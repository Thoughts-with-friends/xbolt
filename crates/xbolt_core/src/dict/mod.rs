//! Dictionaries: translations reused across mods, as xTranslator stores them.
//!
//! [`Dictionary::load_dir`] imports a whole directory (such as xTranslator's
//! `UserDictionaries`) in parallel: `.sst` and `.xml` files, recursively,
//! vocabulary caches (`.cache`, see [`vocabulary`]) and ESP-ESM Translator
//! dictionaries (`.eet`, see [`eet`]).

mod cache;
pub mod eet;
pub mod heuristic;
pub mod import;
pub mod markup;
pub mod pair;
pub mod sst;
pub mod vocabulary;
pub mod xml;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use rayon::prelude::*;
use xbolt_esp::Sig;

use crate::{Entry, Error, Game, Result, Status};

/// xTranslator string flags (`sStrParams`), one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Params(pub u8);

impl Params {
    pub const TRANSLATED: u8 = 1 << 0;
    pub const LOCKED: u8 = 1 << 1;
    pub const INCOMPLETE: u8 = 1 << 2;
    pub const VALIDATED: u8 = 1 << 3;
    pub const OLD_DATA: u8 = 1 << 6;
    pub const PENDING: u8 = 1 << 7;

    /// The params for an entry status.
    pub const fn from_status(s: Status) -> Self {
        Self(match s {
            Status::Untranslated => 0,
            Status::Translated => Self::TRANSLATED,
            Status::Machine | Status::Partial => Self::INCOMPLETE,
            Status::Validated => Self::TRANSLATED | Self::VALIDATED,
            Status::Locked => Self::LOCKED,
        })
    }
}

/// One dictionary pair.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DictEntry {
    /// String list index: 0 STRINGS, 1 DLSTRINGS, 2 ILSTRINGS.
    pub list: u8,
    pub form_id: u32,
    pub record: Option<[u8; 4]>,
    pub field: Option<[u8; 4]>,
    /// Id in the string table (localized plugins); 0 when unknown.
    pub string_id: u32,
    /// The 0-based occurrence of the field in its record (xTranslator's
    /// index, checked against plugins translated with its dictionaries).
    pub index: u16,
    /// Editor id of the record (XML dictionaries).
    pub edid: Option<String>,
    pub params: Params,
    pub source: String,
    pub dest: String,
}

/// A dictionary file that was imported.
#[derive(Clone, Debug)]
pub struct DictFile {
    pub path: PathBuf,
    pub entries: usize,
    /// `(source, dest)` languages, from the XML header or the
    /// `<name>_<source>_<dest>.sst` file name.
    pub languages: Option<(String, String)>,
}

/// A searchable set of dictionary pairs.
#[derive(Clone, Default)]
pub struct Dictionary {
    entries: Vec<DictEntry>,
    /// Source text → indices into `entries`.
    exact: HashMap<String, Vec<u32>>,
    /// Lowercased, trimmed source text → indices into `entries`.
    loose: HashMap<String, Vec<u32>>,
    /// Word → entries, built on first use by the heuristic search.
    words: std::sync::OnceLock<heuristic::WordIndex>,
    /// Source with numbers masked → entries with numbers, built on first use.
    numbers: std::sync::OnceLock<heuristic::NumberIndex>,
    /// Source without tags and whitespace ([`markup::plain_key`]) → entries
    /// with tags, built on first use.
    markup: std::sync::OnceLock<HashMap<String, Vec<u32>>>,
    /// Entries sorted by source, built on first use: texts cut short with
    /// `...` are found by their start.
    sorted: std::sync::OnceLock<Vec<u32>>,
    pub files: Vec<DictFile>,
}

impl std::fmt::Debug for Dictionary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dictionary")
            .field("entries", &self.entries.len())
            .field("files", &self.files.len())
            .finish()
    }
}

