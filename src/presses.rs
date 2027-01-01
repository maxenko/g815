//! Which keys are being pressed, as the lights on them. Used only while a mode that
//! reacts to keys is playing. Presses are passed on and forgotten: never kept,
//! counted or written anywhere.
use crate::values::led;
use crate::{Result, wide};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::{CreateEventW, GetCurrentThreadId, SetEvent};
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Key positions by scan code, in runs of neighbouring codes. These follow the
/// place of a key, whatever letter the keyboard language puts on it.
const PLAIN: &[(u16, &str)] = &[
    (0x01, "esc 1 2 3 4 5 6 7 8 9 0 minus equals backspace tab"),
    (0x10, "q w e r t y u i o p lbracket rbracket enter lctrl"),
    (
        0x1E,
        "a s d f g h j k l semicolon quote grave lshift backslash",
    ),
    (
        0x2C,
        "z x c v b n m comma period slash rshift num_star lalt space capslock",
    ),
    (0x3B, "f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 numlock scrolllock"),
    (
        0x47,
        "num7 num8 num9 num_minus num4 num5 num6 num_plus num1 num2 num3 num0 num_dot",
    ),
    (0x57, "f11 f12"),
];
/// The same for keys that Windows marks as extended.
const EXTENDED: &[(u16, &str)] = &[
    (0x10, "previous"),
    (0x19, "next"),
    (0x1C, "num_enter rctrl"),
    (0x20, "mute"),
    (0x22, "play"),
    (0x35, "num_slash"),
    (0x37, "printscreen ralt"),
    (0x47, "home up pageup"),
    (0x4B, "left"),
    (0x4D, "right"),
    (0x4F, "end down pagedown insert delete"),
    (0x5B, "lwin rwin menu"),
];

fn light(scan: u16, flags: u32) -> Option<u8> {
    let runs = match flags {
        _ if flags & RI_KEY_E1 != 0 => return (scan == 0x1D).then(|| led("pause")).flatten(),
        _ if flags & RI_KEY_E0 != 0 => EXTENDED,
        _ => PLAIN,
    };
    let (start, names) = runs.iter().rev().find(|r| r.0 <= scan)?;
    led(names.split(' ').nth(usize::from(scan - start))?)
}

/// Listens until dropped. Only one at a time: Windows lets a program listen once, so
/// stopping one would stop them all.
pub struct Presses {
    event: HANDLE,
    pressed: Receiver<u8>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Presses {
    pub fn start() -> Result<Self> {
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            return Err("cannot listen for key presses".into());
        }
        let (send, pressed) = channel();
        let (ready, started) = channel();
        let signal = event as usize;
        let thread = std::thread::spawn(move || unsafe {
            let class = wide("STATIC");
            // Seen by nobody: it only exists to receive the messages.
            let (w, n) = (HWND_MESSAGE, null_mut());
            let window = CreateWindowExW(0, class.as_ptr(), null(), 0, 0, 0, 0, 0, w, n, n, null());
            let size = size_of::<RAWINPUTDEVICE>() as u32;
            let mut device = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 6, // keyboards
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: window,
            };
            let works = !window.is_null() && RegisterRawInputDevices(&device, 1, size) != 0;
            let _ = ready.send(works.then(|| GetCurrentThreadId()));
            let mut down = Vec::new();
            let mut message: MSG = std::mem::zeroed();
            while works && GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if message.message == WM_INPUT
                    && let Some(led) = new_press(message.lParam as HRAWINPUT, &mut down)
                {
                    let _ = send.send(led);
                    SetEvent(signal as HANDLE);
                }
                DispatchMessageW(&message);
            }
            device.dwFlags = RIDEV_REMOVE;
            device.hwndTarget = null_mut();
            RegisterRawInputDevices(&device, 1, size);
            DestroyWindow(window);
        });
        let thread_id = started.recv().ok().flatten().unwrap_or(0);
        let presses = Self {
            event,
            pressed,
            thread_id,
            thread: Some(thread),
        };
        match thread_id {
            0 => Err("cannot listen for key presses".into()),
            _ => Ok(presses),
        }
    }

    /// Set when there are new presses.
    pub fn event(&self) -> HANDLE {
        self.event
    }

    pub fn take(&self) -> impl Iterator<Item = u8> {
        self.pressed.try_iter()
    }
}

/// The light of a key that just went down. `down` is the keys held now, so that
/// holding one counts once.
fn new_press(input: HRAWINPUT, down: &mut Vec<u8>) -> Option<u8> {
    let key = unsafe {
        let mut data: RAWINPUT = std::mem::zeroed();
        let mut size = size_of::<RAWINPUT>() as u32;
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let data_at = (&raw mut data).cast();
        let read = GetRawInputData(input, RID_INPUT, data_at, &mut size, header);
        // Keys from remote desktop or a remapper have no device, but count too.
        if read == u32::MAX || data.header.dwType != RIM_TYPEKEYBOARD {
            return None;
        }
        data.data.keyboard
    };
    // 255 is a filler that comes along with some keys.
    let led = light(key.MakeCode, u32::from(key.Flags)).filter(|_| key.VKey != 255)?;
    let held = down.contains(&led);
    down.retain(|k| *k != led);
    if u32::from(key.Flags) & RI_KEY_BREAK != 0 {
        return None;
    }
    down.push(led);
    (!held).then_some(led)
}

impl Drop for Presses {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe { CloseHandle(self.event) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_key_has_its_own_light() {
        let mut lights = BTreeSet::new();
        for (runs, flags) in [(PLAIN, 0), (EXTENDED, RI_KEY_E0)] {
            for (start, names) in runs {
                for (i, name) in names.split(' ').enumerate() {
                    let found = light(start + i as u16, flags);
                    assert!(found.is_some() && found == led(name), "{name}");
                    assert!(lights.insert(found), "{name} is there twice");
                }
            }
        }
        assert_eq!(light(0x1D, RI_KEY_E1), led("pause"));
        assert_eq!((light(0x7F, 0), light(0x56, 0)), (None, None));
        let named = |k: &crate::layout::Key| lights.contains(&led(k.name)) || k.name == "pause";
        let missing = crate::layout::keys().into_iter().filter(|k| !named(k));
        let missing: Vec<_> = missing.map(|k| k.name).collect();
        assert_eq!(
            missing,
            ["logo", "brightness", "g1", "g2", "g3", "g4", "g5"]
        );
    }

    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn listening_starts_and_stops() {
        let _one = ONE.lock();
        for _ in 0..3 {
            drop(Presses::start().unwrap());
        }
    }

    /// Taps the right Ctrl key for real, so it only runs when asked for.
    #[test]
    #[ignore = "presses a real key"]
    fn a_key_press_arrives_once() {
        let _one = ONE.lock();
        let presses = Presses::start().unwrap();
        let key = [crate::input::key("rctrl").unwrap()];
        crate::input::down(&key);
        crate::input::down(&key); // as if held
        crate::input::up(&key);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mine = presses.take().filter(|k| Some(*k) == led("rctrl"));
        assert_eq!(mine.count(), 1);
    }
}
