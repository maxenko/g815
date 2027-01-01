//! Theme files: the designer's JSON on one side, TOML on disk on the other.
use g815::config::{Config, MACRO_FILE, PROFILE_FILE, THEME_FILE, THEME_FOLDER};
use g815::look::Look;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Result<T> = std::result::Result<T, String>;

/// The window's own color schemes, with the background behind the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Skin {
    Grey,
    Charcoal,
    Petrol,
}

impl Skin {
    const ALL: [(Skin, &str, (u8, u8, u8)); 3] = [
        (Skin::Grey, "grey", (0xC8, 0xCA, 0xC7)),
        (Skin::Charcoal, "charcoal", (0x2B, 0x2D, 0x30)),
        (Skin::Petrol, "petrol", (0x12, 0x38, 0x3F)),
    ];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|s| s.1 == name.trim()).map(|s| s.0)
    }

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    pub fn background(self) -> (u8, u8, u8) {
        Self::ALL[self as usize].2
    }
}

pub const SETTINGS_FILE: &str = "g815.toml";
const FILES: [&str; 4] = [SETTINGS_FILE, THEME_FILE, MACRO_FILE, PROFILE_FILE];

pub struct Themes {
    folder: PathBuf,
    /// Each file as this program last read or wrote it. None if it was not there.
    seen: HashMap<&'static str, Option<String>>,
    /// Contents first noticed at the last look, maybe still being written.
    pending: HashMap<&'static str, Option<String>>,
    /// The saved themes and when they changed.
    saved: Vec<(PathBuf, Option<SystemTime>)>,
    /// Saved themes as this program last read or wrote them, by lower-case name.
    opened: HashMap<String, String>,
}

/// What changed on disk without this program's doing.
#[derive(Default, Debug, PartialEq)]
pub struct Changes {
    pub files: Vec<&'static str>,
    pub saved_themes: bool,
}

/// The theme as TOML, only if g815d will accept it.
pub fn to_toml(look: &Value) -> Result<(String, Look)> {
    let table = toml::Table::try_from(look).map_err(|e| e.to_string())?;
    let text = table.to_string();
    let look = Look::parse(&text)?;
    Ok((text, look))
}

fn to_json(table: &toml::Table) -> Result<Value> {
    serde_json::to_value(table).map_err(|e| e.to_string())
}

/// Names become file names, so nothing that could point elsewhere.
fn check_name(name: &str) -> Result<()> {
    let reserved = ["con", "prn", "aux", "nul"].contains(&name.to_lowercase().as_str())
        || (name.len() == 4 && name.to_lowercase().starts_with(['c', 'l']) && {
            let n = name.to_lowercase();
            (n.starts_with("com") || n.starts_with("lpt"))
                && n.ends_with(|c: char| c.is_ascii_digit())
        });
    let bad = |c: char| c.is_control() || "<>:\"/\\|?*.".contains(c);
    if name.is_empty()
        || name.trim() != name
        || name.chars().count() > 60
        || name.contains(bad)
        || reserved
    {
        return Err("Use a name of up to 60 letters, digits, spaces or dashes".into());
    }
    Ok(())
}

/// Replace a file in one go, so g815d never reads half of it.
fn write(path: &Path, text: &str) -> Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

impl Themes {
    pub fn new(folder: PathBuf) -> Self {
        let mut themes = Self {
            folder,
            seen: HashMap::new(),
            pending: HashMap::new(),
            saved: Vec::new(),
            opened: HashMap::new(),
        };
        for file in FILES {
            themes.seen.insert(file, themes.disk(file).unwrap_or(None));
        }
        themes.saved = themes.saved_now();
        themes
    }

