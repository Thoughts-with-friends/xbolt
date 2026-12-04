//! Opening, saving and exporting files.

use std::path::PathBuf;

use xbolt_core::{
    Document, Game,
    dict::{self, Dictionary},
    encoding_rs::Encoding,
};

use crate::{
    app::{App, DictSource, Msg},
    i18n::K,
};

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
                self.load_dictionary(game, DictSource::Files(vec![p]), false);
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
        let files: Vec<(PathBuf, Game, String, Option<&'static Encoding>)> = self
            .s
            .open_files
            .iter()
            .map(|f| {
                let enc = f.encoding.as_deref().and_then(|e| Encoding::for_label(e.as_bytes()));
                (PathBuf::from(&f.path), f.game, self.s.game(f.game).source_lang, enc)
            })
            .collect();
        let current = self.s.current_file;
        self.background(move || {
            let docs = files
                .into_iter()
                .filter(|(p, ..)| p.is_file())
                .map(|(p, game, lang, enc)| Document::open_with(&p, game, &lang, enc).map_err(|e| e.to_string()))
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
        let Some(doc) = self.docs.get(self.cur) else { return };
        let dest = self.s.game(doc.game).dest_lang;
        let mut out = doc.default_output(&dest);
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
        // Saving reads the whole document: do it here (it is fast) to avoid cloning it.
        let r = doc.save_with(&out, &dest, &self.s.backup).map_err(|e| e.to_string());
        if let Ok(r) = &r {
            for b in &r.backups {
                self.log(format!("{}: {}", self.t(K::BackupMade), b.display()));
            }
        }
        let _ = self.tx.send(Msg::Saved(r.map(|r| r.written)));
        self.busy += 1;
    }

    /// Exports the current document's pairs as an xTranslator dictionary.
    pub(crate) fn export_dictionary(&mut self, xml: bool) {
        let Some(doc) = self.docs.get(self.cur) else { return };
        let stem = doc
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let gs = self.s.game(doc.game);
        let (src, dst) = (&gs.source_lang, &gs.dest_lang);
        let ext = if xml { "xml" } else { "sst" };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{stem}_{src}_{dst}.{ext}"))
            .add_filter(ext, &[ext])
            .save_file()
        else {
            return;
        };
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
        match std::fs::write(&path, bytes) {
            Ok(()) => self.log(format!(
                "{} {} ({} {})",
                self.t(K::Done),
                path.display(),
                entries.len(),
                self.t(K::DictionaryEntries)
            )),
            Err(e) => self.log(format!("{}: {e}", path.display())),
        }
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
