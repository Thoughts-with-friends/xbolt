//! Morrowind plugins (`TES3`): 16-byte record headers, no groups, no
//! compression, and records named by an id string rather than a form id.
//!
//! [`Tes3Plugin::extract_strings`] gives the same [`PluginString`]s as the
//! later games' plugins: `form_id` is the record's position in the file (what
//! [`Tes3Plugin::apply_strings`] looks it up by) and `edid` its id (`NAME`, or
//! `INAM` for dialogue responses), which pairs the records of two plugins.

use std::collections::HashMap;

use crate::{Decoded, Encoding, Error, PluginString, Result, Sig, StringList, StringLocation, Subrecord};

const TES3: Sig = Sig::new("TES3");
const NAME: Sig = Sig::new("NAME");
const INAM: Sig = Sig::new("INAM");
const INDX: Sig = Sig::new("INDX");
const HEADER_LEN: usize = 16;

/// A record: its header and subrecords (16-bit sized: 4 + 4 byte headers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tes3Record {
    pub sig: Sig,
    /// The header's unused word, kept as read.
    pub unknown: u32,
    pub flags: u32,
    pub subrecords: Vec<Subrecord>,
}

impl Tes3Record {
    fn first(&self, sig: Sig) -> Option<&Subrecord> {
        self.subrecords.iter().find(|s| s.sig == sig)
    }

    /// The record's id: `INAM` of dialogue responses, the `INDX` number of
    /// skills and magic effects, else `NAME`.
    pub fn id(&self) -> Option<String> {
        let enc = Encoding::UTF8;
        match self.sig.0 {
            [b'I', b'N', b'F', b'O'] => self.first(INAM).map(|s| s.zstring(&enc).into_owned()),
            [b'S', b'K', b'I', b'L'] | [b'M', b'G', b'E', b'F'] => self
                .first(INDX)
                .and_then(|s| s.data.get(..4))
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]).to_string()),
            _ => self.first(NAME).map(|s| s.zstring(&enc).into_owned()),
        }
    }
}

/// How a text field is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// NUL-terminated.
    Zstring,
    /// The whole subrecord, no terminator.
    Raw,
    /// A NUL-padded buffer of this many bytes.
    Fixed(usize),
}

/// A text field of Morrowind: `field` of `record` (`None`: of every record).
struct Field {
    field: Sig,
    record: Option<Sig>,
    layout: Layout,
}

const fn f(field: &str, record: Option<&str>, layout: Layout) -> Field {
    Field {
        field: Sig::new(field),
        record: match record {
            Some(r) => Some(Sig::new(r)),
            None => None,
        },
        layout,
    }
}

/// The text fields. Ids (`NAME` of cells and dialogue topics) are not text:
/// scripts and other records refer to them, so they stay as they are.
#[rustfmt::skip]
const FIELDS: &[Field] = &[
    f("TEXT", Some("BOOK"), Layout::Raw),
    f("NAME", Some("INFO"), Layout::Raw),
    f("STRV", Some("GMST"), Layout::Raw),
    f("DESC", Some("CLAS"), Layout::Raw),
    f("DESC", Some("BSGN"), Layout::Raw),
    f("DESC", Some("RACE"), Layout::Raw),
    f("DESC", Some("SKIL"), Layout::Raw),
    f("DESC", Some("MGEF"), Layout::Raw),
    f("RNAM", Some("FACT"), Layout::Fixed(32)),
    f("FNAM", None,         Layout::Zstring),
];

/// Records whose `FNAM` is not a name: the type of a global, the faction a
/// response is for (an id), a sound's file, a body part's race (an id).
const NOT_NAMED: &[Sig] = &[
    TES3,
    Sig::new("GLOB"),
    Sig::new("INFO"),
    Sig::new("SOUN"),
    Sig::new("BODY"),
    Sig::new("LTEX"),
    Sig::new("CELL"),
];

fn layout(record: Sig, field: Sig) -> Option<Layout> {
    if field == Sig::new("FNAM") && NOT_NAMED.contains(&record) {
        return None;
    }
    FIELDS
        .iter()
        .find(|d| d.field == field && d.record == Some(record))
        .or_else(|| FIELDS.iter().find(|d| d.field == field && d.record.is_none()))
        .map(|d| d.layout)
}

fn decode(data: &[u8], layout: Layout, enc: &Encoding) -> (String, Decoded) {
    let end = match layout {
        Layout::Raw => data.len(),
        Layout::Zstring | Layout::Fixed(_) => data.iter().position(|&b| b == 0).unwrap_or(data.len()),
    };
    let (t, d) = enc.decode_checked(&data[..end]);
    (t.into_owned(), d)
}

