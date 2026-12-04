/// Errors of plugin and string table parsing and writing.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The input ended in the middle of a structure.
    #[error("unexpected end of data at offset {offset:#x} (reading {what})")]
    UnexpectedEof { offset: usize, what: &'static str },

    /// The file does not start with a `TES4` record.
    #[error("not a Skyrim/Fallout 4 plugin: the file must start with a TES4 record, found `{0}`")]
    NotAPlugin(String),

    /// A size field points outside of its container.
    #[error("size {size} at offset {offset:#x} exceeds its container")]
    BadSize { offset: usize, size: usize },

    /// zlib data could not be inflated.
    #[error("decompressing record {form_id:08X}: {source}")]
    Decompress { form_id: u32, source: std::io::Error },

    /// A string table is malformed.
    #[error("invalid string table: {0}")]
    InvalidStrings(String),

    /// A signature is not 4 bytes long.
    #[error("invalid signature `{0}`: a signature has 4 characters")]
    InvalidSignature(String),

    /// A field definition line could not be parsed.
    #[error("invalid field definition `{0}`")]
    InvalidDefinition(String),

    /// A value does not fit its field.
    #[error("{0} is too large for the file format")]
    TooLarge(&'static str),

    /// I/O while writing.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Result of this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;
