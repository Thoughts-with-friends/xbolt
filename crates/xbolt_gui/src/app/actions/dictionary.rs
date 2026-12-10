//! Dictionaries: importing, exact and heuristic matches.

use std::{
    path::PathBuf,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, channel},
    },
};

use rayon::prelude::*;
use xbolt_core::{
    Entry, Game, Status,
    dict::{
        Dictionary, Glossary, files_in,
        heuristic::HeuristicMatch,
        markup::{Adapt, has_markup},
    },
};

use crate::{
    app::{App, DictSource, Msg},
    i18n::K,
    settings::{cache_dir, dictionaries_dir},
};

/// The dictionary of a game not loaded yet.
static EMPTY: LazyLock<Dictionary> = LazyLock::new(Dictionary::new);

/// Entries searched per message of a heuristic job: results show up as they come.
const HEURISTIC_CHUNK: usize = 400;

/// Progress of a heuristic job.
pub(crate) enum HeuristicEvent {
    /// Translations found in document `doc` (`(entry, text)`), after `checked` more entries.
    Found {
        doc: usize,
        found: Vec<(usize, HeuristicMatch)>,
        checked: usize,
    },
    Finished {
        cancelled: bool,
    },
}

/// Entries translated per message of a dictionary job.
const APPLY_CHUNK: usize = 2000;

/// Progress of a dictionary job.
pub(crate) enum ApplyEvent {
    /// Entries of document `path` translated (`(index, before, after)`),
    /// after `checked` more entries.
    Done {
        path: PathBuf,
        changed: Vec<(usize, Entry, Entry)>,
        checked: usize,
    },
    Finished {
        cancelled: bool,
    },
}

/// A document to apply the dictionary to, as it was when the job started.
struct ApplyWork {
    path: PathBuf,
    dict: Arc<Dictionary>,
    entries: Vec<Entry>,
    replace: Vec<(String, String)>,
}

/// The dictionary applied in the background. Results are addressed by
/// path, and taken only for entries not changed meanwhile.
pub(crate) struct DictApplyJob {
    rx: Receiver<ApplyEvent>,
    cancel: Arc<AtomicBool>,
    pub done: usize,
    pub total: usize,
    pub applied: usize,
    /// All of it from opening files: told only when something was translated.
    auto: bool,
}

/// The entries of `after` that differ from `before`, indexed from `base`.
fn changed(before: &[Entry], after: &[Entry], base: usize) -> Vec<(usize, Entry, Entry)> {
    before
        .iter()
        .zip(after)
        .enumerate()
        .filter(|(_, (b, a))| b != a)
        .map(|(k, (b, a))| (base + k, b.clone(), a.clone()))
        .collect()
}

/// A heuristic translation running in the background. Documents cannot be
/// closed meanwhile: results are addressed by document index.
pub(crate) struct HeuristicJob {
    rx: Receiver<HeuristicEvent>,
    cancel: Arc<AtomicBool>,
    pub done: usize,
    pub total: usize,
    pub applied: usize,
}

/// A dictionary suggestion for the inspector.
pub(crate) struct Suggestion {
    pub dest: String,
    /// 1 for an exact match.
    pub score: f32,
    /// Its source, when not identical.
    pub source: Option<String>,
}

impl App {
    /// The mode of the current document, or of files opened next.
    pub(crate) fn game(&self) -> Game {
        self.docs.get(self.cur).map_or(self.s.game, |d| d.game)
    }

    /// The dictionary of the current mode.
    pub(crate) fn dict(&self) -> &Dictionary {
        self.dicts.get(&self.game()).map_or(&EMPTY, |d| d)
    }

    /// Loads the dictionaries of `game` unless done: its own dictionaries and
    /// vocabulary, and the folders and files of its settings.
    pub(crate) fn ensure_dict(&mut self, game: Game) {
        if !self.loaded_games.insert(game) {
            return;
        }
        let gs = self.s.game(game);
        let mut dirs = vec![dictionaries_dir(game), cache_dir(game)];
        dirs.extend(gs.dict_dirs.iter().map(PathBuf::from));
        dirs.retain(|d| d.is_dir());
        let mut files: Vec<PathBuf> = Vec::new();
        for f in gs.dict_files.iter().map(PathBuf::from) {
            if !f.is_file() {
                self.log(format!("{}: {}", self.t(K::NotFound), f.display()));
            } else if !files.contains(&f) {
                files.push(f);
            }
        }
        if !dirs.is_empty() || !files.is_empty() {
            self.load_dictionary(game, DictSource::Many { dirs, files }, false);
        }
    }

