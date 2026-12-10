//! Read and write Bethesda archives without C/C++ libraries:
//!
//! - `.bsa` v104 (Skyrim LE, zlib) and v105 (Skyrim SE, LZ4 frames): [`bsa`]
//! - `.ba2` general archives (`GNRL`) of Fallout 4/76 and Starfield (zlib, or
//!   LZ4 blocks in Starfield's v3): [`ba2`]
//! - writing them, all but Starfield's archives: [`write`]
//!
//! Only the index is read on [`Archive::open`]; file contents are read on
//! demand with a seek, so multi-gigabyte archives are cheap to open.
//! [`DataDir`] puts a game's `Data` folder (loose files over archives) behind
//! one lookup.
//!
//! The BSA reader and [`DataDir`] are derived from `serde_bsa` of
//! [serde-hkx-enhanced](https://github.com/SARDONYX-sard/serde-hkx-enhanced)
//! (`crates/serde_bsa`, commit 8558e88), relicensed MIT OR Apache-2.0 by its
//! author for xbolt. The BA2 reader is new.
//!
//! Formats: <https://en.uesp.net/wiki/Skyrim_Mod:Archive_File_Format>,
//! <https://en.uesp.net/wiki/Fallout4_Mod:Archive_File_Format>.

pub mod ba2;
pub mod bsa;
mod data_dir;
pub mod write;

use std::path::{Path, PathBuf};

pub use data_dir::DataDir;

/// Errors of archive reading.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// I/O error on the archive file.
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: std::io::Error },

    /// The file is not a supported archive.
    #[error("{}: {message}", path.display())]
    Invalid { path: PathBuf, message: String },

    /// A file could not be decompressed.
    #[error("{}: failed to decompress '{name}': {message}", path.display())]
    Decompress {
        path: PathBuf,
        name: String,
        message: String,
    },
}

impl Error {
    pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    pub(crate) fn invalid(path: &Path, message: impl Into<String>) -> Self {
        Self::Invalid {
            path: path.to_owned(),
            message: message.into(),
        }
    }
}

/// Result of this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Normalizes an archive path: lowercase with `/` separators.
pub fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches('/').to_lowercase()
}

/// An opened archive of either format.
#[derive(Debug)]
pub enum Archive {
    Bsa(bsa::Bsa),
    Ba2(ba2::Ba2),
}

impl Archive {
    /// Reads the index of a `.bsa` or `.ba2` archive (told apart by its magic).
    ///
    /// # Errors
    /// If the file cannot be read or is not a supported archive.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        use std::io::Read as _;
        let path = path.as_ref();
        let mut magic = [0u8; 4];
        std::fs::File::open(path)
            .and_then(|mut f| f.read_exact(&mut magic))
            .map_err(Error::io(path))?;
        match &magic {
            bsa::MAGIC => bsa::Bsa::open(path).map(Self::Bsa),
            ba2::MAGIC => ba2::Ba2::open(path).map(Self::Ba2),
            _ => Err(Error::invalid(path, "not a BSA or BA2 archive")),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Bsa(a) => a.path(),
            Self::Ba2(a) => a.path(),
        }
    }

    /// Normalized paths of every file (`lowercase`, `/` separated).
    pub fn paths(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match self {
            Self::Bsa(a) => Box::new(a.paths()),
            Self::Ba2(a) => Box::new(a.paths()),
        }
    }

    /// Every file: its normalized path and size (as stored: compressed
    /// files of BSA archives count their compressed size).
    pub fn files(&self) -> Box<dyn Iterator<Item = (&str, u64)> + '_> {
        match self {
            Self::Bsa(a) => Box::new(a.files()),
            Self::Ba2(a) => Box::new(a.files()),
        }
    }

    pub fn contains(&self, path: &str) -> bool {
        match self {
            Self::Bsa(a) => a.contains(path),
            Self::Ba2(a) => a.contains(path),
        }
    }

    /// Reads and decompresses one file, or `Ok(None)` if it is not in the archive.
    ///
    /// # Errors
    /// If reading or decompression fails.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Bsa(a) => a.read(path),
            Self::Ba2(a) => a.read(path),
        }
    }
}

/// Several archives searched in order (later archives override earlier ones,
/// as the game loads them).
#[derive(Debug, Default)]
pub struct ArchiveSet {
    archives: Vec<Archive>,
}

impl ArchiveSet {
    /// Opens every archive in `paths`.
    ///
    /// # Errors
    /// If an archive cannot be opened.
    pub fn open<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Result<Self> {
        Ok(Self {
            archives: paths.into_iter().map(Archive::open).collect::<Result<_>>()?,
        })
    }

    pub fn archives(&self) -> &[Archive] {
        &self.archives
    }

    /// Normalized paths of every file in all archives (may contain duplicates).
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.archives.iter().flat_map(Archive::paths)
    }

    /// Reads `path` from the last archive that contains it.
    ///
    /// # Errors
    /// If reading or decompression fails.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        for archive in self.archives.iter().rev() {
            if archive.contains(path) {
                return archive.read(path);
            }
        }
        Ok(None)
    }
}

/// Reads `len` bytes at `offset` of `path`.
pub(crate) fn read_at(path: &Path, offset: u64, len: usize) -> Result<Vec<u8>> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(Error::io(path))?;
    file.seek(SeekFrom::Start(offset)).map_err(Error::io(path))?;
    let mut data = vec![0u8; len];
    file.read_exact(&mut data).map_err(Error::io(path))?;
    Ok(data)
}

/// Inflates zlib data.
pub(crate) fn inflate(data: &[u8], size_hint: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::with_capacity(size_hint);
    flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}
