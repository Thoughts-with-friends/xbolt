use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
};

use xbolt_esp::{
    Encoding, Plugin, PluginString, StringList, StringLocation, StringsFile,
    tes3::{self, Tes3Plugin},
};

use crate::{
    Backup, Entry, Error, Game, Result, StringId, papyrus,
    text::{self, Line, TextEncoding, TextKind},
};

/// The kind of file a [`Document`] was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    /// `.esp`, `.esm`, `.esl`.
    Plugin { localized: bool },
    /// `.strings`, `.dlstrings`, `.ilstrings`.
    Strings,
    /// `.txt` and other text files.
    Text(TextKind),
    /// Papyrus source.
    Psc,
    /// Compiled Papyrus script.
    Pex,
}

impl DocKind {
    /// A short label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Plugin { localized: true } => "Plugin (localized)",
            Self::Plugin { localized: false } => "Plugin",
            Self::Strings => "Strings",
            Self::Text(TextKind::Mcm) => "MCM",
            Self::Text(TextKind::Lines) => "Text",
            Self::Psc => "Papyrus (psc)",
            Self::Pex => "Papyrus (pex)",
        }
    }
}

#[derive(Clone)]
enum Backend {
    Plugin {
        plugin: Box<Plugin>,
        strings: Vec<PluginString>,
        tables: Option<Box<[Option<StringsFile>; 3]>>,
    },
    /// A Morrowind plugin.
    Tes3 {
        plugin: Box<Tes3Plugin>,
        strings: Vec<PluginString>,
    },
    Strings {
        file: StringsFile,
    },
    Text {
        lines: Vec<Line>,
        encoding: TextEncoding,
    },
    Psc {
        src: String,
        /// The encoding it was read in.
        encoding: TextEncoding,
        spans: Vec<Range<usize>>,
    },
    Pex {
        bytes: Vec<u8>,
        ids: Vec<u16>,
    },
}

/// What opening a file gives: its kind, strings and backend.
type Opened = (DocKind, Vec<Entry>, Backend);

/// Why a document is saved in one encoding only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedEncoding {
    /// MCM translations: the game reads them as UTF-16LE only.
    Mcm,
}

/// A file being translated.
#[derive(Clone)]
pub struct Document {
    pub path: PathBuf,
    pub kind: DocKind,
    pub entries: Vec<Entry>,
    pub source_lang: String,
    /// The game (mode): its encodings, string table names and dictionaries.
    pub game: Game,
    /// The encoding the texts were read in (`UTF-8`, `windows-1252`, `ASCII`…).
    pub encoding: String,
    /// The encoding chosen by the user, used for reading and writing instead
    /// of the game's.
    pub forced_encoding: Option<&'static encoding_rs::Encoding>,
    /// The encoding to save in, chosen by the user (one of
    /// [`Self::save_encodings`]); `None`: [`Self::auto_save_encoding`].
    pub save_encoding: Option<TextEncoding>,
    /// The line endings of the texts.
    pub newlines: text::Newlines,
    backend: Backend,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("path", &self.path)
            .field("kind", &self.kind)
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

/// The files a save wrote.
#[derive(Clone, Debug, Default)]
pub struct SaveReport {
    pub written: Vec<PathBuf>,
    /// Backups of the files overwritten.
    pub backups: Vec<PathBuf>,
    /// Entries whose translation was written.
    pub translated: usize,
}

/// How `.pex` strings are read and written when no encoding is chosen:
/// `papyrus_pex`'s Windows-1252, with UTF-8 where it has no character.
const PEX_AUTO_ENCODING: &str = "windows-1252 / UTF-8";

/// File extensions [`Document::open`] accepts.
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "esp",
    "esm",
    "esl",
    "strings",
    "dlstrings",
    "ilstrings",
    "txt",
    "ini",
    "csv",
    "json",
    "psc",
    "pex",
];

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// What a save backs up: [`Backup`], but not the files in `skip` (written
/// by an earlier save of this session: backing them up again would keep a
/// copy of xbolt's own output, not of the file the user had).
struct BackupPlan<'a> {
    backup: &'a Backup,
    skip: &'a HashSet<PathBuf>,
}

