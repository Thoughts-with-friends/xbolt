//! Opening, saving, exporting and importing files.

use std::path::PathBuf;

use xbolt_core::{
    DocKind, Document, Game,
    dict::{self, Dictionary},
    encoding_rs::Encoding,
    text::{TextEncoding, TextKind},
};

use crate::{
    app::{App, DictSource, Msg},
    i18n::K,
};

/// An import of a translation being set up: the document, the dictionary file, how.
pub(crate) struct ImportDialog {
    pub doc: usize,
    pub path: PathBuf,
    pub opts: dict::import::ImportOptions,
}

impl App {
    /// Opens documents; directories and dictionary files go to the dictionary.
    /// Documents open in the mode of files opened next ([`Settings::game`](crate::settings::Settings)).
    pub(crate) fn open_paths(&mut self, paths: Vec<PathBuf>) {
        let game = self.s.game;
        let lang = self.s.game(game).source_lang;
        for p in paths {
            if p.is_dir() {
                self.load_dictionary(game, DictSource::Dir(p), false);
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext == "sst" || ext == "cache" || ext == "eet" || (ext == "xml" && dict::read_file(&p).is_ok()) {
                self.load_dictionary(game, DictSource::Files(vec![p]), true);
                continue;
            }
            let lang = lang.clone();
            self.background(move || Msg::Opened(Document::open(&p, game, &lang).map_err(|e| e.to_string())));
        }
    }

    /// Reopens the tabs of the last session, in their order.
    pub(crate) fn restore_tabs(&mut self) {
        if !self.s.restore_tabs || self.s.open_files.is_empty() {
            return;
        }
        type Tab = (PathBuf, Game, String, Option<&'static Encoding>, Option<TextEncoding>);
        let files: Vec<Tab> = self
            .s
            .open_files
            .iter()
            .map(|f| {
                let enc = f.encoding.as_deref().and_then(|e| Encoding::for_label(e.as_bytes()));
                let save = f.save_encoding.as_deref().and_then(TextEncoding::from_label);
                (
                    PathBuf::from(&f.path),
                    f.game,
                    self.s.game(f.game).source_lang,
                    enc,
                    save,
                )
            })
            .collect();
        let current = self.s.current_file;
        self.background(move || {
            let docs = files
                .into_iter()
                .filter(|(p, ..)| p.is_file())
                .map(|(p, game, lang, enc, save)| {
                    let mut d = Document::open_with(&p, game, &lang, enc).map_err(|e| e.to_string())?;
                    d.save_encoding = save;
                    Ok(d)
                })
                .collect();
            Msg::Restored(docs, current)
        });
    }

    /// The tabs to remember.
    pub(crate) fn open_files(&self) -> Vec<crate::settings::OpenFile> {
        self.docs
            .iter()
            .map(|d| crate::settings::OpenFile {
                path: d.path.display().to_string(),
                game: d.game,
                encoding: d.forced_encoding.map(|e| e.name().to_owned()),
                save_encoding: d.save_encoding.map(|e| e.label().to_owned()),
            })
            .collect()
    }

    /// Reads document `i` again in `enc` (`None`: the game's encoding). Its
    /// unsaved translations are lost.
    pub(crate) fn reopen_with_encoding(&mut self, i: usize, enc: Option<&'static Encoding>) {
        let Some(d) = self.docs.get(i) else { return };
        if self.job.as_ref().is_some_and(|j| j.doc == i) || self.heuristic.is_some() {
            return;
        }
        let (path, game) = (d.path.clone(), d.game);
        let lang = self.s.game(game).source_lang;
        self.background(move || {
            let r = Document::open_with(&path, game, &lang, enc).map_err(|e| e.to_string());
            Msg::Reopened(path, r)
        });
    }

    pub(crate) fn open_dialog(&mut self) {
        let exts: Vec<&str> = xbolt_core::SUPPORTED_EXTENSIONS.to_vec();
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("xbolt", &exts)
            .add_filter("*", &["*"])
            .pick_files()
        {
            self.open_paths(paths);
        }
    }

    /// Saves the current document to its default output, or where the user picks (`ask`).
    pub(crate) fn save_current(&mut self, ask: bool) {
        self.save_doc(self.cur, ask);
    }

    /// Saves document `i` to its default output, or where the user picks (`ask`).
    pub(crate) fn save_doc(&mut self, i: usize, ask: bool) {
        let Some(doc) = self.docs.get(i) else { return };
        let mut out = doc.default_output(&self.s.game(doc.game).dest_lang);
        if ask {
            let mut d = rfd::FileDialog::new();
            if let Some(dir) = out.parent() {
                d = d.set_directory(dir);
            }
            if let Some(n) = out.file_name() {
                d = d.set_file_name(n.to_string_lossy());
            }
            match d.save_file() {
                Some(p) => out = p,
                None => return,
            }
        }
        let r = self.write_doc(i, &out);
        let _ = self.tx.send(Msg::Saved(r));
        self.busy += 1;
    }

    /// Writes document `i` to `out`, after the backup of the settings.
    fn write_doc(&self, i: usize, out: &std::path::Path) -> Result<Vec<PathBuf>, String> {
        let doc = &self.docs[i];
        let dest = self.s.game(doc.game).dest_lang;
        // Saving reads the whole document: do it here (it is fast) to avoid cloning it.
        let mut r = doc.save_with(out, &dest, &self.s.backup).map_err(|e| e.to_string())?;
        // The game reads `<mod>_<language>.txt` of its language: also the
        // source's, when asked (a game run in English, with a translation).
        if self.s.mcm_overwrite_source && doc.kind == DocKind::Text(TextKind::Mcm) && out != doc.path {
            let over = doc
                .save_with(&doc.path, &dest, &self.s.backup)
                .map_err(|e| e.to_string())?;
            r.written.extend(over.written);
            r.backups.extend(over.backups);
        }
        for b in &r.backups {
            self.log(format!("{}: {}", self.t(K::BackupMade), b.display()));
        }
        Ok(r.written)
    }

    /// Saves every document to its default output.
    pub(crate) fn save_all(&mut self) {
        let mut saved = 0;
        for i in 0..self.docs.len() {
            let doc = &self.docs[i];
            let out = doc.default_output(&self.s.game(doc.game).dest_lang);
            match self.write_doc(i, &out) {
                Ok(paths) => {
                    for p in paths {
                        self.log(format!("{}: {}", self.t(K::Saved), p.display()));
                    }
                    saved += 1;
                }
                Err(e) => self.log(e),
            }
        }
        self.notify(format!("{}: {saved}/{}", self.t(K::SaveAll), self.docs.len()));
    }

    /// The pairs of document `i` as an xTranslator dictionary (`.xml` or
    /// `.sst`), and its usual file name: `<name>_<source>_<dest>.<ext>`.
    fn dictionary_of(&self, i: usize, xml: bool) -> (String, Vec<u8>, usize) {
        let doc = &self.docs[i];
        let stem = doc
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let gs = self.s.game(doc.game);
        let (src, dst) = (&gs.source_lang, &gs.dest_lang);
        let ext = if xml { "xml" } else { "sst" };
        let entries = Dictionary::entries_from(&doc.entries);
        let bytes = if xml {
            let p = dict::xml::XmlParams {
                addon: doc.name(),
                source: src.clone(),
                dest: dst.clone(),
            };
            dict::xml::to_string(&p, &entries).into_bytes()
        } else {
            dict::sst::to_bytes(&entries)
        };
        (format!("{stem}_{src}_{dst}.{ext}"), bytes, entries.len())
    }

    /// Exports the pairs of document `i` as an xTranslator dictionary.
    pub(crate) fn export_dictionary(&mut self, i: usize, xml: bool) {
        if i >= self.docs.len() {
            return;
        }
        let (name, bytes, n) = self.dictionary_of(i, xml);
        let ext = if xml { "xml" } else { "sst" };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(&name)
            .add_filter(ext, &[ext])
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, bytes) {
            Ok(()) => self.notify(format!(
                "{}: {} ({n} {})",
                self.t(K::Exported),
                path.display(),
                self.t(K::DictionaryEntries)
            )),
            Err(e) => self.log(format!("{}: {e}", path.display())),
        }
    }

    /// Exports the pairs of every document into a folder the user picks.
    pub(crate) fn export_all(&mut self, xml: bool) {
        if self.docs.is_empty() {
            return;
        }
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let mut done = 0;
        for i in 0..self.docs.len() {
            let (name, bytes, n) = self.dictionary_of(i, xml);
            let path = dir.join(name);
            match std::fs::write(&path, bytes) {
                Ok(()) => {
                    self.log(format!(
                        "{}: {} ({n} {})",
                        self.t(K::Exported),
                        path.display(),
                        self.t(K::DictionaryEntries)
                    ));
                    done += 1;
                }
                Err(e) => self.log(format!("{}: {e}", path.display())),
            }
        }
        self.notify(format!(
            "{}: {done}/{} → {}",
            self.t(K::Exported),
            self.docs.len(),
            dir.display()
        ));
    }

    /// Asks for a dictionary file to import into document `i` (see [`ImportDialog`]).
    pub(crate) fn import_translation_dialog(&mut self, i: usize) {
        if i >= self.docs.len() || self.heuristic.is_some() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "xTranslator / ESP-ESM Translator / esp",
                &["sst", "xml", "eet", "esp", "esm", "esl", "cel", "top", "mrk"],
            )
            .pick_file()
        else {
            return;
        };
        self.import = Some(ImportDialog {
            doc: i,
            path,
            opts: dict::import::ImportOptions {
                mode: self.s.import_mode,
                ..Default::default()
            },
        });
    }