/// Splits `<name>_<source>_<dest>.<ext>` into its languages.
pub fn languages_from_file_name(path: &Path) -> Option<(String, String)> {
    let stem = path.file_stem()?.to_str()?;
    let mut parts = stem.rsplitn(3, '_');
    let dest = parts.next()?;
    let source = parts.next()?;
    parts.next()?;
    // `english` (Skyrim) or `en` (the Fallouts, Starfield).
    let (source, dest) = (crate::language_name(source), crate::language_name(dest));
    let known = |l: &str| crate::LANGUAGES.contains(&l);
    (known(&source) && known(&dest)).then_some((source, dest))
}

/// `(source, dest)` language names.
pub type LanguagePair = (String, String);

/// Reads one dictionary file (`.sst`, `.xml`, a vocabulary `.cache`, an
/// ESP-ESM Translator `.eet`, or an OpenMW `.cel`/`.top`/`.mrk`).
///
/// # Errors
/// On I/O failure or malformed data.
pub fn read_file(path: &Path) -> Result<(Vec<DictEntry>, Option<LanguagePair>)> {
    let bytes = std::fs::read(path).map_err(Error::io(path))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "sst" => Ok((sst::parse(&bytes, path)?, languages_from_file_name(path))),
        vocabulary::CACHE_EXTENSION => Ok((vocabulary::parse_cache(&bytes, path)?, languages_from_file_name(path))),
        eet::EXTENSION => Ok((eet::parse(&bytes, path)?, eet::languages(path))),
        e if pair::OPENMW_EXTENSIONS.contains(&e) => Ok((pair::parse_openmw(&bytes, path)?, None)),
        "xml" => {
            let text = crate::text::decode(&bytes).0;
            let (params, entries) = xml::parse(&text, path)?;
            let langs = (!params.source.is_empty() && !params.dest.is_empty())
                .then(|| (params.source.to_ascii_lowercase(), params.dest.to_ascii_lowercase()))
                .or_else(|| languages_from_file_name(path));
            Ok((entries, langs))
        }
        _ => Err(Error::Unsupported { path: path.to_owned() }),
    }
}

/// The dictionary files under `dir` that [`Dictionary::load_dir`] imports:
/// `.sst`, `.xml`, `.cache`, `.eet` and OpenMW's, sorted. With `game`,
/// ESP-ESM Translator dictionaries named for another game are left out.
pub fn files_in(dir: &Path, game: Option<Game>) -> Vec<PathBuf> {
    let other_game = |p: &Path| {
        game.is_some_and(|g| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case(eet::EXTENSION))
                && (eet::game(p).is_some_and(|x| x != g) || eet::names_unsupported_game(p))
        })
    };
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["sst", "xml", vocabulary::CACHE_EXTENSION, eet::EXTENSION]
                    .iter()
                    .chain(pair::OPENMW_EXTENSIONS)
                    .any(|x| e.eq_ignore_ascii_case(x))
            })
        })
        .filter(|p| !other_game(p))
        .collect();
    files.sort();
    files
}

impl Dictionary {
    /// An empty dictionary.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of pairs.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is no pair.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// All pairs.
    pub fn entries(&self) -> &[DictEntry] {
        &self.entries
    }

    /// Imports every `.sst`, `.xml` and `.cache` under `dir`, in parallel. When `languages`
    /// is given, files whose languages are known and differ are skipped. With
    /// `game`, ESP-ESM Translator dictionaries named for another game are
    /// skipped (it keeps those of all games in one folder).
    /// Returns the files that failed.
    pub fn load_dir(&mut self, dir: &Path, languages: Option<(&str, &str)>, game: Option<Game>) -> Vec<Error> {
        self.load_files(&files_in(dir, game), languages, game, "")
    }

