//! The background loop. It sleeps until the keyboard, the config folder, a
//! stop request or a timer wakes it.
use crate::config::{Config, MACRO_FILE, PROFILE_FILE, THEME_FILE, THEME_FOLDER};
use crate::keyboard::{Keyboard, SERVICE_ID};
use crate::macros::{Repeat, Runner};
use crate::player::{Frame, Player};
use crate::presses::Presses;
use crate::profiles;
use crate::programs::{Programs, Watcher};
use crate::session::{Effect, Session, Source};
use crate::{Result, input, wide};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::*;

const STOP_EVENT: &str = "Local\\g815-stop"; // also marks that a copy is running
const RETRY: Duration = Duration::from_secs(3);
/// How often to check that the keyboard is still under our control.
const CHECK: Duration = Duration::from_secs(15);
/// Alt+Tab passes through other windows; wait until one stays in front.
const SETTLE: Duration = Duration::from_millis(200);

pub fn config_path() -> PathBuf {
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name("g815.toml")
}

/// Ask a running copy to stop. False if there is none.
pub fn stop() -> bool {
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide(STOP_EVENT).as_ptr());
        if event.is_null() {
            return false;
        }
        SetEvent(event);
        CloseHandle(event);
        true
    }
}

pub fn is_running() -> bool {
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide(STOP_EVENT).as_ptr());
        !event.is_null() && CloseHandle(event) != 0
    }
}

pub struct Service<L: FnMut(&str)> {
    path: PathBuf,
    stop: HANDLE,
    changes: HANDLE,
    theme_changes: Option<HANDLE>,
    stamps: [Option<SystemTime>; 5],
    /// Only while there are profiles.
    watcher: Option<Watcher>,
    /// Macros being played, by the side key that started them.
    runners: BTreeMap<String, Runner>,
    dry_run: bool,
    log: L,
}

/// When the settings, theme, macros, profiles and newest saved theme changed.
fn modified(path: &Path) -> [Option<SystemTime>; 5] {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let beside = |name| time(&path.with_file_name(name));
    let themes = std::fs::read_dir(path.with_file_name(THEME_FOLDER));
    let newest = themes
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| time(&f.path()))
        .max();
    [
        time(path),
        beside(THEME_FILE),
        beside(MACRO_FILE),
        beside(PROFILE_FILE),
        newest,
    ]
}

/// Has Windows set an event whenever a file in this folder changes.
fn watch(folder: &Path) -> Option<HANDLE> {
    let kinds = FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME;
    let name = wide(&folder.to_string_lossy());
    let handle = unsafe { FindFirstChangeNotificationW(name.as_ptr(), 0, kinds) };
    (handle != INVALID_HANDLE_VALUE).then_some(handle)
}

