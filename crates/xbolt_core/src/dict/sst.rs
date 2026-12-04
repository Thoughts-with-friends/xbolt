// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: McGuffin
//
// Written from the source of xTranslator (https://github.com/MGuffin/xTranslator), commit 9aa38d6,
// licensed MPL-2.0. This file stays under the MPL-2.0; see NOTICE.md.

//! xTranslator binary dictionaries (`.sst`), versions 1 to 8.
//!
//! ```text
//! magic: u32                "SSU2".."SSU9" → version 1..8
//! v≥4: flag: u8
//! v≥8: masters: i32 count × utf16 string
//! v≥7: collab labels: i32 count × (id: i32, utf16 string)
//! records until EOF:
//!   list: u8                0 STRINGS, 1 DLSTRINGS, 2 ILSTRINGS
//!   v≥2: str_id: i32, form_id: u32, [v≥5: rec: 4 bytes], field: 4 bytes,
//!        [v≥3: index: u16], [v≥4: index_max: u16, edid_hash: u32], [v≥6: collab: u8]
//!   params: u8              bit set: translated, locked, incomplete, validated, -, -, old, pending
//!   source, dest: utf16 string
//! utf16 string = byte length: i32, UTF-16LE code units
//! ```

use std::path::Path;

use super::{DictEntry, Params};
use crate::{Error, Result};

const MAGIC_BASE: u32 = 0x3155_5353; // "SSU1": version n is MAGIC_BASE + n << 24

/// The version of an SST header, 1..=8.
fn version_of(magic: u32) -> Option<u8> {
    let v = magic.wrapping_sub(MAGIC_BASE) >> 24;
    (magic & 0x00FF_FFFF == MAGIC_BASE & 0x00FF_FFFF && (1..=8).contains(&v)).then_some(v as u8)
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn sig(&mut self) -> Option<[u8; 4]> {
        self.take(4).map(|b| [b[0], b[1], b[2], b[3]])
    }
    fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}

/// Parses an SST dictionary.
///
/// # Errors
/// When the header is unknown or the data is truncated.
pub fn parse(bytes: &[u8], path: &Path) -> Result<Vec<DictEntry>> {
    let mut r = Reader { b: bytes, pos: 0 };
    let truncated = |r: &Reader<'_>| Error::TruncatedSst {
        path: path.to_owned(),
        offset: r.pos,
    };
    let version = r
        .u32()
        .and_then(version_of)
        .ok_or_else(|| Error::UnknownSst { path: path.to_owned() })?;
    if version >= 4 {
        r.u8().ok_or_else(|| truncated(&r))?;
    }
    if version >= 8 {
        let n = r.u32().ok_or_else(|| truncated(&r))?;
        for _ in 0..n {
            r.string().ok_or_else(|| truncated(&r))?;
        }
    }
    if version >= 7 {
        let n = r.u32().ok_or_else(|| truncated(&r))?;
        for _ in 0..n {
            r.u32().and_then(|_| r.string()).ok_or_else(|| truncated(&r))?;
        }
    }
    let mut out = Vec::new();
    while r.pos < bytes.len() {
        let entry = (|| {
            let list = r.u8()?;
            let mut e = DictEntry {
                list,
                ..DictEntry::default()
            };
            if version >= 2 {
                e.string_id = r.u32()?;
                e.form_id = r.u32()?;
                if version >= 5 {
                    e.record = Some(r.sig()?).filter(|s| *s != [0; 4]);
                }
                e.field = Some(r.sig()?).filter(|s| *s != [0; 4]);
                if version >= 3 {
                    e.index = r.u16()?;
                }
                if version >= 4 {
                    r.u16()?;
                    r.u32()?;
                }
                if version >= 6 {
                    r.u8()?;
                }
            }
            let mut params = Params(r.u8()?);
            if version < 4 {
                params.0 &= !(Params::LOCKED | 0x30);
            }
            e.params = params;
            e.source = r.string()?;
            e.dest = r.string()?;
            Some(e)
        })()
        .ok_or_else(|| truncated(&r))?;
        if !entry.source.is_empty() && !entry.dest.is_empty() {
            out.push(entry);
        }
    }
    Ok(out)
}

fn put_string(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    #[expect(clippy::cast_possible_truncation, reason = "dictionary strings are far below 2 GiB")]
    out.extend_from_slice(&((units.len() * 2) as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

/// Serializes entries as a version 8 SST (no masters, no collaboration labels).
pub fn to_bytes(entries: &[DictEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(MAGIC_BASE + (8 << 24)).to_le_bytes());
    out.push(0); // flag
    out.extend_from_slice(&0u32.to_le_bytes()); // masters
    out.extend_from_slice(&0u32.to_le_bytes()); // collab labels
    for e in entries {
        out.push(e.list);
        out.extend_from_slice(&e.string_id.to_le_bytes());
        out.extend_from_slice(&e.form_id.to_le_bytes());
        out.extend_from_slice(&e.record.unwrap_or(*b"\0\0\0\0"));
        out.extend_from_slice(&e.field.unwrap_or(*b"\0\0\0\0"));
        out.extend_from_slice(&e.index.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // index max
        out.extend_from_slice(&0u32.to_le_bytes()); // edid hash
        out.push(0); // collab id
        out.push(e.params.0 & !Params::VALIDATED); // xTranslator never saves `validated`
        put_string(&mut out, &e.source);
        put_string(&mut out, &e.dest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic() {
        assert_eq!(version_of(u32::from_le_bytes(*b"SSU2")), Some(1));
        assert_eq!(version_of(u32::from_le_bytes(*b"SSU9")), Some(8));
        assert_eq!(version_of(u32::from_le_bytes(*b"SSUA")), None);
        assert_eq!(version_of(u32::from_le_bytes(*b"TES4")), None);
    }

    #[test]
    fn round_trip() {
        let e = vec![
            DictEntry {
                list: 0,
                form_id: 0x0001_2EB7,
                record: Some(*b"WEAP"),
                field: Some(*b"FULL"),
                string_id: 7,
                index: 2,
                params: Params(Params::TRANSLATED),
                source: "Iron Sword".into(),
                dest: "鉄の剣".into(),
                ..DictEntry::default()
            },
            DictEntry {
                list: 1,
                source: "Line\r\nbreak".into(),
                dest: "改\r\n行".into(),
                ..DictEntry::default()
            },
        ];
        let back = parse(&to_bytes(&e), Path::new("t.sst")).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn version1_layout() {
        let mut b = u32::from_le_bytes(*b"SSU2").to_le_bytes().to_vec();
        b.push(2);
        b.push(1);
        put_string(&mut b, "Hello");
        put_string(&mut b, "やあ");
        let e = parse(&b, Path::new("t.sst")).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(
            (e[0].list, e[0].source.as_str(), e[0].dest.as_str()),
            (2, "Hello", "やあ")
        );
    }
}
