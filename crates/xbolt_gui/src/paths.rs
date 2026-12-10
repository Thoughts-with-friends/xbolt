//! Where xbolt keeps its data (settings, themes, game dictionaries, models).
//!
//! The user chooses the mode (Settings › Games › Data of xbolt):
//!
//! - **Portable**: `.xbolt` beside the executable, carried with it.
//! - **User**: the user's data folder ([`dirs::data_local_dir`]/`xbolt`:
//!   `%LOCALAPPDATA%\xbolt`, `~/Library/Application Support/xbolt`,
//!   `~/.local/share/xbolt`).
//!
//! Neither depends on the working directory ("Open with" starts xbolt in the
//! folder of the file, or in `System32`). The choice is kept in
//! [`dirs::config_dir`]/`xbolt/storage.json`, found before the settings are.
//! Until one is made, the mode is portable if `.xbolt` is beside the
//! executable, else the user's.

use std::{
    path::{Path, PathBuf},
    sync::RwLock,
};

/// Where the data folder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Portable,
    User,
}

/// The choice of the user, kept outside the data folder.
#[derive(serde::Serialize, serde::Deserialize)]
struct Choice {
    mode: Mode,
}

/// The mode in use, set on first use.
static MODE: RwLock<Option<Mode>> = RwLock::new(None);

/// The name of the portable data folder.
const PORTABLE_NAME: &str = ".xbolt";

/// Where the choice of mode is kept.
fn choice_file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("xbolt").join("storage.json"))
}

/// The data folder of `mode`.
pub(crate) fn dir_of(mode: Mode) -> Option<PathBuf> {
    match mode {
        Mode::Portable => Some(std::env::current_exe().ok()?.parent()?.join(PORTABLE_NAME)),
        Mode::User => Some(dirs::data_local_dir()?.join("xbolt")),
    }
}

/// The mode chosen, else portable if its folder exists, else the user's.
fn resolve() -> Mode {
    let chosen = choice_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<Choice>(&t).ok());
    if let Some(c) = chosen {
        return c.mode;
    }
    if dir_of(Mode::Portable).is_some_and(|d| d.is_dir()) || dir_of(Mode::User).is_none() {
        Mode::Portable
    } else {
        Mode::User
    }
}

/// The mode of the data folder.
pub(crate) fn mode() -> Mode {
    if let Ok(m) = MODE.read()
        && let Some(m) = *m
    {
        return m;
    }
    let m = resolve();
    if let Ok(mut w) = MODE.write() {
        *w.get_or_insert(m)
    } else {
        m
    }
}

/// The data folder.
pub(crate) fn root() -> PathBuf {
    dir_of(mode()).unwrap_or_else(|| PathBuf::from(PORTABLE_NAME))
}

/// Uses the data folder of `to` from now on, and remembers the choice. When
/// that folder is empty, the current one is moved there (on another drive:
/// copied, then removed); when it already holds data, that data is used and
/// the current folder is left as it is.
///
/// Returns the folder now used, and whether the data was moved.
///
/// # Errors
/// The reason, to show: the choice cannot be saved, or the folder cannot be
/// moved (a file in use: a loaded model).
pub(crate) fn switch(to: Mode) -> Result<(PathBuf, bool), String> {
    let from_mode = mode();
    let dest = dir_of(to).ok_or("no folder for this mode")?;
    if from_mode == to {
        return Ok((dest, false));
    }
    let from = root();
    let empty = std::fs::read_dir(&dest).map_or(true, |mut d| d.next().is_none());
    let moved = empty && from.is_dir();
    if moved {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        // An empty folder in the way would fail the rename.
        let _ = std::fs::remove_dir(&dest);
        if std::fs::rename(&from, &dest).is_err() {
            copy_dir(&from, &dest)?;
            std::fs::remove_dir_all(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    let file = choice_file().ok_or("no configuration folder")?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&Choice { mode: to }).map_err(|e| e.to_string())?;
    std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
    if let Ok(mut w) = MODE.write() {
        *w = Some(to);
    }
    Ok((dest, moved))
}

/// Copies the folder `from` to `to`.
fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}

/// `settings.json`.
pub(crate) fn settings_file() -> PathBuf {
    root().join("settings.json")
}

/// Themes of the user.
pub(crate) fn themes_dir() -> PathBuf {
    root().join("themes")
}

/// Downloaded models.
#[cfg(feature = "plamo")]
pub(crate) fn models_dir() -> PathBuf {
    root().join("models")
}

/// The data of each game.
pub(crate) fn games_dir() -> PathBuf {
    root().join("games")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_folders() {
        let base = std::env::temp_dir().join(format!("xbolt_paths_{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(a.join("sub")).unwrap();
        std::fs::write(a.join("sub/x.txt"), "x").unwrap();
        copy_dir(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("sub/x.txt")).unwrap(), "x");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_choice_reads_back() {
        let t = serde_json::to_string(&Choice { mode: Mode::Portable }).unwrap();
        assert_eq!(t, r#"{"mode":"portable"}"#);
        assert_eq!(serde_json::from_str::<Choice>(&t).unwrap().mode, Mode::Portable);
    }
}
