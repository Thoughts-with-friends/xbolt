//! Writing archives: Skyrim LE (`.bsa` v104, zlib), Skyrim SE (`.bsa` v105,
//! LZ4 frames) and Fallout 4/76 general `.ba2` (v1 `GNRL`, zlib).
//!
//! The layouts are those [`crate::bsa`] and [`crate::ba2`] read. Games find
//! files by hash, so names are hashed as they do:
//!
//! - BSA: the hash of `tes4`-era archives (last two characters, length and
//!   first character of the stem, then a multiplicative hash of the middle
//!   and of the extension), folders and files sorted by it.
//! - BA2: CRC-32 (reflected, initial value 0, no final XOR) of the lowercase
//!   stem and of the directory, `\` separated.
//!
//! Sound files (`.wav`, `.xwm`, `.fuz`) are stored uncompressed: the games
//! stream them from the archive.

use std::{
    collections::BTreeMap,
    io::Write as _,
    path::{Path, PathBuf},
};

use crate::{Error, Result};

/// The kind of archive to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// Skyrim LE: BSA v104, zlib.
    SkyrimLe,
    /// Skyrim SE/AE: BSA v105, LZ4 frames.
    #[default]
    SkyrimSe,
    /// Fallout 4 / Fallout 76: BA2 v1 general archive, zlib.
    Fallout4,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::SkyrimLe, Self::SkyrimSe, Self::Fallout4];

    /// For display.
    pub const fn label(self) -> &'static str {
        match self {
            Self::SkyrimLe => "Skyrim LE (BSA v104)",
            Self::SkyrimSe => "Skyrim SE/AE (BSA v105)",
            Self::Fallout4 => "Fallout 4/76 (BA2 GNRL)",
        }
    }

    /// The file extension, without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::SkyrimLe | Self::SkyrimSe => "bsa",
            Self::Fallout4 => "ba2",
        }
    }
}

/// A file to put in an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackFile {
    /// Its path in the archive (`meshes/foo/bar.nif`; `\` or `/`).
    pub name: String,
    /// Where its bytes are read from.
    pub source: PathBuf,
}

