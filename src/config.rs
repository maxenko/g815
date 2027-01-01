//! Everything the settings files say, put together: g815.toml, the designer's theme,
//! the macros and the profiles.
use crate::Result;
use crate::actions::{Action, Actions, action, read_side_keys};
use crate::look::Look;
use crate::macros::Macro;
use crate::profiles::{self, Profile};
use crate::values::{number, table, unknown_names};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use toml::Table;

pub struct Config {
    /// How long a side key is held before its hold action.
    pub hold: Duration,
    /// The usual theme.
    pub base: Look,
    actions: Actions,
    macros: HashMap<String, Arc<Macro>>,
    pub profiles: Vec<Profile>,
    /// Which profile is on.
    pub profile: Option<usize>,
    /// Things left out that did not stop the rest from loading.
    pub problems: Vec<String>,
}

/// The look chosen in the designer. While it exists it replaces `[lights]`.
pub const THEME_FILE: &str = "theme.toml";
/// The designer's macros and the side keys they are on, which replace those keys'
/// actions in `[keys]`.
pub const MACRO_FILE: &str = "macros.toml";
/// Programs with their own theme and side keys.
pub const PROFILE_FILE: &str = "profiles.toml";
/// The folder of saved themes.
pub const THEME_FOLDER: &str = "themes";