    /// A file's contents; None if there is no such file.
    fn disk(&self, file: &str) -> std::io::Result<Option<String>> {
        match std::fs::read_to_string(self.folder.join(file)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn saved_now(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        let files = std::fs::read_dir(self.folder.join(THEME_FOLDER));
        let stamp = |f: std::fs::DirEntry| (f.path(), f.metadata().and_then(|m| m.modified()).ok());
        files.into_iter().flatten().flatten().map(stamp).collect()
    }

    /// Look for changes made by others. One is reported once it has stayed the same
    /// for two looks, so a file that is still being written is left alone.
    pub fn changes(&mut self) -> Changes {
        let mut found = Changes::default();
        for file in FILES {
            let Ok(now) = self.disk(file) else { continue };
            if self.seen[file] == now {
                self.pending.remove(file);
            } else if self.pending.get(file) == Some(&now) {
                self.pending.remove(file);
                self.seen.insert(file, now);
                found.files.push(file);
            } else {
                self.pending.insert(file, now);
            }
        }
        let saved = self.saved_now();
        found.saved_themes = saved != self.saved;
        self.saved = saved;
        found
    }

    /// The file as last seen; empty if there is none.
    fn table(&self, file: &str) -> Result<toml::Table> {
        let text = self.seen.get(file).cloned().flatten().unwrap_or_default();
        text.parse().map_err(|e| format!("{file}: {e}"))
    }

    /// Write a file, unless someone else has changed it since it was last seen.
    fn store(&mut self, file: &'static str, text: &str) -> Result<()> {
        if self.disk(file).map_err(|e| format!("{file}: {e}"))? != self.seen[file] {
            return Err(format!(
                "{file} was just changed by another program, so that version is used"
            ));
        }
        // A mistake is for its author to fix, not for us to wipe out.
        let fine = match file {
            MACRO_FILE => self.macros().map(drop),
            PROFILE_FILE => self.profiles().map(drop),
            _ => self.current().map(drop),
        };
        fine.map_err(|e| format!("Not saved. Fix or delete the file first: {e}"))?;
        write(&self.folder.join(file), text)?;
        self.seen.insert(file, Some(text.into()));
        Ok(())
    }

    fn file(&self, name: &str) -> Result<PathBuf> {
        check_name(name)?;
        Ok(self.folder.join(THEME_FOLDER).join(format!("{name}.toml")))
    }

    /// The window colors chosen last time.
    pub fn skin(&self) -> Option<Skin> {
        Skin::named(&std::fs::read_to_string(self.folder.join("designer.txt")).ok()?)
    }

    pub fn set_skin(&self, skin: Skin) -> Result<()> {
        write(&self.folder.join("designer.txt"), skin.name())
    }

    /// Whether there is a theme file, which replaces the settings' `[lights]`.
    pub fn has_theme(&self) -> bool {
        self.seen[THEME_FILE].is_some()
    }

    /// What the keyboard shows now: the theme, or the settings' `[lights]`.
    pub fn current(&self) -> Result<Option<Value>> {
        if self.seen[THEME_FILE].is_some() {
            let table = self.table(THEME_FILE)?;
            Look::from_table(&table).map_err(|e| format!("{THEME_FILE}: {e}"))?;
            return to_json(&table).map(Some);
        }
        match self.table(SETTINGS_FILE)?.remove("lights") {
            Some(toml::Value::Table(t)) => to_json(&t).map(Some),
            _ => Ok(None),
        }
    }

    /// Send a theme to the keyboard by way of g815d.
    pub fn apply(&mut self, text: &str) -> Result<()> {
        // The same theme written differently is left as its author wrote it.
        let shown = self
            .current()
            .ok()
            .flatten()
            .and_then(|look| to_toml(&look).ok());
        if shown.is_some_and(|s| Look::parse(text).as_ref() == Ok(&s.1)) {
            return Ok(());
        }
        self.store(THEME_FILE, text)
    }

    /// The saved macros, and what the settings file puts on the side keys.
    pub fn macros(&self) -> Result<(Value, Value)> {
        let macros = self.table(MACRO_FILE)?;
        Config::parse("")?
            .add_macros(&macros.to_string())
            .map_err(|e| format!("{MACRO_FILE}: {e}"))?;
        let keys = match self.table(SETTINGS_FILE)?.remove("keys") {
            Some(toml::Value::Table(t)) => t,
            _ => toml::Table::new(),
        };
        Ok((to_json(&macros)?, to_json(&keys)?))
    }

    pub fn profiles(&self) -> Result<Value> {
        let table = self.table(PROFILE_FILE)?;
        self.check_profiles(&table.to_string())?;
        to_json(&table)
    }

    fn check_profiles(&self, text: &str) -> Result<()> {
        let themes = self.folder.join(THEME_FOLDER);
        let checked = Config::parse("")?.add_profiles(text, &themes);
        checked.map_err(|e| format!("{PROFILE_FILE}: {e}"))
    }

    /// Save all profiles, only if g815d will accept them.
    pub fn set_profiles(&mut self, profiles: &Value) -> Result<()> {
        let table = toml::Table::try_from(profiles).map_err(|e| e.to_string())?;
        self.check_profiles(&table.to_string())?;
        self.store(PROFILE_FILE, &table.to_string())
    }

    /// Save all macros, only if g815d will accept them.
    pub fn set_macros(&mut self, macros: &Value) -> Result<()> {
        let table = toml::Table::try_from(macros).map_err(|e| e.to_string())?;
        let text = table.to_string();
        Config::parse("")?.add_macros(&text)?;
        self.store(MACRO_FILE, &text)
    }

    pub fn list(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.folder.join(THEME_FOLDER));
        let mut names: Vec<String> = files
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_owned()))
            .filter(|n| check_name(n).is_ok())
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// A saved theme. Once it is `opened` for editing, [`Self::save`] notices when
    /// someone else has changed it since.
    pub fn open(&mut self, name: &str) -> Result<Value> {
        let (text, look) = self.read(name)?;
        self.opened.insert(name.to_lowercase(), text);
        Ok(look)
    }