/// Every file under `dir`, named by their path relative to it.
///
/// # Errors
/// If the folder cannot be listed.
pub fn files_under(dir: &Path) -> Result<Vec<PackFile>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(Error::io(&d))? {
            let e = e.map_err(Error::io(&d))?;
            let path = e.path();
            if e.file_type().map_err(Error::io(&path))?.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(dir) {
                out.push(PackFile {
                    name: rel.to_string_lossy().replace('\\', "/"),
                    source: path,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Writes `files` into a new archive at `out`. `progress` is called with
/// the number of files done.
///
/// # Errors
/// If a file cannot be read, the archive cannot be written, or it would be
/// too large for its format (BSA offsets are 32-bit).
pub fn pack(
    files: &[PackFile],
    out: &Path,
    format: Format,
    compress: bool,
    progress: &(dyn Fn(usize) + Sync),
) -> Result<()> {
    let bytes = match format {
        Format::SkyrimLe => bsa_bytes(files, out, 104, compress, progress)?,
        Format::SkyrimSe => bsa_bytes(files, out, 105, compress, progress)?,
        Format::Fallout4 => ba2_bytes(files, out, compress, progress)?,
    };
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(Error::io(d))?;
    }
    std::fs::write(out, bytes).map_err(Error::io(out))
}

/// Whether a file is a sound the games stream: never compressed.
fn is_sound(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".wav", ".xwm", ".fuz"].iter().any(|e| n.ends_with(e))
}

/// `name` lowercase with `\` separators, without a leading separator.
fn archive_name(name: &str) -> String {
    name.replace('/', "\\").trim_start_matches('\\').to_lowercase()
}

fn read(f: &PackFile) -> Result<Vec<u8>> {
    std::fs::read(&f.source).map_err(Error::io(&f.source))
}

fn zlib(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(data)?;
    z.finish()
}

/// The hash of a file (`is_file`: its extension is hashed apart) or
/// folder name of BSA archives; `name` lowercase with `\` separators.
pub fn bsa_hash(name: &str, is_file: bool) -> u64 {
    let b = name.as_bytes();
    let (stem, ext) = match name.rfind('.') {
        Some(i) if is_file => (&b[..i], &b[i..]),
        _ => (b, &[][..]),
    };
    let len = stem.len();
    let mut hash = 0u64;
    if let Some(&last) = stem.last() {
        hash |= u64::from(last);
    }
    if len > 2 {
        hash |= u64::from(stem[len - 2]) << 8;
    }
    hash |= (len as u64) << 16;
    if let Some(&first) = stem.first() {
        hash |= u64::from(first) << 24;
    }
    hash |= match ext {
        b".kf" => 0x80,
        b".nif" => 0x8000,
        b".dds" => 0x8080,
        b".wav" => 0x8000_0000,
        _ => 0,
    };
    let sub = |bytes: &[u8]| {
        bytes
            .iter()
            .fold(0u32, |h, &c| h.wrapping_mul(0x1003F).wrapping_add(u32::from(c)))
    };
    let middle = if len > 3 { &stem[1..len - 2] } else { &[][..] };
    hash | (u64::from(sub(middle).wrapping_add(sub(ext))) << 32)
}

/// The content flags of a BSA: which top folders it holds.
fn content_flags(folders: &[String]) -> u16 {
    let mut flags = 0;
    for f in folders {
        let top = f.split('\\').next().unwrap_or_default();
        flags |= match top {
            "meshes" => 0x1,
            "textures" => 0x2,
            "interface" => 0x4,
            "sound" if f.starts_with("sound\\voice") => 0x10,
            "sound" => 0x8,
            "shadersfx" => 0x20,
            "trees" => 0x40,
            "fonts" => 0x80,
            _ => 0x100,
        };
    }
    flags
}

/// A BSA archive (`version` 104 or 105).
fn bsa_bytes(
    files: &[PackFile],
    out: &Path,
    version: u32,
    compress: bool,
    progress: &(dyn Fn(usize) + Sync),
) -> Result<Vec<u8>> {
    // folder hash → (folder, file hash → (file name, source)).
    type Folder<'a> = (String, BTreeMap<u64, (String, &'a PackFile)>);
    let mut folders: BTreeMap<u64, Folder<'_>> = BTreeMap::new();
    for f in files {
        let name = archive_name(&f.name);
        let (dir, file) = name.rsplit_once('\\').unwrap_or(("", &name));
        let folder = folders
            .entry(bsa_hash(dir, false))
            .or_insert_with(|| (dir.to_owned(), BTreeMap::new()));
        if folder.1.insert(bsa_hash(file, true), (file.to_owned(), f)).is_some() {
            return Err(Error::invalid(out, format!("two files have the hash of '{name}'")));
        }
    }

    let record_size: usize = if version == 105 { 24 } else { 16 };
    let folder_names: usize = folders.values().map(|(n, _)| n.len() + 1).sum();
    let file_names: usize = folders
        .values()
        .flat_map(|(_, fs)| fs.values())
        .map(|(n, _)| n.len() + 1)
        .sum();
    let blocks: usize = folders.values().map(|(n, fs)| 1 + n.len() + 1 + fs.len() * 16).sum();
    let data_start = 36 + folders.len() * record_size + blocks + file_names;

    let too_large = || Error::invalid(out, "the archive would be larger than 4 GiB");
    let u32_of = |n: usize| u32::try_from(n).map_err(|_| too_large());
    let mut head = Vec::with_capacity(data_start);
    head.extend_from_slice(crate::bsa::MAGIC);
    head.extend_from_slice(&version.to_le_bytes());
    head.extend_from_slice(&36u32.to_le_bytes());
    let archive_flags: u32 = 0x1 | 0x2 | if compress { 0x4 } else { 0 };
    head.extend_from_slice(&archive_flags.to_le_bytes());
    head.extend_from_slice(&u32_of(folders.len())?.to_le_bytes());
    head.extend_from_slice(&u32_of(files.len())?.to_le_bytes());
    head.extend_from_slice(&u32_of(folder_names)?.to_le_bytes());
    head.extend_from_slice(&u32_of(file_names)?.to_le_bytes());
    let names: Vec<String> = folders.values().map(|(n, _)| n.clone()).collect();
    head.extend_from_slice(&u32::from(content_flags(&names)).to_le_bytes());

    // Folder records: the offset is of the folder's file record block, plus
    // the length of the file names (as the games expect it).
    let mut block_at = 36 + folders.len() * record_size;
    for (hash, (name, fs)) in &folders {
        head.extend_from_slice(&hash.to_le_bytes());
        head.extend_from_slice(&u32_of(fs.len())?.to_le_bytes());
        let offset = block_at + file_names;
        if version == 105 {
            head.extend_from_slice(&0u32.to_le_bytes());
            head.extend_from_slice(&(offset as u64).to_le_bytes());
        } else {
            head.extend_from_slice(&u32_of(offset)?.to_le_bytes());
        }
        block_at += 1 + name.len() + 1 + fs.len() * 16;
    }

    // File data, in record order.
    let mut data = Vec::new();
    let mut records = Vec::new();
    let mut done = 0;
    for (_, fs) in folders.values() {
        for (hash, (name, f)) in fs {
            let raw = read(f)?;
            let packed = compress && !is_sound(name);
            let blob = if packed {
                let original = u32_of(raw.len())?;
                let body = if version == 105 {
                    let mut enc = lz4_flex::frame::FrameEncoder::new(Vec::new());
                    enc.write_all(&raw).map_err(Error::io(&f.source))?;
                    enc.finish().map_err(|e| Error::invalid(&f.source, e.to_string()))?
                } else {
                    zlib(&raw).map_err(Error::io(&f.source))?
                };
                let mut b = original.to_le_bytes().to_vec();
                b.extend_from_slice(&body);
                b
            } else {
                raw
            };
            let mut size = u32_of(blob.len())?;
            if size > 0x3fff_ffff {
                return Err(too_large());
            }
            if packed != compress {
                size |= 0x4000_0000;
            }
            records.push((*hash, size, u32_of(data_start + data.len())?));
            data.extend_from_slice(&blob);
            done += 1;
            progress(done);
        }
    }
    u32_of(data_start + data.len())?;

    // File record blocks.
    let mut records = records.into_iter();
    for (name, fs) in folders.values() {
        head.push(
            u8::try_from(name.len() + 1).map_err(|_| Error::invalid(out, format!("folder name too long: {name}")))?,
        );
        head.extend_from_slice(name.as_bytes());
        head.push(0);
        for (hash, size, offset) in records.by_ref().take(fs.len()) {
            head.extend_from_slice(&hash.to_le_bytes());
            head.extend_from_slice(&size.to_le_bytes());
            head.extend_from_slice(&offset.to_le_bytes());
        }
    }
    // File names.
    for (_, fs) in folders.values() {
        for (name, _) in fs.values() {
            head.extend_from_slice(name.as_bytes());
            head.push(0);
        }
    }
    debug_assert_eq!(head.len(), data_start);
    head.extend_from_slice(&data);
    Ok(head)
}