    /// Imports the given dictionary files, in parallel. See [`Self::load_dir`]
    /// (files picked by hand are taken whatever game they are named for).
    ///
    /// Translated plugins among `files` are read in `plugin_lang` (the
    /// language they are in) and `game` (else their own, or Skyrim SE): see
    /// [`pair::translated_plugin`].
    pub fn load_files(
        &mut self,
        files: &[PathBuf],
        languages: Option<(&str, &str)>,
        game: Option<Game>,
        plugin_lang: &str,
    ) -> Vec<Error> {
        let results: Vec<_> = files
            .par_iter()
            .map(|p| {
                let r = if pair::is_plugin(p) {
                    crate::Document::open(p, game.unwrap_or_default(), plugin_lang)
                        .map(|d| (pair::translated_plugin(&d), None))
                } else {
                    read_file(p)
                };
                (p, r)
            })
            .collect();
        let mut errors = Vec::new();
        for (path, r) in results {
            match r {
                Ok((entries, langs)) => {
                    if let (Some((fs, fd)), Some((s, d))) = (&langs, languages)
                        && (!fs.eq_ignore_ascii_case(s) || !fd.eq_ignore_ascii_case(d))
                    {
                        continue;
                    }
                    self.files.push(DictFile {
                        path: path.clone(),
                        entries: entries.len(),
                        languages: langs,
                    });
                    self.extend(entries);
                }
                Err(e) => errors.push(e),
            }
        }
        errors
    }

    /// Adds pairs.
    pub fn extend(&mut self, entries: impl IntoIterator<Item = DictEntry>) {
        self.words = std::sync::OnceLock::new();
        self.numbers = std::sync::OnceLock::new();
        self.markup = std::sync::OnceLock::new();
        self.sorted = std::sync::OnceLock::new();
        for e in entries {
            #[expect(clippy::cast_possible_truncation, reason = "fewer than 4G entries")]
            let i = self.entries.len() as u32;
            // Pairs of unknown source (translated plugins) are found by id only.
            if !e.source.is_empty() {
                self.exact.entry(e.source.clone()).or_default().push(i);
                self.loose.entry(normalize(&e.source)).or_default().push(i);
            }
            self.entries.push(e);
        }
    }

    /// Moves all pairs and files of `other` into this dictionary.
    pub fn merge(&mut self, other: Self) {
        self.files.extend(other.files);
        self.extend(other.entries);
    }