/// `text` in `layout`. A fixed buffer keeps its size: the text is cut at a
/// character boundary to leave room for the NUL.
fn encode(text: &str, layout: Layout, enc: &Encoding) -> Vec<u8> {
    let mut b = enc.encode(text).into_owned();
    match layout {
        Layout::Raw => {}
        Layout::Zstring => b.push(0),
        Layout::Fixed(n) => {
            let mut cut = b.len().min(n - 1);
            // Back to a character start (UTF-8 continuation bytes are 10xxxxxx).
            if enc.primary == encoding_rs::UTF_8 {
                while cut > 0 && cut < b.len() && b[cut] & 0xC0 == 0x80 {
                    cut -= 1;
                }
            }
            b.truncate(cut);
            b.resize(n, 0);
        }
    }
    b
}

/// A Morrowind plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tes3Plugin {
    /// Every record, the `TES3` header first.
    pub records: Vec<Tes3Record>,
}

/// Whether `bytes` start like a Morrowind plugin.
pub fn is_tes3(bytes: &[u8]) -> bool {
    bytes.starts_with(b"TES3")
}

fn u32_at(b: &[u8], at: usize, what: &'static str) -> Result<u32> {
    b.get(at..at + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or(Error::UnexpectedEof { offset: at, what })
}

impl Tes3Plugin {
    /// Parses a plugin.
    ///
    /// # Errors
    /// When the data does not start with a `TES3` record or is truncated.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if !is_tes3(bytes) {
            return Err(Error::NotAPlugin(
                String::from_utf8_lossy(bytes.get(..4).unwrap_or(bytes)).into_owned(),
            ));
        }
        let mut records = Vec::new();
        let mut pos = 0;
        while pos < bytes.len() {
            let sig = bytes
                .get(pos..pos + 4)
                .map(|s| Sig([s[0], s[1], s[2], s[3]]))
                .ok_or(Error::UnexpectedEof {
                    offset: pos,
                    what: "record signature",
                })?;
            let size = u32_at(bytes, pos + 4, "record size")? as usize;
            let unknown = u32_at(bytes, pos + 8, "record header")?;
            let flags = u32_at(bytes, pos + 12, "record flags")?;
            let start = pos + HEADER_LEN;
            let data = bytes
                .get(start..start + size)
                .ok_or(Error::BadSize { offset: pos, size })?;
            let mut subrecords = Vec::new();
            let mut at = 0;
            while at < data.len() {
                let s = data.get(at..at + 4).ok_or(Error::UnexpectedEof {
                    offset: start + at,
                    what: "subrecord signature",
                })?;
                let sig = Sig([s[0], s[1], s[2], s[3]]);
                let n = u32_at(data, at + 4, "subrecord size").map_err(|_| Error::UnexpectedEof {
                    offset: start + at,
                    what: "subrecord size",
                })? as usize;
                let d = data.get(at + 8..at + 8 + n).ok_or(Error::BadSize {
                    offset: start + at,
                    size: n,
                })?;
                subrecords.push(Subrecord { sig, data: d.to_vec() });
                at += 8 + n;
            }
            records.push(Tes3Record {
                sig,
                unknown,
                flags,
                subrecords,
            });
            pos = start + size;
        }
        Ok(Self { records })
    }

    /// Serializes the plugin.
    ///
    /// # Errors
    /// When a size does not fit in 32 bits.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for r in &self.records {
            let size: usize = r.subrecords.iter().map(|s| 8 + s.data.len()).sum();
            out.extend(r.sig.0);
            out.extend(
                u32::try_from(size)
                    .map_err(|_| Error::TooLarge("record"))?
                    .to_le_bytes(),
            );
            out.extend(r.unknown.to_le_bytes());
            out.extend(r.flags.to_le_bytes());
            for s in &r.subrecords {
                out.extend(s.sig.0);
                out.extend(
                    u32::try_from(s.data.len())
                        .map_err(|_| Error::TooLarge("subrecord"))?
                        .to_le_bytes(),
                );
                out.extend(&s.data);
            }
        }
        Ok(out)
    }

    /// The master files (`MAST` subrecords of the header).
    pub fn masters(&self) -> Vec<String> {
        self.records
            .first()
            .map(|h| {
                h.subrecords
                    .iter()
                    .filter(|s| s.sig == Sig::new("MAST"))
                    .map(|s| s.zstring(&Encoding::UTF8).into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The translatable texts, in file order (empty texts are left out).
    pub fn extract_strings(&self, enc: Encoding) -> Vec<PluginString> {
        let mut out = Vec::new();
        for (i, r) in self.records.iter().enumerate() {
            let id = r.id();
            let mut seen: HashMap<Sig, u16> = HashMap::new();
            for s in &r.subrecords {
                let Some(layout) = layout(r.sig, s.sig) else { continue };
                let index = seen.entry(s.sig).or_default();
                let (text, decoded) = decode(&s.data, layout, &enc);
                let this = *index;
                *index += 1;
                if text.trim().is_empty() {
                    continue;
                }
                out.push(PluginString {
                    form_id: u32::try_from(i).unwrap_or(u32::MAX),
                    edid: id.clone(),
                    record: r.sig,
                    field: s.sig,
                    index: this,
                    list: StringList::Strings,
                    location: StringLocation::Inline,
                    text,
                    not_null: false,
                    decoded,
                });
            }
        }
        out
    }

    /// Writes translations into the records. `edits` is keyed by
    /// [`PluginString::key`]. Returns the number of records changed.
    pub fn apply_strings(&mut self, enc: Encoding, edits: &HashMap<(u32, Sig, Sig, u16), String>) -> usize {
        let mut per_record: HashMap<u32, Vec<(Sig, u16, &str)>> = HashMap::new();
        for ((i, _, field, index), text) in edits {
            per_record.entry(*i).or_default().push((*field, *index, text));
        }
        let mut changed = 0;
        for (i, fields) in per_record {
            let Some(r) = self.records.get_mut(i as usize) else {
                continue;
            };
            let mut seen: HashMap<Sig, u16> = HashMap::new();
            let mut any = false;
            for s in &mut r.subrecords {
                let Some(layout) = layout(r.sig, s.sig) else { continue };
                let index = seen.entry(s.sig).or_default();
                if let Some((_, _, text)) = fields.iter().find(|(f, n, _)| *f == s.sig && *n == *index) {
                    s.data = encode(text, layout, &enc);
                    any = true;
                }
                *index += 1;
            }
            changed += usize::from(any);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(sig: &str, data: &[u8]) -> Subrecord {
        Subrecord {
            sig: Sig::new(sig),
            data: data.to_vec(),
        }
    }

    fn rec(sig: &str, subs: Vec<Subrecord>) -> Tes3Record {
        Tes3Record {
            sig: Sig::new(sig),
            unknown: 0,
            flags: 0,
            subrecords: subs,
        }
    }

    fn sample() -> Tes3Plugin {
        Tes3Plugin {
            records: vec![
                rec("TES3", vec![sub("HEDR", &[0; 300]), sub("MAST", b"Morrowind.esm\0")]),
                rec("WEAP", vec![sub("NAME", b"iron sword\0"), sub("FNAM", b"Iron Sword\0")]),
                rec("FACT", vec![sub("NAME", b"Guild\0"), sub("RNAM", &[b'A'; 32])]),
                rec("INFO", vec![sub("INAM", b"123\0"), sub("NAME", b"Hello, outlander.")]),
                rec("CELL", vec![sub("NAME", b"Balmora\0")]),
            ],
        }
    }

    #[test]
    fn round_trip_and_translate() {
        let p = sample();
        let bytes = p.to_bytes().unwrap();
        let back = Tes3Plugin::parse(&bytes).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.masters(), ["Morrowind.esm"]);

        let s = back.extract_strings(Encoding::legacy("english"));
        let got: Vec<_> = s
            .iter()
            .map(|s| (s.edid.as_deref().unwrap(), s.field.to_string(), s.text.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("iron sword", "FNAM".into(), "Iron Sword"),
                ("Guild", "RNAM".into(), "A".repeat(32).as_str()),
                ("123", "NAME".into(), "Hello, outlander."),
            ]
        );

        let mut p = back;
        let edits: HashMap<_, _> = [
            (s[0].key(), "鉄の剣".to_owned()),
            (s[1].key(), "あ".repeat(20)),
            (s[2].key(), "こんにちは".to_owned()),
        ]
        .into_iter()
        .collect();
        assert_eq!(p.apply_strings(Encoding::UTF8, &edits), 3);
        let p = Tes3Plugin::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(p.records[1].subrecords[1].data, "鉄の剣\0".as_bytes());
        // 32 bytes: 10 characters of 3 bytes, then NULs.
        let rnam = &p.records[2].subrecords[1].data;
        assert_eq!(rnam.len(), 32);
        assert_eq!(&rnam[..30], "あ".repeat(10).as_bytes());
        assert_eq!(p.records[3].subrecords[1].data, "こんにちは".as_bytes());
        // Ids stay.
        assert_eq!(p.records[4].subrecords[0].data, b"Balmora\0");
    }
}
