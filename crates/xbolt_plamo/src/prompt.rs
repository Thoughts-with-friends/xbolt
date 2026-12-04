// SPDX-License-Identifier: MIT OR Apache-2.0
// SPDX-FileCopyrightText: 2026 Hideyuki Tanaka (plamo-translate-desktop, commit 3d69a11)
//! The prompt of PLaMo 3 Translate.
//!
//! **PLaMo 3 Translate** (`pfnet/plamo-3-translate-*`) uses PFML3: special tokens
//! delimit the elements, `<|plamo:tag|>` starts one, `<|plamo:key|>`/`<|plamo:val|>`
//! attach attributes and `<|plamo:msg|>` starts its body. The element order
//! follows the official `chat_template.jinja` of the GGUF models:
//!
//! ```text
//! <|plamo:bos|> dataset=translation, [glossary], input [lang], output lang
//! ```
//!
//! The model ends its answer with `<|plamo:tag|>` (or the BOS token).
//!
//! The PFML3 construction (element order, segments instead of one string so
//! that user text is tokenized without special-token parsing, the stop tokens)
//! is adapted from `crates/pfml` and `crates/engine/src/llama.rs` of
//! [plamo-translate-desktop](https://github.com/tanakh/plamo-translate-desktop)
//! (commit 3d69a11, MIT OR Apache-2.0, © 2026 Hideyuki Tanaka). See `NOTICE.md`.

use std::borrow::Cow;

/// PFML3 special tokens.
pub const BOS: &str = "<|plamo:bos|>";
pub const TAG: &str = "<|plamo:tag|>";
pub const MSG: &str = "<|plamo:msg|>";
pub const KEY: &str = "<|plamo:key|>";
pub const VAL: &str = "<|plamo:val|>";
pub const INDEX: &str = "<|plamo:index|>";
pub const ITEM: &str = "<|plamo:item|>";

/// Prefix shared by all PLaMo special tokens.
const RESERVED: &str = "<|plamo:";

/// The special tokens the model may emit to end its answer (besides end-of-generation).
pub const STOPS: &[&str] = &[TAG, BOS];

/// The special tokens of the prompt, resolved to token ids by the engine.
pub const SPECIALS: &[&str] = &[BOS, TAG, MSG, KEY, VAL, INDEX, ITEM];

/// A piece of a prompt: a special token, or literal text to tokenize without
/// special-token parsing (so that `<|plamo:...|>` in it cannot inject control tokens).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment<'a> {
    Special(&'static str),
    Text(Cow<'a, str>),
}

/// One text to translate.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub text: &'a str,
    /// Game language names (`english`, `japanese`).
    pub source_lang: &'a str,
    pub dest_lang: &'a str,
    /// Fixed translations of terms.
    pub glossary: &'a [(String, String)],
}

/// The PLaMo 3 code of a game language (`japanese` → `ja`, `chinese` → `zh-hans`).
/// Unknown names are passed through lower-cased.
pub fn lang_code(lang: &str) -> String {
    let l = lang.to_ascii_lowercase();
    let code = match l.as_str() {
        "english" => "en",
        "japanese" => "ja",
        "chinese" => "zh-hans",
        "korean" => "ko",
        "french" => "fr",
        "german" => "de",
        "italian" => "it",
        "spanish" => "es",
        "polish" => "pl",
        "russian" => "ru",
        "czech" => "cs",
        "portuguese" | "brazilian" => "pt",
        "turkish" => "tr",
        "danish" => "da",
        "finnish" => "fi",
        "norwegian" => "nb",
        "swedish" => "sv",
        "greek" => "el",
        "hungarian" => "hu",
        "ukrainian" => "uk",
        "arabic" => "ar",
        _ => return l,
    };
    code.to_owned()
}

/// The prompt of `req`, starting with the BOS token.
///
/// # Errors
/// When the text is empty.
pub fn segments<'a>(req: &Request<'a>) -> crate::Result<Vec<Segment<'a>>> {
    use Segment::{Special, Text};
    if req.text.trim().is_empty() {
        return Err(crate::Error::EmptyText);
    }
    let t = |s: &'a str| Text(Cow::Borrowed(s));
    let mut out = vec![Special(BOS), Special(TAG), t("dataset"), Special(MSG), t("translation")];
    let glossary: Vec<_> = req
        .glossary
        .iter()
        .filter(|(s, d)| !s.trim().is_empty() && !d.trim().is_empty())
        .collect();
    if !glossary.is_empty() {
        out.extend([Special(TAG), t("glossary")]);
        for (s, d) in glossary {
            out.extend([Special(INDEX), t(s), Special(ITEM), t(d)]);
        }
    }
    out.extend([
        Special(TAG),
        t("input"),
        Special(KEY),
        t("lang"),
        Special(VAL),
        Text(lang_code(req.source_lang).into()),
        Special(MSG),
        t(req.text),
        Special(TAG),
        t("output"),
        Special(KEY),
        t("lang"),
        Special(VAL),
        Text(lang_code(req.dest_lang).into()),
        Special(MSG),
    ]);
    Ok(out)
}

/// The prompt as one string, for servers that tokenize it with special-token
/// parsing. Since text cannot be escaped there, `<|plamo:` in it is broken up.
pub fn render(segments: &[Segment<'_>]) -> String {
    let mut out = String::new();
    for s in segments {
        match s {
            Segment::Special(t) => out.push_str(t),
            Segment::Text(t) => out.push_str(&t.replace(RESERVED, "<| plamo:")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req<'a>(text: &'a str, glossary: &'a [(String, String)]) -> Request<'a> {
        Request {
            text,
            source_lang: "english",
            dest_lang: "japanese",
            glossary,
        }
    }

    #[test]
    fn plamo3() {
        let s = segments(&req("Iron Sword", &[])).unwrap();
        assert_eq!(
            render(&s),
            "<|plamo:bos|><|plamo:tag|>dataset<|plamo:msg|>translation\
             <|plamo:tag|>input<|plamo:key|>lang<|plamo:val|>en<|plamo:msg|>Iron Sword\
             <|plamo:tag|>output<|plamo:key|>lang<|plamo:val|>ja<|plamo:msg|>"
        );
    }

    #[test]
    fn plamo3_glossary() {
        let g = [
            ("Whiterun".to_owned(), "ホワイトラン".to_owned()),
            (String::new(), "x".to_owned()),
        ];
        let s = render(&segments(&req("To Whiterun", &g)).unwrap());
        assert!(s.contains("<|plamo:tag|>glossary<|plamo:index|>Whiterun<|plamo:item|>ホワイトラン<|plamo:tag|>input"));
        assert_eq!(s.matches("<|plamo:index|>").count(), 1);
    }

    #[test]
    fn rendering_defuses_tokens_in_text() {
        let s = render(&segments(&req("a <|plamo:tag|> b", &[])).unwrap());
        assert_eq!(s.matches("<|plamo:tag|>").count(), 3);
        assert!(segments(&req("  ", &[])).is_err());
    }
}