    /// Removes everything.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The distinct translations of `source`, most frequent first. Entries
    /// with the same record and field as `record` rank first.
    pub fn candidates(&self, source: &str, record: Option<(Sig, Sig)>) -> Vec<&DictEntry> {
        let ids = self.exact.get(source).or_else(|| self.loose.get(&normalize(source)));
        let Some(ids) = ids else { return Vec::new() };
        let mut counts: HashMap<&str, (usize, bool, u32)> = HashMap::new();
        for &i in ids {
            let e = &self.entries[i as usize];
            if e.params.0 & Params::INCOMPLETE != 0 && ids.len() > 1 {
                continue;
            }
            let same = record.is_some_and(|(r, f)| e.record == Some(r.0) && e.field == Some(f.0));
            let c = counts.entry(&e.dest).or_insert((0, false, i));
            c.0 += 1;
            c.1 |= same;
        }
        let mut v: Vec<_> = counts.into_values().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(&a.0)).then(a.2.cmp(&b.2)));
        v.into_iter().map(|(_, _, i)| &self.entries[i as usize]).collect()
    }

    /// The best translation of `source`, if any.
    pub fn lookup(&self, source: &str, record: Option<(Sig, Sig)>) -> Option<&DictEntry> {
        self.candidates(source, record).into_iter().next()
    }

    fn markup_index(&self) -> &HashMap<String, Vec<u32>> {
        self.markup.get_or_init(|| {
            let mut idx: HashMap<String, Vec<u32>> = HashMap::new();
            for (i, e) in self.entries.iter().enumerate() {
                if let Some(key) = markup::markup_key(&e.source) {
                    #[expect(clippy::cast_possible_truncation, reason = "fewer than 4G entries")]
                    idx.entry(key).or_default().push(i as u32);
                }
            }
            idx
        })
    }

    /// A pair with the same words as `source` (a text with tags) in other
    /// markup; one of the same record and field first.
    pub fn lookup_markup(&self, source: &str, record: Option<(Sig, Sig)>) -> Option<&DictEntry> {
        let ids = self.markup_index().get(&markup::markup_key(source)?)?;
        let same = |e: &DictEntry| record.is_some_and(|(r, f)| e.record == Some(r.0) && e.field == Some(f.0));
        let entries = ids.iter().map(|&i| &self.entries[i as usize]);
        entries.clone().find(|e| same(e)).or_else(|| entries.clone().next())
    }

    /// Which tags of this dictionary became which in texts with tags (and
    /// no exact match) of a document: see [`markup::TagMap`].
    pub fn learn_tags<'a>(&self, sources: impl IntoIterator<Item = (&'a str, Option<(Sig, Sig)>)>) -> markup::TagMap {
        let pairs: Vec<(&str, &str)> = sources
            .into_iter()
            .filter(|(s, r)| markup::has_markup(s) && self.lookup(s, *r).is_none())
            .filter_map(|(s, r)| self.lookup_markup(s, r).map(|d| (d.source.as_str(), s)))
            .collect();
        markup::TagMap::learn(pairs)
    }

    /// The translation of a text cut short with `...` (quest objectives made
    /// from journal entries, say): that of the one text it starts, if all
    /// pairs starting so agree.
    pub fn lookup_truncated(&self, source: &str) -> Option<&DictEntry> {
        /// Shorter starts match too many texts.
        const MIN: usize = 12;
        let stem = source.trim_end().strip_suffix("...")?.trim_end();
        if stem.chars().count() < MIN {
            return None;
        }
        let sorted = self.sorted.get_or_init(|| {
            let mut v: Vec<u32> = (0..self.entries.len())
                .filter(|&i| !self.entries[i].source.is_empty())
                .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
                .collect();
            v.sort_by(|a, b| self.entries[*a as usize].source.cmp(&self.entries[*b as usize].source));
            v
        });
        let start = sorted.partition_point(|&i| self.entries[i as usize].source.as_str() < stem);
        let mut found: Option<&DictEntry> = None;
        for &i in &sorted[start..] {
            let e = &self.entries[i as usize];
            if !e.source.starts_with(stem) {
                break;
            }
            match found {
                Some(f) if f.dest != e.dest => return None,
                Some(_) => {}
                None => found = Some(e),
            }
        }
        found
    }

    /// The translation of `source` from an exact match, or else from a pair
    /// with the same words in other markup (then with the document's tags),
    /// or of the text it is cut from; fitted by `adapt`; and whether it is to
    /// review (markup or cut).
    pub fn translation(
        &self,
        source: &str,
        record: Option<(Sig, Sig)>,
        adapt: &markup::Adapt,
    ) -> Option<(String, Status, bool)> {
        if let Some(d) = self.lookup(source, record) {
            let status = if d.params.0 & Params::INCOMPLETE != 0 {
                Status::Partial
            } else {
                Status::Translated
            };
            return Some((
                adapt.text(&adapt_case(source, &d.source, &d.dest), source, false),
                status,
                false,
            ));
        }
        if let Some(d) = self.lookup_markup(source, record) {
            return Some((adapt.text(&d.dest, source, true), Status::Partial, true));
        }
        let d = self.lookup_truncated(source)?;
        Some((adapt.text(&d.dest, source, false), Status::Partial, true))
    }

    /// Translates open, untranslated entries (all open entries when `overwrite`)
    /// that have an exact match, or a match ignoring markup (see
    /// [`Self::translation`]; those to review). Returns the number of entries changed.
    pub fn apply(&self, entries: &mut [Entry], overwrite: bool, adapt: &markup::Adapt) -> usize {
        entries
            .par_iter_mut()
            .filter(|e| e.is_open() && (overwrite || e.status == Status::Untranslated))
            .map(|e| {
                let Some((dest, status, by_markup)) = self.translation(&e.source, e.record, adapt) else {
                    return 0;
                };
                e.set_translation(dest, status);
                if by_markup {
                    e.match_percent = Some(markup::MARKUP_PERCENT);
                }
                1
            })
            .sum()
    }

    /// Builds a glossary of short pairs (terms of up to `max_words` words) for
    /// prompting LLMs with consistent terminology.
    pub fn glossary(&self, max_words: usize) -> Glossary {
        let mut seen = HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            let s = e.source.trim();
            if s.len() < 3 || s.split_whitespace().count() > max_words || s == e.dest.trim() {
                continue;
            }
            if s.contains(['<', '%', '\n']) {
                continue;
            }
            seen.entry(s.to_lowercase()).or_insert(i);
        }
        let mut terms: Vec<(String, String)> = seen
            .into_values()
            .map(|i| {
                (
                    self.entries[i].source.trim().to_owned(),
                    self.entries[i].dest.trim().to_owned(),
                )
            })
            .collect();
        terms.sort();
        Glossary::new(terms)
    }

    /// Dictionary pairs made from translated entries (for SST/XML export).
    pub fn entries_from(entries: &[Entry]) -> Vec<DictEntry> {
        entries
            .iter()
            .filter(|e| e.status.is_done() && !e.dest.is_empty())
            .map(|e| {
                let id = e.id.unwrap_or_default();
                DictEntry {
                    list: e.list as u8,
                    form_id: id.form_id,
                    record: e.record.map(|(r, _)| r.0),
                    field: e.record.map(|(_, f)| f.0),
                    string_id: id.string_id,
                    index: id.index,
                    edid: e.edid.clone(),
                    params: Params::from_status(e.status),
                    source: e.source.clone(),
                    dest: e.dest.clone(),
                }
            })
            .collect()
    }
}

