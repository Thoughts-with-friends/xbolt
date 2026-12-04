//! Dictionaries made from a plugin and its translation: the texts of the same
//! record and field in both are a pair. Records are matched by form id, or by
//! id in Morrowind, whose plugins have no form ids (a translation that renames
//! dialogue topics keeps the ids of the responses: `INAM`).
//!
//! Also OpenMW's translation files (`Morrowind.cel`, `.top`, `.mrk`): lines of
//! `source<TAB>translation` for cell names and dialogue topics.

use std::{collections::HashMap, path::Path};

use super::{DictEntry, Params};
use crate::{Document, Entry, Error, Game, Result};

/// What pairs an entry with its translation in the other document.
fn key(game: Game, e: &Entry) -> Option<(String, [u8; 4], [u8; 4], u16)> {
    let (record, field) = e.record?;
    let id = e.id?;
    let name = if game == Game::Morrowind {
        e.edid.clone()?
    } else {
        format!("{:08X}", id.form_id)
    };
    Some((name, record.0, field.0, id.index))
}

/// Every text of `source` with its translation in `dest` (the text of the
/// same record and field), where the entry is: what importing a translated
/// plugin applies, by any [`super::import::ImportMode`].
pub fn pairs_by_id(source: &Document, dest: &Document) -> Vec<DictEntry> {
    let translated: HashMap<_, &Entry> = dest
        .entries
        .iter()
        .filter_map(|e| Some((key(dest.game, e)?, e)))
        .collect();
    source
        .entries
        .iter()
        .filter_map(|e| {
            let d = translated.get(&key(source.game, e)?)?;
            if d.source.trim().is_empty() {
                return None;
            }
            let id = e.id.unwrap_or_default();
            Some(DictEntry {
                list: e.list as u8,
                form_id: id.form_id,
                record: e.record.map(|(r, _)| r.0),
                field: e.record.map(|(_, f)| f.0),
                string_id: id.string_id,
                index: id.index,
                edid: e.edid.clone(),
                params: Params(Params::TRANSLATED),
                source: e.source.clone(),
                dest: d.source.clone(),
            })
        })
        .collect()
}

/// The texts of a translated plugin as dictionary entries found by where
/// they are (form id or id, record, field, occurrence): their source is
/// unknown (empty), so only matching by id applies them.
pub fn translated_plugin(dest: &Document) -> Vec<DictEntry> {
    dest.entries
        .iter()
        .filter(|e| !e.source.trim().is_empty())
        .map(|e| {
            let id = e.id.unwrap_or_default();
            DictEntry {
                list: e.list as u8,
                form_id: id.form_id,
                record: e.record.map(|(r, _)| r.0),
                field: e.record.map(|(_, f)| f.0),
                string_id: id.string_id,
                index: id.index,
                edid: e.edid.clone(),
                params: Params(Params::TRANSLATED),
                source: String::new(),
                dest: e.source.clone(),
            }
        })
        .collect()
}

