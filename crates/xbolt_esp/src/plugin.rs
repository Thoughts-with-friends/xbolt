//! Plugin structure: records, groups and subrecords.

use std::{
    collections::HashMap,
    io::{Read as _, Write as _},
};

use rayon::prelude::*;

use crate::{Encoding, Error, FieldDefs, FieldProc, Result, Sig, StringList};

/// `TES4` flag: strings are ids into external string tables.
pub const LOCALIZED_FLAG: u32 = 0x0000_0080;
/// Record flag: the data is zlib-compressed, preceded by its inflated size.
const COMPRESSED_FLAG: u32 = 0x0004_0000;
const HEADER_LEN: usize = 24;
/// Oblivion's headers lack the form version and its neighbour.
const OBLIVION_HEADER_LEN: usize = 20;

const GRUP: Sig = Sig::new("GRUP");
const TES4: Sig = Sig::new("TES4");
const XXXX: Sig = Sig::new("XXXX");
const EDID: Sig = Sig::new("EDID");
const EPFT: Sig = Sig::new("EPFT");

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8]> {
        let s = self
            .bytes
            .get(self.pos..self.pos + n)
            .ok_or(Error::UnexpectedEof { offset: self.pos, what })?;
        self.pos += n;
        Ok(s)
    }
    fn sig(&mut self, what: &'static str) -> Result<Sig> {
        let b = self.take(4, what)?;
        Ok(Sig([b[0], b[1], b[2], b[3]]))
    }
    fn u16(&mut self, what: &'static str) -> Result<u16> {
        let b = self.take(2, what)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self, what: &'static str) -> Result<u32> {
        let b = self.take(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn is_empty(&self) -> bool {
        self.pos >= self.bytes.len()
    }
}

/// The 24-byte header of a record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordHeader {
    pub sig: Sig,
    pub flags: u32,
    pub form_id: u32,
    /// Timestamp and version-control info.
    pub vc_info: u32,
    /// Form version (44 for Skyrim SE).
    pub version: u16,
    pub unknown: u16,
}

/// A subrecord: a typed field of a record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subrecord {
    pub sig: Sig,
    pub data: Vec<u8>,
}

impl Subrecord {
    /// The data as a NUL-terminated string (the NUL and anything after it are dropped).
    pub fn zstring<'a>(&'a self, enc: &Encoding) -> std::borrow::Cow<'a, str> {
        self.zstring_checked(enc).0
    }

    /// [`Self::zstring`], telling which encoding decoded it.
    pub fn zstring_checked<'a>(&'a self, enc: &Encoding) -> (std::borrow::Cow<'a, str>, crate::Decoded) {
        let end = self.data.iter().position(|&b| b == 0).unwrap_or(self.data.len());
        enc.decode_checked(&self.data[..end])
    }
}

/// A record. Its data stays as stored until [`Record::set_subrecords`] replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub header: RecordHeader,
    /// The data as stored in the file (compressed when the flag says so).
    raw: Vec<u8>,
    /// Set when the record was modified; written instead of `raw`.
    modified: Option<Vec<Subrecord>>,
}

/// The 24-byte header of a group (its size is computed when writing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupHeader {
    /// Record type for top groups, form id or block number for the others.
    pub label: [u8; 4],
    pub group_type: i32,
    pub stamp: u16,
    pub unknown1: u16,
    pub version: u16,
    pub unknown2: u16,
}

/// A group of records and subgroups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub header: GroupHeader,
    pub children: Vec<Node>,
}

/// An element of a plugin after its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Group(Group),
    Record(Record),
}

/// A parsed plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    /// The `TES4` header record.
    pub header: Record,
    /// Oblivion's layout: 20-byte record and group headers.
    pub oblivion: bool,
    pub nodes: Vec<Node>,
}

/// Where the text of a [`PluginString`] lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StringLocation {
    /// In the subrecord, NUL-terminated.
    Inline,
    /// In a string table, by id (localized plugins).
    Localized(u32),
}