fn normalize(s: &str) -> String {
    s.trim().to_lowercase()
}

/// When a loose match differs in case only by the first letter, keep the
/// case of the entry (`iron sword` vs `Iron Sword`) for caseful scripts.
fn adapt_case(src: &str, dict_src: &str, dest: &str) -> String {
    if src == dict_src || src.trim() == dict_src.trim() {
        return dest.to_owned();
    }
    let lower = src.chars().next().is_some_and(char::is_lowercase);
    let dict_upper = dict_src.chars().next().is_some_and(char::is_uppercase);
    if lower && dict_upper {
        let mut c = dest.chars();
        if let Some(f) = c.next() {
            return f.to_lowercase().chain(c).collect();
        }
    }
    dest.to_owned()
}

/// Terms found in texts by an Aho-Corasick automaton (case-insensitive, whole words).
pub struct Glossary {
    terms: Vec<(String, String)>,
    automaton: Option<AhoCorasick>,
}

impl std::fmt::Debug for Glossary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Glossary").field("terms", &self.terms.len()).finish()
    }
}

impl Glossary {
    /// Builds a glossary from `(source, dest)` terms.
    pub fn new(terms: Vec<(String, String)>) -> Self {
        let automaton = AhoCorasickBuilder::new()
            .ascii_case_insensitive(true)
            .match_kind(MatchKind::LeftmostLongest)
            .build(terms.iter().map(|(s, _)| s.as_str()))
            .ok();
        Self { terms, automaton }
    }

    /// Number of terms.
    pub fn len(&self) -> usize {
        self.terms.len()
    }

