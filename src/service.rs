//! The background loop. It sleeps until something wakes it: the keyboard, a changed
//! file, another window in front, a key press in a game, a stop request or the time.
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
/// How often to look for a keyboard that is not there.
const RETRY: Duration = Duration::from_secs(3);
/// How often to check that the keyboard is still under our control.
const CHECK: Duration = Duration::from_secs(15);
/// Programs that save a file in two goes get this long to finish.
const SAVING: Duration = Duration::from_millis(40);
/// Alt+Tab passes through other windows; wait until one stays in front.
const SETTLE: Duration = Duration::from_millis(200);

/// The settings file, beside this program.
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

/// Every settings file and saved theme, with its time and size: if these are the same,
/// so are the files.
type Stamps = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

fn stamps(path: &Path) -> Stamps {
    let files = [THEME_FILE, MACRO_FILE, PROFILE_FILE].map(|name| path.with_file_name(name));
    let themes = std::fs::read_dir(path.with_file_name(THEME_FOLDER));
    let themes = themes.into_iter().flatten().flatten().map(|f| f.path());
    let all = [path.to_path_buf()].into_iter().chain(files).chain(themes);
    let stamp = |p: PathBuf| {
        let about = std::fs::metadata(&p).ok()?;
        Some((p, (about.modified().ok(), about.len())))
    };
    all.filter_map(stamp).collect()
}

/// What can end the wait, other than the time.
#[derive(Clone, Copy)]
enum Wake {
    Stop,
    Keyboard,
    Settings,
    Themes,
    /// Another window came to the front.
    Window,
    /// A key was pressed, for a game.
    Press,
}

