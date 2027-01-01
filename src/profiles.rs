//! Themes and side keys that go with a program.
use crate::Result;
use crate::config::{Actions, SIDE_KEYS, action};
use crate::look::{Look, bank_number, table};
use crate::macros::Macro;
use crate::programs::Programs;
use std::collections::HashMap;
use std::sync::Arc;
use toml::{Table, Value};

pub struct Profile {
    /// Lower-case file name, such as `dota2.exe`.
    program: String,
    /// Stay on while the program runs, not only while it is in front.
    background: bool,
    /// None keeps the usual theme.
    pub look: Option<Look>,
    /// Goes before the usual side-key actions.
    pub actions: Actions,
}

/// While this is in front the usual theme shows, since that is what it edits.
const DESIGNER: &str = "g815-designer.exe";

type Macros = HashMap<String, Arc<Macro>>;

fn text<'a>(t: &'a Table, name: &str) -> Option<&'a str> {
    t.get(name)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
}

/// Read a profile file. `theme` loads a saved theme by name. A theme, macro or
/// version that is gone costs only itself: it is left out and mentioned in `problems`.
pub fn parse(
    file: &str,
    macros: &Macros,
    theme: impl Fn(&str) -> Result<Look>,
    problems: &mut Vec<String>,
) -> Result<Vec<Profile>> {
    let root: Table = file.parse().map_err(|e| format!("{e}"))?;
    let mut profiles = Vec::new();
    for t in tables(&root, "profiles")? {
        let program = text(t, "program")
            .ok_or("a profile needs a program")?
            .to_lowercase();
        let mut part = |t: &Table| -> Result<(Option<Look>, Actions)> {
            let look = text(t, "theme").and_then(|name| {
                theme(name)
                    .map_err(|e| problems.push(format!("{program}: {e}")))
                    .ok()
            });
            let actions = actions(t, macros, |e| problems.push(format!("{program}: {e}")));
            Ok((look, actions.map_err(|e| format!("{program}: {e}"))?))
        };
        let (mut look, mut actions) = part(t)?;
        // Every version is checked, but only the default one is used.
        let default = text(t, "default");
        let mut found = default.is_none();
        for version in tables(t, "versions")? {
            let name = text(version, "name").ok_or("a version needs a name")?;
            let (its_look, its_actions) = part(version)?;
            if default == Some(name) && !found {
                found = true;
                look = its_look.or(look);
                // Setting a key replaces its hold action too, and what a version
                // has for every bank goes over what the profile has for one.
                actions.retain(|(bank, name), _| {
                    let key = name.strip_suffix("_hold").unwrap_or(name);
                    let has = |bank, name: &str| its_actions.contains_key(&(bank, name.into()));
                    !has(0, name) && !has(*bank, key) && !has(0, key)
                });
                actions.extend(its_actions);
            }
        }
        if !found {
            problems.push(format!(
                "{program}: there is no version {:?}",
                default.unwrap_or("")
            ));
        }
        let background = t
            .get("background")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        profiles.push(Profile {
            program,
            background,
            look,
            actions,
        });
    }
    Ok(profiles)
}

fn tables<'a>(t: &'a Table, name: &str) -> Result<Vec<&'a Table>> {
    let Some(list) = t.get(name) else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .ok_or_else(|| format!("{name} should be a list"))?;
    let each = |item: &'a Value| {
        item.as_table()
            .ok_or_else(|| format!("{name} should be sections"))
    };
    list.iter().map(each).collect()
}

fn actions(t: &Table, macros: &Macros, mut problem: impl FnMut(String)) -> Result<Actions> {
    let mut actions = Actions::new();
    let keys = table(t, "keys")?;
    for bank in keys.keys() {
        for (key, value) in &table(&keys, bank)? {
            let side = key.strip_suffix("_hold").unwrap_or(key);
            if !SIDE_KEYS.contains(&side) {
                return Err(format!("unknown side key {key:?}"));
            }
            let action = match value.as_str().and_then(|name| macros.get(name)) {
                Some(_) if side != key => Err("a macro cannot be a hold action".into()),
                Some(found) => Ok(found.clone().into()),
                None => action(value),
            };
            match action {
                Ok(action) => {
                    actions.insert((bank_number(bank)?, key.clone()), action);
                }
                // It may name a macro that is gone.
                Err(_) if value.is_str() => {
                    problem(format!("{key}: {value} is not a macro or a shortcut"));
                }
                Err(e) => return Err(format!("{key}: {e}")),
            }
        }
    }
    Ok(actions)
}

/// The profile to use now: the program in front, else one that stays on.
pub fn choose(profiles: &[Profile], front: Option<&str>, programs: &Programs) -> Option<usize> {
    if front == Some(DESIGNER) {
        return None;
    }
    let in_front = profiles
        .iter()
        .position(|p| Some(p.program.as_str()) == front);
    let stays = |p: &Profile| p.background && programs.is_running(&p.program);
    in_front.or_else(|| profiles.iter().position(stays))
}
