// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: McGuffin
//
// Written from the source of xTranslator (https://github.com/MGuffin/xTranslator), commit 9aa38d6,
// licensed MPL-2.0. This file stays under the MPL-2.0; see NOTICE.md.

//! xTranslator XML dictionaries (`SSTXMLRessources`).
//!
//! ```xml
//! <SSTXMLRessources>
//!   <Params><Addon>MyMod</Addon><Source>english</Source><Dest>japanese</Dest><Version>2</Version></Params>
//!   <Content>
//!     <String List="0" Partial="1">
//!       <EDID>MyBook</EDID><REC>BOOK:FULL</REC><Source>The Book</Source><Dest>本</Dest>
//!     </String>
//!     <String List="0">
//!       <EDID>MyMessage</EDID><REC id="1" idMax="2">MESG:ITXT</REC><Source>No</Source><Dest>いいえ</Dest>
//!     </String>
//!   </Content>
//! </SSTXMLRessources>
//! ```
//! `Partial` is 1 for incomplete and 2 for locked translations. `REC`'s `id`
//! is the 0-based occurrence of a field the record has several of (`idMax`:
//! the last one). XML dictionaries carry no form id.

use std::{fmt::Write as _, path::Path};

use quick_xml::{Reader, XmlVersion, events::Event};

use super::{DictEntry, Params};
use crate::{Error, Result};

/// Header of an XML dictionary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XmlParams {
    pub addon: String,
    pub source: String,
    pub dest: String,
}

/// Parses an XML dictionary.
///
/// # Errors
/// On malformed XML.
pub fn parse(text: &str, path: &Path) -> Result<(XmlParams, Vec<DictEntry>)> {
    let err = |message: String| Error::Xml {
        path: path.to_owned(),
        message,
    };
    let mut reader = Reader::from_str(text);
    let mut params = XmlParams::default();
    let mut entries = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut cur: Option<DictEntry> = None;
    let mut buf_text = String::new();
    loop {
        match reader.read_event().map_err(|e| err(e.to_string()))? {
            Event::Start(e) => {
                let name = e.name().as_ref().to_owned();
                if name == "String" {
                    let mut entry = DictEntry {
                        params: Params(Params::TRANSLATED),
                        ..DictEntry::default()
                    };
                    for a in e.attributes().flatten() {
                        let v = a
                            .normalized_value(XmlVersion::Implicit1_0)
                            .map_err(|e| err(e.to_string()))?;
                        match a.key.as_ref() {
                            "List" => entry.list = v.parse().unwrap_or(0),
                            "Partial" => {
                                entry.params = Params(match v.as_ref() {
                                    "1" => Params::INCOMPLETE,
                                    "2" => Params::LOCKED,
                                    _ => Params::TRANSLATED,
                                });
                            }
                            _ => {}
                        }
                    }
                    cur = Some(entry);
                } else if name == "REC"
                    && let Some(entry) = cur.as_mut()
                {
                    for a in e.attributes().flatten() {
                        if a.key.as_ref() == "id" {
                            let v = a
                                .normalized_value(XmlVersion::Implicit1_0)
                                .map_err(|e| err(e.to_string()))?;
                            entry.index = v.parse().unwrap_or(0);
                        }
                    }
                }
                stack.push(name);
                buf_text.clear();
            }
            // Raw content: CR LF inside game strings must survive (no EOL normalization).
            Event::Text(t) => buf_text.push_str(&t.into_inner()),
            Event::CData(t) => buf_text.push_str(&t.into_inner()),
            Event::GeneralRef(r) => {
                if let Some(c) = r.resolve_char_ref().map_err(|e| err(e.to_string()))? {
                    buf_text.push(c);
                } else {
                    let name = r.into_inner();
                    match quick_xml::escape::resolve_predefined_entity(&name) {
                        Some(v) => buf_text.push_str(v),
                        None => return Err(err(format!("unknown entity `&{name};`"))),
                    }
                }
            }
            Event::End(_) => {
                let name = stack.pop().unwrap_or_default();
                let parent = stack.last().map(String::as_str);
                let text = std::mem::take(&mut buf_text);
                match (parent, name.as_str()) {
                    (Some("Params"), "Addon") => params.addon = text,
                    (Some("Params"), "Source") => params.source = text,
                    (Some("Params"), "Dest") => params.dest = text,
                    (Some("String"), field) => {
                        if let Some(e) = cur.as_mut() {
                            match field {
                                "Source" => e.source = text,
                                "Dest" => e.dest = text,
                                "EDID" => e.edid = Some(text).filter(|t| !t.is_empty()),
                                "REC" => {
                                    if let Some((r, f)) = text.split_once(':') {
                                        e.record = sig4(r);
                                        e.field = sig4(f);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    (_, "String") => {
                        if let Some(e) = cur.take()
                            && !e.source.is_empty()
                            && !e.dest.is_empty()
                        {
                            entries.push(e);
                        }
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok((params, entries))
}

fn sig4(s: &str) -> Option<[u8; 4]> {
    let b = s.as_bytes();
    (b.len() == 4).then(|| [b[0], b[1], b[2], b[3]])
}

fn escape(s: &str) -> std::borrow::Cow<'_, str> {
    quick_xml::escape::escape(s)
}

/// Serializes entries as an xTranslator XML dictionary.
pub fn to_string(params: &XmlParams, entries: &[DictEntry]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<SSTXMLRessources>\n");
    let _ = write!(
        out,
        "  <Params>\n    <Addon>{}</Addon>\n    <Source>{}</Source>\n    <Dest>{}</Dest>\n    <Version>2</Version>\n  </Params>\n  <Content>\n",
        escape(&params.addon),
        escape(&params.source),
        escape(&params.dest)
    );
    for e in entries {
        let partial = if e.params.0 & Params::LOCKED != 0 {
            " Partial=\"2\""
        } else if e.params.0 & Params::INCOMPLETE != 0 {
            " Partial=\"1\""
        } else {
            ""
        };
        let _ = write!(out, "    <String List=\"{}\"{partial}>", e.list);
        if let Some(edid) = &e.edid {
            let _ = write!(out, "<EDID>{}</EDID>", escape(edid));
        }
        if let (Some(r), Some(f)) = (e.record, e.field) {
            let _ = write!(
                out,
                "<REC{}>{}:{}</REC>",
                if e.index > 0 {
                    format!(" id=\"{}\"", e.index)
                } else {
                    String::new()
                },
                String::from_utf8_lossy(&r),
                String::from_utf8_lossy(&f)
            );
        }
        let _ = writeln!(
            out,
            "<Source>{}</Source><Dest>{}</Dest></String>",
            escape(&e.source),
            escape(&e.dest)
        );
    }
    out.push_str("  </Content>\n</SSTXMLRessources>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let p = XmlParams {
            addon: "Mod".into(),
            source: "english".into(),
            dest: "japanese".into(),
        };
        let e = vec![DictEntry {
            list: 1,
            record: Some(*b"BOOK"),
            field: Some(*b"DESC"),
            params: Params(Params::INCOMPLETE),
            source: "a < b & \"c\"\nline".into(),
            dest: "あ < い & 'う'".into(),
            ..DictEntry::default()
        }];
        let (p2, e2) = parse(&to_string(&p, &e), Path::new("t.xml")).unwrap();
        assert_eq!(p2, p);
        assert_eq!(e2, e);
    }
}
