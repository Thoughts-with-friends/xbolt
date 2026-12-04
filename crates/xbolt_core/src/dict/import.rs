//! Importing a translation: the pairs of one dictionary file (usually the
//! `.sst` saved with an earlier version of the same mod) applied to a document
//! by where the strings are and/or by their source text, as xTranslator's
//! "Import translation" does.

use std::collections::HashMap;

use super::{DictEntry, Params};
use crate::{Entry, Status};

/// How pairs find their strings (xTranslator's import modes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ImportMode {
    /// Same form id (without its master index), record, field and occurrence;
    /// the source text may differ (then marked "to review").
    FormId,
    /// Same form id (master index included), record, field, occurrence and source text.
    FormIdStrict,
    /// Same form id (without its master index), record, field, occurrence and source text.
    #[default]
    FormIdRelaxed,
    /// Same source text, wherever it is.
    StringsOnly,
    /// Same editor id, record, field and occurrence; the source text may differ.
    Edid,
    /// Same editor id, record, field, occurrence and source text.
    EdidStrings,
}

impl ImportMode {
    pub const ALL: [Self; 6] = [
        Self::FormIdRelaxed,
        Self::FormIdStrict,
        Self::FormId,
        Self::StringsOnly,
        Self::EdidStrings,
        Self::Edid,
    ];

    /// Whether the source texts must be equal.
    pub const fn checks_source(self) -> bool {
        !matches!(self, Self::FormId | Self::Edid)
    }
}

/// How an import goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportOptions {
    pub mode: ImportMode,
    /// Also replace translations already there (locked strings stay).
    pub overwrite: bool,
    /// Reset every string (but locked ones) to untranslated first.
    pub reset: bool,
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Strings translated.
    pub applied: usize,
    /// Pairs of the file that matched no string.
    pub unused: usize,
}

/// Where a string is, as a lookup key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key<'a> {
    /// Form id, record, field, occurrence.
    Form(u32, [u8; 4], [u8; 4], u16),
    /// Editor id, record, field, occurrence.
    Edid(&'a str, [u8; 4], [u8; 4], u16),
    /// String table and id (string table files).
    Table(u8, u32),
    Source(&'a str),
}

const fn form(id: u32, mode: ImportMode) -> u32 {
    if matches!(mode, ImportMode::FormIdStrict) {
        id
    } else {
        id & 0x00FF_FFFF
    }
}

fn pair_key(p: &DictEntry, mode: ImportMode) -> Option<Key<'_>> {
    let rf = p.record.zip(p.field);
    match mode {
        // A pair of unknown source has no text to match.
        ImportMode::StringsOnly => (!p.source.is_empty()).then_some(Key::Source(&p.source)),
        ImportMode::Edid | ImportMode::EdidStrings => {
            let (r, f) = rf?;
            Some(Key::Edid(p.edid.as_deref()?, r, f, p.index))
        }
        _ => match rf {
            Some((r, f)) if p.form_id != 0 => Some(Key::Form(form(p.form_id, mode), r, f, p.index)),
            _ if p.string_id != 0 => Some(Key::Table(p.list, p.string_id)),
            _ => None,
        },
    }
}

fn entry_key(e: &Entry, mode: ImportMode) -> Option<Key<'_>> {
    let rf = e.record.map(|(r, f)| (r.0, f.0));
    let id = e.id.unwrap_or_default();
    match mode {
        ImportMode::StringsOnly => Some(Key::Source(&e.source)),
        ImportMode::Edid | ImportMode::EdidStrings => {
            let (r, f) = rf?;
            Some(Key::Edid(e.edid.as_deref()?, r, f, id.index))
        }
        _ => match rf {
            Some((r, f)) if id.form_id != 0 => Some(Key::Form(form(id.form_id, mode), r, f, id.index)),
            None if id.string_id != 0 => Some(Key::Table(e.list as u8, id.string_id)),
            _ => None,
        },
    }
}

/// The status a pair's flags give.
fn status_of(p: &DictEntry) -> Status {
    let f = p.params.0;
    if f & Params::LOCKED != 0 {
        Status::Locked
    } else if f & Params::INCOMPLETE != 0 {
        Status::Partial
    } else if f & Params::VALIDATED != 0 {
        Status::Validated
    } else {
        Status::Translated
    }
}

