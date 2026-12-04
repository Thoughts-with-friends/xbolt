//! Heuristic translation: dictionary pairs whose source is *similar* to a text.
//!
//! - Candidates share words with the text (an inverted word index, built on
//!   first use; very common words are ignored), and are ranked by the
//!   normalized edit distance of the whole strings.
//! - When a candidate differs from the text in numbers only
//!   (`Deals 10 damage` vs `Deals 25 damage`), its translation is adapted by
//!   replacing the numbers: such matches are safe to apply automatically.
//!   They are found directly through an index of sources with numbers masked.
//! - Long texts (books) are compared by words, not characters: the edit
//!   distance of two 10 000-character texts would take seconds.

use std::collections::HashMap;

use rayon::prelude::*;

use super::{DictEntry, Dictionary};
use crate::{Entry, Status};

/// Words with more entries than this are too common to select candidates.
const MAX_POSTINGS: usize = 4000;
/// Candidates scored per search.
const MAX_SCORED: usize = 300;

/// Lowercase word → entry indices.
#[derive(Clone, Default)]
pub struct WordIndex(HashMap<String, Vec<u32>>);

/// Source with numbers masked (`Deals # damage`) → indices of entries whose
/// source has numbers.
#[derive(Clone, Default)]
pub struct NumberIndex(HashMap<String, Vec<u32>>);

/// Above this product of lengths, texts are compared by words.
const MAX_CHAR_CELLS: usize = 250_000;

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !w.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_lowercase)
}

/// A heuristic translation and how similar its pair was.
#[derive(Clone, Debug, PartialEq)]
pub struct HeuristicMatch {
    pub dest: String,
    /// 0..=1, 1 for an exact match.
    pub score: f32,
}

impl HeuristicMatch {
    /// The score in percent, as entries keep it.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0..=100")]
    pub fn percent(&self) -> u8 {
        (self.score.clamp(0.0, 1.0) * 100.0).round() as u8
    }

    /// Applies it to `e`: exact matches as translated, others to review.
    pub fn apply(&self, e: &mut Entry) {
        let exact = self.score >= 1.0;
        e.set_translation(
            self.dest.clone(),
            if exact { Status::Translated } else { Status::Partial },
        );
        e.match_percent = Some(self.percent());
    }
}

/// A similar dictionary pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion<'a> {
    pub entry: &'a DictEntry,
    /// 0..=1, 1 for identical texts.
    pub score: f32,
    /// The translation, with numbers replaced when only they differ.
    pub dest: String,
    /// The pair differs from the text in numbers only.
    pub numbers_only: bool,
}

/// Normalized similarity of two strings by edit distance on characters
/// (case-insensitive), or on words for long texts.
pub fn similarity(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().saturating_mul(b.len()) > MAX_CHAR_CELLS {
        return word_similarity(&a.iter().collect::<String>(), &b.iter().collect::<String>());
    }
    let max = a.len().max(b.len());
    if max == 0 {
        return 1.0;
    }
    // Too different in length to be similar: skip the quadratic part.
    let diff = a.len().abs_diff(b.len());
    if diff * 2 > max {
        #[expect(clippy::cast_precision_loss, reason = "a score")]
        return 1.0 - diff as f32 / max as f32;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(!ca.to_lowercase().eq(cb.to_lowercase()));
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    #[expect(clippy::cast_precision_loss, reason = "a score")]
    let d = prev[b.len()] as f32 / max as f32;
    1.0 - d
}

/// Similarity of two long texts: edit distance on words, or the overlap of
/// their words when even that would be slow.
fn word_similarity(a: &str, b: &str) -> f32 {
    let a: Vec<String> = a.split_whitespace().map(str::to_lowercase).collect();
    let b: Vec<String> = b.split_whitespace().map(str::to_lowercase).collect();
    let max = a.len().max(b.len());
    if max == 0 {
        return 1.0;
    }
    let diff = a.len().abs_diff(b.len());
    #[expect(clippy::cast_precision_loss, reason = "a score")]
    if diff * 2 > max {
        return 1.0 - diff as f32 / max as f32;
    }
    if a.len().saturating_mul(b.len()) > MAX_CHAR_CELLS * 4 {
        // Dice coefficient of the word multisets.
        let mut counts: HashMap<&str, i32> = HashMap::new();
        for w in &a {
            *counts.entry(w).or_default() += 1;
        }
        let mut common = 0usize;
        for w in &b {
            if let Some(c) = counts.get_mut(w.as_str())
                && *c > 0
            {
                *c -= 1;
                common += 1;
            }
        }
        #[expect(clippy::cast_precision_loss, reason = "a score")]
        return (2 * common) as f32 / (a.len() + b.len()) as f32;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, wa) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, wb) in b.iter().enumerate() {
            let cost = usize::from(wa != wb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    #[expect(clippy::cast_precision_loss, reason = "a score")]
    let d = prev[b.len()] as f32 / max as f32;
    1.0 - d
}

/// Splits a text into the text with numbers masked, and its numbers.
fn mask_numbers(s: &str) -> (String, Vec<&str>) {
    let mut masked = String::with_capacity(s.len());
    let mut nums = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len()
                && (b[i].is_ascii_digit() || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)))
            {
                i += 1;
            }
            nums.push(&s[start..i]);
            masked.push('#');
        } else {
            let c = s[i..].chars().next().unwrap_or_default();
            masked.push(c);
            i += c.len_utf8();
        }
    }
    (masked, nums)
}