    /// Whether there is no term.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// The terms occurring in `text` as whole words, at most `limit`.
    pub fn find(&self, text: &str, limit: usize) -> Vec<(&str, &str)> {
        let Some(ac) = &self.automaton else { return Vec::new() };
        let b = text.as_bytes();
        let is_word = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_alphanumeric());
        let mut out: Vec<(&str, &str)> = Vec::new();
        for m in ac.find_iter(text) {
            if (m.start() > 0 && is_word(m.start() - 1)) || is_word(m.end()) {
                continue;
            }
            let (s, d) = &self.terms[m.pattern().as_usize()];
            if !out.iter().any(|(x, _)| *x == s) {
                out.push((s, d));
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_cut_short_takes_the_translation_of_its_whole() {
        let mut d = Dictionary::new();
        let e = |s: &str, t: &str| DictEntry {
            source: s.into(),
            dest: t.into(),
            ..DictEntry::default()
        };
        d.extend([
            e(
                "I found Mehra Milo in the back of the library.",
                "図書館の奥でメーラ・ミロを見つけた。",
            ),
            e(
                "Mehra Milo says copies of the book are rare.",
                "本の写しは珍しいとメーラ・ミロは言う。",
            ),
            e(
                "Mehra Milo says copies of the scroll are rare.",
                "巻物の写しは珍しいとメーラ・ミロは言う。",
            ),
        ]);
        let t = d.translation("I found Mehra Milo in the...", None, &markup::Adapt::default());
        assert_eq!(
            t,
            Some(("図書館の奥でメーラ・ミロを見つけた。".into(), Status::Partial, true))
        );
        // Two texts start so: none is taken.
        assert!(d.lookup_truncated("Mehra Milo says copies of the...").is_none());
        // Too short a start.
        assert!(d.lookup_truncated("I found...").is_none());
    }

    fn dict() -> Dictionary {
        let mut d = Dictionary::new();
        let e = |s: &str, t: &str, rec: Option<&[u8; 4]>| DictEntry {
            source: s.into(),
            dest: t.into(),
            record: rec.copied(),
            field: rec.map(|_| *b"FULL"),
            params: Params(Params::TRANSLATED),
            ..DictEntry::default()
        };
        d.extend([
            e("Iron Sword", "鉄の剣", Some(b"WEAP")),
            e("Iron Sword", "アイアンソード", None),
            e("Iron Sword", "アイアンソード", None),
            e("Whiterun", "ホワイトラン", None),
            e("Dragonborn", "ドラゴンボーン", None),
        ]);
        d
    }

    #[test]
    fn lookup_prefers_same_field_then_frequency() {
        let d = dict();
        assert_eq!(d.lookup("Iron Sword", None).unwrap().dest, "アイアンソード");
        let weap = Some((Sig::new("WEAP"), Sig::new("FULL")));
        assert_eq!(d.lookup("Iron Sword", weap).unwrap().dest, "鉄の剣");
        assert_eq!(d.lookup("  iron sword ", None).unwrap().dest, "アイアンソード");
    }

    #[test]
    fn apply_respects_status() {
        let d = dict();
        let mut entries = vec![
            Entry::new("Whiterun", "a"),
            Entry::new("Unknown", "b"),
            Entry::new("Dragonborn", "c"),
        ];
        entries[2].status = Status::Locked;
        assert_eq!(d.apply(&mut entries, false, &markup::Adapt::default()), 1);
        assert_eq!(entries[0].dest, "ホワイトラン");
        assert_eq!(entries[0].status, Status::Translated);
        assert_eq!(entries[2].dest, "Dragonborn");
    }

    #[test]
    fn glossary_whole_words() {
        let g = dict().glossary(3);
        let found = g.find("Travel to whiterun, Dragonborn. Whiterunner", 10);
        assert_eq!(found, [("Whiterun", "ホワイトラン"), ("Dragonborn", "ドラゴンボーン")]);
    }

    #[test]
    fn languages_from_names() {
        assert_eq!(
            languages_from_file_name(Path::new("Skyrim_english_japanese.sst")),
            Some(("english".into(), "japanese".into()))
        );
        assert_eq!(languages_from_file_name(Path::new("My_Mod.sst")), None);
    }
}