/// Read a file, waiting briefly if a program that is still saving it has it locked.
fn read(path: &Path) -> Result<String> {
    let mut tries = 0;
    loop {
        match std::fs::read_to_string(path) {
            Ok(text) => return Ok(text),
            Err(e) if tries == 10 || e.kind() == std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {e}", path.display()));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
        tries += 1;
    }
}

impl Config {
    /// Read g815.toml at this path and the other files beside it.
    pub fn load(path: &Path) -> Result<Self> {
        let mut config = Self::parse(&read(path)?)?;
        let theme = path.with_file_name(THEME_FILE);
        if theme.exists() {
            let name = theme.display();
            let text = read(&theme)?;
            config.base = Look::parse(&text).map_err(|e| format!("{name}: {e}"))?;
            let unknown = unknown_names(&text.parse().unwrap_or_default(), &Look::NAMES);
            let unknown = unknown.iter().map(|u| format!("{THEME_FILE}: {u}"));
            config.problems.extend(unknown);
        }
        let macros = path.with_file_name(MACRO_FILE);
        if macros.exists() {
            config
                .add_macros(&read(&macros)?)
                .map_err(|e| format!("{}: {e}", macros.display()))?;
        }
        let profiles = path.with_file_name(PROFILE_FILE);
        if profiles.exists() {
            let themes = path.with_file_name(THEME_FOLDER);
            config
                .add_profiles(&read(&profiles)?, &themes)
                .map_err(|e| format!("{}: {e}", profiles.display()))?;
        }
        Ok(config)
    }

    /// Add the contents of a profile file, after the macros it uses.
    pub fn add_profiles(&mut self, text: &str, themes: &Path) -> Result<()> {
        let theme = |name: &str| {
            let plain = !name.contains(['/', '\\', ':']) && !name.starts_with('.');
            let path = themes.join(format!("{name}.toml"));
            match plain && path.exists() {
                true => Look::parse(&read(&path)?).map_err(|e| format!("theme {name:?}: {e}")),
                false => Err(format!("there is no theme {name:?}")),
            }
        };
        self.profiles = profiles::parse(text, &self.macros, theme, &mut self.problems)?;
        Ok(())
    }

    /// What the keyboard should show.
    pub fn look(&self) -> &Look {
        let profile = self.profile.and_then(|p| self.profiles.get(p));
        profile.and_then(|p| p.look.as_ref()).unwrap_or(&self.base)
    }

    /// Add the contents of a macro file.
    pub fn add_macros(&mut self, text: &str) -> Result<()> {
        let root: Table = text.parse().map_err(|e| format!("{e}"))?;
        for (name, value) in &table(&root, "macros")? {
            let t = value.as_table().ok_or("a macro should be a section")?;
            let parsed = Macro::parse(t).map_err(|e| format!("{name}: {e}"))?;
            self.macros.insert(name.clone(), Arc::new(parsed));
        }
        let played = read_side_keys(&table(&root, "keys")?, |_, name| {
            let found = name.as_str().and_then(|n| self.macros.get(n));
            let found = found.ok_or_else(|| format!("there is no macro {name}"))?;
            Ok(Some(found.clone().into()))
        })?;
        self.actions.extend(played);
        Ok(())
    }

    /// Read the contents of g815.toml alone.
    pub fn parse(text: &str) -> Result<Self> {
        let root: Table = text.parse().map_err(|e| format!("{e}"))?;
        let base = Look::from_table(&table(&root, "lights")?)?;
        let mut keys = table(&root, "keys")?;
        let hold = Duration::from_millis(number(&keys, "hold_ms", 350)? as u64);
        keys.remove("hold_ms");
        let actions = read_side_keys(&keys, |_, value| action(value).map(Some))?;
        let mut problems = unknown_names(&root, &["lights", "keys"]);
        problems.extend(unknown_names(&table(&root, "lights")?, &Look::NAMES));
        Ok(Self {
            hold,
            base,
            actions,
            macros: HashMap::new(),
            profiles: Vec::new(),
            profile: None,
            problems,
        })
    }

    /// What a side key does when no profile is on.
    pub fn usual_action(&self, bank: u8, name: &str) -> Option<&Action> {
        let set = |bank| self.actions.get(&(bank, name.to_string()));
        set(bank).or_else(|| set(0))
    }

    /// What a side key does. A profile goes before the usual keys, and in each of
    /// them the bank itself goes before what is set for every bank.
    pub fn action(&self, bank: u8, name: &str) -> Option<&Action> {
        let profile = self.profile.and_then(|p| self.profiles.get(p));
        // A profile that sets a key replaces its usual hold action too.
        if let (Some(p), Some(key)) = (profile, name.strip_suffix("_hold")) {
            let has = |name: &str| {
                [bank, 0]
                    .iter()
                    .any(|b| p.actions.contains_key(&(*b, name.into())))
            };
            if has(key) && !has(name) {
                return None;
            }
        }
        let sets = profile
            .map(|p| &p.actions)
            .into_iter()
            .chain([&self.actions]);
        let places = [(bank, name.to_string()), (0, name.to_string())];
        sets.flat_map(|set| places.iter().map(move |place| set.get(place)))
            .flatten()
            .next()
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
        assert_eq!(loaded.unwrap().base.base, [0x50, 0xFF, 0]);
    }

    #[test]
    fn a_profile_changes_the_theme_and_only_its_own_side_keys() {
        let folder = std::env::temp_dir().join(format!("g815-profiles-{}", std::process::id()));
        std::fs::create_dir_all(folder.join(THEME_FOLDER)).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "g815.toml",
            "[lights]\ncolor='00ff00'\n[keys.M1]\nG1='a'\nG2='b'",
        );
        write("macros.toml", "[macros.spin]\nsteps=[{keys='left'}]");
        write("themes/Dota 2.toml", "color='0000ff'");
        write(
            "profiles.toml",
            "[[profiles]]\nprogram='DOTA2.exe'\ntheme='Dota 2'\n[profiles.keys.M1]\nG1='spin'\nG3='gone'\n\
            [[profiles]]\nprogram='music.exe'\ntheme='missing'\nbackground=true\n\
            [[profiles]]\nprogram='sneaky.exe'\ntheme='../g815'",
        );
        let mut c = Config::load(&folder.join("g815.toml")).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(c.problems.len(), 3, "{:?}", c.problems);
        assert_eq!(c.look().base, [0, 255, 0]);
        c.profile = Some(0);
        assert_eq!(c.look().base, [0, 0, 255]);
        assert!(matches!(c.action(1, "G1"), Some(Action::Macro(_))));
        assert_eq!(c.action(1, "G2"), Some(&Action::Chord(vec![0x42])));
        assert!(c.action(1, "G3").is_none());
        c.profile = Some(1); // its theme is missing, so the usual one stays
        assert_eq!(c.look().base, [0, 255, 0]);

        let running = |names: &[&str]| crate::programs::Programs::of(names);
        let choose = |front, names: &[&str]| profiles::choose(&c.profiles, front, &running(names));
        assert_eq!(
            choose(Some("dota2.exe"), &["dota2.exe", "music.exe"]),
            Some(0)
        );
        assert_eq!(choose(Some("explorer.exe"), &["dota2.exe"]), None);
        assert_eq!(
            choose(Some("explorer.exe"), &["dota2.exe", "music.exe"]),
            Some(1)
        );
        assert_eq!(choose(Some("g815-designer.exe"), &["music.exe"]), None);
        assert_eq!(choose(None, &[]), None);
    }

    #[test]
    fn every_example_in_the_guide_works() {
        let folder = std::env::temp_dir().join(format!("g815-guide-{}", std::process::id()));
        std::fs::create_dir_all(folder.join(THEME_FOLDER)).unwrap();
        let guide = include_str!("../docs/AGENTS.md").replace("\r\n", "\n");
        let mut themes = 0;
        for block in guide.split("```toml\n# file: ").skip(1) {
            let (name, rest) = block.split_once('\n').unwrap();
            let text = rest.split("```").next().unwrap();
            std::fs::write(folder.join(name), text).unwrap();
            if name.starts_with(THEME_FOLDER) {
                let look = Look::parse(text).unwrap();
                assert!(look.animation.is_some() || look.mode.is_some() || look.timeline.is_some());
                themes += 1;
            }
        }
        let config = Config::load(&folder.join("g815.toml"));
        std::fs::remove_dir_all(&folder).unwrap();
        let config = config.unwrap();
        assert_eq!(
            (config.problems.len(), config.profiles.len(), themes),
            (0, 1, 3)
        );
        assert!(matches!(config.action(1, "G5"), Some(Action::Macro(_))));
    }

    #[test]
    fn the_default_version_goes_over_its_profile() {
        let folder = std::env::temp_dir().join(format!("g815-versions-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Main.toml"), "color='0000ff'").unwrap();
        std::fs::write(folder.join("Lina.toml"), "color='ff0000'").unwrap();
        let load = |default: &str| {
            let mut c = Config::parse("").unwrap();
            c.add_macros("[macros.a]\nsteps=[{keys='a'}]\n[macros.b]\nsteps=[{keys='b'}]")
                .unwrap();
            let text = format!(
                "[[profiles]]\nprogram='dota2.exe'\ntheme='Main'\ndefault='{default}'\n\
                [profiles.keys.M1]\nG1='a'\nG2='a'\n\
                [[profiles.versions]]\nname='Lina'\ntheme='Lina'\n[profiles.versions.keys.all]\nG1='b'\n\
                [[profiles.versions]]\nname='Keys only'\n[profiles.versions.keys.M1]\nG2='b'"
            );
            c.add_profiles(&text, &folder).unwrap();
            c.profile = Some(0);
            c
        };
        let plays = |c: &Config, key| match c.action(1, key) {
            Some(Action::Macro(m)) => c.macros.iter().find(|x| x.1 == m).unwrap().0.clone(),
            other => panic!("{other:?}"),
        };
        let shown = |default| {
            let c = load(default);
            (
                c.look().base,
                plays(&c, "G1") + &plays(&c, "G2"),
                c.problems.len(),
            )
        };
        assert_eq!(shown(""), ([0, 0, 255], "aa".into(), 0));
        assert_eq!(shown("Lina"), ([255, 0, 0], "ba".into(), 0));
        assert_eq!(shown("Keys only"), ([0, 0, 255], "ab".into(), 0));
        assert_eq!(shown("gone"), ([0, 0, 255], "aa".into(), 1));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn profiles_take_shortcuts_as_well_as_macros() {
        let mut c = Config::parse("[keys.M1]\nG1='a'\nG1_hold='b'\nG2='a'\nG2_hold='b'").unwrap();
        c.add_macros("[macros.Spin]\nsteps=[{keys='left'}]")
            .unwrap();
        let text = "[[profiles]]\nprogram='x.exe'\ndefault='v'\n\
            [profiles.keys.M1]\nG1='ctrl+x'\nG3={text='gg'}\nG4='Spin'\nG5='ctrl+nope'\nMR='c'\nMR_hold='d'\n\
            [[profiles.versions]]\nname='v'\n[profiles.versions.keys.M1]\nMR='e'";
        c.add_profiles(text, Path::new("none")).unwrap();
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
        c.profile = Some(0);
        assert_eq!(c.action(1, "G1"), Some(&Action::Chord(vec![0x11, 0x58])));
        assert_eq!(c.action(1, "G1_hold"), None);
        assert!(c.action(1, "G2_hold").is_some());
        assert!(matches!(c.action(1, "G3"), Some(Action::Steps(_))));
        assert!(matches!(c.action(1, "G4"), Some(Action::Macro(_))));
        assert_eq!(c.action(1, "MR"), Some(&Action::Chord(vec![0x45])));
        assert_eq!(c.action(1, "MR_hold"), None); // Main's goes with Main's key
        let wrong = "[[profiles]]\nprogram='x.exe'\n[profiles.keys.M1]\nG1={txt='a'}";
        assert!(c.add_profiles(wrong, Path::new("none")).is_err());
    }
}
