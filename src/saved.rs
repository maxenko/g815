//! The saved themes, and flipping through them with a side key.
use crate::Result;
use crate::config::{THEME_FILE, THEME_FOLDER};
use crate::look::Look;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Where a theme goes that would otherwise be lost.
pub const UNSAVED: &str = "Unsaved";

/// Where a saved theme is.
pub fn file(folder: &Path, name: &str) -> PathBuf {
    folder.join(THEME_FOLDER).join(format!("{name}.toml"))
}

/// Replace a file in one go, so nobody ever reads half of it.
pub fn write(path: &Path, text: &str) -> Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The names of all saved themes, in alphabetical order. Names with a dot are left
/// out, as they are in the designer.
pub fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder.join(THEME_FOLDER));
    let files = files.into_iter().flatten().flatten().map(|f| f.path());
    let mut names: Vec<String> = files
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_owned()))
        .filter(|name| !name.contains('.'))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

struct Theme {
    name: String,
    text: String,
    look: Look,
}

/// Every saved theme without a mistake in it.
fn themes(folder: &Path) -> Vec<Theme> {
    let read = |name: String| {
        let text = std::fs::read_to_string(file(folder, &name)).ok()?;
        let look = Look::parse(&text).ok()?;
        Some(Theme { name, text, look })
    };
    names(folder).into_iter().filter_map(read).collect()
}

/// The saved theme that looks like this, if there is one.
pub fn name_of(folder: &Path, look: &Look) -> Option<String> {
    let mut themes = themes(folder).into_iter();
    themes.find(|t| t.look == *look).map(|t| t.name)
}

/// Keep a theme as "Unsaved", unless it is saved already.
pub fn keep(folder: &Path, text: &str) -> Result<()> {
    if name_of(folder, &Look::parse(text)?).is_some() {
        return Ok(());
    }
    let path = file(folder, UNSAVED);
    std::fs::create_dir_all(folder.join(THEME_FOLDER)).map_err(|e| e.to_string())?;
    write(&path, text)
}

/// Make the next saved theme the usual one, or the previous. After the last comes the
/// first. Themes that look just like the current one are passed over.
pub fn flip(folder: &Path, forwards: bool) -> Result<()> {
    /// The theme chosen last, in case two look the same. Also keeps quick presses in turn.
    static CHOSEN: Mutex<String> = Mutex::new(String::new());
    let mut chosen = CHOSEN.lock().unwrap_or_else(PoisonError::into_inner);

    let path = folder.join(THEME_FILE);
    let current = match std::fs::read_to_string(&path) {
        Ok(text) => {
            keep(folder, &text)?;
            Some(Look::parse(&text)?)
        }
        // Then the settings' own colors are on, which stay where they are.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut themes = themes(folder);
    if !forwards {
        themes.reverse();
    }
    let is_current = |t: &&Theme| Some(&t.look) == current.as_ref();
    let at = |t: &Theme| themes.iter().position(|other| other.name == t.name);
    let same: Vec<&Theme> = themes.iter().filter(is_current).collect();
    let now = same.iter().find(|t| t.name == *chosen).or(same.first());
    let start = now.and_then(|t| at(t)).map_or(0, |i| i + 1);
    let mut turn = themes.iter().cycle().skip(start).take(themes.len());
    if let Some(next) = turn.find(|t| !is_current(t)) {
        write(&path, &next.text)?;
        chosen.clone_from(&next.name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipping_visits_every_theme_and_loses_none() {
        let folder = std::env::temp_dir().join(format!("g815-flip-{}", std::process::id()));
        let put = |name: &str, color: &str| {
            let text = format!("# by hand\ncolor = '{color}'");
            std::fs::write(file(&folder, name), text).unwrap();
        };
        let current = || std::fs::read_to_string(folder.join(THEME_FILE)).unwrap();
        let flip = |forwards| {
            super::flip(&folder, forwards).unwrap();
            current()[19..25].to_string()
        };
        std::fs::create_dir_all(folder.join(THEME_FOLDER)).unwrap();
        assert!(super::flip(&folder, true).is_ok()); // nothing saved, nothing to do
        assert!(!folder.join(THEME_FILE).exists());

        // Two that look the same do not trap it, and a broken one is passed over.
        put("apple", "aa0000");
        put("Bear", "bb0000");
        put("Cat", "aa0000");
        put("Dog", "dd0000");
        put("Broken", "nope");
        let turn: Vec<String> = (0..6).map(|_| flip(true)).collect();
        let colors = ["aa0000", "bb0000", "aa0000", "dd0000", "aa0000", "bb0000"];
        assert_eq!(turn, colors);
        assert_eq!([flip(false), flip(false)], ["aa0000", "dd0000"]);

        // What was never saved comes round again.
        std::fs::write(folder.join(THEME_FILE), "# by hand\ncolor = '123456'").unwrap();
        assert_eq!(flip(true), "aa0000"); // after Unsaved, the last by name
        assert_eq!(flip(false), "123456");
        assert_eq!(
            name_of(&folder, &Look::parse(&current()).unwrap()).unwrap(),
            UNSAVED
        );

        // A theme with a mistake is for its author to fix.
        std::fs::write(folder.join(THEME_FILE), "color = 'nope'").unwrap();
        assert!(super::flip(&folder, true).is_err());
        assert_eq!(current(), "color = 'nope'");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_themes_that_come_with_it_work() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (names, themes) = (names(folder), themes(folder));
        assert!(
            themes.len() >= 6 && themes.len() == names.len(),
            "{names:?}"
        );
        for theme in &themes {
            assert_eq!(name_of(folder, &theme.look).as_ref(), Some(&theme.name));
        }
    }
}
