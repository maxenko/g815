//! What side keys do, and how that is written in the settings.
//!
//! To add a kind of action: give it a [`Step`], read it in `step` and carry it out in
//! `perform`. Then describe it in `docs/AGENTS.md`.
use crate::input::{self, parse_chord};
use crate::macros::Macro;
use crate::values::{bank_number, table};
use crate::{Result, saved, wide};
use std::collections::HashMap;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::Duration;
use toml::{Table, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Press these keys together and let go.
    Keys(Vec<u16>),
    /// Type this.
    Text(String),
    /// Open a web address, file, folder or program.
    Open(String),
    /// Start a program with arguments.
    Run(Vec<String>),
    /// Milliseconds.
    Wait(u64),
    /// Go to the next saved theme, or the previous one.
    NextTheme,
    PreviousTheme,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A lone chord, held down for as long as the side key is.
    Chord(Vec<u16>),
    Steps(Vec<Step>),
    /// Key presses with exact timing. The service plays these, so it can stop them.
    Macro(Arc<Macro>),
}

impl From<Arc<Macro>> for Action {
    fn from(played: Arc<Macro>) -> Self {
        Action::Macro(played)
    }
}

impl Action {
    /// Carry out the whole action, on its own thread so waits block nothing. `folder` is
    /// where the settings are.
    pub fn perform(self, folder: &Path) {
        let steps = match self {
            Action::Chord(keys) => vec![Step::Keys(keys)],
            Action::Steps(steps) => steps,
            Action::Macro(_) => return,
        };
        let folder = folder.to_path_buf();
        std::thread::spawn(move || steps.into_iter().for_each(|step| perform(step, &folder)));
    }
}

fn perform(step: Step, folder: &Path) {
    match step {
        Step::Keys(keys) => {
            input::down(&keys);
            input::up(&keys);
        }
        Step::Text(text) => input::type_text(&text),
        Step::Wait(ms) => std::thread::sleep(Duration::from_millis(ms)),
        // Fails only if the current theme cannot be read, which is in the log by then.
        Step::NextTheme => drop(saved::flip(folder, true)),
        Step::PreviousTheme => drop(saved::flip(folder, false)),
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

/// Side-key actions by bank and key. Bank 0 is every bank.
pub type Actions = HashMap<(u8, String), Action>;

/// The keys that can have an action. Each also takes one for holding it, with
/// `_hold` after its name.
const SIDE_KEYS: [&str; 6] = ["G1", "G2", "G3", "G4", "G5", "MR"];

/// Read one step: a shortcut as text, or a table with one entry.
fn step(value: &Value) -> Result<Step> {
    let bad = || format!("unknown action {value}");
    if let Some(chord) = value.as_str() {
        return parse_chord(chord).map(Step::Keys);
    }
    let table = value.as_table().filter(|t| t.len() == 1).ok_or_else(bad)?;
    let (kind, v) = table.iter().next().unwrap();
    match (kind.as_str(), v) {
        ("text", Value::String(s)) => Ok(Step::Text(s.clone())),
        ("theme", Value::String(s)) if s == "next" => Ok(Step::NextTheme),
        ("theme", Value::String(s)) if s == "previous" => Ok(Step::PreviousTheme),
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

/// Read an action as it is written in the settings.
pub fn action(value: &Value) -> Result<Action> {
    match value {
        Value::String(chord) => parse_chord(chord).map(Action::Chord),
        Value::Array(steps) => steps
            .iter()
            .map(step)
            .collect::<Result<_>>()
            .map(Action::Steps),
        Value::Table(t) if t.contains_key("steps") => Ok(Action::Macro(Arc::new(Macro::parse(t)?))),
        _ => Ok(Action::Steps(vec![step(value)?])),
    }
}

/// Read a `keys` section: a table for each bank, with an action for each side key.
/// `read` gets the name of a key and what it is set to, and may leave it out.
pub fn read_side_keys(
    keys: &Table,
    mut read: impl FnMut(&str, &Value) -> Result<Option<Action>>,
) -> Result<Actions> {
    let mut actions = Actions::new();
    for bank in keys.keys() {
        let number = bank_number(bank)?;
        for (name, value) in &table(keys, bank)? {
            let key = name.strip_suffix("_hold").unwrap_or(name);
            if !SIDE_KEYS.contains(&key) {
                return Err(format!("unknown side key {name:?}"));
            }
            let action = read(name, value).map_err(|e| format!("{name}: {e}"))?;
            if key != name && matches!(action, Some(Action::Macro(_))) {
                return Err(format!("{name}: a macro cannot be a hold action"));
            }
            if let Some(action) = action {
                actions.insert((number, name.clone()), action);
            }
        }
    }
    Ok(actions)
}
