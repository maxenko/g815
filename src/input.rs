//! Key names, and sending keys and text to Windows.
use crate::Result;
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// Key names and their codes in Windows. Letters, digits, F keys and the number
/// pad's digits are worked out in [`key`].
const NAMED: &[(&str, u16)] = &[
    ("ctrl", 0x11),
    ("shift", 0x10),
    ("alt", 0x12),
    ("win", 0x5B),
    ("enter", 0x0D),
    ("tab", 0x09),
    ("esc", 0x1B),
    ("space", 0x20),
    ("backspace", 0x08),
    ("delete", 0x2E),
    ("insert", 0x2D),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("printscreen", 0x2C),
    ("pause", 0x13),
    ("menu", 0x5D),
    ("mute", 0xAD),
    ("volumedown", 0xAE),
    ("volumeup", 0xAF),
    ("next", 0xB0),
    ("previous", 0xB1),
    ("stop", 0xB2),
    ("playpause", 0xB3),
    // The rest of the keyboard, by the names its lights have.
    ("play", 0xB3),
    ("lshift", 0xA0),
    ("rshift", 0xA1),
    ("lctrl", 0xA2),
    ("rctrl", 0xA3),
    ("lalt", 0xA4),
    ("ralt", 0xA5),
    ("lwin", 0x5B),
    ("capslock", 0x14),
    ("numlock", 0x90),
    ("scrolllock", 0x91),
    ("semicolon", 0xBA),
    ("equals", 0xBB),
    ("comma", 0xBC),
    ("minus", 0xBD),
    ("period", 0xBE),
    ("slash", 0xBF),
    ("grave", 0xC0),
    ("lbracket", 0xDB),
    ("backslash", 0xDC),
    ("rbracket", 0xDD),
    ("quote", 0xDE),
    ("num_star", 0x6A),
    ("num_plus", 0x6B),
    ("num_minus", 0x6D),
    ("num_dot", 0x6E),
    ("num_slash", 0x6F),
];

/// The virtual-key code of a key name.
pub fn key(name: &str) -> Option<u16> {
    if let &[c] = name.as_bytes() {
        return c
            .is_ascii_alphanumeric()
            .then(|| c.to_ascii_uppercase() as u16);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    if let Some(n) = name.strip_prefix("num").and_then(|n| n.parse::<u16>().ok()) {
        return (0..=9).contains(&n).then_some(0x60 + n);
    }
    NAMED.iter().find(|(n, _)| *n == name).map(|&(_, vk)| vk)
}

/// What the keyboard itself calls a key: its USB usage. 0xE0 to 0xE7 are modifiers.
pub fn usage(vk: u16) -> Option<u8> {
    const OTHERS: &[(u16, u8)] = &[
        (0x0D, 0x28), // enter
        (0x1B, 0x29), // esc
        (0x08, 0x2A), // backspace
        (0x09, 0x2B), // tab
        (0x20, 0x2C), // space
        (0xBD, 0x2D), // minus
        (0xBB, 0x2E), // equals
        (0xDB, 0x2F), // lbracket
        (0xDD, 0x30), // rbracket
        (0xDC, 0x31), // backslash
        (0xBA, 0x33), // semicolon
        (0xDE, 0x34), // quote
        (0xC0, 0x35), // grave
        (0xBC, 0x36), // comma
        (0xBE, 0x37), // period
        (0xBF, 0x38), // slash
        (0x14, 0x39), // capslock
        (0x2C, 0x46), // printscreen
        (0x91, 0x47), // scrolllock
        (0x13, 0x48), // pause
        (0x2D, 0x49), // insert
        (0x24, 0x4A), // home
        (0x21, 0x4B), // pageup
        (0x2E, 0x4C), // delete
        (0x23, 0x4D), // end
        (0x22, 0x4E), // pagedown
        (0x27, 0x4F), // right
        (0x25, 0x50), // left
        (0x28, 0x51), // down
        (0x26, 0x52), // up
        (0x90, 0x53), // numlock
        (0x6F, 0x54), // num_slash
        (0x6A, 0x55), // num_star
        (0x6D, 0x56), // num_minus
        (0x6B, 0x57), // num_plus
        (0x60, 0x62), // num0
        (0x6E, 0x63), // num_dot
        (0x5D, 0x65), // menu
        (0x11, 0xE0), // ctrl
        (0xA2, 0xE0), // lctrl
        (0x10, 0xE1), // shift
        (0xA0, 0xE1), // lshift
        (0x12, 0xE2), // alt
        (0xA4, 0xE2), // lalt
        (0x5B, 0xE3), // win
        (0xA3, 0xE4), // rctrl
        (0xA1, 0xE5), // rshift
        (0xA5, 0xE6), // ralt
    ];
    Some(match vk {
        0x41..=0x5A => (vk - 0x41) as u8 + 0x04, // letters
        0x31..=0x39 => (vk - 0x31) as u8 + 0x1E, // digits, where 0 comes last
        0x30 => 0x27,
        0x70..=0x7B => (vk - 0x70) as u8 + 0x3A, // F1 to F12
        0x7C..=0x87 => (vk - 0x7C) as u8 + 0x68, // F13 to F24
        0x61..=0x69 => (vk - 0x61) as u8 + 0x59, // number pad
        _ => OTHERS.iter().find(|(key, _)| *key == vk)?.1,
    })
}

/// "ctrl+shift+t" to virtual-key codes.
pub fn parse_chord(chord: &str) -> Result<Vec<u16>> {
    chord
        .split('+')
        .map(|part| {
            let name = part.trim().to_lowercase();
            key(&name).ok_or_else(|| format!("unknown key {name:?} in {chord:?}"))
        })
        .collect()
}

fn keyboard_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
    }
}