    /// Drops the dictionaries of `game` and loads them again.
    pub(crate) fn reload_dict(&mut self, game: Game) {
        self.dicts.remove(&game);
        self.dict_found.remove(&game);
        self.dict_selection_changed = false;
        self.loaded_games.remove(&game);
        self.dict_generation += 1;
        self.ensure_dict(game);
    }

    /// Sets the mode of document `i` (and of files opened next).
    pub(crate) fn set_doc_game(&mut self, i: usize, game: Game) {
        if let Some(d) = self.docs.get_mut(i) {
            d.game = game;
        }
        self.s.game = game;
        self.suggestions = None;
        self.ensure_dict(game);
    }

    /// Adds dictionaries to `game`'s. `remember`: load them at every start.
    pub(crate) fn load_dictionary(&mut self, game: Game, src: DictSource, remember: bool) {
        if remember {
            let gs = self.s.game_mut(game);
            let (list, paths) = match &src {
                DictSource::Dir(d) => (&mut gs.dict_dirs, std::slice::from_ref(d)),
                DictSource::Files(f) => (&mut gs.dict_files, f.as_slice()),
                DictSource::Many { .. } => (&mut gs.dict_dirs, &[][..]),
            };
            for p in paths {
                let s = p.to_string_lossy().into_owned();
                if !list.contains(&s) {
                    list.push(s);
                }
            }
        }
        let gs = self.s.game(game);
        // Translated plugins are in the language translated into.
        let plugin_lang = gs.dest_lang.clone();
        let langs = self.s.only_matching_dicts.then_some((gs.source_lang, gs.dest_lang));
        let disabled: std::collections::HashSet<PathBuf> = gs.disabled_dicts.iter().map(PathBuf::from).collect();
        self.background(move || {
            let mut dict = Dictionary::new();
            let l = langs.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
            let mut found: Vec<PathBuf> = match src {
                DictSource::Dir(d) => files_in(&d, Some(game)),
                DictSource::Many { dirs, files } => {
                    dirs.iter().flat_map(|d| files_in(d, Some(game))).chain(files).collect()
                }
                DictSource::Files(f) => f,
            };
            let mut seen = std::collections::HashSet::new();
            found.retain(|f| seen.insert(f.clone()));
            let used: Vec<PathBuf> = found.iter().filter(|f| !disabled.contains(*f)).cloned().collect();
            let errors = dict.load_files(&used, l, Some(game), &plugin_lang);
            Msg::DictLoaded {
                game,
                dict,
                errors: errors.into_iter().map(|e| e.to_string()).collect(),
                found,
            }
        });
    }

    /// Unloads the current mode's dictionaries and forgets its extra folders
    /// (its own folder is loaded again at the next start).
    pub(crate) fn clear_dictionary(&mut self) {
        let game = self.game();
        self.dicts.remove(&game);
        self.dict_found.remove(&game);
        let gs = self.s.game_mut(game);
        gs.dict_dirs.clear();
        gs.dict_files.clear();
        self.dict_generation += 1;
    }

    pub(super) fn glossary(&mut self) -> Arc<Glossary> {
        let key = (self.game(), self.dict_generation);
        if let Some((k, gl)) = &self.glossary
            && *k == key
        {
            return gl.clone();
        }
        let gl = Arc::new(self.dict().glossary(4));
        self.glossary = Some((key, gl.clone()));
        gl
    }

    /// Translates the current document, or all (`all`), from every file of
    /// the dictionary of its mode, matched as the toolbar says: in the
    /// background, with progress.
    pub(crate) fn apply_dictionary(&mut self, all: bool) {
        let paths: Vec<PathBuf> = self
            .docs
            .iter()
            .enumerate()
            .filter(|(i, _)| all || *i == self.cur)
            .map(|(_, d)| d.path.clone())
            .collect();
        self.queue_dict_apply(paths, false);
    }

