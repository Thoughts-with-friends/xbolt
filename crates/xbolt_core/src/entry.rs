use xbolt_esp::{Sig, StringList};

/// The state of a translation, as xTranslator colors it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Status {
    /// No translation yet (the source is used as is).
    #[default]
    Untranslated,
    /// Translated by hand or from a dictionary.
    Translated,
    /// Translated by a machine; to review.
    Machine,
    /// To review: a check failed or the translation is partial.
    Partial,
    /// Reviewed and validated.
    Validated,
    /// Never touched by batch operations.
    Locked,
}

impl Status {
    /// All states.
    pub const ALL: [Self; 6] = [
        Self::Untranslated,
        Self::Translated,
        Self::Machine,
        Self::Partial,
        Self::Validated,
        Self::Locked,
    ];

    /// Whether the entry has a translation.
    pub const fn is_done(self) -> bool {
        !matches!(self, Self::Untranslated)
    }
}

/// Where a text is stored in a plugin or string table, as xTranslator's
/// dictionaries record it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StringId {
    /// Form id of the record, as stored in the plugin (the top byte indexes
    /// its masters); 0 for string tables.
    pub form_id: u32,
    /// Occurrence of the field in the record (0-based).
    pub index: u16,
    /// Id in the string table (localized plugins and string tables); 0 for inline texts.
    pub string_id: u32,
}

/// One translatable text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The original text.
    pub source: String,
    /// The translation (equal to `source` while untranslated).
    pub dest: String,
    pub status: Status,
    /// Where the text comes from, for display: `BOOK:FULL`, `$KEY`, `Foo.psc:12`, ...
    pub context: String,
    /// Editor id of the record, when the text comes from a plugin.
    pub edid: Option<String>,
    /// Record and field signatures, when the text comes from a plugin.
    pub record: Option<(Sig, Sig)>,
    /// The string table of the text (for dictionaries).
    pub list: StringList,
    /// Where a plugin or string-table text is stored, to import translations by id.
    pub id: Option<StringId>,
    /// `false` for texts that are probably identifiers (e.g. Papyrus strings
    /// passed to functions that take names). Batch translation skips them.
    pub translatable: bool,
    /// The last check failure, if any.
    pub warning: Option<String>,
    /// How similar (0-100 %) the dictionary pair was, when the translation
    /// came from a heuristic match; cleared by any other change of it.
    pub match_percent: Option<u8>,
}

impl Entry {
    /// A new untranslated entry.
    pub fn new(source: impl Into<String>, context: impl Into<String>) -> Self {
        let source = source.into();
        Self {
            dest: source.clone(),
            source,
            context: context.into(),
            translatable: true,
            ..Self::default()
        }
    }

    /// Sets a translation and its status, and re-runs the checks.
    pub fn set_translation(&mut self, dest: impl Into<String>, status: Status) {
        self.dest = dest.into();
        self.status = status;
        self.match_percent = None;
        self.warning = crate::check::check(&self.source, &self.dest);
        if self.warning.is_some() && status == Status::Machine {
            self.status = Status::Partial;
        }
    }

    /// Reverts to the source text.
    pub fn reset(&mut self) {
        self.dest.clone_from(&self.source);
        self.status = Status::Untranslated;
        self.warning = None;
        self.match_percent = None;
    }

    /// Whether batch operations may change this entry.
    pub const fn is_open(&self) -> bool {
        !matches!(self.status, Status::Locked | Status::Validated)
    }
}
