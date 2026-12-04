use std::path::PathBuf;

/// Errors of xbolt_core.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },

    #[error("{path}: {source}")]
    Plugin { path: PathBuf, source: xbolt_esp::Error },

    #[error("{path}: {message}")]
    Pex { path: PathBuf, message: String },

    #[error("{path}: not an xTranslator dictionary (unknown SST header)")]
    UnknownSst { path: PathBuf },

    #[error("{path}: truncated SST data at offset {offset}")]
    TruncatedSst { path: PathBuf, offset: usize },

    #[error("{path}: {message}")]
    InvalidDictionary { path: PathBuf, message: String },

    #[error("{path}: XML: {message}")]
    Xml { path: PathBuf, message: String },

    #[error("{path}: unsupported file type")]
    Unsupported { path: PathBuf },

    #[error("{path}: missing string table {expected} (the plugin is localized)")]
    MissingStrings { path: PathBuf, expected: PathBuf },

    #[error("{0}")]
    Other(String),
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}

/// Result of xbolt_core.
pub type Result<T, E = Error> = std::result::Result<T, E>;
