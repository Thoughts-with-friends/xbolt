//! Importing an xTranslator installation: per game, its user dictionaries,
//! vocabulary caches, vocabulary list, languages, folders and recent files, and
//! the translation service settings shared by all games.
//!
//! ```text
//! <xTranslator>/
//!   UserDictionaries/<game>/*.sst, *.xml   (Backup/ is left out)
//!   Cache/<game>/*.cache                   vocabulary from the game's strings
//!   Data/<game>/vocabulary.txt             the tables of the vocabulary
//!   UserPrefs/<game>/prefs.ini             languages, folders, recent files
//!   UserPrefs/commonPrefs.ini              UI language
//!   UserPrefs/commonApiPrefs.ini           translation service keys and models
//! ```
//!
//! [`read`] only reads; the caller decides where the files go.

use std::path::{Path, PathBuf};

use crate::{Error, Game, Result, dict::vocabulary};

/// `key=value` lines of an xTranslator `.ini` (no sections, UTF-8 with BOM).
fn ini(path: &Path) -> Vec<(String, String)> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let (text, _) = crate::text::decode(&bytes);
    text.lines()
        .filter_map(|l| l.trim_start_matches('\u{feff}').split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect()
}

fn get<'a>(kv: &'a [(String, String)], key: &str) -> Option<&'a str> {
    kv.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
}

/// The files directly in `dir` with one of `exts`.
fn files_with(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x)))
        })
        .collect();
    v.sort();
    v
}

/// What xTranslator has for one game.
#[derive(Clone, Debug, Default)]
pub struct GameProfile {
    pub game: Game,
    pub source_lang: Option<String>,
    pub dest_lang: Option<String>,
    /// The game's `Data` folder.
    pub data_dir: Option<String>,
    /// Where the game's string tables are (`Data/Strings`).
    pub strings_dir: Option<String>,
    /// String tables of the vocabulary (`vocabulary.txt`).
    pub vocabulary: Vec<String>,
    /// Recently opened files, newest first.
    pub recent: Vec<String>,
    /// `UserDictionaries/<game>/*.sst|xml`, and those of its `Auto/`.
    pub dictionaries: Vec<PathBuf>,
    /// `Cache/<game>/*.cache`.
    pub caches: Vec<PathBuf>,
    /// Search and replace patterns (`Regex1_n` → `Regex2_n`), not imported.
    pub regex_pairs: usize,
}

impl GameProfile {
    /// Whether xTranslator was used for the game.
    pub fn is_used(&self) -> bool {
        !self.dictionaries.is_empty() || !self.caches.is_empty() || self.source_lang.is_some()
    }
}

/// Translation service settings (`commonApiPrefs.ini`).
#[derive(Clone, Debug, Default)]
pub struct ApiPrefs {
    pub deepl_key: Option<String>,
    /// `(chat completions URL, model)`.
    pub ollama: Option<(String, String)>,
    /// `(chat completions URL, key, model)`.
    pub openai: Option<(String, String, String)>,
}

/// An xTranslator installation.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub root: PathBuf,
    /// `UILang` (`Japanese`, `English`, ...).
    pub ui_lang: Option<String>,
    pub api: ApiPrefs,
    pub games: Vec<GameProfile>,
}

/// Reads the xTranslator installation at `root` (the folder of `xTranslator.exe`).
///
/// # Errors
/// When `root` has neither `UserDictionaries` nor `UserPrefs`.
pub fn read(root: &Path) -> Result<Profile> {
    if !root.join("UserDictionaries").is_dir() && !root.join("UserPrefs").is_dir() {
        return Err(Error::Other(format!(
            "{}: not an xTranslator folder (no UserDictionaries or UserPrefs)",
            root.display()
        )));
    }
    let prefs = root.join("UserPrefs");
    let common = ini(&prefs.join("commonPrefs.ini"));
    let api = ini(&prefs.join("commonApiPrefs.ini"));
    let api = ApiPrefs {
        deepl_key: get(&api, "DeepL_Key").map(str::to_owned),
        ollama: get(&api, "Ollama_ApiUrl")
            .zip(get(&api, "Ollama_Model"))
            .map(|(u, m)| (u.to_owned(), m.to_owned())),
        openai: get(&api, "OpenAI_Key").map(|k| {
            (
                get(&api, "OpenAI_ApiURL")
                    .unwrap_or("https://api.openai.com/v1/chat/completions")
                    .to_owned(),
                k.to_owned(),
                get(&api, "OpenAI_Model").unwrap_or_default().to_owned(),
            )
        }),
    };
    let games = Game::ALL
        .into_iter()
        .map(|g| read_game(root, g))
        .filter(GameProfile::is_used)
        .collect();
    Ok(Profile {
        root: root.to_owned(),
        ui_lang: get(&common, "UILang").map(str::to_owned),
        api,
        games,
    })
}