pub struct Service<L: FnMut(&str)> {
    path: PathBuf,
    stop: HANDLE,
    /// Set by Windows when a file beside the settings changes.
    changes: HANDLE,
    /// The same for the folder of saved themes, if it is there.
    theme_changes: Option<HANDLE>,
    /// The files as they were when last loaded, and when last tried.
    loaded: Stamps,
    tried: Stamps,
    /// The last problems written to the log, so they are not repeated.
    reported: Vec<String>,
    /// Only while there are profiles.
    watcher: Option<Watcher>,
    /// Macros being played, by the side key that started them.
    runners: BTreeMap<String, Runner>,
    /// Print what side keys do instead of doing it.
    dry_run: bool,
    log: L,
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
            loaded: Stamps::new(),
            tried: stamps(&path),
            reported: Vec::new(),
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
            Ok(config) => {
                self.loaded = self.tried.clone();
                config
            }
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
        let handed_back = kb.give_back();
        if result.is_ok() {
            (self.log)(&match handed_back {
                Ok(()) => "Control handed back to the keyboard".into(),
                Err(e) => format!("Stopped without handing control back: {e}"),
            });
        }
        result
    }

    /// The loop itself, for as long as the keyboard is there.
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
        // When to read the files again, and to see which program is in front.
        let mut reload: Option<Instant> = None;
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
                self.try_again();
                reload = Some(now);
                if !kb.software_lights()? || !kb.software_mode()? {
                    kb.take()?;
                    // Side keys let go in the meantime were not reported.
                    self.runners.clear();
                    self.apply(session.release_all());
                    kb.light_bank(session.bank)?;
                    due = Some(now);
                }
                continue; // the calls above may have queued notices
            }
            if reload.is_some_and(|r| r <= now) {
                reload = None;
                self.reload(session);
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
                reload,
                settled,
                due.filter(|_| idle),
            ];
            let wake = wakes.into_iter().flatten().min().unwrap_or(next_check);
            // Rounded up, so it does not spin through the last millisecond.
            let ms = match idle && kb.hid.notices.is_empty() {
                true => wake.saturating_duration_since(Instant::now()).as_millis() as u32 + 1,
                false => 0,
            };
            match self.wait(kb, presses.as_ref(), ms)? {
                Some(Wake::Stop) => return Ok(()),
                Some(Wake::Keyboard) => {
                    let notice = kb.hid.read(Duration::ZERO)?;
                    kb.hid.notices.extend(notice);
                }
                Some(Wake::Settings | Wake::Themes) => {
                    reload.get_or_insert(Instant::now() + SAVING);
                }
                Some(Wake::Window) => settled = Some(Instant::now() + SETTLE),
                // A press is taken at the top of the loop.
                Some(Wake::Press) | None => {}
            }
        }
    }

    /// Sleep until something happens, for at most `ms`. None if nothing did.
    fn wait(&mut self, kb: &Keyboard, presses: Option<&Presses>, ms: u32) -> Result<Option<Wake>> {
        let events = [
            (Wake::Stop, Some(self.stop)),
            (Wake::Keyboard, Some(kb.hid.read_event())),
            (Wake::Settings, Some(self.changes)),
            (Wake::Themes, self.theme_changes),
            (Wake::Window, self.watcher.as_ref().map(Watcher::event)),
            (Wake::Press, presses.map(Presses::event)),
        ];
        let events = events.into_iter().filter_map(|(w, h)| Some((w, h?)));
        let (wakes, handles): (Vec<Wake>, Vec<HANDLE>) = events.unzip();
        let result =
            unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, ms) };
        if result == WAIT_FAILED {
            return Err("wait failed".into());
        }
        let wake = wakes.get((result - WAIT_OBJECT_0) as usize).copied();
        // Ask for the next change before reading the files, so none is missed.
        match wake {
            Some(Wake::Settings) => unsafe {
                FindNextChangeNotification(self.changes);
            },
            Some(Wake::Themes) => self.keep_watching_themes(),
            _ => {}
        }
        Ok(wake)
    }

    fn keep_watching_themes(&mut self) {
        if let Some(handle) = self.theme_changes
            && unsafe { FindNextChangeNotification(handle) } == 0
        {
            // The folder is gone. `try_again` looks for a new one.
            unsafe { FindCloseChangeNotification(handle) };
            self.theme_changes = None;
        }
    }

    /// At the regular check, give what failed before another chance: files that were
    /// locked, and a folder that was missing.
    fn try_again(&mut self) {
        if self.tried != self.loaded {
            self.tried.clear();
        }
        if self.theme_changes.is_none() {
            self.theme_changes = watch(&self.path.with_file_name(THEME_FOLDER));
        }
    }

    /// Read the settings again if any file changed. New side keys or profiles stop
    /// the macros that are playing; a new theme does not.
    fn reload(&mut self, session: &mut Session) {
        let now = stamps(&self.path);
        // Without a settings file, someone is just replacing it.
        if now == self.tried || !now.contains_key(&self.path) {
            return;
        }
        self.tried = now;
        let config = match Config::load(&self.path) {
            Ok(config) => config,
            Err(e) => {
                return self.report(vec![format!(
                    "Settings not loaded, keeping the old ones: {e}"
                )]);
            }
        };
        let same = |name: &str| {
            let file = self.path.with_file_name(name);
            self.tried.get(&file) == self.loaded.get(&file)
        };
        let same_settings = self.tried.get(&self.path) == self.loaded.get(&self.path);
        let same_keys = same_settings && same(MACRO_FILE) && same(PROFILE_FILE);
        self.loaded = self.tried.clone();
        let profile = session.config.profile;
        session.config = config;
        if same_keys {
            session.config.profile = profile;
        } else {
            self.runners.clear();
            self.pick_profile(session);
        }
        self.mention_problems(session);
        // Not for every theme: the designer saves many times a minute.
        if !same_settings {
            (self.log)("Settings reloaded");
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
        let problems = std::mem::take(&mut session.config.problems);
        self.report(problems.iter().map(|p| format!("Ignored: {p}")).collect());
    }

    /// Log these problems, unless they are the same as last time.
    fn report(&mut self, problems: Vec<String>) {
        if problems != self.reported {
            problems.iter().for_each(|p| (self.log)(p));
            self.reported = problems;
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

    /// Do what the side keys ask for.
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
                // Nobody should start anything from a locked PC.
                Effect::Down(_) | Effect::Perform(_) | Effect::Play(..)
                    if !input::desktop_is_open() => {}
                Effect::Down(keys) => input::down(&keys),
                Effect::Up(keys) => input::up(&keys),
                Effect::Perform(action) => {
                    action.perform(self.path.parent().unwrap_or(Path::new("")));
                }
                Effect::Play(key, played) => {
                    let running = self.runners.get(&key).filter(|r| r.is_running());
                    if running.is_none_or(|r| r.played != played) {
                        // Another bank may have left a different macro playing. It has
                        // to let go of its keys before the new one starts.
                        self.runners.remove(&key);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_to_a_settings_file_or_theme_is_noticed() {
        let folder = std::env::temp_dir().join(format!("g815-stamps-{}", std::process::id()));
        let themes = folder.join(THEME_FOLDER);
        std::fs::create_dir_all(&themes).unwrap();
        let settings = folder.join("g815.toml");
        let (old, new) = (themes.join("Old.toml"), themes.join("New.toml"));
        std::fs::write(&settings, "").unwrap();
        std::fs::write(&new, "").unwrap();
        let mut seen = vec![stamps(&settings)];
        let mut differs = |what: &str| {
            let now = stamps(&settings);
            assert_ne!(seen.last(), Some(&now), "{what}");
            seen.push(now);
        };
        std::fs::write(&old, "").unwrap();
        let long_ago = SystemTime::now() - Duration::from_secs(86_400);
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(long_ago).unwrap();
        drop(file);
        differs("a theme older than the others");
        std::fs::rename(&old, themes.join("Renamed.toml")).unwrap();
        differs("a renamed theme");
        std::fs::remove_file(themes.join("Renamed.toml")).unwrap();
        differs("a deleted theme");
        std::fs::write(folder.join(MACRO_FILE), "x").unwrap();
        differs("a new macro file");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
