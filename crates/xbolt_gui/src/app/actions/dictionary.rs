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
    Game, Status,
    dict::{
        Dictionary, Glossary,
        heuristic::HeuristicMatch,
        markup::{Adapt, has_markup},
    },
};

use crate::{
    app::{App, DictSource, Msg},
    i18n::K,
    settings::{bdd_dir, bdd_files, cache_dir, dictionaries_dir},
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
    /// vocabulary, the database named for it, and the folders and files of its
    /// settings.
    pub(crate) fn ensure_dict(&mut self, game: Game) {
        if !self.loaded_games.insert(game) {
            return;
        }
        let gs = self.s.game(game);
        let mut dirs = vec![dictionaries_dir(game), cache_dir(game)];
        dirs.extend(gs.dict_dirs.iter().map(PathBuf::from));
        dirs.retain(|d| d.is_dir());
        let mut files: Vec<PathBuf> = bdd_files()
            .into_iter()
            .filter(|p| xbolt_core::dict::eet::game(p) == Some(game))
            .collect();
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

    /// Copies ESP-ESM Translator's databases (a `BDD` folder, or the folder
    /// holding one) into [`bdd_dir`], then loads them again.
    pub(crate) fn import_bdd_dialog(&mut self) {
        let Some(mut dir) = rfd::FileDialog::new().set_title("ESP-ESM Translator BDD").pick_folder() else {
            return;
        };
        if dir.join("BDD").is_dir() {
            dir.push("BDD");
        }
        self.log(format!("importing {}", dir.display()));
        self.background(move || {
            let copy = || -> std::io::Result<usize> {
                let to = bdd_dir();
                std::fs::create_dir_all(&to)?;
                let mut n = 0;
                for e in std::fs::read_dir(&dir)? {
                    let p = e?.path();
                    if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("eet")) {
                        std::fs::copy(&p, to.join(p.file_name().unwrap_or_default()))?;
                        n += 1;
                    }
                }
                Ok(n)
            };
            Msg::BddImported(copy().map_err(|e| e.to_string()))
        });
    }

    pub(crate) fn bdd_imported(&mut self, r: Result<usize, String>) {
        match r {
            Ok(n) => {
                self.notify(format!("{}: {n}", self.t(K::BddImported)));
                for g in self.loaded_games.clone() {
                    self.reload_dict(g);
                }
            }
            Err(e) => self.notify(e),
        }
    }

    /// Drops the dictionaries of `game` and loads them again.
    pub(crate) fn reload_dict(&mut self, game: Game) {
        self.dicts.remove(&game);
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
        let langs = self.s.only_matching_dicts.then_some((gs.source_lang, gs.dest_lang));
        self.background(move || {
            let mut dict = Dictionary::new();
            let l = langs.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
            let errors = match src {
                DictSource::Dir(d) => dict.load_dir(&d, l, Some(game)),
                DictSource::Many { dirs, files } => {
                    let mut errors: Vec<_> = dirs.iter().flat_map(|d| dict.load_dir(d, l, Some(game))).collect();
                    errors.extend(dict.load_files(&files, l, None));
                    errors
                }
                DictSource::Files(f) => dict.load_files(&f, l, None),
            };
            Msg::DictLoaded {
                game,
                dict,
                errors: errors.into_iter().map(|e| e.to_string()).collect(),
            }
        });
    }

    /// Unloads the current mode's dictionaries and forgets its extra folders
    /// (its own folder is loaded again at the next start).
    pub(crate) fn clear_dictionary(&mut self) {
        let game = self.game();
        self.dicts.remove(&game);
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

    /// Translates by exact matches in the current document, or in all (`all`),
    /// each with the dictionary of its mode.
    pub(crate) fn apply_dictionary(&mut self, all: bool) {
        let overwrite = self.s.overwrite;
        let mut n = 0;
        for (i, d) in self.docs.iter_mut().enumerate() {
            if (all || i == self.cur)
                && let Some(dict) = self.dicts.get(&d.game)
            {
                let adapt = Adapt {
                    tags: dict.learn_tags(d.entries.iter().map(|e| (e.source.as_str(), e.record))),
                    replace: self.s.game(d.game).replacements,
                };
                n += dict.apply(&mut d.entries, overwrite, &adapt);
            }
        }
        self.generation += 1;
        self.notify(format!("{}: {n} {}", self.t(K::ApplyDictionary), self.t(K::Applied)));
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