    /// Applies the dictionary to the documents `paths` after those queued.
    /// `auto`: on opening, told only when something was translated.
    fn queue_dict_apply(&mut self, paths: Vec<PathBuf>, auto: bool) {
        for p in paths {
            if !self.dict_apply_queue.iter().any(|(q, _)| *q == p) {
                self.dict_apply_queue.push((p, auto));
            }
        }
        self.start_dict_apply();
    }

    /// Starts a job of the queued documents, unless one is running.
    fn start_dict_apply(&mut self) {
        use xbolt_core::dict::import::ImportMode;
        if self.dict_apply.is_some() || self.dict_apply_queue.is_empty() {
            return;
        }
        let queue = std::mem::take(&mut self.dict_apply_queue);
        let auto = queue.iter().all(|(_, a)| *a);
        let mut work = Vec::new();
        for (path, _) in queue {
            let Some(d) = self.docs.iter().find(|d| d.path == path) else {
                continue;
            };
            let Some(dict) = self.dicts.get(&d.game).filter(|d| !d.is_empty()) else {
                continue;
            };
            work.push(ApplyWork {
                path,
                dict: dict.clone(),
                entries: d.entries.clone(),
                replace: self.s.game(d.game).replacements,
            });
        }
        let total: usize = work.iter().map(|w| w.entries.len()).sum();
        if total == 0 {
            if !auto {
                let msg = format!("{}: {}", self.t(K::ApplyDictionary), self.t(K::NoDictionaryLoaded));
                self.tell(msg);
            }
            return;
        }
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.dict_apply = Some(DictApplyJob {
            rx,
            cancel: cancel.clone(),
            done: 0,
            total,
            applied: 0,
            auto,
        });
        let ctx = self.ctx.clone();
        let mode = self.s.apply_match;
        let overwrite = self.s.overwrite;
        std::thread::spawn(move || {
            let send = |e| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            for w in work {
                let mut after = w.entries.clone();
                let mut base = 0;
                if mode == ImportMode::StringsOnly {
                    let adapt = Adapt {
                        tags: w
                            .dict
                            .learn_tags(w.entries.iter().map(|e| (e.source.as_str(), e.record))),
                        replace: w.replace,
                    };
                    for chunk in after.chunks_mut(APPLY_CHUNK) {
                        if cancel.load(Ordering::Relaxed) {
                            send(ApplyEvent::Finished { cancelled: true });
                            return;
                        }
                        w.dict.apply(chunk, overwrite, &adapt);
                        send(ApplyEvent::Done {
                            path: w.path.clone(),
                            changed: changed(&w.entries[base..], chunk, base),
                            checked: chunk.len(),
                        });
                        base += chunk.len();
                    }
                } else {
                    // By form id / editor id: matched over the whole document.
                    use xbolt_core::dict::import::{ImportOptions, import};
                    let opts = ImportOptions {
                        mode,
                        overwrite,
                        reset: false,
                    };
                    import(&mut after, w.dict.entries(), opts);
                    send(ApplyEvent::Done {
                        path: w.path.clone(),
                        changed: changed(&w.entries, &after, 0),
                        checked: after.len(),
                    });
                }
            }
            send(ApplyEvent::Finished { cancelled: false });
        });
    }

    pub(crate) fn cancel_dict_apply(&mut self) {
        if let Some(j) = &self.dict_apply {
            j.cancel.store(true, Ordering::Relaxed);
        }
        self.dict_apply_queue.clear();
    }