/// Applies `pairs` to `entries` (see [`ImportOptions`]).
pub fn import(entries: &mut [Entry], pairs: &[DictEntry], opts: ImportOptions) -> ImportReport {
    if opts.reset {
        for e in entries.iter_mut().filter(|e| e.status != Status::Locked) {
            e.reset();
        }
    }
    // The first pair of a key wins, as in a dictionary lookup.
    let mut by_key: HashMap<Key<'_>, usize> = HashMap::new();
    for (i, p) in pairs.iter().enumerate() {
        if let Some(k) = pair_key(p, opts.mode) {
            by_key.entry(k).or_insert(i);
        }
    }
    let mut used = vec![false; pairs.len()];
    let mut report = ImportReport::default();
    for e in entries.iter_mut() {
        if e.status == Status::Locked || (!opts.overwrite && e.status != Status::Untranslated) {
            continue;
        }
        let Some(&i) = entry_key(e, opts.mode).and_then(|k| by_key.get(&k)) else {
            continue;
        };
        let p = &pairs[i];
        // A pair of unknown source (a translated plugin) is taken as of this text.
        let same_source = p.source == e.source || p.source.is_empty();
        if opts.mode.checks_source() && !same_source {
            continue;
        }
        used[i] = true;
        // A translation of another source text needs a look.
        let status = if same_source { status_of(p) } else { Status::Partial };
        e.set_translation(p.dest.clone(), status);
        report.applied += 1;
    }
    report.unused = used.iter().filter(|u| !**u).count();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StringId, esp::Sig};

    fn entry(src: &str, form_id: u32, field: &[u8; 4], index: u16, edid: &str) -> Entry {
        let mut e = Entry::new(src, "");
        e.record = Some((Sig(*b"QUST"), Sig(*field)));
        e.edid = Some(edid.into());
        e.id = Some(StringId {
            form_id,
            index,
            string_id: 0,
        });
        e
    }

    fn pair(src: &str, dest: &str, form_id: u32, field: &[u8; 4], index: u16, edid: &str) -> DictEntry {
        DictEntry {
            form_id,
            record: Some(*b"QUST"),
            field: Some(*field),
            index,
            edid: Some(edid.into()),
            source: src.into(),
            dest: dest.into(),
            ..DictEntry::default()
        }
    }

    fn doc() -> Vec<Entry> {
        vec![
            entry("Find the sword", 0x0100_0D62, b"FULL", 0, "MQ01"),
            entry("Talk to Esbern", 0x0100_0D62, b"NNAM", 0, "MQ01"),
            entry("Talk to the Jarl", 0x0100_0D62, b"NNAM", 1, "MQ01"),
        ]
    }

    fn pairs() -> Vec<DictEntry> {
        vec![
            // From an earlier version: the master index was 2, a text changed.
            pair("Find the sword", "剣を探す", 0x0200_0D62, b"FULL", 0, "MQ01"),
            pair("Talk to Esbern", "エズバーンと話す", 0x0200_0D62, b"NNAM", 0, "MQ01"),
            pair(
                "Talk to the Jarl of Whiterun",
                "ホワイトランの首長と話す",
                0x0200_0D62,
                b"NNAM",
                1,
                "MQ01",
            ),
        ]
    }

    fn run(mode: ImportMode) -> (Vec<Entry>, ImportReport) {
        let mut d = doc();
        let r = import(
            &mut d,
            &pairs(),
            ImportOptions {
                mode,
                ..Default::default()
            },
        );
        (d, r)
    }

    #[test]
    fn modes() {
        let (d, r) = run(ImportMode::FormIdRelaxed);
        assert_eq!((r.applied, r.unused), (2, 1));
        assert_eq!(d[1].dest, "エズバーンと話す");
        assert_eq!(d[2].status, Status::Untranslated);

        // The master index differs: nothing matches.
        assert_eq!(run(ImportMode::FormIdStrict).1.applied, 0);

        // Without the source check, the changed text comes too, to review.
        let (d, r) = run(ImportMode::FormId);
        assert_eq!(r.applied, 3);
        assert_eq!(d[2].dest, "ホワイトランの首長と話す");
        assert_eq!(d[2].status, Status::Partial);
        assert_eq!(d[0].status, Status::Translated);

        assert_eq!(run(ImportMode::StringsOnly).1.applied, 2);
        assert_eq!(run(ImportMode::EdidStrings).1.applied, 2);
        assert_eq!(run(ImportMode::Edid).1.applied, 3);
    }

    #[test]
    fn keeps_translations_unless_asked() {
        let mut d = doc();
        d[0].set_translation("既訳", Status::Validated);
        d[1].set_translation("ロック", Status::Locked);
        let opts = ImportOptions::default();
        assert_eq!(import(&mut d, &pairs(), opts).applied, 0);
        assert_eq!(d[0].dest, "既訳");
        let r = import(
            &mut d,
            &pairs(),
            ImportOptions {
                overwrite: true,
                ..opts
            },
        );
        assert_eq!(r.applied, 1);
        assert_eq!(d[0].dest, "剣を探す");
        assert_eq!(d[1].dest, "ロック");
    }
}
