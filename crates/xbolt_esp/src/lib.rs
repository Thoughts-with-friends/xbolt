//! Reader and writer for Bethesda plugins (`.esp`, `.esm`, `.esl`) of the
//! Skyrim / Fallout 4 generation (24-byte record and group headers; Oblivion's
//! 20-byte ones too) and for
//! their localized string tables (`.strings`, `.dlstrings`, `.ilstrings`);
//! Morrowind's plugins in [`tes3`].
//!
//! The plugin model is lossless: records that are not modified are written back
//! byte for byte (compressed data included), so a round trip reproduces the
//! input exactly.
//!
//! ```no_run
//! let bytes = std::fs::read("MyMod.esp").unwrap();
//! let plugin = xbolt_esp::Plugin::parse(&bytes).unwrap();
//! for s in plugin.extract_strings(&xbolt_esp::FieldDefs::skyrim(), xbolt_esp::Encoding::UTF8) {
//!     println!("{:08X} {}:{} {}", s.form_id, s.record, s.field, s.text);
//! }
//! ```

mod defs;
mod encoding;
mod error;
mod plugin;
mod strings;
pub mod tes3;

pub use self::{
    defs::{FieldDef, FieldDefs, FieldProc},
    encoding::{Decoded, Encoding},
    error::{Error, Result},
    plugin::{
        Group, GroupHeader, LOCALIZED_FLAG, Node, Plugin, PluginString, Record, RecordHeader, StringLocation, Subrecord,
    },
    strings::{StringList, StringsFile},
};

/// A four-character signature such as `BOOK` or `FULL`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Sig(pub [u8; 4]);

impl Sig {
    /// Creates a signature from a 4-byte string.
    ///
    /// # Panics
    /// When `s` is not 4 bytes long (a compile-time error in const context).
    pub const fn new(s: &str) -> Self {
        let b = s.as_bytes();
        assert!(b.len() == 4, "a signature has 4 bytes");
        Self([b[0], b[1], b[2], b[3]])
    }

    /// The signature as text (non-ASCII bytes are replaced).
    pub fn as_str(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
    }
}

impl std::fmt::Display for Sig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.as_str())
    }
}

impl std::fmt::Debug for Sig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sig({self})")
    }
}

impl std::str::FromStr for Sig {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let b = s.as_bytes();
        if b.len() != 4 {
            return Err(Error::InvalidSignature(s.to_owned()));
        }
        Ok(Self([b[0], b[1], b[2], b[3]]))
    }
}
