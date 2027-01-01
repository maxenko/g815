//! g815.toml: lights and side-key actions.
use crate::input::parse_chord;
use crate::keyboard::Rgb;
use crate::{Result, input, wide};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;
use toml::{Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Keys(Vec<u16>),
    Text(String),
    Open(String),
    Run(Vec<String>),
    Wait(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A lone chord, held down for as long as the side key is.
    Chord(Vec<u16>),
    Steps(Vec<Step>),
}

impl Action {
    /// Carry out the whole action, on its own thread so waits block nothing.
    pub fn perform(self) {
        let steps = match self {
            Action::Chord(keys) => vec![Step::Keys(keys)],
            Action::Steps(steps) => steps,
        };
        std::thread::spawn(move || steps.into_iter().for_each(perform));
    }
}

fn perform(step: Step) {
    match step {
        Step::Keys(keys) => {
            input::down(&keys);
            input::up(&keys);
        }
        Step::Text(text) => input::type_text(&text),
        Step::Wait(ms) => std::thread::sleep(Duration::from_millis(ms)),
        Step::Run(command) => {
            let _ = std::process::Command::new(&command[0])
                .args(&command[1..])
                .spawn();
        }
        Step::Open(target) => unsafe {
            use windows_sys::Win32::UI::{
                Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL,
            };
            ShellExecuteW(
                null_mut(),
                null(),
                wide(&target).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        },
    }
}

pub struct Config {
    pub hold: Duration,
    pub base: Rgb,
    key_colors: BTreeMap<u8, Rgb>,
    bank_colors: HashMap<u8, Rgb>,
    actions: HashMap<(u8, String), Action>, // bank 0 = every bank
}

const G_LEDS: std::ops::RangeInclusive<u8> = 180..=184;

fn led(name: &str) -> Option<u8> {
    const FROM_ENTER: &str = "enter esc backspace tab space minus equals lbracket rbracket \
        backslash iso_hash semicolon quote grave comma period slash capslock";
    const FROM_PRINT: &str = "printscreen scrolllock pause insert home pageup delete end pagedown \
        right left down up numlock num_slash num_star num_minus num_plus num_enter num1 num2 num3 \
        num4 num5 num6 num7 num8 num9 num0 num_dot iso_backslash menu";
    const MODIFIERS: &str = "lctrl lshift lalt lwin rctrl rshift ralt rwin";
    if let &[c] = name.as_bytes() {
        return "abcdefghijklmnopqrstuvwxyz1234567890"
            .find(c as char)
            .map(|i| i as u8 + 1);
    }
    let numbered = |prefix, last, offset| {
        name.strip_prefix(prefix)
            .and_then(|n: &str| n.parse::<u8>().ok())
            .filter(|n| (1..=last).contains(n))
            .map(|n| n + offset)
    };
    let listed = |list: &str, first: u8| {
        list.split_whitespace()
            .position(|n| n == name)
            .map(|i| first + i as u8)
    };
    numbered("f", 12, 54)
        .or_else(|| numbered("g", 5, 179))
        .or_else(|| listed(FROM_ENTER, 37))
        .or_else(|| listed(FROM_PRINT, 67))
        .or_else(|| listed(MODIFIERS, 104))
        .or((name == "logo").then_some(210))
}

fn bank_number(name: &str) -> Result<u8> {
    match name {
        "all" => Ok(0),
        "M1" => Ok(1),
        "M2" => Ok(2),
        "M3" => Ok(3),
        _ => Err(format!("unknown bank {name:?}")),
    }
}

fn rgb(value: &Value, scale: f64) -> Result<Rgb> {
    let bad = || format!("color {value} is not \"RRGGBB\"");
    let hex = value.as_str().ok_or_else(bad)?.trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return Err(bad());
    }
    let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
    Ok([n >> 16, n >> 8, n].map(|c| ((c & 0xFF) as f64 * scale).round() as u8))
}

fn step(value: &Value) -> Result<Step> {
    let bad = || format!("unknown action {value}");
    if let Some(chord) = value.as_str() {
        return parse_chord(chord).map(Step::Keys);
    }
    let table = value.as_table().filter(|t| t.len() == 1).ok_or_else(bad)?;
    let (kind, v) = table.iter().next().unwrap();
    match (kind.as_str(), v) {
        ("text", Value::String(s)) => Ok(Step::Text(s.clone())),
        ("open", Value::String(s)) => Ok(Step::Open(s.clone())),
        ("wait", Value::Integer(ms)) => u64::try_from(*ms).map(Step::Wait).map_err(|_| bad()),
        ("run", Value::Array(args)) if !args.is_empty() => args
            .iter()
            .map(|a| a.as_str().map(String::from))
            .collect::<Option<_>>()
            .map(Step::Run)
            .ok_or_else(bad),
        _ => Err(bad()),
    }
}

fn action(value: &Value) -> Result<Action> {
    match value {
        Value::String(chord) => parse_chord(chord).map(Action::Chord),
        Value::Array(steps) => steps
            .iter()
            .map(step)
            .collect::<Result<_>>()
            .map(Action::Steps),
        _ => Ok(Action::Steps(vec![step(value)?])),
    }
}

/// A sub-table, or an empty one if it is missing.
fn table(parent: &Table, name: &str) -> Result<Table> {
    match parent.get(name) {
        None => Ok(Table::new()),
        Some(Value::Table(t)) => Ok(t.clone()),
        Some(_) => Err(format!("{name} should be a section")),
    }
}

/// A whole number, or `default` if it is missing.
fn number(parent: &Table, name: &str, default: i64) -> Result<i64> {
    parent.get(name).map_or(Ok(default), |v| {
        v.as_integer()
            .filter(|n| *n >= 0)
            .ok_or_else(|| format!("{name} should be a whole number"))
    })
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        // A program that is still saving the file can lock it for a moment.
        let mut tries = 0;
        let text = loop {
            match std::fs::read_to_string(path) {
                Ok(text) => break text,
                Err(e) if tries == 10 || e.kind() == std::io::ErrorKind::NotFound => {
                    return Err(format!("{}: {e}", path.display()));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
            tries += 1;
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let root: Table = text.parse().map_err(|e| format!("{e}"))?;
        let lights = table(&root, "lights")?;
        let scale = number(&lights, "brightness", 100)?.min(100) as f64 / 100.0;
        let base = lights
            .get("color")
            .map_or(Ok([255; 3]), |c| rgb(c, scale))?;
        let mut key_colors = BTreeMap::new();
        for (name, color) in &table(&lights, "keys")? {
            let id = led(&name.to_lowercase()).ok_or_else(|| format!("unknown light {name:?}"))?;
            key_colors.insert(id, rgb(color, scale)?);
        }
        let mut bank_colors = HashMap::new();
        for (name, color) in &table(&lights, "banks")? {
            bank_colors.insert(bank_number(name)?, rgb(color, scale)?);
        }
        let mut keys = table(&root, "keys")?;
        let hold = Duration::from_millis(number(&keys, "hold_ms", 350)? as u64);
        keys.remove("hold_ms");
        let mut actions = HashMap::new();
        for bank in keys.keys() {
            for (name, value) in &table(&keys, bank)? {
                let key = name.strip_suffix("_hold").unwrap_or(name);
                if !["G1", "G2", "G3", "G4", "G5", "MR"].contains(&key) {
                    return Err(format!("unknown side key {name:?}"));
                }
                actions.insert((bank_number(bank)?, name.clone()), action(value)?);
            }
        }
        Ok(Self {
            hold,
            base,
            key_colors,
            bank_colors,
            actions,
        })
    }

    pub fn action(&self, bank: u8, name: &str) -> Option<&Action> {
        self.actions
            .get(&(bank, name.into()))
            .or_else(|| self.actions.get(&(0, name.into())))
    }

    pub fn colors(&self, leds: &[u8], bank: u8) -> BTreeMap<u8, Rgb> {
        leds.iter()
            .map(|&id| {
                let bank_color = self.bank_colors.get(&bank).filter(|_| G_LEDS.contains(&id));
                (
                    id,
                    *self
                        .key_colors
                        .get(&id)
                        .or(bank_color)
                        .unwrap_or(&self.base),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn a_file_locked_while_being_saved_is_read_once_released() {
        let path = std::env::temp_dir().join(format!("g815-test-{}.toml", std::process::id()));
        std::fs::write(&path, "[lights]\ncolor = '50ff00'").unwrap();
        let lock = std::fs::OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(std::fs::read_to_string(&path).is_err());
        let saver = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(lock);
        });
        let loaded = Config::load(&path);
        saver.join().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.unwrap().base, [0x50, 0xFF, 0]);
    }
}