/// Backs up `path` (see [`BackupPlan`]), then writes it.
fn put(report: &mut SaveReport, plan: &BackupPlan<'_>, path: &Path, bytes: &[u8]) -> Result<()> {
    if !plan.skip.contains(path)
        && let Some(b) = plan.backup.make(path)?
    {
        report.backups.push(b);
    }
    write(path, bytes)
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(Error::io(dir))?;
    }
    std::fs::write(path, bytes).map_err(Error::io(path))
}

impl Document {
    /// Opens a file of `game`. `source_lang` is the language of its texts (used
    /// to find string tables and decode legacy code pages).
    ///
    /// # Errors
    /// When the file cannot be read or parsed.
    pub fn open(path: &Path, game: Game, source_lang: &str) -> Result<Self> {
        Self::open_with(path, game, source_lang, None)
    }

    /// [`Self::open`], reading (and later writing) the texts in `forced`
    /// instead of the game's encoding.
    ///
    /// # Errors
    /// When the file cannot be read or parsed.
    pub fn open_with(
        path: &Path,
        game: Game,
        source_lang: &str,
        forced: Option<&'static encoding_rs::Encoding>,
    ) -> Result<Self> {
        let ext = ext_of(path);
        let bytes = std::fs::read(path).map_err(Error::io(path))?;
        // Morrowind's plugins are of one game only, whatever the mode.
        let game = if tes3::is_tes3(&bytes) {
            Game::Morrowind
        } else if Plugin::is_oblivion(&bytes) {
            Game::Oblivion
        } else {
            game
        };
        let enc = forced.map_or_else(
            || game.encoding(source_lang),
            |e| Encoding {
                primary: e,
                fallback: e,
            },
        );
        let decode_text = |b: &[u8]| forced.map_or_else(|| text::decode(b), |e| text::decode_as(b, e));
        let mut label = String::new();
        let mut newlines = None;
        let (kind, entries, backend) = match ext.as_str() {
            "esp" | "esm" | "esl" if tes3::is_tes3(&bytes) => {
                let (r, l) = Self::open_tes3(path, &bytes, enc)?;
                label = l;
                r
            }
            "esp" | "esm" | "esl" => {
                let (r, l) = Self::open_plugin(path, &bytes, &game.file_lang(source_lang), enc)?;
                label = l;
                r
            }
            "strings" | "dlstrings" | "ilstrings" => {
                let list = StringList::from_extension(&ext).unwrap_or_default();
                let file = StringsFile::parse(&bytes, list, enc).map_err(|source| Error::Plugin {
                    path: path.to_owned(),
                    source,
                })?;
                // The text data follows the directory of (id, offset) pairs.
                let count = bytes
                    .get(..4)
                    .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
                label = enc
                    .name_of(enc.detect(bytes.get(8 + count * 8..).unwrap_or_default()))
                    .to_owned();
                let entries = file
                    .entries
                    .iter()
                    .map(|(id, s)| {
                        let mut e = Entry::new(s.clone(), format!("{} {id:08X}", list.extension()));
                        e.list = list;
                        e.id = Some(StringId {
                            string_id: *id,
                            ..StringId::default()
                        });
                        e
                    })
                    .collect();
                (DocKind::Strings, entries, Backend::Strings { file })
            }
            "psc" => {
                let (src, e) = decode_text(&bytes);
                label = e.label().to_owned();
                newlines = Some(text::Newlines::of([src.as_str()]));
                let found = papyrus::psc_strings(&src);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let entries = found
                    .iter()
                    .map(|s| {
                        let mut e = Entry::new(s.value.clone(), format!("{name}:{}", s.line));
                        if let Some(c) = &s.call {
                            e.context.push_str(&format!(" {c}()"));
                        }
                        e.translatable = !(s.call.as_deref().is_some_and(papyrus::is_no_translation_function)
                            || papyrus::looks_like_identifier(&s.value));
                        e
                    })
                    .collect();
                let spans = found.into_iter().map(|s| s.span).collect();
                (
                    DocKind::Psc,
                    entries,
                    Backend::Psc {
                        src,
                        spans,
                        encoding: e,
                    },
                )
            }
            "pex" => {
                let pex = papyrus_pex::PexFile::from_bytes(&bytes).map_err(|e| Error::Pex {
                    path: path.to_owned(),
                    message: e.to_string(),
                })?;
                let found = papyrus::pex_strings(&pex, forced);
                let entries = found
                    .iter()
                    .map(|s| {
                        let mut e = Entry::new(s.value.clone(), format!("#{}", s.id));
                        if s.shared_with_identifier {
                            e.context.push_str(" (also identifier)");
                        }
                        e.translatable = !(s.identifier_use || papyrus::looks_like_identifier(&s.value));
                        e
                    })
                    .collect();
                let ids = found.into_iter().map(|s| s.id).collect();
                drop(pex);
                forced.map_or(PEX_AUTO_ENCODING, |e| e.name()).clone_into(&mut label);
                (DocKind::Pex, entries, Backend::Pex { bytes, ids })
            }
            _ => {
                let (content, encoding) = decode_text(&bytes);
                label = encoding.label().to_owned();
                newlines = Some(text::Newlines::of([content.as_str()]));
                let kind = text::detect_kind(&content);
                let lines = text::parse(&content, kind);
                let entries = lines
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.is_entry)
                    .map(|(i, l)| Entry::new(l.value.clone(), l.key.clone().unwrap_or_else(|| format!("L{}", i + 1))))
                    .collect();
                (DocKind::Text(kind), entries, Backend::Text { lines, encoding })
            }
        };
        let newlines =
            newlines.unwrap_or_else(|| text::Newlines::of(entries.iter().map(|e: &Entry| e.source.as_str())));
        Ok(Self {
            path: path.to_owned(),
            kind,
            entries,
            source_lang: source_lang.to_owned(),
            game,
            encoding: label,
            forced_encoding: forced,
            save_encoding: None,
            newlines,
            backend,
        })
    }

    fn open_plugin(path: &Path, bytes: &[u8], source_lang: &str, enc: Encoding) -> Result<(Opened, String)> {
        let plugin = Plugin::parse(bytes).map_err(|source| Error::Plugin {
            path: path.to_owned(),
            source,
        })?;
        let mut strings = plugin.extract_strings(&plugin.field_defs(), enc);
        let localized = plugin.is_localized();
        let decoded = strings.iter().map(|s| s.decoded).max().unwrap_or_default();
        let label = if localized && decoded == xbolt_esp::Decoded::Ascii {
            // The texts are in the string tables, read in the primary encoding.
            enc.primary.name().to_owned()
        } else {
            enc.name_of(decoded).to_owned()
        };
        let tables = if localized {
            let t = crate::plugin::load_tables(path, source_lang, enc)?;
            Plugin::resolve_localized(&mut strings, &t);
            Some(Box::new(t))
        } else {
            None
        };
        let entries = strings
            .iter()
            .map(|s| {
                let mut e = Entry::new(s.text.clone(), format!("{}:{} [{:08X}]", s.record, s.field, s.form_id));
                e.edid.clone_from(&s.edid);
                e.record = Some((s.record, s.field));
                e.list = s.list;
                e.id = Some(StringId {
                    form_id: s.form_id,
                    index: s.index,
                    string_id: match s.location {
                        xbolt_esp::StringLocation::Localized(id) => id,
                        xbolt_esp::StringLocation::Inline => 0,
                    },
                });
                e
            })
            .collect();
        Ok((
            (
                DocKind::Plugin { localized },
                entries,
                Backend::Plugin {
                    plugin: Box::new(plugin),
                    strings,
                    tables,
                },
            ),
            label,
        ))
    }

    fn open_tes3(path: &Path, bytes: &[u8], enc: Encoding) -> Result<(Opened, String)> {
        let plugin = Tes3Plugin::parse(bytes).map_err(|source| Error::Plugin {
            path: path.to_owned(),
            source,
        })?;
        let strings = plugin.extract_strings(enc);
        let decoded = strings.iter().map(|s| s.decoded).max().unwrap_or_default();
        let entries = strings
            .iter()
            .map(|s| {
                let mut e = Entry::new(
                    s.text.clone(),
                    format!("{}:{} [{}]", s.record, s.field, s.edid.as_deref().unwrap_or_default()),
                );
                e.edid.clone_from(&s.edid);
                e.record = Some((s.record, s.field));
                e.id = Some(StringId {
                    form_id: s.form_id,
                    index: s.index,
                    string_id: 0,
                });
                e
            })
            .collect();
        Ok((
            (
                DocKind::Plugin { localized: false },
                entries,
                Backend::Tes3 {
                    plugin: Box::new(plugin),
                    strings,
                },
            ),
            enc.name_of(decoded).to_owned(),
        ))
    }

    /// The file name.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Number of entries with a translation.
    pub fn translated_count(&self) -> usize {
        self.entries.iter().filter(|e| e.status.is_done()).count()
    }

    /// Where [`Self::save`] writes by default: over the file itself, so the
    /// translation is used at once (a save over the file backs it up first,
    /// see [`Self::save_with`]); except the files the game picks by language.
    ///
    /// - plugin, script, plain text: the file itself (a localized plugin's
    ///   string tables go to `Strings/`)
    /// - MCM text, string table: the name with the language suffix replaced
    pub fn default_output(&self, dest_lang: &str) -> PathBuf {
        match self.kind {
            DocKind::Plugin { .. } | DocKind::Psc | DocKind::Pex | DocKind::Text(TextKind::Lines) => self.path.clone(),
            DocKind::Strings => text::translated_path(
                &self.path,
                &self.game.file_lang(&self.source_lang),
                &self.game.file_lang(dest_lang),
            ),
            DocKind::Text(TextKind::Mcm) => text::translated_path(&self.path, &self.source_lang, dest_lang),
        }
    }

    fn changed(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.status.is_done() || e.dest != e.source)
    }

    /// Writes the translation to `out` (see [`Self::default_output`]).
    ///
    /// # Errors
    /// When writing fails.
    pub fn save(&self, out: &Path, dest_lang: &str) -> Result<SaveReport> {
        self.save_with(out, dest_lang, &Backup::Off)
    }

    /// The encoding of plugins and string tables when none is chosen: the one
    /// they were read in when forced, else the game's for `dest_lang`.
    fn plugin_encoding(&self, dest_lang: &str) -> Encoding {
        self.forced_encoding.map_or_else(
            || self.game.encoding(dest_lang),
            |e| Encoding {
                primary: e,
                fallback: e,
            },
        )
    }

    /// The encoding texts and Papyrus sources are written in: the one chosen,
    /// else the one read (UTF-8 for Windows-1252 guessed, and for sources).
    fn text_save_encoding(&self) -> TextEncoding {
        if self.kind == DocKind::Text(TextKind::Mcm) {
            return self.text_auto_encoding();
        }
        self.save_encoding.unwrap_or_else(|| self.text_auto_encoding())
    }

    /// [`Self::text_save_encoding`] when none is chosen.
    fn text_auto_encoding(&self) -> TextEncoding {
        match &self.backend {
            // The game reads MCM translations as UTF-16 only.
            _ if self.kind == DocKind::Text(TextKind::Mcm) => TextEncoding::Utf16Le,
            Backend::Text { encoding, .. } | Backend::Psc { encoding, .. } if *encoding != TextEncoding::Ansi => {
                *encoding
            }
            _ => TextEncoding::Utf8,
        }
    }

    /// The encodings the document can be saved in, or why it can be saved in
    /// one only.
    ///
    /// # Errors
    /// When the encoding is fixed: see [`FixedEncoding`].
    pub fn save_encodings(&self) -> std::result::Result<Vec<TextEncoding>, FixedEncoding> {
        let code_pages = text::ENCODINGS
            .iter()
            .filter(|e| **e != encoding_rs::UTF_8 && **e != encoding_rs::UTF_16LE)
            .map(|e| TextEncoding::CodePage(e));
        match self.kind {
            DocKind::Text(TextKind::Mcm) => Err(FixedEncoding::Mcm),
            DocKind::Plugin { .. } | DocKind::Strings | DocKind::Pex => {
                Ok(std::iter::once(TextEncoding::Utf8).chain(code_pages).collect())
            }
            DocKind::Text(_) | DocKind::Psc => Ok([
                TextEncoding::Utf8,
                TextEncoding::Utf8Bom,
                TextEncoding::Utf16Le,
                TextEncoding::Utf16Be,
            ]
            .into_iter()
            .chain(code_pages)
            .collect()),
        }
    }

    /// The label of the encoding a save uses when none is chosen.
    pub fn auto_save_encoding(&self, dest_lang: &str) -> String {
        match self.kind {
            DocKind::Plugin { .. } | DocKind::Strings => self.plugin_encoding(dest_lang).primary.name().to_owned(),
            DocKind::Pex => self.forced_encoding.map_or(PEX_AUTO_ENCODING, |e| e.name()).to_owned(),
            DocKind::Text(_) | DocKind::Psc => self.text_auto_encoding().label().to_owned(),
        }
    }

    /// [`Self::save`], backing up each file it overwrites first.
    ///
    /// A save over the opened file always keeps a backup: with backups off,
    /// one beside it ([`Backup::Beside`], made once: the original).
    ///
    /// # Errors
    /// When a backup or writing fails (nothing is written without its backup).
    pub fn save_with(&self, out: &Path, dest_lang: &str, backup: &Backup) -> Result<SaveReport> {
        self.save_skipping(out, dest_lang, backup, &HashSet::new())
    }

    /// [`Self::save_with`], but the files in `written` are not backed up:
    /// they were written by an earlier save (pass [`SaveReport::written`] of
    /// the saves made since the files were opened), so they hold xbolt's
    /// output and a backup of them would replace the user's original
    /// ([`Backup::Folder`] keeping few) or be useless.
    ///
    /// # Errors
    /// When a backup or writing fails (nothing is written without its backup).
    pub fn save_skipping(
        &self,
        out: &Path,
        dest_lang: &str,
        backup: &Backup,
        written: &HashSet<PathBuf>,
    ) -> Result<SaveReport> {
        let backup = BackupPlan {
            backup: match backup {
                Backup::Off if out == self.path => &Backup::Beside,
                b => b,
            },
            skip: written,
        };
        let enc = match self.save_encoding.and_then(TextEncoding::code_page) {
            Some(e) => Encoding {
                primary: e,
                fallback: e,
            },
            None => self.plugin_encoding(dest_lang),
        };
        let mut report = SaveReport {
            translated: self.changed().count(),
            ..SaveReport::default()
        };
        match &self.backend {
            Backend::Plugin {
                plugin,
                strings,
                tables,
            } => {
                if let Some(tables) = tables {
                    let mut by_id: HashMap<(StringList, u32), &str> = HashMap::new();
                    for (i, e) in self.changed() {
                        if let StringLocation::Localized(id) = strings[i].location {
                            by_id.insert((strings[i].list, id), &e.dest);
                        }
                    }
                    for (list, table) in StringList::ALL.into_iter().zip(tables.iter()) {
                        let Some(table) = table else { continue };
                        let mut t = table.clone();
                        for (id, text) in &mut t.entries {
                            if let Some(d) = by_id.get(&(list, *id)) {
                                (*d).clone_into(text);
                            }
                        }
                        let path = list.path_for(out, &self.game.file_lang(dest_lang));
                        let bytes = t.to_bytes(enc).map_err(|source| Error::Plugin {
                            path: path.clone(),
                            source,
                        })?;
                        put(&mut report, &backup, &path, &bytes)?;
                        report.written.push(path);
                    }
                } else {
                    let edits: HashMap<_, _> = self
                        .changed()
                        .map(|(i, e)| (strings[i].key(), e.dest.clone()))
                        .collect();
                    let mut p = (**plugin).clone();
                    let wrap = |source| Error::Plugin {
                        path: out.to_owned(),
                        source,
                    };
                    p.apply_strings(&p.field_defs(), enc, &edits).map_err(wrap)?;
                    put(&mut report, &backup, out, &p.to_bytes().map_err(wrap)?)?;
                    report.written.push(out.to_owned());
                }
            }
            Backend::Tes3 { plugin, strings } => {
                let edits: HashMap<_, _> = self
                    .changed()
                    .map(|(i, e)| (strings[i].key(), e.dest.clone()))
                    .collect();
                let mut p = (**plugin).clone();
                p.apply_strings(enc, &edits);
                let bytes = p.to_bytes().map_err(|source| Error::Plugin {
                    path: out.to_owned(),
                    source,
                })?;
                put(&mut report, &backup, out, &bytes)?;
                report.written.push(out.to_owned());
            }
            Backend::Strings { file } => {
                let mut t = file.clone();
                for ((_, text), e) in t.entries.iter_mut().zip(&self.entries) {
                    e.dest.clone_into(text);
                }
                put(
                    &mut report,
                    &backup,
                    out,
                    &t.to_bytes(enc).map_err(|source| Error::Plugin {
                        path: out.to_owned(),
                        source,
                    })?,
                )?;
                report.written.push(out.to_owned());
            }
            Backend::Text { lines, .. } => {
                let content = text::render(lines, self.entries.iter().map(|e| e.dest.as_str()));
                let encoding = self.text_save_encoding();
                put(&mut report, &backup, out, &text::encode(&content, encoding))?;
                report.written.push(out.to_owned());
            }
            Backend::Psc { src, spans, .. } => {
                let reps: Vec<_> = self
                    .changed()
                    .map(|(i, e)| (spans[i].clone(), e.dest.as_str()))
                    .collect();
                let bytes = text::encode(&papyrus::psc_render(src, &reps), self.text_save_encoding());
                put(&mut report, &backup, out, &bytes)?;
                report.written.push(out.to_owned());
            }
            Backend::Pex { bytes, ids } => {
                let tr: Vec<_> = self.changed().map(|(i, e)| (ids[i], e.dest.as_str())).collect();
                // The encoding chosen, else the one read in, else papyrus_pex's.
                let enc = self
                    .save_encoding
                    .and_then(TextEncoding::code_page)
                    .or(self.forced_encoding);
                let b = papyrus::pex_apply(bytes, &tr, enc).map_err(|message| Error::Pex {
                    path: out.to_owned(),
                    message,
                })?;
                put(&mut report, &backup, out, &b)?;
                report.written.push(out.to_owned());
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Status;

    #[test]
    fn saving_over_the_file_keeps_the_original() {
        let dir = std::env::temp_dir().join(format!("xbolt_over_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        std::fs::write(
            &path, "Hello
",
        )
        .unwrap();
        let mut doc = Document::open(&path, crate::Game::SkyrimSE, "english").unwrap();
        assert_eq!(doc.default_output("japanese"), path);
        doc.entries[0].set_translation("こんにちは", Status::Translated);
        for _ in 0..2 {
            let report = doc.save(&path, "japanese").unwrap();
            assert_eq!(report.written, std::slice::from_ref(&path));
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "こんにちは
"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.txt.bak")).unwrap(),
            "Hello
"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_second_save_does_not_back_up_its_own_output() {
        let dir = std::env::temp_dir().join(format!("xbolt_again_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.txt");
        std::fs::write(&path, "Hello\n").unwrap();
        let mut doc = Document::open(&path, crate::Game::SkyrimSE, "english").unwrap();
        doc.entries[0].set_translation("こんにちは", Status::Translated);
        let backup = Backup::Folder {
            dir: dir.join("baks"),
            keep: 1,
        };
        let mut written = HashSet::new();
        let first = doc.save_skipping(&path, "japanese", &backup, &written).unwrap();
        assert_eq!(first.backups.len(), 1);
        written.extend(first.written);
        let second = doc.save_skipping(&path, "japanese", &backup, &written).unwrap();
        assert!(second.backups.is_empty());
        assert_eq!(std::fs::read_to_string(&first.backups[0]).unwrap(), "Hello\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mcm_document_round_trip() {
        let dir = std::env::temp_dir().join(format!("xbolt_doc_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("MyMod_english.txt");
        std::fs::write(&path, text::encode("$A\tHello\r\n$B\tWorld\r\n", TextEncoding::Utf16Le)).unwrap();

        let mut doc = Document::open(&path, crate::Game::SkyrimSE, "english").unwrap();
        assert_eq!(doc.kind, DocKind::Text(TextKind::Mcm));
        assert_eq!(doc.entries.len(), 2);
        doc.entries[0].set_translation("こんにちは", Status::Translated);
        let out = doc.default_output("japanese");
        assert_eq!(out, dir.join("MyMod_japanese.txt"));
        doc.save(&out, "japanese").unwrap();
        let (text, enc) = text::decode(&std::fs::read(&out).unwrap());
        assert_eq!(enc, TextEncoding::Utf16Le);
        assert_eq!(text, "$A\tこんにちは\r\n$B\tWorld\r\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