/// A translatable text of a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginString {
    pub form_id: u32,
    pub edid: Option<String>,
    pub record: Sig,
    pub field: Sig,
    /// Occurrence of `field` among the text fields of the record (0-based).
    pub index: u16,
    pub list: StringList,
    pub location: StringLocation,
    /// The text; empty for localized strings until resolved with [`Plugin::resolve_localized`].
    pub text: String,
    pub not_null: bool,
    /// Which encoding decoded an inline text.
    pub decoded: crate::Decoded,
}

impl PluginString {
    /// The key used to apply a translation back: `(form id, record, field, index)`.
    pub fn key(&self) -> (u32, Sig, Sig, u16) {
        (self.form_id, self.record, self.field, self.index)
    }
}

fn parse_record(c: &mut Cursor<'_>, sig: Sig, oblivion: bool) -> Result<Record> {
    let start = c.pos - 4;
    let size = c.u32("record size")? as usize;
    let flags = c.u32("record flags")?;
    let form_id = c.u32("form id")?;
    let vc_info = c.u32("vc info")?;
    let (version, unknown) = if oblivion {
        (0, 0)
    } else {
        (c.u16("form version")?, c.u16("record header")?)
    };
    let raw = c
        .take(size, "record data")
        .map_err(|_| Error::BadSize { offset: start, size })?
        .to_vec();
    Ok(Record {
        header: RecordHeader {
            sig,
            flags,
            form_id,
            vc_info,
            version,
            unknown,
        },
        raw,
        modified: None,
    })
}

fn parse_nodes(c: &mut Cursor<'_>, end: usize, oblivion: bool) -> Result<Vec<Node>> {
    let mut nodes = Vec::new();
    while c.pos < end {
        let sig = c.sig("signature")?;
        if sig == GRUP {
            let start = c.pos - 4;
            let size = c.u32("group size")? as usize;
            let label = c.take(4, "group label")?;
            let label = [label[0], label[1], label[2], label[3]];
            #[expect(clippy::cast_possible_wrap, reason = "the field is signed")]
            let group_type = c.u32("group type")? as i32;
            let stamp = c.u16("group stamp")?;
            let unknown1 = c.u16("group header")?;
            let (version, unknown2) = if oblivion {
                (0, 0)
            } else {
                (c.u16("group version")?, c.u16("group header")?)
            };
            let group_end = start + size;
            let header_len = if oblivion { OBLIVION_HEADER_LEN } else { HEADER_LEN };
            if size < header_len || group_end > end {
                return Err(Error::BadSize { offset: start, size });
            }
            let children = parse_nodes(c, group_end, oblivion)?;
            nodes.push(Node::Group(Group {
                header: GroupHeader {
                    label,
                    group_type,
                    stamp,
                    unknown1,
                    version,
                    unknown2,
                },
                children,
            }));
        } else {
            nodes.push(Node::Record(parse_record(c, sig, oblivion)?));
        }
    }
    Ok(nodes)
}

fn parse_subrecords(data: &[u8]) -> Result<Vec<Subrecord>> {
    let mut c = Cursor { bytes: data, pos: 0 };
    let mut out = Vec::new();
    let mut size_override = None;
    while !c.is_empty() {
        let sig = c.sig("subrecord signature")?;
        let size = c.u16("subrecord size")? as usize;
        if sig == XXXX && size == 4 {
            size_override = Some(c.u32("XXXX size")? as usize);
            continue;
        }
        let size = size_override.take().unwrap_or(size);
        out.push(Subrecord {
            sig,
            data: c.take(size, "subrecord data")?.to_vec(),
        });
    }
    Ok(out)
}

impl Record {
    /// Creates a record from subrecords.
    pub fn new(header: RecordHeader, subrecords: Vec<Subrecord>) -> Self {
        Self {
            header,
            raw: Vec::new(),
            modified: Some(subrecords),
        }
    }

