//! Which subrecords hold translatable text.

use crate::{Error, Result, Sig, StringList};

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

/// The table of text fields. Exact `field=record` rules win over `field=****` fallbacks.
#[derive(Clone, Debug, Default)]
pub struct FieldDefs {
    defs: Vec<FieldDef>,
}

/// Skyrim (LE and SE) text fields, as `FIELD=RECORD=LIST` with optional `*`
/// (not null) and `-proc` suffixes. `****` matches any record.
const SKYRIM_DEFS: &str = "\
DNAM=MGEF=0
NAM1=INFO=2*
SHRT=NPC_=0
CNAM=QUST=1
CNAM=BOOK=1
TNAM=WOOP=0
NNAM=QUST=0
ITXT=MESG=0
RDMP=REGN=0
RNAM=ACTI=0
RNAM=FLOR=0
RNAM=INFO=0*
BPTN=BPTD=0
MNAM=FACT=0
FNAM=FACT=0
DESC=LSCR=0
DATA=GMST=0-gmst
EPFD=PERK=0-perk
EPF2=PERK=0
FULL=****=0
DESC=****=1
";

impl FieldDefs {
    /// The definitions for Skyrim LE/SE/AE.
    pub fn skyrim() -> Self {
        #[expect(clippy::expect_used, reason = "the built-in table is valid")]
        Self::parse(SKYRIM_DEFS).expect("built-in definitions are valid")
    }

    /// Parses definitions: one `FIELD=RECORD=LIST[*][-gmst|-perk]` per line;
    /// `#` starts a comment.
    ///
    /// # Errors
    /// When a line is malformed.
    pub fn parse(text: &str) -> Result<Self> {
        let mut defs = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = line.strip_prefix("Def_:").unwrap_or(line);
            let bad = || Error::InvalidDefinition(line.to_owned());
            let mut parts = line.splitn(3, '=');
            let field: Sig = parts.next().ok_or_else(bad)?.parse()?;
            let record = parts.next().ok_or_else(bad)?;
            let record = if record == "****" { None } else { Some(record.parse()?) };
            let rest = parts.next().ok_or_else(bad)?;
            let (rest, proc) = match rest.split_once('-') {
                Some((r, "gmst" | "proc1")) => (r, FieldProc::StringGameSetting),
                Some((r, "perk" | "proc2")) => (r, FieldProc::PerkStringData),
                Some((r, _)) => (r, FieldProc::None),
                None => (rest, FieldProc::None),
            };
            let (rest, not_null) = match rest.strip_suffix('*') {
                Some(r) => (r, true),
                None => (rest, false),
            };
            let list = match rest {
                "0" => StringList::Strings,
                "1" => StringList::DlStrings,
                "2" => StringList::IlStrings,
                _ => return Err(bad()),
            };
            defs.push(FieldDef {
                field,
                record,
                list,
                not_null,
                proc,
            });
        }
        Ok(Self { defs })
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
