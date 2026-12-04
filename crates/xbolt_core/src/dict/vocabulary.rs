//! Vocabulary: dictionaries built from the game's own string tables.
//!
//! The game ships every string table in each language with the same ids
//! (`Skyrim_english.STRINGS`, `Skyrim_japanese.STRINGS`, loose or in the
//! `Skyrim - Interface.bsa` archive), so pairing them by id
//! gives the official translation of every name and line, which the exact and
//! heuristic matches then use. This is xTranslator's "build vocabulary from
//! strings" (its `Data/<game>/vocabulary.txt` lists the tables), and the result
//! is saved in xTranslator's cache format, so caches move between the two:
//!
//! ```text
//! magic: "SST2"
//! records until EOF:
//!   list: u8          0 STRINGS, 1 DLSTRINGS, 2 ILSTRINGS
//!   source, dest: utf16 string (byte length: u32, UTF-16LE code units)
//! ```

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use xbolt_esp::{StringList, StringsFile};

use super::DictEntry;
use crate::{Error, Game, Result};

/// The magic of a vocabulary cache.
pub const CACHE_MAGIC: &[u8; 4] = b"SST2";

/// The file extension of vocabulary caches.
pub const CACHE_EXTENSION: &str = "cache";

/// Whether `bytes` are a vocabulary cache.
pub fn is_cache(bytes: &[u8]) -> bool {
    bytes.starts_with(CACHE_MAGIC)
}

/// Parses a vocabulary cache.
///
/// # Errors
/// When the magic is wrong or the data is truncated.
pub fn parse_cache(bytes: &[u8], path: &Path) -> Result<Vec<DictEntry>> {
    let bad = |what: &str| Error::InvalidDictionary {
        path: path.to_owned(),
        message: what.to_owned(),
    };
    if !is_cache(bytes) {
        return Err(bad("not an SST2 vocabulary cache"));
    }
    let mut pos = 4;
    let string = |pos: &mut usize| -> Option<String> {
        let len = u32::from_le_bytes(bytes.get(*pos..*pos + 4)?.try_into().ok()?) as usize;
        let raw = bytes.get(*pos + 4..*pos + 4 + len)?;
        *pos += 4 + len;
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&units))
    };
    let mut out = Vec::new();
    while pos < bytes.len() {
        let list = bytes[pos];
        pos += 1;
        let source = string(&mut pos).ok_or_else(|| bad("truncated source"))?;
        let dest = string(&mut pos).ok_or_else(|| bad("truncated translation"))?;
        out.push(DictEntry {
            list: list.min(2),
            params: super::Params(super::Params::TRANSLATED),
            source,
            dest,
            ..DictEntry::default()
        });
    }
    Ok(out)
}

/// Serializes entries as a vocabulary cache.
pub fn cache_to_bytes(entries: &[DictEntry]) -> Vec<u8> {
    let mut out = CACHE_MAGIC.to_vec();
    let string = |out: &mut Vec<u8>, s: &str| {
        let units: Vec<u16> = s.encode_utf16().collect();
        #[expect(clippy::cast_possible_truncation, reason = "a game string is far below 4 GiB")]
        out.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
    };
    for e in entries {
        out.push(e.list);
        string(&mut out, &e.source);
        string(&mut out, &e.dest);
    }
    out
}

/// The cache file of the table `name` (`skyrim_english_japanese.cache`).
pub fn cache_file_name(name: &str, source_lang: &str, dest_lang: &str) -> String {
    format!(
        "{}_{}_{}.{CACHE_EXTENSION}",
        name.to_lowercase(),
        source_lang.to_lowercase(),
        dest_lang.to_lowercase()
    )
}

/// `dir/name` with any letter case (the game ships upper and lower case names).
fn find_ignoring_case(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    let lower = name.to_lowercase();
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == lower)
    })
}

/// Where the game's string tables are: a folder of loose tables, then the
/// game's `Data` folder (its `Strings` folder, then its `.bsa`/`.ba2` archives,
/// where Skyrim SE and the Fallouts keep them).
#[derive(Debug, Default)]
pub struct StringsSource {
    strings_dir: Option<PathBuf>,
    data: Option<xbolt_bsa::DataDir>,
}

impl StringsSource {
    /// # Errors
    /// When an archive of `data_dir` cannot be opened.
    pub fn open(data_dir: Option<&Path>, strings_dir: Option<&Path>) -> Result<Self> {
        let data = data_dir
            .filter(|d| d.is_dir())
            .map(|d| xbolt_bsa::DataDir::open(d).map_err(|e| Error::Other(e.to_string())))
            .transpose()?;
        Ok(Self {
            strings_dir: strings_dir.map(Path::to_path_buf),
            data,
        })
    }

    /// Reads the table `file_name` (`Skyrim_english.STRINGS`).
    fn read(&self, file_name: &str) -> Result<Option<Vec<u8>>> {
        if let Some(p) = self
            .strings_dir
            .as_deref()
            .and_then(|d| find_ignoring_case(d, file_name))
        {
            return std::fs::read(&p).map(Some).map_err(Error::io(p));
        }
        let Some(data) = &self.data else { return Ok(None) };
        data.read(&format!("strings/{file_name}"))
            .map_err(|e| Error::Other(e.to_string()))
    }