    /// Whether the data is zlib-compressed.
    pub const fn is_compressed(&self) -> bool {
        self.header.flags & COMPRESSED_FLAG != 0
    }

    /// Whether the record was changed since it was parsed.
    pub const fn is_modified(&self) -> bool {
        self.modified.is_some()
    }

    /// The uncompressed data.
    ///
    /// # Errors
    /// When the compressed data is corrupt.
    pub fn data(&self) -> Result<std::borrow::Cow<'_, [u8]>> {
        if !self.is_compressed() {
            return Ok(std::borrow::Cow::Borrowed(&self.raw));
        }
        let form_id = self.header.form_id;
        let len = self.raw.get(..4).ok_or(Error::UnexpectedEof {
            offset: 0,
            what: "inflated size",
        })?;
        let len = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
        let mut out = Vec::with_capacity(len);
        flate2::read::ZlibDecoder::new(&self.raw[4..])
            .read_to_end(&mut out)
            .map_err(|source| Error::Decompress { form_id, source })?;
        Ok(std::borrow::Cow::Owned(out))
    }

    /// The subrecords.
    ///
    /// # Errors
    /// When the data is corrupt.
    pub fn subrecords(&self) -> Result<Vec<Subrecord>> {
        match &self.modified {
            Some(s) => Ok(s.clone()),
            None => parse_subrecords(&self.data()?),
        }
    }

    /// Replaces the subrecords. The record is re-serialized (and recompressed
    /// when compressed) on write.
    pub fn set_subrecords(&mut self, subrecords: Vec<Subrecord>) {
        self.modified = Some(subrecords);
    }

    fn write(&self, out: &mut Vec<u8>, oblivion: bool) -> Result<()> {
        let data: std::borrow::Cow<'_, [u8]> = match &self.modified {
            None => std::borrow::Cow::Borrowed(&self.raw),
            Some(subs) => {
                let mut plain = Vec::new();
                for s in subs {
                    if let Ok(n) = u16::try_from(s.data.len()) {
                        plain.extend_from_slice(&s.sig.0);
                        plain.extend_from_slice(&n.to_le_bytes());
                    } else {
                        let n = u32::try_from(s.data.len()).map_err(|_| Error::TooLarge("subrecord"))?;
                        plain.extend_from_slice(&XXXX.0);
                        plain.extend_from_slice(&4u16.to_le_bytes());
                        plain.extend_from_slice(&n.to_le_bytes());
                        plain.extend_from_slice(&s.sig.0);
                        plain.extend_from_slice(&0u16.to_le_bytes());
                    }
                    plain.extend_from_slice(&s.data);
                }
                if self.is_compressed() {
                    let n = u32::try_from(plain.len()).map_err(|_| Error::TooLarge("record"))?;
                    let mut packed = n.to_le_bytes().to_vec();
                    let mut enc = flate2::write::ZlibEncoder::new(&mut packed, flate2::Compression::default());
                    enc.write_all(&plain)?;
                    enc.finish()?;
                    std::borrow::Cow::Owned(packed)
                } else {
                    std::borrow::Cow::Owned(plain)
                }
            }
        };
        let h = &self.header;
        out.extend_from_slice(&h.sig.0);
        out.extend_from_slice(
            &u32::try_from(data.len())
                .map_err(|_| Error::TooLarge("record"))?
                .to_le_bytes(),
        );
        out.extend_from_slice(&h.flags.to_le_bytes());
        out.extend_from_slice(&h.form_id.to_le_bytes());
        out.extend_from_slice(&h.vc_info.to_le_bytes());
        if !oblivion {
            out.extend_from_slice(&h.version.to_le_bytes());
            out.extend_from_slice(&h.unknown.to_le_bytes());
        }
        out.extend_from_slice(&data);
        Ok(())
    }

    /// The text fields of this record.
    fn strings(&self, defs: &FieldDefs, enc: &Encoding, localized: bool) -> Result<Vec<PluginString>> {
        let rec = self.header.sig;
        let subs = self.subrecords()?;
        let edid = subs.iter().find(|s| s.sig == EDID).map(|s| s.zstring(enc).into_owned());
        let mut counts: HashMap<Sig, u16> = HashMap::new();
        let mut last_epft = None;
        let mut out = Vec::new();
        for s in &subs {
            if s.sig == EPFT {
                last_epft = s.data.first().copied();
            }
            let Some(def) = defs.get(rec, s.sig) else { continue };
            let ok = match def.proc {
                FieldProc::None => true,
                FieldProc::StringGameSetting => edid.as_deref().is_some_and(|e| e.starts_with('s')),
                FieldProc::PerkStringData => last_epft == Some(7),
            };
            if !ok {
                continue;
            }
            let index = counts.entry(s.sig).or_default();
            let (location, text, decoded) = if localized && s.data.len() == 4 {
                let id = u32::from_le_bytes([s.data[0], s.data[1], s.data[2], s.data[3]]);
                (StringLocation::Localized(id), String::new(), crate::Decoded::Ascii)
            } else {
                let (t, d) = s.zstring_checked(enc);
                (StringLocation::Inline, t.into_owned(), d)
            };
            out.push(PluginString {
                form_id: self.header.form_id,
                edid: edid.clone(),
                record: rec,
                field: s.sig,
                index: *index,
                list: def.list,
                location,
                text,
                not_null: def.not_null,
                decoded,
            });
            *index += 1;
        }
        Ok(out)
    }

    /// Rewrites the inline text fields of this record listed in `edits`
    /// (keyed by `(field, index)`). Returns whether anything changed.
    fn apply(&mut self, defs: &FieldDefs, enc: &Encoding, edits: &HashMap<(Sig, u16), &str>) -> Result<bool> {
        let rec = self.header.sig;
        let mut subs = self.subrecords()?;
        let mut counts: HashMap<Sig, u16> = HashMap::new();
        let mut changed = false;
        let gmst_ok = subs
            .iter()
            .find(|s| s.sig == EDID)
            .is_some_and(|s| s.data.first() == Some(&b's'));
        let mut last_epft = None;
        for s in &mut subs {
            if s.sig == EPFT {
                last_epft = s.data.first().copied();
            }
            let Some(def) = defs.get(rec, s.sig) else { continue };
            let ok = match def.proc {
                FieldProc::None => true,
                FieldProc::StringGameSetting => gmst_ok,
                FieldProc::PerkStringData => last_epft == Some(7),
            };
            if !ok {
                continue;
            }
            let index = counts.entry(s.sig).or_default();
            if let Some(text) = edits.get(&(s.sig, *index)) {
                let text = if text.is_empty() && def.not_null { " " } else { text };
                let mut data = enc.encode(text).into_owned();
                data.push(0);
                if data != s.data {
                    s.data = data;
                    changed = true;
                }
            }
            *index += 1;
        }
        if changed {
            self.set_subrecords(subs);
        }
        Ok(changed)
    }
}

