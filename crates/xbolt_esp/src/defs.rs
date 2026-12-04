//! Which subrecords hold translatable text.

use crate::{Sig, StringList};

/// An extra condition for a field to be text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldProc {
    /// Always text.
    None,
    /// `GMST:DATA`: only game settings whose editor ID starts with `s` hold strings.
    StringGameSetting,
    /// `PERK:EPFD`: only when the preceding `EPFT` is 7 (a string value).
    PerkStringData,
}

/// A text field: subrecord `field` of record `record` (`None` for any record).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDef {
    pub field: Sig,
    pub record: Option<Sig>,
    /// The string table the text goes to in localized plugins.
    pub list: StringList,
    /// The game needs at least one character (an empty translation is written as a space).
    pub not_null: bool,
    pub proc: FieldProc,
}

/// The table of text fields. Exact `field=record` rules win over `field=any` fallbacks.
#[derive(Clone, Copy, Debug, Default)]
pub struct FieldDefs {
    defs: &'static [FieldDef],
}

const fn def(field: &str, record: Option<Sig>, list: StringList, not_null: bool, proc: FieldProc) -> FieldDef {
    FieldDef {
        field: Sig::new(field),
        record,
        list,
        not_null,
        proc,
    }
}

/// Skyrim (LE and SE) text fields. `None`: any record (the fallbacks, last).
#[rustfmt::skip]
const SKYRIM: &[FieldDef] = &[
    def("DNAM", Some(Sig::new("MGEF")), StringList::Strings,   false, FieldProc::None),
    def("NAM1", Some(Sig::new("INFO")), StringList::IlStrings, true,  FieldProc::None),
    def("SHRT", Some(Sig::new("NPC_")), StringList::Strings,   false, FieldProc::None),
    def("CNAM", Some(Sig::new("QUST")), StringList::DlStrings, false, FieldProc::None),
    def("CNAM", Some(Sig::new("BOOK")), StringList::DlStrings, false, FieldProc::None),
    def("TNAM", Some(Sig::new("WOOP")), StringList::Strings,   false, FieldProc::None),
    def("NNAM", Some(Sig::new("QUST")), StringList::Strings,   false, FieldProc::None),
    def("ITXT", Some(Sig::new("MESG")), StringList::Strings,   false, FieldProc::None),
    def("RDMP", Some(Sig::new("REGN")), StringList::Strings,   false, FieldProc::None),
    def("RNAM", Some(Sig::new("ACTI")), StringList::Strings,   false, FieldProc::None),
    def("RNAM", Some(Sig::new("FLOR")), StringList::Strings,   false, FieldProc::None),
    def("RNAM", Some(Sig::new("INFO")), StringList::Strings,   true,  FieldProc::None),
    def("BPTN", Some(Sig::new("BPTD")), StringList::Strings,   false, FieldProc::None),
    def("MNAM", Some(Sig::new("FACT")), StringList::Strings,   false, FieldProc::None),
    def("FNAM", Some(Sig::new("FACT")), StringList::Strings,   false, FieldProc::None),
    def("DESC", Some(Sig::new("LSCR")), StringList::Strings,   false, FieldProc::None),
    def("DATA", Some(Sig::new("GMST")), StringList::Strings,   false, FieldProc::StringGameSetting),
    def("EPFD", Some(Sig::new("PERK")), StringList::Strings,   false, FieldProc::PerkStringData),
    def("EPF2", Some(Sig::new("PERK")), StringList::Strings,   false, FieldProc::None),
    def("FULL", None,                   StringList::Strings,   false, FieldProc::None),
    def("DESC", None,                   StringList::DlStrings, false, FieldProc::None),
];

/// Oblivion text fields (its plugins are never localized). `None`: any
/// record. Books keep their text in `DESC`.
#[rustfmt::skip]
const OBLIVION: &[FieldDef] = &[
    def("NAM1", Some(Sig::new("INFO")), StringList::Strings, false, FieldProc::None),
    def("CNAM", Some(Sig::new("QUST")), StringList::Strings, false, FieldProc::None),
    def("MNAM", Some(Sig::new("FACT")), StringList::Strings, false, FieldProc::None),
    def("FNAM", Some(Sig::new("FACT")), StringList::Strings, false, FieldProc::None),
    def("DATA", Some(Sig::new("GMST")), StringList::Strings, false, FieldProc::StringGameSetting),
    def("ANAM", Some(Sig::new("SKIL")), StringList::Strings, false, FieldProc::None),
    def("JNAM", Some(Sig::new("SKIL")), StringList::Strings, false, FieldProc::None),
    def("ENAM", Some(Sig::new("SKIL")), StringList::Strings, false, FieldProc::None),
    def("MNAM", Some(Sig::new("SKIL")), StringList::Strings, false, FieldProc::None),
    def("FULL", None,                   StringList::Strings, false, FieldProc::None),
    def("DESC", None,                   StringList::Strings, false, FieldProc::None),
];

impl FieldDefs {
    /// The definitions for Skyrim LE/SE/AE.
    pub const fn skyrim() -> Self {
        Self { defs: SKYRIM }
    }

    /// The definitions for Oblivion.
    pub const fn oblivion() -> Self {
        Self { defs: OBLIVION }
    }

    /// The definition of `field` in `record`, if it is text.
    pub fn get(&self, record: Sig, field: Sig) -> Option<&FieldDef> {
        self.defs
            .iter()
            .find(|d| d.field == field && d.record == Some(record))
            .or_else(|| self.defs.iter().find(|d| d.field == field && d.record.is_none()))
    }

    /// All definitions.
    pub fn iter(&self) -> impl Iterator<Item = &FieldDef> {
        self.defs.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_rule_wins_over_fallback() {
        let defs = FieldDefs::skyrim();
        let d = defs.get(Sig::new("LSCR"), Sig::new("DESC")).unwrap();
        assert_eq!(d.list, StringList::Strings);
        let d = defs.get(Sig::new("BOOK"), Sig::new("DESC")).unwrap();
        assert_eq!(d.list, StringList::DlStrings);
        assert!(defs.get(Sig::new("BOOK"), Sig::new("EDID")).is_none());
        let d = defs.get(Sig::new("INFO"), Sig::new("NAM1")).unwrap();
        assert!(d.not_null);
        assert_eq!(d.list, StringList::IlStrings);
    }
}
