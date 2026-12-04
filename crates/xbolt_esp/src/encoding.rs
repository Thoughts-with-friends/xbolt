use std::borrow::Cow;

/// Text encoding of non-localized plugin strings and of string tables.
///
/// The game reads bytes in the encoding of its language (`sLanguage`): UTF-8
/// for most translations of the Special Edition, a Windows code page for the
/// original English data. Reading falls back to `fallback` when the bytes are
/// not valid in `primary`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    /// Used for writing, and tried first for reading.
    pub primary: &'static encoding_rs::Encoding,
    /// Tried for reading when `primary` fails.
    pub fallback: &'static encoding_rs::Encoding,
}

impl Encoding {
    /// UTF-8, falling back to Windows-1252.
    pub const UTF8: Self = Self {
        primary: encoding_rs::UTF_8,
        fallback: encoding_rs::WINDOWS_1252,
    };

    /// The encoding xTranslator uses for a game language name such as
    /// `english` or `japanese` (UTF-8 with the legacy code page as fallback).
    pub fn for_language(lang: &str) -> Self {
        let fallback = match lang.to_ascii_lowercase().as_str() {
            "polish" | "czech" | "hungarian" => encoding_rs::WINDOWS_1250,
            "russian" | "ukrainian" => encoding_rs::WINDOWS_1251,
            "greek" => encoding_rs::WINDOWS_1253,
            "turkish" => encoding_rs::WINDOWS_1254,
            "arabic" => encoding_rs::WINDOWS_1256,
            "japanese" => encoding_rs::SHIFT_JIS,
            "korean" => encoding_rs::EUC_KR,
            "chinese" => encoding_rs::GBK,
            _ => encoding_rs::WINDOWS_1252,
        };
        Self {
            primary: encoding_rs::UTF_8,
            fallback,
        }
    }

    /// The Windows code page of a language, as the games before the Special
    /// Edition read it (`None` for the languages they read as UTF-8: Japanese,
    /// Chinese, Korean, Thai).
    pub fn legacy_code_page(lang: &str) -> Option<&'static encoding_rs::Encoding> {
        Some(match lang.to_ascii_lowercase().as_str() {
            "polish" | "czech" | "hungarian" => encoding_rs::WINDOWS_1250,
            "russian" | "ukrainian" => encoding_rs::WINDOWS_1251,
            "greek" => encoding_rs::WINDOWS_1253,
            "turkish" => encoding_rs::WINDOWS_1254,
            "arabic" => encoding_rs::WINDOWS_1256,
            "japanese" | "chinese" | "korean" | "thai" => return None,
            _ => encoding_rs::WINDOWS_1252,
        })
    }

    /// The code page of a language for reading and writing (Skyrim LE, Fallout
    /// New Vegas), or UTF-8 for the languages those games read as UTF-8.
    pub fn legacy(lang: &str) -> Self {
        match Self::legacy_code_page(lang) {
            Some(cp) => Self {
                primary: cp,
                fallback: cp,
            },
            None => Self::for_language(lang),
        }
    }

    /// Decodes `bytes` (without the terminating NUL).
    pub fn decode<'a>(&self, bytes: &'a [u8]) -> Cow<'a, str> {
        self.decode_checked(bytes).0
    }

    /// Decodes `bytes`, telling which encoding it took.
    pub fn decode_checked<'a>(&self, bytes: &'a [u8]) -> (Cow<'a, str>, Decoded) {
        if bytes.is_ascii() {
            // Every supported encoding is ASCII-compatible.
            return (
                Cow::Borrowed(std::str::from_utf8(bytes).unwrap_or_default()),
                Decoded::Ascii,
            );
        }
        if let Some(s) = self.primary.decode_without_bom_handling_and_without_replacement(bytes) {
            return (s, Decoded::Primary);
        }
        (self.fallback.decode_without_bom_handling(bytes).0, Decoded::Fallback)
    }

    /// Which encoding a whole block of text (such as the data of a string table) is in.
    pub fn detect(&self, bytes: &[u8]) -> Decoded {
        if bytes.is_ascii() {
            Decoded::Ascii
        } else if self
            .primary
            .decode_without_bom_handling_and_without_replacement(bytes)
            .is_some()
        {
            Decoded::Primary
        } else {
            Decoded::Fallback
        }
    }

    /// The name of the encoding text decoded as `d` is in (`ASCII`, `UTF-8`, `windows-1252`).
    pub fn name_of(&self, d: Decoded) -> &'static str {
        match d {
            Decoded::Ascii => "ASCII",
            Decoded::Primary => self.primary.name(),
            Decoded::Fallback => self.fallback.name(),
        }
    }

    /// Encodes `text` in the primary encoding. Characters the encoding cannot
    /// represent become numeric character references, as encoding_rs does.
    pub fn encode<'a>(&self, text: &'a str) -> Cow<'a, [u8]> {
        self.primary.encode(text).0
    }
}

/// Which encoding decoded a text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Decoded {
    /// ASCII only: valid in every encoding.
    #[default]
    Ascii,
    Primary,
    Fallback,
}

impl Default for Encoding {
    fn default() -> Self {
        Self::UTF8
    }
}