/// Translations of the fields of one record, by `(field, index)`.
type FieldEdits<'a> = HashMap<(Sig, u16), &'a str>;

fn collect<'a>(nodes: &'a [Node], out: &mut Vec<&'a Record>) {
    for n in nodes {
        match n {
            Node::Record(r) => out.push(r),
            Node::Group(g) => collect(&g.children, out),
        }
    }
}

fn collect_mut<'a>(nodes: &'a mut [Node], out: &mut Vec<&'a mut Record>) {
    for n in nodes {
        match n {
            Node::Record(r) => out.push(r),
            Node::Group(g) => collect_mut(&mut g.children, out),
        }
    }
}

fn write_nodes(nodes: &[Node], out: &mut Vec<u8>, oblivion: bool) -> Result<()> {
    for n in nodes {
        match n {
            Node::Record(r) => r.write(out, oblivion)?,
            Node::Group(g) => {
                let start = out.len();
                out.extend_from_slice(&GRUP.0);
                out.extend_from_slice(&[0; 4]);
                out.extend_from_slice(&g.header.label);
                out.extend_from_slice(&g.header.group_type.to_le_bytes());
                out.extend_from_slice(&g.header.stamp.to_le_bytes());
                out.extend_from_slice(&g.header.unknown1.to_le_bytes());
                if !oblivion {
                    out.extend_from_slice(&g.header.version.to_le_bytes());
                    out.extend_from_slice(&g.header.unknown2.to_le_bytes());
                }
                write_nodes(&g.children, out, oblivion)?;
                let size = u32::try_from(out.len() - start).map_err(|_| Error::TooLarge("group"))?;
                out[start + 4..start + 8].copy_from_slice(&size.to_le_bytes());
            }
        }
    }
    Ok(())
}

