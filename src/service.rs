//! The background loop. It sleeps until the keyboard, the config folder, a
//! stop request or a timer wakes it.
use crate::config::Config;
use crate::keyboard::{Keyboard, SERVICE_ID};
use crate::session::{Effect, Session, Source};
use crate::{Result, input, wide};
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
    stamp: Option<SystemTime>,
    dry_run: bool,
    log: L,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl<L: FnMut(&str)> Service<L> {
    pub fn new(path: PathBuf, dry_run: bool, log: L) -> Result<Self> {
        let stop = unsafe { CreateEventW(null(), 1, 0, wide(STOP_EVENT).as_ptr()) };
        if stop.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Err("already running".into());
        }
        let folder = path
            .parent()
            .unwrap_or(Path::new("."))
            .to_string_lossy()
            .into_owned();
        let changes = unsafe {
            FindFirstChangeNotificationW(
                wide(&folder).as_ptr(),
                0,
                FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME,
            )
        };
        if changes == INVALID_HANDLE_VALUE {
            return Err(format!("cannot watch {folder}"));
        }
        Ok(Self {
            stamp: modified(&path),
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
        let mut last = String::new();
        loop {
            let result = self.connected(&mut session);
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
        show(kb, session, true)?;
        (self.log)(&format!("Running: {} lights, side keys on", kb.leds.len()));
        if kb.brightness()? == 0 {
            (self.log)(
                "The keyboard's brightness is 0. Use its brightness key, or: g815 brightness 100",
            );
        }
        let mut next_check = Instant::now() + CHECK;
        let mut rival = false;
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
                    show(kb, session, false)?;
                }
            }
            let now = Instant::now();
            self.apply(session.tick(now));
            if now >= next_check {
                next_check = now + CHECK;
                if !kb.software_lights()? || !kb.software_mode()? {
                    kb.take()?;
                    show(kb, session, true)?;
                }
                continue; // the calls above may have queued notices
            }
            let wake = session.deadline().map_or(next_check, |d| d.min(next_check));
            // Rounded up, so it does not spin through the last millisecond.
            let ms = wake.saturating_duration_since(now).as_millis() as u32 + 1;
            let handles = [self.stop, kb.hid.read_event(), self.changes];
            match unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, ms) } {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_FAILED => return Err("wait failed".into()),
                1 => {
                    if let Some(r) = kb.hid.read(Duration::ZERO)? {
                        kb.hid.notices.push_back(r);
                    }
                }
                2 => {
                    unsafe { FindNextChangeNotification(self.changes) };
                    if self.reload(session) {
                        show(kb, session, false)?;
                    }
                }
                _ => {}
            }
        }
    }

    /// Re-read the settings if the file changed. True if new ones were loaded.
    fn reload(&mut self, session: &mut Session) -> bool {
        let stamp = modified(&self.path);
        if stamp.is_none() || stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        match Config::load(&self.path) {
            Ok(config) => {
                session.config = config;
                (self.log)("Settings reloaded");
                true
            }
            Err(e) => {
                (self.log)(&format!("Settings not loaded, keeping the old ones: {e}"));
                false
            }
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
            }
        }
        repaint
    }
}

impl<L: FnMut(&str)> Drop for Service<L> {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.changes);
            CloseHandle(self.stop);
        }
    }
}

fn show(kb: &mut Keyboard, session: &Session, first: bool) -> Result<()> {
    let colors = session.config.colors(&kb.leds, session.bank);
    kb.paint(&colors, session.config.base, first)?;
    kb.light_bank(session.bank)
}
