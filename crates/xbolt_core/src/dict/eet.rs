//! The dictionaries of ESP-ESM Translator (`BDD/*.eet`).
//!
//! The format, as read from its files (version 2 and 10):
//!
//! ```text
//! "EET_" u32 version, then a short header ending with
//! "LINE" u32 count, then `count` records:
//!   u32 length, then `length` bytes:
//!     six strings (u32 byte length + UTF-8): record (`WEAP`), form id in hex,
//!     editor id, field (`FULL`), source, translation; then data xbolt ignores
//!     (flags, hashes, the source again).
//! ```
//!
//! After the records come other sections, which xbolt ignores. The
//! "text only" dictionaries (`BDDOT_*`) leave record and field empty.
//! File names tell the game and the languages: `BDD_SkyrimSE_EN-JA.eet`.

use std::path::Path;

use super::{DictEntry, LanguagePair, Params};
use crate::{Error, Game, Result};

/// The file extension.
pub const EXTENSION: &str = "eet";

/// Reads the pairs of a dictionary (translated ones only: the files also
/// list every untranslated string of the game).
///
/// # Errors
/// When the data is not an ESP-ESM Translator dictionary or is truncated.
pub fn parse(bytes: &[u8], path: &Path) -> Result<Vec<DictEntry>> {
    let invalid = |message: &str| Error::InvalidDictionary {
        path: path.to_owned(),
        message: message.to_owned(),
    };
    if !bytes.starts_with(b"EET_") {
        return Err(invalid("not an ESP-ESM Translator dictionary (no EET_ header)"));
    }
    let head = &bytes[..bytes.len().min(64)];
    let line = head
        .windows(4)
        .position(|w| w == b"LINE")
        .ok_or_else(|| invalid("no LINE section"))?;
    let u32_at = |pos: usize| -> Option<u32> {
        bytes
            .get(pos..pos + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let count = u32_at(line + 4).ok_or_else(|| invalid("truncated header"))? as usize;
    let mut pos = line + 8;
    let mut out = Vec::new();
    for _ in 0..count {
        let len = u32_at(pos).ok_or_else(|| invalid("truncated record"))? as usize;
        let rec = bytes
            .get(pos + 4..pos + 4 + len)
            .ok_or_else(|| invalid("truncated record"))?;
        pos += 4 + len;
        let mut strings: [&[u8]; 6] = [&[]; 6];
        let mut p = 0;
        for s in &mut strings {
            let l = rec
                .get(p..p + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
            let l = l.ok_or_else(|| invalid("truncated string"))?;
            *s = rec.get(p + 4..p + 4 + l).ok_or_else(|| invalid("truncated string"))?;
            p += 4 + l;
        }
        let [record, form_id, edid, field, source, dest] = strings;
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let (source, dest) = (text(source), text(dest));
        if source.trim().is_empty() || dest.trim().is_empty() || source == dest {
            continue;
        }
        let sig = |b: &[u8]| <[u8; 4]>::try_from(b).ok();
        out.push(DictEntry {
            list: 0,
            form_id: std::str::from_utf8(form_id)
                .ok()
                .and_then(|f| u32::from_str_radix(f, 16).ok())
                .unwrap_or(0),
            record: sig(record),
            field: sig(field),
            edid: Some(text(edid)).filter(|e| !e.is_empty()),
            params: Params(Params::TRANSLATED),
            source,
            dest,
            ..DictEntry::default()
        });
    }
    Ok(out)
}

/// The languages of `BDD_SkyrimSE_EN-JA.eet`: (`english`, `japanese`).
pub fn languages(path: &Path) -> Option<LanguagePair> {
    let stem = path.file_stem()?.to_str()?;
    let (src, dst) = stem.rsplit('_').next()?.split_once('-')?;
    let (src, dst) = (crate::language_name(src), crate::language_name(dst));
    let known = |l: &str| crate::LANGUAGES.contains(&l);
    (known(&src) && known(&dst)).then_some((src, dst))
}

/// The game of `BDD_SkyrimSE_EN-JA.eet`; `None` for games xbolt has no mode for (Fallout 3).
pub fn game(path: &Path) -> Option<Game> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let name = stem.split('_').nth(1)?;
    Some(match name {
        "skyrimse" | "skyrimae" | "sse" => Game::SkyrimSE,
        "skyrim" | "skyrimle" => Game::Skyrim,
        "fallout4" | "fo4" => Game::Fallout4,
        "fallout76" | "fo76" => Game::Fallout76,
        "falloutnv" | "fnv" => Game::FalloutNV,
        "starfield" => Game::Starfield,
        "morrowind" | "tes3" => Game::Morrowind,
        "oblivion" | "tes4" => Game::Oblivion,
        _ => return None,
    })
}

/// Whether the file is named for a game xbolt has no mode for (`BDD_Fallout3.eet`).
pub fn names_unsupported_game(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    ["fallout3"].iter().any(|g| stem.contains(g))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(strings: [&str; 6]) -> Vec<u8> {
        let mut r = Vec::new();
        for s in strings {
            r.extend((s.len() as u32).to_le_bytes());
            r.extend(s.as_bytes());
        }
        r.extend([0u8; 12]);
        let mut out = (r.len() as u32).to_le_bytes().to_vec();
        out.extend(r);
        out
    }

    #[test]
    fn reads_translated_pairs() {
        let mut b = b"EET_\x02\0\0\0\x03\0\0\0GAME\0\0LINE\x03\0\0\0".to_vec();
        b.extend(record([
            "WEAP",
            "00012EB7",
            "IronSword",
            "FULL",
            "Iron Sword",
            "鉄の剣",
        ]));
        b.extend(record(["GMST", "00017025", "sSearch", "DATA", "Search", "Search"]));
        b.extend(record(["", "", "", "", "Sneak", "隠密"]));
        b.extend(b"trailing section");
        let path = Path::new("BDD_SkyrimSE_EN-JA.eet");
        let e = parse(&b, path).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].source.as_str(), e[0].dest.as_str()), ("Iron Sword", "鉄の剣"));
        assert_eq!(
            (e[0].record, e[0].field, e[0].form_id),
            (Some(*b"WEAP"), Some(*b"FULL"), 0x12EB7)
        );
        assert_eq!(e[1].record, None);
        assert_eq!(languages(path), Some(("english".into(), "japanese".into())));
        assert_eq!(game(path), Some(Game::SkyrimSE));
        assert_eq!(game(Path::new("BDD_Oblivion.eet")), Some(Game::Oblivion));
        assert_eq!(game(Path::new("BDD_Fallout3.eet")), None);
        assert!(names_unsupported_game(Path::new("BDDOT_Fallout3_OnlyText.eet")));
        assert!(parse(b"nope", path).is_err());
    }
}