    /// Runs the import the dialog set up.
    pub(crate) fn import_translation(&mut self, d: ImportDialog) {
        self.s.import_mode = d.opts.mode;
        let Some(doc) = self.docs.get(d.doc) else { return };
        let is_plugin = d
            .path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| ["esp", "esm", "esl"].iter().any(|x| e.eq_ignore_ascii_case(x)));
        // A translated copy of the plugin: its texts where the plugin has them.
        let pairs = if is_plugin {
            let lang = self.s.game(doc.game).dest_lang;
            xbolt_core::Document::open(&d.path, doc.game, &lang)
                .map(|t| dict::pair::pairs_by_id(doc, &t))
                .map_err(|e| e.to_string())
        } else {
            dict::read_file(&d.path).map(|(p, _)| p).map_err(|e| e.to_string())
        };
        let Some(doc) = self.docs.get_mut(d.doc) else { return };
        let pairs = match pairs {
            Ok(p) => p,
            Err(e) => {
                self.notify(e);
                return;
            }
        };
        let r = dict::import::import(&mut doc.entries, &pairs, d.opts);
        self.generation += 1;
        self.notify(format!(
            "{} — {}: {} {} ({} {})",
            self.t(K::Import),
            d.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            r.applied,
            self.t(K::Applied),
            r.unused,
            self.t(K::Unused)
        ));
    }

    /// Closes document `i`.
    pub(crate) fn close_doc(&mut self, i: usize) {
        if self.job.as_ref().is_some_and(|j| j.doc == i)
            // Its results are addressed by document index.
            || self.heuristic.is_some()
            || i >= self.docs.len()
        {
            return;
        }
        self.docs.remove(i);
        if let Some(j) = &mut self.job
            && j.doc > i
        {
            j.doc -= 1;
        }
        self.cur = self.cur.min(self.docs.len().saturating_sub(1));
        self.selected = None;
        self.generation += 1;
    }

    /// Closes every document but the one being translated.
    pub(crate) fn close_all(&mut self) {
        for i in (0..self.docs.len()).rev() {
            self.close_doc(i);
        }
    }
}
