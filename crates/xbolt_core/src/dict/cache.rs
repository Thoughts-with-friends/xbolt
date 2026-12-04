// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: McGuffin
//
// Written from the source of xTranslator (https://github.com/MGuffin/xTranslator), commit 9aa38d6,
// licensed MPL-2.0. This file stays under the MPL-2.0; see NOTICE.md.

//! xTranslator's vocabulary caches (`Cache/<game>/*.cache`): pairs of the
//! game's string tables, built by [`super::vocabulary`].
//!
//! ```text
//! magic: "SST2"
//! records until EOF:
//!   list: u8          0 STRINGS, 1 DLSTRINGS, 2 ILSTRINGS
//!   source, dest: utf16 string (byte length: u32, UTF-16LE code units)
//! ```

use std::path::Path;

use super::DictEntry;
use crate::{Error, Result};

/// The magic of a vocabulary cache.
pub const CACHE_MAGIC: &[u8; 4] = b"SST2";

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
