//! The translation model of xbolt.
//!
//! - [`Document`]: a file being translated (plugin, string table, MCM/text,
//!   Papyrus source or compiled script) as a list of [`Entry`].
//! - [`dict`]: xTranslator dictionaries (`.sst`, SST XML) and lookups.
//! - [`text`]: text and MCM translation files, parsed with winnow.
//! - [`papyrus`]: string literals of `.psc` and `.pex` scripts.
//! - [`Game`]: the game (xTranslator's mode) a file belongs to.
//! - [`dict::vocabulary`]: dictionaries built from the game's own string tables.
//! - [`xtranslator`]: importing an xTranslator installation.
//! - [`check`]: consistency checks between a source and its translation.

mod backup;
pub mod check;
pub mod dict;
mod document;
mod entry;
mod error;
mod game;
pub mod papyrus;
pub mod plugin;
pub mod text;
pub mod xtranslator;

pub use self::{
    backup::Backup,
    document::{DocKind, Document, FixedEncoding, SUPPORTED_EXTENSIONS, SaveReport},
    entry::{Entry, Status, StringId},
    error::{Error, Result},
    game::{Game, language_name},
};
pub use encoding_rs;
pub use xbolt_esp as esp;

/// Language names as the games and xTranslator spell them.
pub const LANGUAGES: &[&str] = &[
    "english",
    "japanese",
    "chinese",
    "korean",
    "french",
    "german",
    "italian",
    "spanish",
    "polish",
    "russian",
    "czech",
    "portuguese",
    "brazilian",
    "turkish",
    "danish",
    "finnish",
    "norwegian",
    "swedish",
    "greek",
    "hungarian",
    "ukrainian",
    "arabic",
];
