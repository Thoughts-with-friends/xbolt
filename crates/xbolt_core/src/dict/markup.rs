//! Texts with markup (books): matching them by their words, and converting
//! the tags of a translation to the document's.
//!
//! Ports change the markup of books, not their words: Oblivion's
//! `<font face=1>` became `<font face='$SkyrimBooks'>` in the Skyrim port,
//! `<IMG src="Book/x.dds">` became `<img src='img://textures/tes4/menus/Book/x.dds'>`,
//! `<p>` became `<br>`. So books are also looked up with their tags and
//! whitespace removed, and the translation found gets the document's tags:
//! [`TagMap`] learns which tag became which from the books both sides have,
//! and rewrites the translation's tags.

use std::collections::HashMap;

/// The similarity shown for a translation found by its words only (its tags
/// are converted, so it needs a look).
pub const MARKUP_PERCENT: u8 = 98;

/// Whether `s` has tags.
pub fn has_markup(s: &str) -> bool {
    s.contains('<') && s.contains('>')
}

/// `s` without its tags and whitespace, lowercased: the key books are matched by.
pub fn plain_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if in_tag || c.is_whitespace() => {}
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// The key `s` is matched by its words: [`plain_key`], for a text with tags
/// and words. A text of tags only (a book of pictures) has none: all of them
/// would match each other.
pub fn markup_key(s: &str) -> Option<String> {
    if !has_markup(s) {
        return None;
    }
    let key = plain_key(s);
    key.chars().any(char::is_alphanumeric).then_some(key)
}

/// The tags of `s`, in order.
pub fn tags(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        match c {
            '<' => start = Some(i),
            '>' => {
                if let Some(st) = start.take() {
                    out.push(&s[st..=i]);
                }
            }
            _ => {}
        }
    }
    out
}

/// A tag compared loosely: lowercase, single spaces, double quotes.
fn norm(tag: &str) -> String {
    tag.to_lowercase()
        .replace('\'', "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The `src` of an image tag.
fn img_src(tag: &str) -> Option<&str> {
    let lower = tag.to_ascii_lowercase();
    if !lower.starts_with("<img") {
        return None;
    }
    let at = lower.find("src=")? + 4;
    let rest = &tag[at..];
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'');
    let rest = if quote.is_some() { &rest[1..] } else { rest };
    let end = rest
        .find(|c: char| Some(c) == quote || (quote.is_none() && (c.is_whitespace() || c == '>')))
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Which tag became which, learned from pairs of the same text in two markups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagMap {
    /// Normalized tag of the dictionary → the document's tag.
    map: HashMap<String, String>,
    /// What image paths got in front (`img://textures/tes4/menus/`).
    img_prefix: Option<String>,
}

impl TagMap {
    /// Learns from `(dictionary source, document source)` pairs of the same
    /// text: their tags are paired in order when both have as many, and each
    /// tag maps to what it became most often.
    pub fn learn<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut counts: HashMap<String, HashMap<&'a str, usize>> = HashMap::new();
        let mut prefixes: HashMap<String, usize> = HashMap::new();
        for (from, to) in pairs {
            let (a, b) = (tags(from), tags(to));
            // Paired in order: only texts whose tags line up, as far as
            // can be told (as many, images where images are).
            let aligned = a.len() == b.len()
                && a.iter()
                    .zip(&b)
                    .all(|(x, y)| img_src(x).is_some() == img_src(y).is_some());
            if !aligned {
                continue;
            }
            for (x, y) in a.into_iter().zip(b) {
                *counts.entry(norm(x)).or_default().entry(y).or_default() += 1;
                if let (Some(sx), Some(sy)) = (img_src(x), img_src(y))
                    && let Some(p) = sy.strip_suffix(sx)
                {
                    *prefixes.entry(p.to_owned()).or_default() += 1;
                }
            }
        }
        let map = counts
            .into_iter()
            .filter_map(|(from, to)| {
                let (best, _) = to.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))?;
                (norm(best) != from).then(|| (from, best.to_owned()))
            })
            .collect();
        let img_prefix = prefixes
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(p, _)| p)
            .filter(|p| !p.is_empty());
        Self { map, img_prefix }
    }

    /// [`Self::convert`], keeping the font of `source` (the document's text):
    /// when it has a `<font>` tag and the converted translation has none (a
    /// translator replaced it), its first one goes in front.
    pub fn fit(&self, dest: &str, source: &str) -> String {
        let out = self.convert(dest);
        let is_font = |t: &&str| t.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("<font"));
        match tags(source).into_iter().find(is_font) {
            Some(font) if !tags(&out).iter().any(is_font) => format!("{font}{out}"),
            _ => out,
        }
    }

    /// Whether nothing was learned.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty() && self.img_prefix.is_none()
    }

    /// `text` with its tags converted: tags learned as they are, other images
    /// with the learned path prefix, the rest unchanged.
    pub fn convert(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 64);
        let mut last = 0;
        for t in tags(text) {
            // `tags` returns slices of `text`, in order.
            let at = t.as_ptr() as usize - text.as_ptr() as usize;
            out.push_str(&text[last..at]);
            last = at + t.len();
            if let Some(to) = self.map.get(&norm(t)) {
                out.push_str(to);
            } else if let (Some(prefix), Some(src)) = (&self.img_prefix, img_src(t)) {
                let attrs = t
                    .find(src)
                    .map(|i| t[i + src.len()..].trim_start_matches(['"', '\'']))
                    .unwrap_or(">");
                out.push_str(&format!("<img src='{prefix}{src}'{}", attrs.trim_end()));
            } else {
                out.push_str(t);
            }
        }
        out.push_str(&text[last..]);
        out
    }
}

