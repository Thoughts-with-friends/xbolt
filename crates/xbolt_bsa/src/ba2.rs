//! General BA2 archives (`GNRL`) of Fallout 4, Fallout 76 and Starfield.
//! Texture archives (`DX10`) open with no files: they hold no text.
//!
//! ```text
//! header      magic "BTDX", version u32, type [4] ("GNRL" | "DX10"), file count u32,
//!             name table offset u64, [v2, v3: unknown u64], [v3: compression u32 (3: LZ4)]
//! records     per file (36 bytes): name hash u32, extension [4], directory hash u32,
//!             flags u32, offset u64, packed size u32 (0: stored), size u32, 0xBAADF00D
//! name table  per file: length u16, path
//! ```

use std::{
    collections::HashMap,
    io::Read as _,
    path::{Path, PathBuf},
};

use crate::{Error, Result, normalize};

pub(crate) const MAGIC: &[u8; 4] = b"BTDX";

const RECORD_SIZE: usize = 36;

#[derive(Debug, Clone, Copy)]
struct Entry {
    offset: u64,
    packed: u32,
    size: u32,
}

/// An opened BA2 archive.
#[derive(Debug)]
pub struct Ba2 {
    path: PathBuf,
    /// Starfield's v3 compresses with LZ4 blocks instead of zlib.
    lz4: bool,
    /// Normalized path → entry.
    entries: HashMap<String, Entry>,
}

impl Ba2 {
    /// Reads the index of a BA2 archive.
    ///
    /// # Errors
    /// If the file cannot be read or is not a BA2 archive.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        use std::io::{Seek as _, SeekFrom};
        let path = path.as_ref().to_path_buf();
        let mut file = std::io::BufReader::new(std::fs::File::open(&path).map_err(Error::io(&path))?);

        let mut header = [0u8; 24];
        file.read_exact(&mut header).map_err(Error::io(&path))?;
        if &header[..4] != MAGIC {
            return Err(Error::invalid(&path, "not a BA2 archive"));
        }
        let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let version = u32_at(&header, 4);
        let kind = &header[8..12];
        let count = u32_at(&header, 12) as usize;
        let names_at = u64::from_le_bytes(header[16..24].try_into().unwrap_or_default());
        let mut lz4 = false;
        if matches!(version, 2 | 3) {
            let mut extra = [0u8; 8];
            file.read_exact(&mut extra).map_err(Error::io(&path))?;
        }
        if version == 3 {
            let mut method = [0u8; 4];
            file.read_exact(&mut method).map_err(Error::io(&path))?;
            lz4 = u32::from_le_bytes(method) == 3;
        }
        if kind != b"GNRL" {
            return Ok(Self {
                path,
                lz4,
                entries: HashMap::new(),
            });
        }

        let mut records = vec![0u8; count * RECORD_SIZE];
        file.read_exact(&mut records).map_err(Error::io(&path))?;
        file.seek(SeekFrom::Start(names_at)).map_err(Error::io(&path))?;
        let mut entries = HashMap::with_capacity(count);
        for r in records.as_chunks::<RECORD_SIZE>().0 {
            let mut len = [0u8; 2];
            file.read_exact(&mut len).map_err(Error::io(&path))?;
            let mut name = vec![0u8; u16::from_le_bytes(len) as usize];
            file.read_exact(&mut name).map_err(Error::io(&path))?;
            let entry = Entry {
                offset: u64::from_le_bytes(r[16..24].try_into().unwrap_or_default()),
                packed: u32_at(r, 24),
                size: u32_at(r, 28),
            };
            entries.insert(normalize(&String::from_utf8_lossy(&name)), entry);
        }
        Ok(Self { path, lz4, entries })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Normalized paths of every file (`lowercase`, `/` separated).
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// Every file: its normalized path and stored size.
    pub fn files(&self) -> impl Iterator<Item = (&str, u64)> {
        self.entries.iter().map(|(p, e)| (p.as_str(), u64::from(e.size)))
    }

    pub fn contains(&self, path: &str) -> bool {
        self.entries.contains_key(&normalize(path))
    }

    /// Reads and decompresses one file, or `Ok(None)` if it is not in the archive.
    ///
    /// # Errors
    /// If reading or decompression fails.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let name = normalize(path);
        let Some(e) = self.entries.get(&name).copied() else {
            return Ok(None);
        };
        if e.packed == 0 {
            return crate::read_at(&self.path, e.offset, e.size as usize).map(Some);
        }
        let data = crate::read_at(&self.path, e.offset, e.packed as usize)?;
        let decompress_error = |message: String| Error::Decompress {
            path: self.path.clone(),
            name: name.clone(),
            message,
        };
        let bytes = if self.lz4 {
            lz4_flex::block::decompress(&data, e.size as usize).map_err(|err| decompress_error(err.to_string()))?
        } else {
            crate::inflate(&data, e.size as usize).map_err(|err| decompress_error(err.to_string()))?
        };
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A v1 GNRL archive with a stored and a zlib-compressed file.
    fn archive() -> Vec<u8> {
        use std::io::Write as _;
        let stored = b"hello";
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(b"compressed text").unwrap();
        let packed = z.finish().unwrap();

        let names = ["Strings\\A_en.STRINGS", "strings/b_en.strings"];
        let data_at = 24 + 2 * RECORD_SIZE as u64;
        let names_at = data_at + stored.len() as u64 + packed.len() as u64;
        let mut out = Vec::new();
        out.extend_from_slice(b"BTDX");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(b"GNRL");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&names_at.to_le_bytes());
        let record = |out: &mut Vec<u8>, offset: u64, packed: u32, size: u32| {
            // Name hash, extension, directory hash, flags: unused by the reader.
            out.extend_from_slice(&[0; 16]);
            out.extend_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&packed.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&0xBAAD_F00Du32.to_le_bytes());
        };
        record(&mut out, data_at, 0, 5);
        record(&mut out, data_at + 5, packed.len() as u32, 15);
        out.extend_from_slice(stored);
        out.extend_from_slice(&packed);
        for n in names {
            out.extend_from_slice(&(n.len() as u16).to_le_bytes());
            out.extend_from_slice(n.as_bytes());
        }
        out
    }

    #[test]
    fn reads_gnrl() {
        let path = std::env::temp_dir().join(format!("xbolt_bsa_{}.ba2", std::process::id()));
        std::fs::write(&path, archive()).unwrap();
        let a = crate::Archive::open(&path).unwrap();
        assert!(a.contains("STRINGS/a_en.strings"));
        assert_eq!(a.read("strings/a_en.strings").unwrap().unwrap(), b"hello");
        assert_eq!(a.read("strings/b_en.strings").unwrap().unwrap(), b"compressed text");
        assert!(a.read("strings/c_en.strings").unwrap().is_none());
        std::fs::remove_file(path).ok();
    }
}
