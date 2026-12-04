//! Localized string tables: `<Plugin>_<language>.STRINGS`, `.DLSTRINGS`, `.ILSTRINGS`.
//!
//! Layout (little-endian):
//! ```text
//! count: u32, data_size: u32
//! count × (id: u32, offset: u32)      offset is relative to the data block
//! data: STRINGS   → NUL-terminated text
//!       DL/IL     → length: u32 (NUL included), text, NUL
//! ```

use std::path::{Path, PathBuf};

use crate::{Encoding, Error, Result};

/// Which of the three string tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[repr(u8)]
pub enum StringList {
    /// Names and short texts.
    #[default]
    Strings = 0,
    /// Descriptions and book texts.
    DlStrings = 1,
    /// Dialogue lines.
    IlStrings = 2,
}

impl StringList {
    /// All lists, in index order.
    pub const ALL: [Self; 3] = [Self::Strings, Self::DlStrings, Self::IlStrings];

    /// The file extension, upper case as the game ships it.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Strings => "STRINGS",
            Self::DlStrings => "DLSTRINGS",
            Self::IlStrings => "ILSTRINGS",
        }
    }

    /// The list of a file extension (case-insensitive).
    pub fn from_extension(ext: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.extension().eq_ignore_ascii_case(ext))
    }

    /// From the index xTranslator uses (0, 1, 2).
    pub const fn from_index(i: u8) -> Option<Self> {
        match i {
            0 => Some(Self::Strings),
            1 => Some(Self::DlStrings),
            2 => Some(Self::IlStrings),
            _ => None,
        }
    }

    /// Whether entries are length-prefixed.
    const fn has_length(self) -> bool {
        !matches!(self, Self::Strings)
    }

    /// The path of this table for `plugin` (e.g. `Data/MyMod.esp`) in `language`:
    /// `Data/Strings/MyMod_english.STRINGS`.
    pub fn path_for(self, plugin: &Path, language: &str) -> PathBuf {
        let stem = plugin
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = plugin.parent().unwrap_or(Path::new("")).join("Strings");
        dir.join(format!("{stem}_{language}.{}", self.extension()))
    }
}

/// One string table, in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StringsFile {
    pub list: StringList,
    /// `(id, text)` pairs.
    pub entries: Vec<(u32, String)>,
}

fn u32_at(b: &[u8], pos: usize, what: &'static str) -> Result<u32> {
    b.get(pos..pos + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or(Error::UnexpectedEof { offset: pos, what })
}

impl StringsFile {
    /// Parses a table.
    ///
    /// # Errors
    /// When the data is truncated or an offset is out of range.
    pub fn parse(bytes: &[u8], list: StringList, enc: Encoding) -> Result<Self> {
        let count = u32_at(bytes, 0, "string count")? as usize;
        let data_size = u32_at(bytes, 4, "data size")? as usize;
        let dir_end = 8 + count * 8;
        let data = bytes
            .get(dir_end..dir_end + data_size)
            .or_else(|| bytes.get(dir_end..))
            .ok_or(Error::UnexpectedEof {
                offset: dir_end,
                what: "string data",
            })?;
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let id = u32_at(bytes, 8 + i * 8, "string id")?;
            let offset = u32_at(bytes, 12 + i * 8, "string offset")? as usize;
            let start = if list.has_length() { offset + 4 } else { offset };
            let rest = data
                .get(start..)
                .ok_or_else(|| Error::InvalidStrings(format!("offset {offset} of id {id}")))?;
            let len = if list.has_length() {
                let n = u32_at(data, offset, "string length")? as usize;
                n.saturating_sub(1).min(rest.len())
            } else {
                rest.iter().position(|&b| b == 0).unwrap_or(rest.len())
            };
            entries.push((id, enc.decode(&rest[..len]).into_owned()));
        }
        Ok(Self { list, entries })
    }

    /// Reads a table, taking the list from the file extension.
    ///
    /// # Errors
    /// On I/O failure, an unknown extension or malformed data.
    pub fn read(path: &Path, enc: Encoding) -> Result<Self> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let list = StringList::from_extension(ext)
            .ok_or_else(|| Error::InvalidStrings(format!("unknown extension `{ext}`")))?;
        Self::parse(&std::fs::read(path)?, list, enc)
    }

    /// Serializes the table. Identical texts share their data.
    ///
    /// # Errors
    /// When the table exceeds 4 GiB.
    pub fn to_bytes(&self, enc: Encoding) -> Result<Vec<u8>> {
        let mut dir = Vec::with_capacity(self.entries.len() * 8);
        let mut data = Vec::new();
        let mut seen = std::collections::HashMap::<&str, u32>::new();
        for (id, text) in &self.entries {
            let offset = match seen.get(text.as_str()) {
                Some(&o) => o,
                None => {
                    let o = u32::try_from(data.len()).map_err(|_| Error::TooLarge("string table"))?;
                    let bytes = enc.encode(text);
                    if self.list.has_length() {
                        let n = u32::try_from(bytes.len() + 1).map_err(|_| Error::TooLarge("string"))?;
                        data.extend_from_slice(&n.to_le_bytes());
                    }
                    data.extend_from_slice(&bytes);
                    data.push(0);
                    seen.insert(text, o);
                    o
                }
            };
            dir.extend_from_slice(&id.to_le_bytes());
            dir.extend_from_slice(&offset.to_le_bytes());
        }
        let count = u32::try_from(self.entries.len()).map_err(|_| Error::TooLarge("string count"))?;
        let size = u32::try_from(data.len()).map_err(|_| Error::TooLarge("string table"))?;
        let mut out = Vec::with_capacity(8 + dir.len() + data.len());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&dir);
        out.extend_from_slice(&data);
        Ok(out)
    }

    /// Looks up a string by id.
    pub fn get(&self, id: u32) -> Option<&str> {
        self.entries.iter().find(|(i, _)| *i == id).map(|(_, s)| s.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_all_lists() {
        for list in StringList::ALL {
            let f = StringsFile {
                list,
                entries: vec![(1, "Iron Sword".into()), (2, "鉄の剣".into()), (3, "Iron Sword".into())],
            };
            let bytes = f.to_bytes(Encoding::UTF8).unwrap();
            assert_eq!(StringsFile::parse(&bytes, list, Encoding::UTF8).unwrap(), f);
        }
    }

    #[test]
    fn path_for() {
        let p = StringList::DlStrings.path_for(Path::new("Data/My Mod.esp"), "japanese");
        assert_eq!(p, Path::new("Data/Strings/My Mod_japanese.DLSTRINGS"));
    }
}