/// CRC-32 as BA2 archives hash names: reflected, initial value 0, no final XOR.
pub fn ba2_hash(name: &str) -> u32 {
    let mut crc = 0u32;
    for &b in name.as_bytes() {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// A Fallout 4 general BA2 archive (v1).
fn ba2_bytes(files: &[PackFile], out: &Path, compress: bool, progress: &(dyn Fn(usize) + Sync)) -> Result<Vec<u8>> {
    const RECORD_SIZE: usize = 36;
    let count = u32::try_from(files.len()).map_err(|_| Error::invalid(out, "too many files"))?;
    let data_start = 24 + files.len() * RECORD_SIZE;
    let mut records = Vec::with_capacity(files.len() * RECORD_SIZE);
    let mut data = Vec::new();
    let mut names = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let name = archive_name(&f.name);
        let (dir, file) = name.rsplit_once('\\').unwrap_or(("", &name));
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
        let raw = read(f)?;
        let size = u32::try_from(raw.len()).map_err(|_| Error::invalid(&f.source, "larger than 4 GiB"))?;
        let packed = if compress && !is_sound(&name) {
            Some(zlib(&raw).map_err(Error::io(&f.source))?).filter(|z| z.len() < raw.len())
        } else {
            None
        };
        let offset = (data_start + data.len()) as u64;
        let packed_size = packed.as_ref().map_or(0, |z| z.len() as u32);
        let mut ext4 = [0u8; 4];
        for (d, s) in ext4.iter_mut().zip(ext.bytes()) {
            *d = s;
        }
        records.extend_from_slice(&ba2_hash(stem).to_le_bytes());
        records.extend_from_slice(&ext4);
        records.extend_from_slice(&ba2_hash(dir).to_le_bytes());
        records.extend_from_slice(&0x0010_0100u32.to_le_bytes());
        records.extend_from_slice(&offset.to_le_bytes());
        records.extend_from_slice(&packed_size.to_le_bytes());
        records.extend_from_slice(&size.to_le_bytes());
        records.extend_from_slice(&0xBAAD_F00Du32.to_le_bytes());
        data.extend_from_slice(packed.as_deref().unwrap_or(&raw));

        let shown = f.name.replace('/', "\\");
        let len = u16::try_from(shown.len()).map_err(|_| Error::invalid(out, format!("name too long: {shown}")))?;
        names.extend_from_slice(&len.to_le_bytes());
        names.extend_from_slice(shown.as_bytes());
        progress(i + 1);
    }
    let names_at = (data_start + data.len()) as u64;
    let mut out_bytes = Vec::with_capacity(data_start + data.len() + names.len());
    out_bytes.extend_from_slice(crate::ba2::MAGIC);
    out_bytes.extend_from_slice(&1u32.to_le_bytes());
    out_bytes.extend_from_slice(b"GNRL");
    out_bytes.extend_from_slice(&count.to_le_bytes());
    out_bytes.extend_from_slice(&names_at.to_le_bytes());
    out_bytes.extend_from_slice(&records);
    out_bytes.extend_from_slice(&data);
    out_bytes.extend_from_slice(&names);
    Ok(out_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Archive;

    fn fixture(tag: &str) -> (PathBuf, Vec<PackFile>) {
        let dir = std::env::temp_dir().join(format!("xbolt_pack_{tag}_{}", std::process::id()));
        let src = dir.join("src");
        for (name, text) in [
            ("meshes/a/b.nif", "mesh ".repeat(100)),
            ("Strings/Mod_English.STRINGS", "strings".to_owned()),
            ("sound/fx/x.wav", "wave".repeat(50)),
            ("textures/t.dds", String::new()),
        ] {
            let p = src.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let files = files_under(&src).unwrap();
        (dir, files)
    }

    #[test]
    fn round_trips_every_format() {
        for (format, compress) in [
            (Format::SkyrimLe, true),
            (Format::SkyrimSe, true),
            (Format::SkyrimSe, false),
            (Format::Fallout4, true),
            (Format::Fallout4, false),
        ] {
            let (dir, files) = fixture(&format!("{format:?}{compress}"));
            assert_eq!(files.len(), 4);
            let out = dir.join(format!("out.{}", format.extension()));
            pack(&files, &out, format, compress, &|_| {}).unwrap();
            let a = Archive::open(&out).unwrap();
            let mut paths: Vec<&str> = a.paths().collect();
            paths.sort_unstable();
            assert_eq!(
                paths,
                [
                    "meshes/a/b.nif",
                    "sound/fx/x.wav",
                    "strings/mod_english.strings",
                    "textures/t.dds"
                ],
                "{format:?}"
            );
            for f in &files {
                let read = a.read(&f.name).unwrap().unwrap();
                assert_eq!(read, std::fs::read(&f.source).unwrap(), "{format:?} {}", f.name);
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn hashes() {
        // Low half: last, second last, length and first character of the stem.
        assert_eq!(bsa_hash("meshes", false) & 0xffff_ffff, 0x6d06_6573);
        // `.kf` sets 0x80; a stem of 1 has no middle.
        assert_eq!(bsa_hash("a.kf", true), 0x6101_0061 | 0x80 | (u64::from(kf_sub()) << 32));
        assert_eq!(ba2_hash(""), 0);
        assert_ne!(ba2_hash("a"), ba2_hash("b"));
    }

    fn kf_sub() -> u32 {
        b".kf"
            .iter()
            .fold(0u32, |h, &c| h.wrapping_mul(0x1003F).wrapping_add(u32::from(c)))
    }
}