impl<L: FnMut(&str)> Service<L> {
    pub fn new(path: PathBuf, dry_run: bool, log: L) -> Result<Self> {
        let stop = unsafe { CreateEventW(null(), 1, 0, wide(STOP_EVENT).as_ptr()) };
        if stop.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Err("already running".into());
        }
        let folder = path.parent().unwrap_or(Path::new("."));
        let changes = watch(folder).ok_or_else(|| format!("cannot watch {}", folder.display()))?;
        let themes = folder.join(THEME_FOLDER);
        let _ = std::fs::create_dir_all(&themes); // without it, only saved themes go unwatched
        Ok(Self {
            stamps: modified(&path),
            runners: BTreeMap::new(),
            watcher: None,
            theme_changes: watch(&themes),
            path,
            stop,
            changes,
            dry_run,
            log,
        })
    }

    pub fn run(&mut self) -> Result<()> {
        let mut session = Session::new(match Config::load(&self.path) {
            Ok(config) => config,
            Err(e) => {
                (self.log)(&format!(
                    "Using the built-in settings until this is fixed: {e}"
                ));
                Config::parse(include_str!("../g815.toml"))?
            }
        });
        self.mention_problems(&mut session);
        let mut last = String::new();
        loop {
            let result = self.connected(&mut session);
            self.runners.clear();
            self.apply(session.release_all());
            match result {
                Ok(()) => return Ok(()),
                Err(e) if e != last => {
                    (self.log)(&format!("{e}. Waiting for the keyboard"));
                    last = e;
                }
                Err(_) => {}
            }
            if unsafe { WaitForSingleObject(self.stop, RETRY.as_millis() as u32) } == WAIT_OBJECT_0
            {
                return Ok(());
            }
            self.reload(&mut session);
        }
    }

    /// Serve one connection. Ok means a stop was requested.
    fn connected(&mut self, session: &mut Session) -> Result<()> {
        let mut kb = Keyboard::open(SERVICE_ID)?;
        let result = self.serve(&mut kb, session);
        // After an unplug this fails at once and there is nothing to hand back.
        match (result, kb.give_back()) {
            (Ok(()), handed_back) => {
                handed_back?;
                (self.log)("Control handed back to the keyboard");
                Ok(())
            }
            (failed, _) => failed,
        }
    }

    fn serve(&mut self, kb: &mut Keyboard, session: &mut Session) -> Result<()> {
        kb.take()?;
        kb.light_bank(session.bank)?;
        self.pick_profile(session);
        let mut player = Player::new(session.config.look().clone());
        let mut presses = None;
        self.listen(&mut presses, &player);
        let mut started = Instant::now();
        let mut due = Some(started); // when to work out the next colors
        (self.log)(&format!("Running: {} lights, side keys on", kb.leds.len()));
        if kb.brightness()? == 0 {
            (self.log)(
                "The keyboard's brightness is 0. Use its brightness key, or: g815 brightness 100",
            );
        }
        let mut next_check = Instant::now() + CHECK;
        let mut rival = false;
        let mut settled: Option<Instant> = None;
        loop {
            while let Some(r) = kb.hid.notices.pop_front() {
                if kb.is_rival_paint(&r) && !rival {
                    rival = true;
                    (self.log)(
                        "Another program is also painting the keys (Windows Dynamic Lighting?)",
                    );
                }
                let source = match r[2] {
                    _ if r[3] != 0 => continue,
                    i if i == kb.gkeys => Source::GKeys,
                    i if i == kb.mkeys => Source::MKeys,
                    i if i == kb.mr => Source::Mr,
                    _ => continue,
                };
                let effects = session.keys(source, r[4], Instant::now());
                if self.apply(effects) {
                    kb.light_bank(session.bank)?;
                    due = Some(Instant::now());
                }
            }
            let now = Instant::now();
            self.apply(session.tick(now));
            if now >= next_check {
                next_check = now + CHECK;
                settled = Some(now); // in case Windows did not mention a change
                if !kb.software_lights()? || !kb.software_mode()? {
                    kb.take()?;
                    kb.light_bank(session.bank)?;
                    due = Some(now);
                }
                continue; // the calls above may have queued notices
            }
            if settled.is_some_and(|s| s <= now) {
                settled = None;
                self.pick_profile(session);
            }
            if session.config.look() != player.look() {
                player = Player::new(session.config.look().clone());
                self.listen(&mut presses, &player);
                started = now;
                due = Some(now);
            }
            for led in presses.iter().flat_map(Presses::take) {
                player.press(led);
                due = Some(now); // shown at once
            }
            // A few commands at a time, so side keys never wait for a big repaint.
            // New colors wait for the old ones: a busy keyboard skips frames.
            let mut idle = kb.send(3)?;
            if idle && due.is_some_and(|d| d <= now) {
                due = match player.frame(&kb.leds, session.bank, now - started) {
                    Frame::BuiltIn(animation) => {
                        kb.animate(animation)?;
                        None
                    }
                    Frame::Colors(colors, next) => {
                        kb.paint(colors)?;
                        next.map(|n| now + n)
                    }
                };
                idle = kb.send(3)?;
            }
            let wakes = [
                Some(next_check),
                session.deadline(),
                settled,
                due.filter(|_| idle),
            ];
            let wake = wakes.into_iter().flatten().min().unwrap_or(next_check);
            // Rounded up, so it does not spin through the last millisecond.
            let ms = match idle && kb.hid.notices.is_empty() {
                true => wake.saturating_duration_since(Instant::now()).as_millis() as u32 + 1,
                false => 0,
            };
            let mut handles = vec![self.stop, kb.hid.read_event(), self.changes];
            let programs = self.watcher.as_ref().map(Watcher::event);
            handles.extend(programs);
            handles.extend(self.theme_changes);
            let others = handles.len() as u32;
            handles.extend(presses.as_ref().map(Presses::event));
            let count = handles.len() as u32;
            match unsafe { WaitForMultipleObjects(count, handles.as_ptr(), 0, ms) } {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_FAILED => return Err("wait failed".into()),
                1 => {
                    if let Some(r) = kb.hid.read(Duration::ZERO)? {
                        kb.hid.notices.push_back(r);
                    }
                }
                2 => {
                    unsafe { FindNextChangeNotification(self.changes) };
                    self.reload(session);
                }
                n if n == others => {} // a key press, taken above
                3 if programs.is_some() => settled = Some(Instant::now() + SETTLE),
                3 | 4 => {
                    // Fails if the folder is gone; then stop listening to it.
                    let again = |h: &HANDLE| unsafe { FindNextChangeNotification(*h) } != 0;
                    self.theme_changes = self.theme_changes.filter(again);
                    self.reload(session);
                }
                _ => {}
            }
        }
    }

    /// Re-read the settings if the file changed. True if new ones were loaded.
    fn reload(&mut self, session: &mut Session) -> bool {
        let stamps = modified(&self.path);
        let same = |i: usize| stamps[i] == self.stamps[i];
        let (same_settings, same_keys) = (same(0), same(2) && same(3));
        if stamps[0].is_none() || stamps == self.stamps {
            return false;
        }
        self.stamps = stamps;
        match Config::load(&self.path) {
            Ok(config) => {
                let profile = session.config.profile;
                session.config = config;
                if same_settings && same_keys {
                    session.config.profile = profile;
                } else {
                    self.runners.clear();
                    self.mention_problems(session);
                    self.pick_profile(session);
                }
                // The designer saves many times a minute.
                if !same_settings {
                    (self.log)("Settings reloaded");
                }
                true
            }
            Err(e) => {
                (self.log)(&format!("Settings not loaded, keeping the old ones: {e}"));
                false
            }
        }
    }

    /// Listen for key presses only while something reacts to them.
    fn listen(&mut self, presses: &mut Option<Presses>, player: &Player) {
        if !player.wants_presses() {
            *presses = None;
        } else if presses.is_none() {
            *presses = Presses::start().map_err(|e| (self.log)(&e)).ok();
        }
    }

    fn mention_problems(&mut self, session: &mut Session) {
        for problem in std::mem::take(&mut session.config.problems) {
            (self.log)(&format!("Left out: {problem}"));
        }
    }

    /// Switch to the profile of the program in use.
    fn pick_profile(&mut self, session: &mut Session) {
        let config = &mut session.config;
        if config.profiles.is_empty() {
            self.watcher = None;
            config.profile = None;
            return;
        }
        if self.watcher.is_none() {
            // Without it, changes are still noticed at the regular check.
            self.watcher = Watcher::start().map_err(|e| (self.log)(&e)).ok();
        }
        let programs = Programs::now();
        // Nothing is in front for a moment while windows change places.
        if programs.front.is_none() && config.profile.is_some() {
            return;
        }
        let chosen = profiles::choose(&config.profiles, programs.front.as_deref(), &programs);
        if chosen != config.profile {
            config.profile = chosen;
            self.runners.clear();
        }
    }

    /// Returns true if the bank changed and the lights need repainting.
    fn apply(&mut self, effects: Vec<Effect>) -> bool {
        let mut repaint = false;
        for effect in effects {
            if self.dry_run {
                (self.log)(&format!("{effect:?}"));
            }
            match effect {
                Effect::Bank(_) => repaint = true,
                _ if self.dry_run => {}
                Effect::Down(keys) => input::down(&keys),
                Effect::Up(keys) => input::up(&keys),
                Effect::Perform(action) => action.perform(),
                Effect::Play(key, played) => {
                    let running = self.runners.get(&key).is_some_and(Runner::is_running);
                    if !running {
                        self.runners.insert(key, Runner::start(played));
                    } else if played.repeat == Repeat::Toggle {
                        self.runners.remove(&key);
                    }
                }
                Effect::Finish(key) => drop(self.runners.remove(&key)),
            }
        }
        repaint
    }
}

impl<L: FnMut(&str)> Drop for Service<L> {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.changes);
            self.theme_changes.map(|h| FindCloseChangeNotification(h));
            CloseHandle(self.stop);
        }
    }
}