/// When `text` and `src` differ in numbers only, `dest` with `src`'s numbers
/// replaced by `text`'s (in order of appearance in `src`).
pub fn adapt_numbers(text: &str, src: &str, dest: &str) -> Option<String> {
    let (mt, nt) = mask_numbers(text);
    let (ms, ns) = mask_numbers(src);
    if mt != ms || nt.is_empty() || nt == ns {
        return None;
    }
    let (_, nd) = mask_numbers(dest);
    // Every number of the source must appear in the translation, once each.
    let mut out = String::new();
    let mut rest = dest;
    let mut used = vec![false; ns.len()];
    for n in nd {
        let pos = rest.find(n)?;
        out.push_str(&rest[..pos]);
        let k = ns.iter().enumerate().position(|(k, s)| !used[k] && *s == n)?;
        used[k] = true;
        out.push_str(nt[k]);
        rest = &rest[pos + n.len()..];
    }
    out.push_str(rest);
    used.iter().all(|u| *u).then_some(out)
}

impl Dictionary {
    fn word_index(&self) -> &WordIndex {
        self.words.get_or_init(|| {
            let mut idx: HashMap<String, Vec<u32>> = HashMap::new();
            for (i, e) in self.entries.iter().enumerate() {
                #[expect(clippy::cast_possible_truncation, reason = "fewer than 4G entries")]
                let i = i as u32;
                let mut seen: Vec<String> = words(&e.source).collect();
                seen.sort_unstable();
                seen.dedup();
                for w in seen {
                    idx.entry(w).or_default().push(i);
                }
            }
            WordIndex(idx)
        })
    }

    /// Builds the indexes of the heuristic search now (they are built on first use otherwise).
    pub fn warm(&self) {
        self.word_index();
        self.number_index();
    }

    fn number_index(&self) -> &NumberIndex {
        self.numbers.get_or_init(|| {
            let mut idx: HashMap<String, Vec<u32>> = HashMap::new();
            for (i, e) in self.entries.iter().enumerate() {
                let (masked, nums) = mask_numbers(&e.source);
                if !nums.is_empty() {
                    #[expect(clippy::cast_possible_truncation, reason = "fewer than 4G entries")]
                    idx.entry(masked).or_default().push(i as u32);
                }
            }
            NumberIndex(idx)
        })
    }

    /// The translation of a pair differing from `text` in numbers only, with
    /// `text`'s numbers.
    pub fn numbers_match(&self, text: &str) -> Option<(&DictEntry, String)> {
        let (masked, nums) = mask_numbers(text);
        if nums.is_empty() {
            return None;
        }
        self.number_index().0.get(&masked)?.iter().find_map(|&i| {
            let e = &self.entries[i as usize];
            adapt_numbers(text, &e.source, &e.dest).map(|d| (e, d))
        })
    }

    /// What [`Self::apply_heuristic`] writes for `source`: the translation
    /// of the most similar pair scoring at least `min_score` (an exact match
    /// scores 1, a pair differing in numbers only 0.99, with the numbers
    /// adapted), and its score.
    pub fn heuristic_translation(
        &self,
        source: &str,
        record: Option<(xbolt_esp::Sig, xbolt_esp::Sig)>,
        min_score: f32,
        adapt: &super::markup::Adapt,
    ) -> Option<HeuristicMatch> {
        if source.trim().is_empty() {
            return None;
        }
        if let Some((dest, _, by_markup)) = self.translation(source, record, adapt) {
            let score = if by_markup {
                f32::from(super::markup::MARKUP_PERCENT) / 100.0
            } else {
                1.0
            };
            return Some(HeuristicMatch { dest, score });
        }
        if let Some((_, dest)) = self.numbers_match(source) {
            return Some(HeuristicMatch {
                dest: adapt.text(&dest, source, false),
                score: 0.99,
            });
        }
        let best = self.similar(source, 1, min_score).into_iter().next()?;
        Some(HeuristicMatch {
            dest: adapt.text(&best.dest, source, false),
            score: best.score,
        })
    }

    /// Up to `limit` pairs similar to `text`, best first, scoring at least `min_score`.
    pub fn similar(&self, text: &str, limit: usize, min_score: f32) -> Vec<Suggestion<'_>> {
        let idx = self.word_index();
        let mut shared: HashMap<u32, u32> = HashMap::new();
        // The first words of a long text select its candidates well enough.
        for w in words(text).take(200) {
            if let Some(ids) = idx.0.get(&w)
                && ids.len() <= MAX_POSTINGS
            {
                for &i in ids {
                    *shared.entry(i).or_default() += 1;
                }
            }
        }
        let mut cands: Vec<(u32, u32)> = shared.into_iter().collect();
        cands.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        cands.truncate(MAX_SCORED);