impl Plugin {
    /// Parses a plugin.
    ///
    /// # Errors
    /// When the data is not a 24-byte-header plugin or is truncated.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut c = Cursor { bytes, pos: 0 };
        let sig = c.sig("TES4")?;
        if sig != TES4 {
            return Err(Error::NotAPlugin(sig.to_string()));
        }
        let oblivion = Self::is_oblivion(bytes);
        let header = parse_record(&mut c, sig, oblivion)?;
        let nodes = parse_nodes(&mut c, bytes.len(), oblivion)?;
        Ok(Self {
            header,
            oblivion,
            nodes,
        })
    }

    /// Whether `bytes` are an Oblivion plugin: its `HEDR` comes right after
    /// a 20-byte header.
    pub fn is_oblivion(bytes: &[u8]) -> bool {
        bytes.starts_with(b"TES4") && bytes.get(OBLIVION_HEADER_LEN..OBLIVION_HEADER_LEN + 4) == Some(b"HEDR")
    }

    /// The text fields of the plugin's game.
    pub const fn field_defs(&self) -> FieldDefs {
        if self.oblivion {
            FieldDefs::oblivion()
        } else {
            FieldDefs::skyrim()
        }
    }

    /// Serializes the plugin.
    ///
    /// # Errors
    /// When a record cannot be compressed or a size overflows.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.header.write(&mut out, self.oblivion)?;
        write_nodes(&self.nodes, &mut out, self.oblivion)?;
        Ok(out)
    }

    /// Whether text fields hold string table ids.
    pub const fn is_localized(&self) -> bool {
        self.header.header.flags & LOCALIZED_FLAG != 0
    }

    /// The master files (`MAST` subrecords of the header).
    pub fn masters(&self) -> Vec<String> {
        self.header
            .subrecords()
            .unwrap_or_default()
            .iter()
            .filter(|s| s.sig == Sig::new("MAST"))
            .map(|s| s.zstring(&Encoding::UTF8).into_owned())
            .collect()
    }

    /// All records, depth first.
    pub fn records(&self) -> Vec<&Record> {
        let mut out = Vec::new();
        collect(&self.nodes, &mut out);
        out
    }

    /// The translatable texts, in file order. Records are decompressed and scanned in parallel.
    /// Records that fail to parse are skipped.
    pub fn extract_strings(&self, defs: &FieldDefs, enc: Encoding) -> Vec<PluginString> {
        let localized = self.is_localized();
        self.records()
            .par_iter()
            .map(|r| r.strings(defs, &enc, localized).unwrap_or_default())
            .collect::<Vec<_>>()
            .into_iter()
            .flatten()
            .collect()
    }

    /// Fills the text of localized strings from string tables (indexed by [`StringList`]).
    pub fn resolve_localized(strings: &mut [PluginString], tables: &[Option<crate::StringsFile>; 3]) {
        let maps: Vec<HashMap<u32, &str>> = tables
            .iter()
            .map(|t| {
                t.as_ref()
                    .map(|t| t.entries.iter().map(|(id, s)| (*id, s.as_str())).collect())
                    .unwrap_or_default()
            })
            .collect();
        for s in strings {
            if let StringLocation::Localized(id) = s.location {
                // A field may live in another table than its definition says: try all.
                let primary = s.list as usize;
                let found = maps[primary].get(&id).or_else(|| maps.iter().find_map(|m| m.get(&id)));
                if let Some(t) = found {
                    s.text = (*t).to_owned();
                }
            }
        }
    }

    /// Writes translated inline texts into the records. `edits` is keyed by
    /// [`PluginString::key`]. Returns the number of records changed.
    ///
    /// # Errors
    /// When a record to change cannot be parsed.
    pub fn apply_strings(
        &mut self,
        defs: &FieldDefs,
        enc: Encoding,
        edits: &HashMap<(u32, Sig, Sig, u16), String>,
    ) -> Result<usize> {
        let mut per_record: HashMap<(u32, Sig), FieldEdits<'_>> = HashMap::new();
        for ((form_id, rec, field, index), text) in edits {
            per_record
                .entry((*form_id, *rec))
                .or_default()
                .insert((*field, *index), text);
        }
        let mut records = Vec::new();
        collect_mut(&mut self.nodes, &mut records);
        let results: Vec<Result<bool>> = records
            .into_par_iter()
            .filter_map(|r| {
                let e = per_record.get(&(r.header.form_id, r.header.sig))?;
                Some(r.apply(defs, &enc, e))
            })
            .collect();
        let mut n = 0;
        for r in results {
            n += usize::from(r?);
        }
        Ok(n)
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

    fn header(sig: &str, flags: u32, form_id: u32) -> RecordHeader {
        RecordHeader {
            sig: Sig::new(sig),
            flags,
            form_id,
            vc_info: 0,
            version: 44,
            unknown: 0,
        }
    }

    fn sample(localized: bool, compressed: bool) -> Vec<u8> {
        let tes4 = Record::new(
            header("TES4", if localized { LOCALIZED_FLAG } else { 0 }, 0),
            vec![sub("HEDR", &[0; 12])],
        );
        let book = Record::new(
            header("BOOK", if compressed { COMPRESSED_FLAG } else { 0 }, 0x800),
            vec![
                sub("EDID", b"MyBook\0"),
                sub("FULL", if localized { &[1, 0, 0, 0] } else { b"The Book\0" }),
                sub("DESC", if localized { &[2, 0, 0, 0] } else { b"Long text\0" }),
            ],
        );
        let gmst = Record::new(
            header("GMST", 0, 0x801),
            vec![sub("EDID", b"sHello\0"), sub("DATA", b"Hello\0")],
        );
        let gmst_int = Record::new(
            header("GMST", 0, 0x802),
            vec![sub("EDID", b"iCount\0"), sub("DATA", &[1, 0, 0, 0])],
        );
        let group = |label: &str, rec| {
            Node::Group(Group {
                header: GroupHeader {
                    label: Sig::new(label).0,
                    group_type: 0,
                    stamp: 0,
                    unknown1: 0,
                    version: 0,
                    unknown2: 0,
                },
                children: rec,
            })
        };
        let p = Plugin {
            header: tes4,
            oblivion: false,
            nodes: vec![
                group("BOOK", vec![Node::Record(book)]),
                group("GMST", vec![Node::Record(gmst), Node::Record(gmst_int)]),
            ],
        };
        p.to_bytes().unwrap()
    }

    #[test]
    fn round_trip_is_lossless() {
        for compressed in [false, true] {
            let bytes = sample(false, compressed);
            let p = Plugin::parse(&bytes).unwrap();
            assert_eq!(p.to_bytes().unwrap(), bytes);
        }
    }

    #[test]
    fn extract_and_apply() {
        for compressed in [false, true] {
            let bytes = sample(false, compressed);
            let mut p = Plugin::parse(&bytes).unwrap();
            let defs = FieldDefs::skyrim();
            let s = p.extract_strings(&defs, Encoding::UTF8);
            let texts: Vec<_> = s.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, ["The Book", "Long text", "Hello"]);
            assert_eq!(s[1].list, StringList::DlStrings);

            let mut edits = HashMap::new();
            edits.insert(s[0].key(), "本".to_owned());
            edits.insert(s[2].key(), "こんにちは".to_owned());
            assert_eq!(p.apply_strings(&defs, Encoding::UTF8, &edits).unwrap(), 2);
            let p2 = Plugin::parse(&p.to_bytes().unwrap()).unwrap();
            let texts: Vec<_> = p2
                .extract_strings(&defs, Encoding::UTF8)
                .into_iter()
                .map(|s| s.text)
                .collect();
            assert_eq!(texts, ["本", "Long text", "こんにちは"]);
        }
    }

    #[test]
    fn localized_strings_resolve_from_tables() {
        let p = Plugin::parse(&sample(true, false)).unwrap();
        assert!(p.is_localized());
        let mut s = p.extract_strings(&FieldDefs::skyrim(), Encoding::UTF8);
        let tables = [
            Some(crate::StringsFile {
                list: StringList::Strings,
                entries: vec![(1, "Name".into())],
            }),
            Some(crate::StringsFile {
                list: StringList::DlStrings,
                entries: vec![(2, "Desc".into())],
            }),
            None,
        ];
        Plugin::resolve_localized(&mut s, &tables);
        assert_eq!(s[0].location, StringLocation::Localized(1));
        assert_eq!(s[0].text, "Name");
        assert_eq!(s[1].text, "Desc");
    }

    /// An Oblivion plugin: 20-byte headers, a book whose text is `DESC`.
    fn oblivion_sample() -> Vec<u8> {
        let mut b = Vec::new();
        let sub = |b: &mut Vec<u8>, sig: &[u8; 4], d: &[u8]| {
            b.extend(sig);
            b.extend(u16::try_from(d.len()).unwrap().to_le_bytes());
            b.extend(d);
        };
        let mut hedr = Vec::new();
        sub(&mut hedr, b"HEDR", &[0; 12]);
        b.extend(b"TES4");
        b.extend(u32::try_from(hedr.len()).unwrap().to_le_bytes());
        b.extend([0; 12]);
        b.extend(&hedr);
        let mut book = Vec::new();
        sub(&mut book, b"EDID", b"Book1 ");
        sub(&mut book, b"FULL", b"The Book ");
        sub(&mut book, b"DESC", b"Long text ");
        let grup_len = 20 + 20 + book.len();
        b.extend(b"GRUP");
        b.extend(u32::try_from(grup_len).unwrap().to_le_bytes());
        b.extend(b"BOOK");
        b.extend([0; 8]);
        b.extend(b"BOOK");
        b.extend(u32::try_from(book.len()).unwrap().to_le_bytes());
        b.extend(0u32.to_le_bytes());
        b.extend(0x0100_0ABCu32.to_le_bytes());
        b.extend(0u32.to_le_bytes());
        b.extend(&book);
        b
    }

    #[test]
    fn oblivion_round_trip_and_translate() {
        let bytes = oblivion_sample();
        assert!(Plugin::is_oblivion(&bytes));
        let mut p = Plugin::parse(&bytes).unwrap();
        assert!(p.oblivion);
        assert_eq!(p.to_bytes().unwrap(), bytes);
        let defs = p.field_defs();
        let s = p.extract_strings(&defs, Encoding::UTF8);
        let got: Vec<_> = s.iter().map(|s| (s.field.to_string(), s.text.as_str())).collect();
        assert_eq!(got, [("FULL".into(), "The Book"), ("DESC".into(), "Long text")]);
        let edits = [(s[1].key(), "長い本文".to_owned())].into_iter().collect();
        p.apply_strings(&defs, Encoding::UTF8, &edits).unwrap();
        let back = Plugin::parse(&p.to_bytes().unwrap()).unwrap();
        let s = back.extract_strings(&defs, Encoding::UTF8);
        assert_eq!(s[1].text, "長い本文");
    }
}
