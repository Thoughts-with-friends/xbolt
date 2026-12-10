//! Per-frame work: results of background tasks, dropped files, the table's rows.

use std::{path::PathBuf, sync::Arc};

use rayon::prelude::*;
use xbolt_core::Status;
use xbolt_translate::Event;

use crate::{
    app::{App, Msg, ViewKey},
    i18n::K,
    settings::SortKey,
};

impl App {
    pub(crate) fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            match msg {
                Msg::Opened(Ok(doc)) => {
                    // Opened twice: show the tab it already has.
                    if let Some(i) = self.docs.iter().position(|d| d.path == doc.path) {
                        self.cur = i;
                        self.selected = None;
                        continue;
                    }
                    self.log(format!("{} — {} ({})", doc.name(), doc.entries.len(), doc.kind.label()));
                    self.s.add_recent(&doc.path);
                    self.ensure_dict(doc.game);
                    let path = doc.path.clone();
                    self.docs.push(doc);
                    self.cur = self.docs.len() - 1;
                    self.selected = None;
                    self.generation += 1;
                    self.auto_apply_dictionary(path);
                }
                Msg::Opened(Err(e)) | Msg::Reopened(_, Err(e)) => self.log(e),
                Msg::Restored(docs, current) => {
                    // Files opened meanwhile (command line) stay after the restored ones.
                    let mut restored = Vec::new();
                    for d in docs {
                        match d {
                            Ok(d) if self.docs.iter().any(|x| x.path == d.path) => {}
                            Ok(d) => {
                                self.ensure_dict(d.game);
                                restored.push(d);
                            }
                            Err(e) => self.log(e),
                        }
                    }
                    let n = restored.len();
                    if n > 0 && self.job.is_none() && self.heuristic.is_none() {
                        let had = !self.docs.is_empty();
                        let paths: Vec<PathBuf> = restored.iter().map(|d| d.path.clone()).collect();
                        self.docs.splice(0..0, restored);
                        self.cur = if had { n } else { current.min(n - 1) };
                        self.selected = None;
                        self.generation += 1;
                        for p in paths {
                            self.auto_apply_dictionary(p);
                        }
                    }
                }
                Msg::Reopened(path, Ok(mut doc)) => {
                    if let Some(i) = self.docs.iter().position(|d| d.path == path) {
                        doc.save_encoding = self.docs[i].save_encoding;
                        self.log(format!("{} — {} ({})", doc.name(), doc.encoding, doc.entries.len()));
                        self.docs[i] = doc;
                        self.selected = None;
                        self.suggestions = None;
                        self.generation += 1;
                        self.auto_apply_dictionary(path);
                    }
                }
                Msg::DictLoaded {
                    game,
                    dict,
                    errors,
                    found,
                } => {
                    let known = self.dict_found.entry(game).or_default();
                    for f in found {
                        if !known.contains(&f) {
                            known.push(f);
                        }
                    }
                    for e in errors {
                        self.log(e);
                    }
                    let files = dict.files.len();
                    let n = dict.len();
                    let d = self.dicts.entry(game).or_default();
                    Arc::make_mut(d).merge(dict);
                    self.dict_generation += 1;
                    // Build the search indexes now rather than at the first suggestion.
                    let d = d.clone();
                    rayon::spawn(move || d.warm());
                    self.auto_apply_waiting(game);
                    self.log(format!(
                        "{} [{game}]: +{n} {} ({files} files)",
                        self.t(K::Dictionary),
                        self.t(K::DictionaryEntries)
                    ));
                }
                Msg::Imported(r) => self.imported(r),
                Msg::ArchiveOpened(path, r) => self.archive_opened(&path, r),
                Msg::ArchiveDone(msg, errors) => self.archive_done(msg, errors),
                Msg::VocabularyBuilt { game, lines } => {
                    self.vocab_building = false;
                    for l in lines {
                        self.log(l);
                    }
                    self.reload_dict(game);
                }
                Msg::Saved(name, r) => {
                    if let Some(k) = self.saving.iter().position(|n| *n == name) {
                        self.saving.remove(k);
                    }
                    match r {
                        Ok(r) => {
                            for b in &r.backups {
                                self.log(format!("{}: {}", self.t(K::BackupMade), b.display()));
                            }
                            self.written.extend(r.written.iter().cloned());
                            let list: Vec<String> = r.written.iter().map(|p| p.display().to_string()).collect();
                            self.notify(format!("{}: {}", self.t(K::Saved), list.join("\n")));
                        }
                        Err(e) => self.notify(format!("{name}: {e}")),
                    }
                }
                Msg::Models(i, Ok(m)) => {
                    self.log(format!("{}: {}", self.t(K::ListModels), m.len()));
                    self.models.insert(i, m);
                }
                Msg::Models(_, Err(e)) => self.log(e),
                Msg::Suggestions(key, s) => {
                    if self.suggestions_pending == Some(key) {
                        self.suggestions_pending = None;
                    }
                    self.suggestions = Some((key, Arc::new(s)));
                }
                #[cfg(feature = "plamo")]
                Msg::HfFiles(r) => self.local.files_listed(r, &self.log),
            }
        }
        #[cfg(feature = "plamo")]
        self.poll_local();
        self.poll_heuristic();
        self.poll_dict_apply();

        let mut finished = None;
        if let Some(job) = &mut self.job {
            while let Ok(ev) = job.rx.try_recv() {
                match ev {
                    Event::Translated { id, text } => {
                        if let Some(e) = self.docs.get_mut(job.doc).and_then(|d| d.entries.get_mut(id))
                            && e.is_open()
                        {
                            e.set_translation(text, Status::Machine);
                        }
                        self.generation += 1;
                    }
                    Event::Failed { id, error } => {
                        job.failed += 1;
                        self.log.push(format!("#{id}: {error}"));
                    }
                    Event::Progress { done, total } => {
                        job.done = done;
                        job.total = total;
                    }
                    Event::Log(l) => self.log.push(l),
                    Event::Finished { cancelled } => finished = Some(cancelled),
                }
            }
        }
        if let Some(cancelled) = finished
            && let Some(j) = self.job.take()
        {
            let label = if cancelled { self.t(K::Cancel) } else { self.t(K::Done) };
            self.log(format!("{label}: {}/{} ({} failed)", j.done, j.total, j.failed));
        }

        let dropped: Vec<PathBuf> = self.ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() {
            self.open_paths(dropped);
        }
    }

    /// Recomputes the table's rows when the filter or the entries changed.
    pub(crate) fn refresh_view(&mut self) {
        let key = ViewKey {
            doc: self.cur,
            filter: self.filter.clone(),
            status: self.status_filter,
            only_translatable: self.only_translatable,
            sort: self.s.sort,
            generation: self.generation,
        };
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        let Some(doc) = self.docs.get(self.cur) else {
            self.view.clear();
            self.view_key = Some(key);
            return;
        };
        let needle = self.filter.to_lowercase();
        self.view = doc
            .entries
            .par_iter()
            .enumerate()
            .filter(|(_, e)| {
                self.status_filter.is_none_or(|s| e.status == s)
                    && (!self.only_translatable || e.translatable)
                    && (needle.is_empty()
                        || e.source.to_lowercase().contains(&needle)
                        || e.dest.to_lowercase().contains(&needle)
                        || e.context.to_lowercase().contains(&needle)
                        || e.edid.as_deref().is_some_and(|x| x.to_lowercase().contains(&needle)))
            })
            .map(|(i, _)| i)
            .collect();
        let e = &doc.entries;
        match self.s.sort.key {
            SortKey::Id => {}
            SortKey::Context => self.view.par_sort_by_cached_key(|&i| e[i].context.to_lowercase()),
            SortKey::Source => self.view.par_sort_by_cached_key(|&i| e[i].source.to_lowercase()),
            SortKey::Dest => self.view.par_sort_by_cached_key(|&i| e[i].dest.to_lowercase()),
            SortKey::Length => self.view.par_sort_by_key(|&i| e[i].source.len()),
            // Rows without a percentage stay last either way.
            SortKey::Match => {
                let desc = self.s.sort.desc;
                self.view.par_sort_by_key(|&i| match e[i].match_percent {
                    Some(p) if desc => -i16::from(p),
                    Some(p) => i16::from(p),
                    None => i16::MAX,
                });
            }
        }
        if self.s.sort.desc && self.s.sort.key != SortKey::Match {
            self.view.reverse();
        }
        self.view_key = Some(key);
    }
}