        let mut out: Vec<Suggestion<'_>> = Vec::new();
        if let Some((e, dest)) = self.numbers_match(text) {
            out.push(Suggestion {
                entry: e,
                score: 0.99,
                dest,
                numbers_only: true,
            });
        }
        let text_len = text.chars().count();
        for (i, _) in cands {
            let e = &self.entries[i as usize];
            // The length difference bounds the score: skip what cannot reach `min_score`.
            let len = e.source.chars().count();
            let max = text_len.max(len).max(1);
            #[expect(clippy::cast_precision_loss, reason = "a score bound")]
            let bound = 1.0 - text_len.abs_diff(len) as f32 / max as f32;
            if bound < min_score {
                continue;
            }
            let adapted = adapt_numbers(text, &e.source, &e.dest);
            let numbers_only = adapted.is_some();
            let score = if numbers_only {
                0.99
            } else {
                similarity(text, &e.source)
            };
            if score < min_score || out.iter().any(|s| s.entry.source == e.source && s.entry.dest == e.dest) {
                continue;
            }
            out.push(Suggestion {
                entry: e,
                score,
                dest: adapted.unwrap_or_else(|| e.dest.clone()),
                numbers_only,
            });
        }
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out.truncate(limit);
        out
    }

    /// Translates open, untranslated entries with [`Self::heuristic_translation`].
    /// Returns the number of entries changed.
    pub fn apply_heuristic(&self, entries: &mut [Entry], min_score: f32, adapt: &super::markup::Adapt) -> usize {
        self.warm();
        entries
            .par_iter_mut()
            .filter(|e| e.is_open() && e.status == Status::Untranslated)
            .map(
                |e| match self.heuristic_translation(&e.source, e.record, min_score, adapt) {
                    Some(m) => {
                        m.apply(e);
                        1
                    }
                    None => 0,
                },
            )
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::Params;

    fn dict() -> Dictionary {
        let mut d = Dictionary::new();
        let e = |s: &str, t: &str| DictEntry {
            source: s.into(),
            dest: t.into(),
            params: Params(Params::TRANSLATED),
            ..DictEntry::default()
        };
        d.extend([
            e(
                "Deals 10 points of fire damage for 5 seconds.",
                "5秒間、10ポイントの炎ダメージを与える。",
            ),
            e("Iron Sword of Burning", "燃焼の鉄の剣"),
            e("Steel Sword of Burning", "燃焼の鋼鉄の剣"),
        ]);
        d
    }

    #[test]
    fn numbers_only_difference_is_adapted() {
        let d = dict();
        let s = d.similar("Deals 25 points of fire damage for 8 seconds.", 3, 0.5);
        assert!(s[0].numbers_only);
        assert_eq!(s[0].dest, "8秒間、25ポイントの炎ダメージを与える。");
    }

    #[test]
    fn similar_ranks_by_distance() {
        let d = dict();
        let s = d.similar("Iron Sword of Burning ", 3, 0.5);
        assert_eq!(s[0].entry.dest, "燃焼の鉄の剣");
        assert!(s[0].score > s[1].score);
        assert!(!s[0].numbers_only);
    }

    #[test]
    fn heuristic_apply_keeps_the_score() {
        let d = dict();
        let mut entries = vec![
            Entry::new("Deals 3 points of fire damage for 1 seconds.", ""),
            Entry::new("Iron Sword of Freezing", ""),
            Entry::new("Iron Sword of Burning", ""),
            Entry::new("Something else entirely", ""),
        ];
        assert_eq!(
            d.apply_heuristic(&mut entries, 0.7, &super::super::markup::Adapt::default()),
            3
        );
        assert_eq!(entries[0].dest, "1秒間、3ポイントの炎ダメージを与える。");
        assert_eq!(entries[0].status, Status::Partial);
        assert_eq!(entries[0].match_percent, Some(99));
        // Similar, not equal: the closest pair's translation, to review.
        assert_eq!(entries[1].dest, "燃焼の鉄の剣");
        assert_eq!(entries[1].status, Status::Partial);
        assert!(entries[1].match_percent.is_some_and(|p| (70..99).contains(&p)));
        assert_eq!(entries[2].status, Status::Translated);
        assert_eq!(entries[2].match_percent, Some(100));
        assert_eq!(entries[3].status, Status::Untranslated);
        // Editing clears the score.
        entries[1].set_translation("凍結の鉄の剣", Status::Translated);
        assert_eq!(entries[1].match_percent, None);
    }

    #[test]
    fn long_texts_are_compared_by_words() {
        let a = "word ".repeat(3000);
        let b = format!("{a}other");
        let t = std::time::Instant::now();
        let s = similarity(&a, &b);
        assert!(s > 0.99 && s < 1.0, "{s}");
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn adapt_requires_all_numbers() {
        assert_eq!(
            adapt_numbers("x 2 y", "x 1 y", "エックス 1 ワイ").as_deref(),
            Some("エックス 2 ワイ")
        );
        assert_eq!(adapt_numbers("x 2 y", "x 1 y", "エックス ワイ"), None);
        assert_eq!(adapt_numbers("x 1 y", "x 1 y", "エックス 1 ワイ"), None);
    }
}