    /// Takes the translations of the dictionary job, where the entries are
    /// still as they were when it started.
    pub(crate) fn poll_dict_apply(&mut self) {
        let Some(j) = &mut self.dict_apply else { return };
        let mut finished = None;
        while let Ok(ev) = j.rx.try_recv() {
            match ev {
                ApplyEvent::Done { path, changed, checked } => {
                    j.done += checked;
                    if let Some(d) = self.docs.iter_mut().find(|d| d.path == path) {
                        for (k, before, after) in changed {
                            if let Some(e) = d.entries.get_mut(k)
                                && *e == before
                            {
                                *e = after;
                                j.applied += 1;
                            }
                        }
                    }
                    self.generation += 1;
                }
                ApplyEvent::Finished { cancelled } => finished = Some(cancelled),
            }
        }
        if let Some(cancelled) = finished
            && let Some(j) = self.dict_apply.take()
        {
            if !(j.auto && j.applied == 0 && !cancelled) {
                let label = if cancelled { self.t(K::Cancel) } else { self.t(K::Done) };
                let msg = format!(
                    "{} — {label}: {} {}",
                    self.t(K::ApplyDictionary),
                    j.applied,
                    self.t(K::Applied)
                );
                self.tell(msg);
            }
            self.start_dict_apply();
        }
    }

    /// Shows `msg` as a notice on the translation page, else only logs it.
    fn tell(&mut self, msg: String) {
        if self.s.page == crate::settings::Page::Translate {
            self.notify(msg);
        } else {
            self.log(msg);
        }
    }

    /// A file was just opened: applies the dictionary to it, now or when its
    /// mode's dictionary is loaded (unless turned off).
    pub(crate) fn auto_apply_dictionary(&mut self, path: PathBuf) {
        if !self.s.auto_apply_dict {
            return;
        }
        let Some(i) = self.docs.iter().position(|d| d.path == path) else {
            return;
        };
        if self.dicts.get(&self.docs[i].game).is_some_and(|d| !d.is_empty()) {
            self.queue_dict_apply(vec![path], true);
        } else if !self.auto_apply.contains(&path) {
            self.auto_apply.push(path);
        }
    }

    /// The dictionary of `game` was loaded: applies it to the files waiting for it.
    pub(crate) fn auto_apply_waiting(&mut self, game: Game) {
        let waiting = std::mem::take(&mut self.auto_apply);
        let mut ready = Vec::new();
        for path in waiting {
            match self.docs.iter().find(|d| d.path == path) {
                Some(d) if d.game == game => ready.push(path),
                Some(_) => self.auto_apply.push(path),
                None => {}
            }
        }
        self.queue_dict_apply(ready, true);
    }

