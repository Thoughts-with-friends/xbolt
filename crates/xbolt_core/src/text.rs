//! Text translation files.
//!
//! - MCM / SkyUI translations (`Interface/Translations/<Mod>_<LANGUAGE>.txt`):
//!   `$KEY<TAB>value` lines in UTF-16LE with BOM.
//! - Any other text: each non-blank line is a string.
//!
//! Files are parsed losslessly with winnow: writing back changes the values only.

use std::path::{Path, PathBuf};

use winnow::{
    ModalResult, Parser as _,
    ascii::{line_ending, till_line_ending},
    combinator::{alt, eof},
    token::{take_till, take_while},
};

/// The encoding a text file was read in (and is written back in).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextEncoding {
    Utf16Le,
    Utf16Be,
    Utf8Bom,
    #[default]
    Utf8,
    /// Windows-1252, read when the file is not valid UTF-8.
    Ansi,
    /// A code page chosen by the user (Shift_JIS for the Japanese Oblivion).
    CodePage(&'static encoding_rs::Encoding),
}

impl TextEncoding {
    /// `UTF-8`, `UTF-16LE BOM`, `Shift_JIS`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf16Le => "UTF-16LE BOM",
            Self::Utf16Be => "UTF-16BE BOM",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf8 => "UTF-8",
            Self::Ansi => "windows-1252",
            Self::CodePage(e) => e.name(),
        }
    }

    /// The encoding of a [`label`](Self::label).
    pub fn from_label(label: &str) -> Option<Self> {
        [Self::Utf16Le, Self::Utf16Be, Self::Utf8Bom, Self::Utf8]
            .into_iter()
            .find(|e| e.label().eq_ignore_ascii_case(label))
            .or_else(|| encoding_rs::Encoding::for_label(label.as_bytes()).map(Self::CodePage))
    }

    /// The code page this is, for files that hold no BOM (plugins, string
    /// tables): UTF-8 for UTF-8 with or without BOM; `None` for UTF-16.
    pub fn code_page(self) -> Option<&'static encoding_rs::Encoding> {
        match self {
            Self::Utf8 | Self::Utf8Bom => Some(encoding_rs::UTF_8),
            Self::Ansi => Some(encoding_rs::WINDOWS_1252),
            Self::CodePage(e) => Some(e),
            Self::Utf16Le | Self::Utf16Be => None,
        }
    }
}

/// The encodings a user may choose for a file: UTF-8, UTF-16 and the code
/// pages of the games' languages.
pub const ENCODINGS: &[&encoding_rs::Encoding] = &[
    encoding_rs::UTF_8,
    encoding_rs::UTF_16LE,
    encoding_rs::WINDOWS_1252,
    encoding_rs::WINDOWS_1250,
    encoding_rs::WINDOWS_1251,
    encoding_rs::WINDOWS_1253,
    encoding_rs::WINDOWS_1254,
    encoding_rs::WINDOWS_1256,
    encoding_rs::SHIFT_JIS,
    encoding_rs::EUC_KR,
    encoding_rs::GBK,
    encoding_rs::BIG5,
];

/// Decodes a text file in `enc` (a BOM, if any, still wins).
pub fn decode_as(bytes: &[u8], enc: &'static encoding_rs::Encoding) -> (String, TextEncoding) {
    if encoding_rs::Encoding::for_bom(bytes).is_some() {
        return decode(bytes);
    }
    let as_text = match enc.name() {
        "UTF-16LE" => TextEncoding::Utf16Le,
        "UTF-16BE" => TextEncoding::Utf16Be,
        "UTF-8" => TextEncoding::Utf8,
        _ => TextEncoding::CodePage(enc),
    };
    (enc.decode_without_bom_handling(bytes).0.into_owned(), as_text)
}

/// The line endings of a text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Newlines {
    /// No line break.
    #[default]
    None,
    Crlf,
    Lf,
    /// Both `\r\n` and lone `\n`.
    Mixed,
}

impl Newlines {
    /// The line endings of `texts` together.
    pub fn of<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let (mut crlf, mut lf) = (false, false);
        for t in texts {
            let b = t.as_bytes();
            for (i, _) in b.iter().enumerate().filter(|(_, c)| **c == b'\n') {
                if i > 0 && b[i - 1] == b'\r' {
                    crlf = true;
                } else {
                    lf = true;
                }
            }
            if crlf && lf {
                return Self::Mixed;
            }
        }
        match (crlf, lf) {
            (true, true) => Self::Mixed,
            (true, false) => Self::Crlf,
            (false, true) => Self::Lf,
            (false, false) => Self::None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "—",
            Self::Crlf => "CRLF",
            Self::Lf => "LF",
            Self::Mixed => "CRLF/LF",
        }
    }
}