/// Whether `path` is a plugin (`.esp`, `.esm`, `.esl`).
pub fn is_plugin(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["esp", "esm", "esl"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The pairs of `source` and its translation `dest` for a dictionary: texts
/// of the same record and field that differ, repeated pairs once.
pub fn pair(source: &Document, dest: &Document) -> Vec<DictEntry> {
    let mut seen = std::collections::HashSet::new();
    pairs_by_id(source, dest)
        .into_iter()
        .filter(|p| !p.source.trim().is_empty() && p.source != p.dest)
        .filter(|p| seen.insert((p.source.clone(), p.dest.clone())))
        .collect()
}

/// File extensions of OpenMW's translation files.
pub const OPENMW_EXTENSIONS: &[&str] = &["cel", "top", "mrk"];

/// Reads an OpenMW translation file: `source<TAB>translation` lines, UTF-8 or
/// in a legacy code page.
///
/// # Errors
/// When no line has a tab.
pub fn parse_openmw(bytes: &[u8], path: &Path) -> Result<Vec<DictEntry>> {
    let (text, _) = crate::text::decode(bytes);
    let record = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cel")) {
        *b"CELL"
    } else {
        *b"DIAL"
    };
    let entries: Vec<DictEntry> = text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(s, d)| (s.trim(), d.trim()))
        .filter(|(s, d)| !s.is_empty() && !d.is_empty() && s != d)
        .map(|(s, d)| DictEntry {
            record: Some(record),
            field: Some(*b"NAME"),
            params: Params(Params::TRANSLATED),
            source: s.to_owned(),
            dest: d.to_owned(),
            ..DictEntry::default()
        })
        .collect();
    if entries.is_empty() && !text.trim().is_empty() {
        return Err(Error::Other(format!(
            "{}: no `source<TAB>translation` line",
            path.display()
        )));
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::import::{ImportMode, ImportOptions, import};
    use crate::esp::{
        Sig, Subrecord,
        tes3::{Tes3Plugin, Tes3Record},
    };

    fn plugin(dir: &Path, name: &str, sword: &str, line: &str) -> std::path::PathBuf {
        let rec = |sig: &str, subs: Vec<(&str, Vec<u8>)>| Tes3Record {
            sig: Sig::new(sig),
            unknown: 0,
            flags: 0,
            subrecords: subs
                .into_iter()
                .map(|(s, d)| Subrecord {
                    sig: Sig::new(s),
                    data: d,
                })
                .collect(),
        };
        let z = |s: &str| [s.as_bytes(), b"\0"].concat();
        let p = Tes3Plugin {
            records: vec![
                rec("TES3", vec![("HEDR", vec![0; 300])]),
                // The translation renames the topic: the response keeps its id.
                rec("DIAL", vec![("NAME", z(if line.is_ascii() { "rumors" } else { "噂" }))]),
                rec("INFO", vec![("INAM", z("42")), ("NAME", line.as_bytes().to_vec())]),
                rec("WEAP", vec![("NAME", z("sword")), ("FNAM", z(sword))]),
            ],
        };
        let path = dir.join(name);
        std::fs::write(&path, p.to_bytes().unwrap()).unwrap();
        path
    }

    #[test]
    fn pairs_morrowind_plugins_by_id() {
        let dir = std::env::temp_dir().join(format!("xbolt_pair_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let en = plugin(&dir, "en.esm", "Iron Sword", "Nothing to report.");
        let ja = plugin(&dir, "ja.esp", "鉄の剣", "特に何もない。");
        // The mode does not matter: TES3 files are Morrowind's.
        let en = Document::open(&en, Game::SkyrimSE, "english").unwrap();
        let ja = Document::open(&ja, Game::Morrowind, "japanese").unwrap();
        assert_eq!(en.game, Game::Morrowind);
        let p = pair(&en, &ja);
        let got: Vec<_> = p.iter().map(|e| (e.source.as_str(), e.dest.as_str())).collect();
        assert_eq!(
            got,
            [("Nothing to report.", "特に何もない。"), ("Iron Sword", "鉄の剣")]
        );
        // Imported by id: the translation lands where the text is.
        let mut entries = en.entries.clone();
        let opts = ImportOptions {
            mode: ImportMode::Edid,
            ..Default::default()
        };
        let r = import(&mut entries, &pairs_by_id(&en, &ja), opts);
        assert_eq!(r.applied, 2);
        assert_eq!(entries[1].dest, "鉄の剣");

        // Loaded as a dictionary: by id only, the source being unknown.
        let mut d = super::super::Dictionary::new();
        let errors = d.load_files(&[dir.join("ja.esp")], None, Some(Game::Morrowind), "japanese");
        assert!(errors.is_empty());
        assert!(d.lookup("Iron Sword", None).is_none());
        let mut entries = en.entries.clone();
        let opts = ImportOptions {
            mode: ImportMode::EdidStrings,
            ..Default::default()
        };
        assert_eq!(import(&mut entries, d.entries(), opts).applied, 2);
        assert_eq!(entries[0].dest, "特に何もない。");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn openmw_files() {
        let e = parse_openmw(
            "\u{feff}Balmora\tバルモラ\r\nSame\tSame\n".as_bytes(),
            Path::new("x.cel"),
        )
        .unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].source.as_str(), e[0].dest.as_str()), ("Balmora", "バルモラ"));
        assert_eq!(e[0].record, Some(*b"CELL"));
    }
}