    /// Translates untranslated strings from pairs differing in numbers only,
    /// in the background: results are applied as they come (marked "To review").
    pub(crate) fn apply_heuristic(&mut self, all: bool) {
        if self.heuristic.is_some() {
            return;
        }
        // The work: per document, its dictionary and the open untranslated entries.
        let mut work = Vec::new();
        let mut no_dict = false;
        for (i, d) in self.docs.iter().enumerate() {
            if !(all || i == self.cur) {
                continue;
            }
            let Some(dict) = self.dicts.get(&d.game).filter(|d| !d.is_empty()) else {
                no_dict = true;
                continue;
            };
            let todo: Vec<(usize, String, Option<_>)> = d
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.is_open() && e.status == Status::Untranslated && !e.source.trim().is_empty())
                .map(|(k, e)| (k, e.source.clone(), e.record))
                .collect();
            // Books with markup: which tag became which is learned from them.
            let marked: Vec<(String, Option<_>)> = d
                .entries
                .iter()
                .filter(|e| has_markup(&e.source))
                .map(|e| (e.source.clone(), e.record))
                .collect();
            if !todo.is_empty() {
                work.push((i, dict.clone(), todo, marked, self.s.game(d.game).replacements));
            }
        }
        let total: usize = work.iter().map(|w| w.2.len()).sum();
        if total == 0 {
            let k = if no_dict {
                K::NoDictionaryLoaded
            } else {
                K::NothingUntranslated
            };
            self.notify(format!("{}: {}", self.t(K::ApplyHeuristic), self.t(k)));
            return;
        }
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.heuristic = Some(HeuristicJob {
            rx,
            cancel: cancel.clone(),
            done: 0,
            total,
            applied: 0,
        });
        let ctx = self.ctx.clone();
        let min_score = f32::from(self.s.heuristic_min.min(100)) / 100.0;
        std::thread::spawn(move || {
            let send = |e| {
                let _ = tx.send(e);
                ctx.request_repaint();
            };
            for (doc, dict, todo, marked, replace) in work {
                let adapt = Adapt {
                    tags: dict.learn_tags(marked.iter().map(|(s, r)| (s.as_str(), *r))),
                    replace,
                };
                for chunk in todo.chunks(HEURISTIC_CHUNK) {
                    if cancel.load(Ordering::Relaxed) {
                        send(HeuristicEvent::Finished { cancelled: true });
                        return;
                    }
                    let found = chunk
                        .par_iter()
                        .filter_map(|(k, src, record)| {
                            dict.heuristic_translation(src, *record, min_score, &adapt)
                                .map(|t| (*k, t))
                        })
                        .collect();
                    send(HeuristicEvent::Found {
                        doc,
                        found,
                        checked: chunk.len(),
                    });
                }
            }
            send(HeuristicEvent::Finished { cancelled: false });
        });
    }

    pub(crate) fn cancel_heuristic(&self) {
        if let Some(h) = &self.heuristic {
            h.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Applies the results of the heuristic job.
    pub(crate) fn poll_heuristic(&mut self) {
        let Some(h) = &mut self.heuristic else { return };
        let mut finished = None;
        while let Ok(ev) = h.rx.try_recv() {
            match ev {
                HeuristicEvent::Found { doc, found, checked } => {
                    h.done += checked;
                    if let Some(d) = self.docs.get_mut(doc) {
                        for (k, m) in found {
                            if let Some(e) = d.entries.get_mut(k)
                                && e.is_open()
                                && e.status == Status::Untranslated
                            {
                                m.apply(e);
                                h.applied += 1;
                            }
                        }
                    }
                    self.generation += 1;
                }
                HeuristicEvent::Finished { cancelled } => finished = Some(cancelled),
            }
        }
        if let Some(cancelled) = finished
            && let Some(h) = self.heuristic.take()
        {
            let label = if cancelled { self.t(K::Cancel) } else { self.t(K::Done) };
            let msg = format!(
                "{} — {label}: {} {} ({}/{} {})",
                self.t(K::ApplyHeuristic),
                h.applied,
                self.t(K::Applied),
                h.done,
                h.total,
                self.t(K::Checked)
            );
            self.notify(msg);
        }
    }

    /// The suggestions of entry `id` of the current document, computed in
    /// the background (the first search builds the word index of the
    /// dictionary: seconds for xTranslator's dictionaries). `None` while computing.
    pub(crate) fn suggestions_of(&mut self, id: usize) -> Option<Arc<Vec<Suggestion>>> {
        let key = (self.cur, id, self.dict_generation);
        if let Some((k, s)) = &self.suggestions
            && *k == key
        {
            return Some(s.clone());
        }
        if self.suggestions_pending == Some(key) {
            return None;
        }
        let e = self.docs.get(self.cur)?.entries.get(id)?;
        let Some(dict) = self.dicts.get(&self.game()).cloned() else {
            let empty = Arc::new(Vec::new());
            self.suggestions = Some((key, empty.clone()));
            return Some(empty);
        };
        let (source, record) = (e.source.clone(), e.record);
        self.suggestions_pending = Some(key);
        self.background(move || Msg::Suggestions(key, suggestions(&dict, &source, record)));
        None
    }
}

/// Exact matches first, then similar pairs.
fn suggestions(
    dict: &Dictionary,
    source: &str,
    record: Option<(xbolt_core::esp::Sig, xbolt_core::esp::Sig)>,
) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = dict
        .candidates(source, record)
        .into_iter()
        .take(6)
        .map(|d| Suggestion {
            dest: d.dest.clone(),
            score: 1.0,
            source: None,
        })
        .collect();
    if source.trim().is_empty() {
        return out;
    }
    for s in dict.similar(source, 8, 0.55) {
        if out.iter().any(|o| o.dest == s.dest) || s.entry.source == source {
            continue;
        }
        out.push(Suggestion {
            dest: s.dest,
            score: s.score,
            source: Some(s.entry.source.clone()),
        });
    }
    out
}