    /// A saved theme, only to look at.
    pub fn load(&self, name: &str) -> Result<Value> {
        Ok(self.read(name)?.1)
    }

    fn read(&self, name: &str) -> Result<(String, Value)> {
        let path = self.file(name)?;
        if !path.exists() {
            return Err(format!("There is no saved theme named {name}"));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        let table: toml::Table = text.parse().map_err(|e| format!("{name}: {e}"))?;
        Look::from_table(&table).map_err(|e| format!("{name}: {e}"))?;
        Ok((text, to_json(&table)?))
    }

    /// Save a theme. False, without saving, if someone else has changed it since it
    /// was opened or saved here; `force` replaces it even so.
    pub fn save(&mut self, name: &str, look: &Value, force: bool) -> Result<bool> {
        let path = self.file(name)?;
        let text = to_toml(look)?.0;
        if let Some(known) = self.opened.get(&name.to_lowercase())
            && !force
            && std::fs::read_to_string(&path).is_ok_and(|now| now != *known)
        {
            return Ok(false);
        }
        std::fs::create_dir_all(self.folder.join(THEME_FOLDER)).map_err(|e| e.to_string())?;
        write(&path, &text)?;
        self.opened.insert(name.to_lowercase(), text);
        Ok(true)
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        std::fs::remove_file(self.file(name)?).map_err(|e| format!("{name}: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn themes_survive_saving_and_bad_ones_are_refused() {
        let folder = std::env::temp_dir().join(format!("g815-themes-{}", std::process::id()));
        let mut themes = Themes::new(folder.clone());
        let look = json!({"color": "e5ff00", "brightness": 80, "keys": {"esc": "ff0000", "1": "00ff00"},
            "timeline": {"playback": "loop", "frames": [
                {"color": "000000", "ms": 300, "curve": [0.3, 1.5, 0.6, 1]},
                {"color": "ffffff", "keys": {"w": "0000ff"}, "ms": 200, "curve": "hold"}]}});
        assert!(themes.save("My theme", &look, false).unwrap());
        assert_eq!(themes.load("My theme").unwrap(), look);
        assert_eq!(themes.list(), ["My theme"]);
        assert!(
            themes
                .save("Bad", &json!({"color": "nope"}), false)
                .is_err()
        );
        for name in ["", "..", "a/b", "a\\b", "c:x", " a", "NUL", "com1"] {
            assert!(themes.save(name, &look, false).is_err(), "{name}");
        }
        assert!(themes.current().unwrap().is_none() && themes.skin().is_none());
        for (skin, name, _) in Skin::ALL {
            assert_eq!((Skin::named(name), skin.name()), (Some(skin), name));
            themes.set_skin(skin).unwrap();
            assert_eq!(themes.skin(), Some(skin));
        }
        themes.apply(&to_toml(&look).unwrap().0).unwrap();
        assert_eq!(themes.current().unwrap().unwrap(), look);
        let macros = json!({"macros": {"Spin 360!": {"repeat": "held", "jitter": 10, "steps": [
            {"keys": "left", "ms": 17}, {"keys": "left+down", "ms": 17}, {"keys": "", "ms": 40}]}},
            "keys": {"M1": {"G1": "Spin 360!"}}});
        assert_eq!(themes.macros().unwrap().0, json!({}));
        themes.set_macros(&macros).unwrap();
        assert!(
            themes
                .set_macros(&json!({"keys": {"M1": {"G1": "gone"}}}))
                .is_err()
        );
        assert_eq!(themes.macros().unwrap().0, macros);
        assert_eq!(themes.profiles().unwrap(), json!({}));
        let profiles = json!({"profiles": [{"name": "Dota 2", "program": "dota2.exe", "theme": "My theme",
            "background": false, "keys": {"M1": {"G1": "Spin 360!"}}}]});
        themes.set_profiles(&profiles).unwrap();
        assert!(
            themes
                .set_profiles(&json!({"profiles": [{"name": "x"}]}))
                .is_err()
        );
        assert_eq!(themes.profiles().unwrap(), profiles);
        themes.delete("My theme").unwrap();
        assert!(themes.list().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn edits_made_elsewhere_are_noticed_and_never_overwritten() {
        let folder = std::env::temp_dir().join(format!("g815-sync-{}", std::process::id()));
        std::fs::create_dir_all(folder.join(THEME_FOLDER)).unwrap();
        let put = |file: &str, text: &str| std::fs::write(folder.join(file), text).unwrap();
        put("g815.toml", "[lights]\ncolor = 'ff0000'");
        let mut themes = Themes::new(folder.clone());
        // Showing what is already there creates nothing.
        themes.apply("color = 'FF0000'\nbrightness = 100").unwrap();
        assert!(!folder.join(THEME_FILE).exists());
        themes.apply("color = '00ff00'").unwrap();
        assert_eq!(themes.changes(), Changes::default()); // our own writes are not news

        put(THEME_FILE, "# by an agent\ncolor = '0000ff'");
        assert!(
            themes.apply("color = 'ffffff'").is_err(),
            "must not overwrite"
        );
        assert_eq!(themes.changes().files, [""; 0]); // maybe still being written
        assert_eq!(themes.changes().files, [THEME_FILE]);
        assert_eq!(themes.changes(), Changes::default());
        assert_eq!(themes.current().unwrap().unwrap()["color"], "0000ff");
        themes.apply("color = '0000ff'\nbrightness = 100").unwrap();
        assert!(
            std::fs::read_to_string(folder.join(THEME_FILE))
                .unwrap()
                .contains("agent")
        );

        // A saved theme that someone changes while it is open here.
        put("themes/Mine.toml", "color = 'ff0000'");
        themes.open("Mine").unwrap();
        put("themes/Mine.toml", "color = '0000ff'");
        let look = json!({"color": "00ff00"});
        assert_eq!(themes.save("mine", &look, false), Ok(false));
        assert_eq!(themes.load("Mine").unwrap()["color"], "0000ff");
        assert_eq!(themes.save("Mine", &look, true), Ok(true));
        assert_eq!(themes.save("Mine", &look, false), Ok(true));

        put(MACRO_FILE, "[macros.x]\nsteps = [{ keys = 'nope' }]");
        put("themes/New.toml", "color = 'ffffff'");
        assert!(themes.changes().saved_themes);
        assert_eq!(themes.changes().files, [MACRO_FILE]);
        assert!(themes.macros().unwrap_err().contains("nope"));
        assert!(
            themes.set_macros(&json!({})).is_err(),
            "must keep the broken file"
        );
        assert!(folder.join(MACRO_FILE).exists());
        std::fs::remove_file(folder.join(MACRO_FILE)).unwrap();
        themes.changes();
        assert_eq!(themes.changes().files, [MACRO_FILE]);
        assert!(themes.macros().is_ok());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