    fn describe(&self) -> PathBuf {
        self.strings_dir
            .clone()
            .or_else(|| self.data.as_ref().map(|d| d.root().join("Strings")))
            .unwrap_or_default()
    }
}

/// Pairs the string tables `name` of `source_lang` and `dest_lang` by id.
/// Strings empty in either language are left out, and so are repeated pairs.
///
/// # Errors
/// When no table of `name` exists in both languages, or a table is malformed.
pub fn build(
    source: &StringsSource,
    name: &str,
    game: Game,
    source_lang: &str,
    dest_lang: &str,
) -> Result<Vec<DictEntry>> {
    let (src_code, dst_code) = (game.file_lang(source_lang), game.file_lang(dest_lang));
    let mut out = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut found = false;
    for list in StringList::ALL {
        let ext = list.extension();
        let (src_name, dst_name) = (format!("{name}_{src_code}.{ext}"), format!("{name}_{dst_code}.{ext}"));
        let (Some(src), Some(dst)) = (source.read(&src_name)?, source.read(&dst_name)?) else {
            continue;
        };
        found = true;
        let parse = |bytes: &[u8], file: &str, lang: &str| {
            StringsFile::parse(bytes, list, game.encoding(lang)).map_err(|e| Error::Plugin {
                path: PathBuf::from(file),
                source: e,
            })
        };
        let src = parse(&src, &src_name, source_lang)?;
        let dst = parse(&dst, &dst_name, dest_lang)?;
        let dest_by_id: HashMap<u32, &str> = dst.entries.iter().map(|(id, s)| (*id, s.as_str())).collect();
        for (id, text) in &src.entries {
            let Some(dest) = dest_by_id.get(id) else { continue };
            if text.trim().is_empty() || dest.trim().is_empty() || !seen.insert((text.clone(), (*dest).to_owned())) {
                continue;
            }
            out.push(DictEntry {
                list: list as u8,
                params: super::Params(super::Params::TRANSLATED),
                source: text.clone(),
                dest: (*dest).to_owned(),
                ..DictEntry::default()
            });
        }
    }
    if !found {
        let dir = source.describe();
        return Err(Error::MissingStrings {
            path: dir.join(name),
            expected: dir.join(format!("{name}_{src_code}.STRINGS")),
        });
    }
    Ok(out)
}

/// What [`build_all`] did with one table.
#[derive(Debug)]
pub struct Built {
    pub name: String,
    /// The cache written and its number of pairs, or why it failed.
    pub result: Result<(PathBuf, usize)>,
}

/// Builds the vocabulary of every table of `names` and writes each to
/// `cache_dir` as a cache. Tables are processed in parallel.
pub fn build_all(
    source: &StringsSource,
    names: &[String],
    game: Game,
    source_lang: &str,
    dest_lang: &str,
    cache_dir: &Path,
) -> Vec<Built> {
    use rayon::prelude::*;
    names
        .par_iter()
        .map(|name| {
            let result = build(source, name, game, source_lang, dest_lang).and_then(|entries| {
                std::fs::create_dir_all(cache_dir).map_err(Error::io(cache_dir))?;
                let path = cache_dir.join(cache_file_name(name, source_lang, dest_lang));
                std::fs::write(&path, cache_to_bytes(&entries)).map_err(Error::io(&path))?;
                Ok((path, entries.len()))
            });
            Built {
                name: name.clone(),
                result,
            }
        })
        .collect()
}

/// Reads xTranslator's `vocabulary.txt` (`STRINGS=<name>` lines).
pub fn parse_list(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("STRINGS="))
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(entries: &[(u32, &str)]) -> Vec<u8> {
        let f = StringsFile {
            list: StringList::Strings,
            entries: entries.iter().map(|(i, s)| (*i, (*s).to_owned())).collect(),
        };
        f.to_bytes(xbolt_esp::Encoding::UTF8).unwrap()
    }

    #[test]
    fn builds_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("xbolt_vocab_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Skyrim_english.STRINGS"),
            table(&[(1, "Goat"), (2, "Iron Sword"), (3, "")]),
        )
        .unwrap();
        std::fs::write(
            dir.join("skyrim_japanese.strings"),
            table(&[(1, "ヤギ"), (2, "鉄の剣"), (3, "x")]),
        )
        .unwrap();
        let src = StringsSource::open(None, Some(&dir)).unwrap();
        let v = build(&src, "Skyrim", Game::SkyrimSE, "english", "japanese").unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!((v[1].source.as_str(), v[1].dest.as_str()), ("Iron Sword", "鉄の剣"));

        let bytes = cache_to_bytes(&v);
        let back = parse_cache(&bytes, Path::new("x.cache")).unwrap();
        assert_eq!(back, v);
        assert!(build(&src, "Dawnguard", Game::SkyrimSE, "english", "japanese").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list() {
        assert_eq!(
            parse_list("#c\nSTRINGS=Update\r\nSTRINGS=Skyrim\n\n"),
            ["Update", "Skyrim"]
        );
    }
}