fn read_game(root: &Path, game: Game) -> GameProfile {
    let name = game.dir_name();
    let prefs = ini(&root.join("UserPrefs").join(name).join("prefs.ini"));
    let dicts = root.join("UserDictionaries").join(name);
    let mut dictionaries = files_with(&dicts, &["sst", "xml"]);
    dictionaries.extend(files_with(&dicts.join("Auto"), &["sst", "xml"]));
    let vocabulary = std::fs::read(root.join("Data").join(name).join("vocabulary.txt"))
        .map(|b| vocabulary::parse_list(&crate::text::decode(&b).0))
        .unwrap_or_default();
    // `Recent0=[ESP] D:\...\Mod.esp`, newest first.
    let mut recent: Vec<(usize, String)> = prefs
        .iter()
        .filter_map(|(k, v)| {
            let n = k.strip_prefix("Recent")?.parse().ok()?;
            let path = v.split_once("] ").map_or(v.as_str(), |(_, p)| p);
            Some((n, path.to_owned()))
        })
        .collect();
    recent.sort_by_key(|(n, _)| *n);
    let dir = |key: &str| get(&prefs, key).map(|d| d.trim_end_matches(['\\', '/']).to_owned());
    GameProfile {
        game,
        source_lang: get(&prefs, "SourceLang").map(crate::language_name),
        dest_lang: get(&prefs, "DestLang").map(crate::language_name),
        data_dir: dir("Game_CacheDataFolder").or_else(|| dir("EspFolder")),
        strings_dir: dir("Game_CacheStringFolder"),
        vocabulary,
        recent: recent.into_iter().map(|(_, p)| p).collect(),
        dictionaries,
        caches: files_with(&root.join("Cache").join(name), &[vocabulary::CACHE_EXTENSION]),
        regex_pairs: prefs.iter().filter(|(k, _)| k.starts_with("Regex1_")).count(),
    }
}

/// Copies `files` into `dir`, replacing files of the same name. Returns how
/// many were copied.
///
/// # Errors
/// When the directory cannot be created or a file cannot be copied.
pub fn copy_into(files: &[PathBuf], dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(dir).map_err(Error::io(dir))?;
    for f in files {
        let Some(name) = f.file_name() else { continue };
        std::fs::copy(f, dir.join(name)).map_err(Error::io(f))?;
    }
    Ok(files.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_installation() {
        let root = std::env::temp_dir().join(format!("xbolt_xt_{}", std::process::id()));
        let w = |p: &str, s: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        w("UserDictionaries/SkyrimSE/a_english_japanese.sst", "");
        w("UserDictionaries/SkyrimSE/Backup/a_english_japanese.sst.2023", "");
        w("Cache/SkyrimSE/skyrim_english_japanese.cache", "SST2");
        w("Data/SkyrimSE/vocabulary.txt", "#x\nSTRINGS=Update\nSTRINGS=Skyrim\n");
        w(
            "UserPrefs/SkyrimSE/prefs.ini",
            "\u{feff}SourceLang=english\nDestLang=japanese\nGame_CacheDataFolder=D:\\Skyrim\\Data\\\nRecent1=[TXT] D:\\b.txt\nRecent0=[ESP] D:\\a.esp\nRegex1_0=x\n",
        );
        w("UserPrefs/commonPrefs.ini", "UILang=Japanese\n");
        w(
            "UserPrefs/commonApiPrefs.ini",
            "DeepL_Key=k\nOllama_ApiUrl=http://localhost:11434/v1/chat/completions\nOllama_Model=m\n",
        );
        let p = read(&root).unwrap();
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(p.ui_lang.as_deref(), Some("Japanese"));
        assert_eq!(p.api.deepl_key.as_deref(), Some("k"));
        assert!(p.api.openai.is_none());
        assert_eq!(p.games.len(), 1);
        let g = &p.games[0];
        assert_eq!(g.game, Game::SkyrimSE);
        assert_eq!(g.dest_lang.as_deref(), Some("japanese"));
        assert_eq!(g.data_dir.as_deref(), Some("D:\\Skyrim\\Data"));
        assert_eq!(g.vocabulary, ["Update", "Skyrim"]);
        assert_eq!(g.recent, ["D:\\a.esp", "D:\\b.txt"]);
        assert_eq!((g.dictionaries.len(), g.caches.len(), g.regex_pairs), (1, 1, 1));
    }
}