/// The event for pressing or releasing a key.
fn entry(vk: u16, flags: u32) -> INPUT {
    let extended = matches!(vk, 0x21..=0x28 | 0x2C..=0x2E | 0x5B | 0x5D | 0x6F | 0x90 | 0xA3 | 0xA5 | 0xAD..=0xB3);
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    keyboard_input(
        vk,
        scan,
        flags | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 },
    )
}

/// Whether the user's own desktop is showing. While the PC is locked, or Windows asks
/// for permission, this program may not open what is on screen.
pub fn desktop_is_open() -> bool {
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        !desktop.is_null() && CloseDesktop(desktop) != 0
    }
}

/// Press keys, in this order.
pub fn down(vks: &[u16]) {
    send(&vks.iter().map(|&vk| entry(vk, 0)).collect::<Vec<_>>());
}

/// Let go of keys, the last one first.
pub fn up(vks: &[u16]) {
    send(
        &vks.iter()
            .rev()
            .map(|&vk| entry(vk, KEYEVENTF_KEYUP))
            .collect::<Vec<_>>(),
    );
}

/// Let go of some keys and press others, with nothing able to come between.
pub fn change(up: &[u16], down: &[u16]) {
    let released = up.iter().rev().map(|&vk| entry(vk, KEYEVENTF_KEYUP));
    send(
        &released
            .chain(down.iter().map(|&vk| entry(vk, 0)))
            .collect::<Vec<_>>(),
    );
}

/// Type text, whatever the keyboard language is.
pub fn type_text(text: &str) {
    let inputs: Vec<_> = text
        .replace("\r\n", "\n") // as some editors save it
        .replace('\n', "\r") // the Enter key
        .encode_utf16()
        .flat_map(|u| [0, KEYEVENTF_KEYUP].map(|f| keyboard_input(0, u, KEYEVENTF_UNICODE | f)))
        .collect();
    send(&inputs);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs someone signed in and the PC unlocked, so only on request.
    #[test]
    #[ignore]
    fn the_desktop_is_open_while_the_pc_is_in_use() {
        assert!(desktop_is_open());
    }

    #[test]
    fn every_key_but_the_media_keys_can_be_stored() {
        let missing = |(name, vk): &(&'static str, u16)| usage(*vk).is_none().then_some(*name);
        let missing: Vec<_> = NAMED.iter().filter_map(missing).collect();
        let media = "mute volumedown volumeup next previous stop playpause play";
        assert_eq!(missing, media.split(' ').collect::<Vec<_>>());
        let code = |name| usage(key(name).unwrap()).unwrap();
        let keys = [
            "a", "z", "1", "0", "f1", "f12", "f13", "f24", "num1", "num9",
        ];
        let codes = [4, 0x1D, 0x1E, 0x27, 0x3A, 0x45, 0x68, 0x73, 0x59, 0x61];
        assert_eq!(keys.map(code), codes);
    }

    #[test]
    fn every_key_that_can_be_pressed_has_a_code() {
        let unknown: Vec<_> = crate::layout::keys()
            .iter()
            .map(|k| k.name)
            .filter(|n| key(n).is_none())
            .collect();
        // Not keys to Windows, or not told apart from another one.
        assert_eq!(
            unknown,
            [
                "logo",
                "brightness",
                "g1",
                "g2",
                "g3",
                "g4",
                "g5",
                "num_enter",
                "rwin"
            ]
        );
    }
}