/// How dictionary translations are fitted to a document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adapt {
    /// For translations found by [`plain_key`]: the document's tags.
    pub tags: TagMap,
    /// Text replacements (`from`, `to`), in order, on every translation
    /// taken from a dictionary (`__` → `　` for Japanese Oblivion's spacing).
    pub replace: Vec<(String, String)>,
}

impl Adapt {
    /// `dest`, a translation of `source`'s words, fitted: tags converted
    /// ([`TagMap::fit`]) when it was found `by_markup`, then replacements.
    pub fn text(&self, dest: &str, source: &str, by_markup: bool) -> String {
        let mut s = if by_markup {
            self.tags.fit(dest, source)
        } else {
            dest.to_owned()
        };
        for (from, to) in &self.replace {
            if !from.is_empty() && s.contains(from.as_str()) {
                s = replace_outside_tags(&s, from, to);
            }
        }
        s
    }
}

/// `s` with `from` replaced by `to` outside its tags (image paths and font
/// names stay intact).
fn replace_outside_tags(s: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for t in tags(s) {
        let at = t.as_ptr() as usize - s.as_ptr() as usize;
        out.push_str(&s[last..at].replace(from, to));
        out.push_str(t);
        last = at + t.len();
    }
    out.push_str(&s[last..].replace(from, to));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "<font face=1><br>\nEvening Star<br>\n<IMG src=\"Book/fancy_font/t_52x61.dds\" width=52 height=61>he winter sun.<p>The end.";
    const NEW: &str = "<font face='$SkyrimBooks'><br>\nEvening  Star<br>\n<img src='img://textures/tes4/menus/Book/fancy_font/t_52x61.dds' width=52 height=61>he winter sun.<br>The end.";

    #[test]
    fn keys_ignore_markup() {
        assert_eq!(plain_key(OLD), plain_key(NEW));
        assert_eq!(plain_key("<b>A b</b>"), "ab");
        assert!(has_markup(OLD) && !has_markup("a < b"));
        assert_eq!(markup_key("<br><IMG src=\"a.dds\"> _<br>"), None);
        assert_eq!(markup_key("<br>Ab"), Some("ab".into()));
    }

    #[test]
    fn converts_learned_tags_and_images() {
        let m = TagMap::learn([(OLD, NEW)]);
        let dest = "<font face=1><br>\n宵の明星<br>\n<IMG src=\"Book/fancy_font/t_52x61.dds\" width=52 height=61>冬の陽。<p><IMG src=\"Book/other.dds\" width=10 height=20>終わり。";
        assert_eq!(
            m.convert(dest),
            "<font face='$SkyrimBooks'><br>\n宵の明星<br>\n<img src='img://textures/tes4/menus/Book/fancy_font/t_52x61.dds' width=52 height=61>冬の陽。<br><img src='img://textures/tes4/menus/Book/other.dds' width=10 height=20>終わり。"
        );
    }

    #[test]
    fn ignores_misaligned_tags() {
        let m = TagMap::learn([("<IMG src=\"Book/a.dds\"><HR>", "<BR><HR>")]);
        assert!(m.is_empty());
    }

    #[test]
    fn keeps_the_documents_font() {
        let m = TagMap::learn([(OLD, NEW)]);
        assert_eq!(
            m.fit("<div align=\"left\">本<p>終", NEW),
            "<font face='$SkyrimBooks'><div align=\"left\">本<br>終"
        );
        assert_eq!(m.fit("<font face=1>本", NEW), "<font face='$SkyrimBooks'>本");
    }

    #[test]
    fn adapt_replaces() {
        let a = Adapt {
            replace: vec![("__".into(), "　".into())],
            ..Adapt::default()
        };
        assert_eq!(a.text("第一紀__最後の年", "", false), "第一紀　最後の年");
        assert_eq!(a.text("<img src='a__b.dds'>__x", "", false), "<img src='a__b.dds'>　x");
    }
}