/// Decodes a text file, detecting BOMs and BOM-less UTF-16LE.
pub fn decode(bytes: &[u8]) -> (String, TextEncoding) {
    let utf16 = |b: &[u8], le: bool| {
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => (utf16(rest, true), TextEncoding::Utf16Le),
        [0xFE, 0xFF, rest @ ..] => (utf16(rest, false), TextEncoding::Utf16Be),
        [0xEF, 0xBB, 0xBF, rest @ ..] => (String::from_utf8_lossy(rest).into_owned(), TextEncoding::Utf8Bom),
        _ => {
            // BOM-less UTF-16LE: ASCII text has a NUL in every odd byte.
            let sample = &bytes[..bytes.len().min(512)];
            let odd_nuls = sample.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
            if sample.len() >= 4 && odd_nuls * 4 > sample.len() {
                return (utf16(bytes, true), TextEncoding::Utf16Le);
            }
            match std::str::from_utf8(bytes) {
                Ok(s) => (s.to_owned(), TextEncoding::Utf8),
                Err(_) => (
                    encoding_rs::WINDOWS_1252
                        .decode_without_bom_handling(bytes)
                        .0
                        .into_owned(),
                    TextEncoding::Ansi,
                ),
            }
        }
    }
}

/// Encodes text, with the BOM of the encoding.
pub fn encode(text: &str, enc: TextEncoding) -> Vec<u8> {
    match enc {
        TextEncoding::Utf16Le => {
            let mut out = vec![0xFF, 0xFE];
            out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            out
        }
        TextEncoding::Utf16Be => {
            let mut out = vec![0xFE, 0xFF];
            out.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
            out
        }
        TextEncoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        TextEncoding::Utf8 => text.as_bytes().to_vec(),
        TextEncoding::Ansi => encoding_rs::WINDOWS_1252.encode(text).0.into_owned(),
        TextEncoding::CodePage(e) => e.encode(text).0.into_owned(),
    }
}

/// How lines are turned into strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// `$KEY<TAB>value` lines.
    Mcm,
    /// Every non-blank line.
    Lines,
}

/// A line split into an untouched prefix, a translatable value and its line ending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Text before the value (`$KEY\t` for MCM, leading blanks for plain lines).
    pub prefix: String,
    pub value: String,
    /// Blanks after the value.
    pub suffix: String,
    pub ending: String,
    /// Whether `value` is a string to translate.
    pub is_entry: bool,
    /// The MCM key, if any.
    pub key: Option<String>,
}

/// `$KEY<TABs>value` → `(key, tabs, value)`.
fn mcm_entry<'i>(input: &mut &'i str) -> ModalResult<(&'i str, &'i str, &'i str)> {
    let key = ('$', take_till(1.., ['\t', '\r', '\n'])).take().parse_next(input)?;
    let sep = take_while(1.., '\t').parse_next(input)?;
    let value = till_line_ending.parse_next(input)?;
    Ok((key, sep, value))
}

/// One raw line and its ending (empty at the end of the input).
fn raw_line<'i>(input: &mut &'i str) -> ModalResult<(&'i str, &'i str)> {
    (till_line_ending, alt((line_ending, eof))).parse_next(input)
}

/// Splits text into lines (lossless).
pub fn lines(text: &str) -> Vec<(&str, &str)> {
    let mut input = text;
    let mut out = Vec::new();
    while !input.is_empty() {
        match raw_line(&mut input) {
            Ok(l) => out.push(l),
            Err(_) => {
                out.push((input, ""));
                break;
            }
        }
    }
    out
}

fn parse_mcm_line(content: &str, ending: &str) -> Line {
    let mut input = content;
    if let Ok((key, sep, value)) = mcm_entry(&mut input) {
        let trimmed = value.trim_end_matches([' ', '\t']);
        if !trimmed.is_empty() {
            return Line {
                prefix: format!("{key}{sep}"),
                value: trimmed.to_owned(),
                suffix: value[trimmed.len()..].to_owned(),
                ending: ending.to_owned(),
                is_entry: true,
                key: Some(key.to_owned()),
            };
        }
    }
    other_line(content, ending)
}

fn other_line(content: &str, ending: &str) -> Line {
    Line {
        prefix: content.to_owned(),
        value: String::new(),
        suffix: String::new(),
        ending: ending.to_owned(),
        is_entry: false,
        key: None,
    }
}

fn parse_plain_line(content: &str, ending: &str) -> Line {
    let start = content.len() - content.trim_start().len();
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return other_line(content, ending);
    }
    Line {
        prefix: content[..start].to_owned(),
        value: trimmed.to_owned(),
        suffix: content[start + trimmed.len()..].to_owned(),
        ending: ending.to_owned(),
        is_entry: true,
        key: None,
    }
}

/// Guesses the kind: MCM when most non-blank, non-comment lines are `$KEY<TAB>value`.
pub fn detect_kind(text: &str) -> TextKind {
    let (mut total, mut mcm) = (0usize, 0usize);
    for (content, _) in lines(text).into_iter().take(500) {
        let t = content.trim();
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        total += 1;
        let mut input = content;
        mcm += usize::from(mcm_entry(&mut input).is_ok());
    }
    if mcm > 0 && mcm * 2 >= total {
        TextKind::Mcm
    } else {
        TextKind::Lines
    }
}

/// Parses text into lines of the given kind.
pub fn parse(text: &str, kind: TextKind) -> Vec<Line> {
    lines(text)
        .into_iter()
        .map(|(c, e)| match kind {
            TextKind::Mcm => parse_mcm_line(c, e),
            TextKind::Lines => parse_plain_line(c, e),
        })
        .collect()
}

/// Joins lines back, replacing the values of entries with `values` (in entry order).
pub fn render<'a>(lines: &[Line], mut values: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.prefix);
        if l.is_entry {
            out.push_str(values.next().unwrap_or(&l.value));
        }
        out.push_str(&l.suffix);
        out.push_str(&l.ending);
    }
    out
}

/// The output path for a translation file: a `_<source>` suffix of the stem
/// (case-insensitive) becomes `_<dest>` (upper case kept); otherwise `_<dest>` is appended.
pub fn translated_path(path: &Path, source_lang: &str, dest_lang: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let suffix = format!("_{source_lang}");
    let new_stem = if stem.len() > suffix.len() && stem[stem.len() - suffix.len()..].eq_ignore_ascii_case(&suffix) {
        let keep_upper = stem[stem.len() - suffix.len() + 1..].chars().all(|c| !c.is_lowercase());
        let lang = if keep_upper {
            dest_lang.to_uppercase()
        } else {
            dest_lang.to_owned()
        };
        format!("{}_{lang}", &stem[..stem.len() - suffix.len()])
    } else {
        format!("{stem}_{dest_lang}")
    };
    path.with_file_name(format!("{new_stem}{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MCM: &str = "$MCM_Title\tMy Mod\r\n$Desc\t\tLong text  \r\n\r\n; comment\r\n$Empty\t\r\n$Last\tEnd";

    #[test]
    fn mcm_parse_and_render_lossless() {
        assert_eq!(detect_kind(MCM), TextKind::Mcm);
        let lines = parse(MCM, TextKind::Mcm);
        let entries: Vec<_> = lines
            .iter()
            .filter(|l| l.is_entry)
            .map(|l| (l.key.as_deref().unwrap(), l.value.as_str()))
            .collect();
        assert_eq!(
            entries,
            [("$MCM_Title", "My Mod"), ("$Desc", "Long text"), ("$Last", "End")]
        );
        assert_eq!(render(&lines, std::iter::empty()), MCM);
        let out = render(&lines, ["私のMOD", "長い文", "終わり"].into_iter());
        assert_eq!(
            out,
            "$MCM_Title\t私のMOD\r\n$Desc\t\t長い文  \r\n\r\n; comment\r\n$Empty\t\r\n$Last\t終わり"
        );
    }

    #[test]
    fn plain_lines() {
        let text = "  Hello world\n\nBye\n";
        assert_eq!(detect_kind(text), TextKind::Lines);
        let lines = parse(text, TextKind::Lines);
        assert_eq!(
            render(&lines, ["こんにちは", "じゃあ"].into_iter()),
            "  こんにちは\n\nじゃあ\n"
        );
    }

    #[test]
    fn encodings() {
        for enc in [
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
            TextEncoding::Utf8Bom,
            TextEncoding::Utf8,
        ] {
            let b = encode("$A\tあ", enc);
            assert_eq!(decode(&b), ("$A\tあ".to_owned(), enc));
        }
        let no_bom: Vec<u8> = "$Key\tValue".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&no_bom).1, TextEncoding::Utf16Le);
    }

    #[test]
    fn newlines_and_forced_encodings() {
        assert_eq!(Newlines::of(["a\r\nb", "c"]), Newlines::Crlf);
        assert_eq!(Newlines::of(["a\nb"]), Newlines::Lf);
        assert_eq!(Newlines::of(["a\r\nb", "c\nd"]), Newlines::Mixed);
        assert_eq!(Newlines::of(["ab"]), Newlines::None);
        let sjis = encoding_rs::SHIFT_JIS.encode("$A\tあ").0.into_owned();
        let (t, e) = decode_as(&sjis, encoding_rs::SHIFT_JIS);
        assert_eq!((t.as_str(), e.label()), ("$A\tあ", "Shift_JIS"));
        assert_eq!(encode(&t, e), sjis);
    }

    #[test]
    fn output_names() {
        let p = Path::new("Interface/Translations/MyMod_ENGLISH.txt");
        assert_eq!(
            translated_path(p, "english", "japanese"),
            Path::new("Interface/Translations/MyMod_JAPANESE.txt")
        );
        let p = Path::new("MyMod_english.txt");
        assert_eq!(
            translated_path(p, "english", "japanese"),
            Path::new("MyMod_japanese.txt")
        );
    }
}
