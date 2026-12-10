//! The archive page: opening `.bsa`/`.ba2` archives, listing and searching
//! their files, extracting some or all of them, and packing a folder (or
//! part of it) into a new archive. Apart from the translation: it shares
//! only the window, the log and the background workers.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use xbolt_bsa::{
    Archive,
    write::{Format, PackFile},
};

use crate::{
    app::{App, Msg},
    i18n::K,
};

/// One file of an open archive.
pub(crate) struct ArchiveRow {
    /// Index in [`Archives::open`].
    pub archive: usize,
    pub path: String,
    pub size: u64,
}

/// What the file list is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ArchiveSort {
    #[default]
    Path,
    Size,
    Archive,
}

/// Work running in the background, with its progress.
pub(crate) struct ArchiveTask {
    pub label: String,
    pub done: Arc<AtomicUsize>,
    pub total: usize,
}

/// The folder being packed.
#[derive(Default)]
pub(crate) struct PackDialog {
    pub open: bool,
    pub source: Option<PathBuf>,
    pub files: Vec<PackFile>,
    /// Ticked files (indices into `files`).
    pub chosen: BTreeSet<usize>,
    pub search: String,
    pub regex: bool,
    pub format: Format,
    pub compress: bool,
    pub out: String,
}

/// The state of the archive page.
#[derive(Default)]
pub(crate) struct Archives {
    pub open: Vec<Arc<Archive>>,
    pub rows: Vec<ArchiveRow>,
    /// The archive the list shows (`None`: all).
    pub scope: Option<usize>,
    pub search: String,
    pub regex: bool,
    pub sort: (ArchiveSort, bool),
    /// Rows shown, in order, and what they were made for.
    pub view: Vec<usize>,
    view_key: Option<ViewKey>,
    pub view_error: Option<String>,
    /// Bumped when the archives change.
    generation: u64,
    pub selected: BTreeSet<usize>,
    pub anchor: Option<usize>,
    /// Extract into folders as in the archive, or all files into one.
    pub keep_folders: bool,
    pub task: Option<ArchiveTask>,
    pub pack: PackDialog,
}

type ViewKey = (Option<usize>, String, bool, (ArchiveSort, bool), u64);

impl Archives {
    /// Extracting keeps folders, packing compresses.
    pub(crate) fn new() -> Self {
        let mut a = Self {
            keep_folders: true,
            ..Self::default()
        };
        a.pack.compress = true;
        a
    }

    /// Makes [`Self::view`] match the search, scope and order.
    pub(crate) fn refresh_view(&mut self) {
        let key: ViewKey = (self.scope, self.search.clone(), self.regex, self.sort, self.generation);
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        self.view_error = None;
        let matcher: Box<dyn Fn(&str) -> bool> = if self.search.is_empty() {
            Box::new(|_| true)
        } else if self.regex {
            match crate::app::ui::replace::pattern(&self.search, true, false) {
                Ok(re) => Box::new(move |p| re.is_match(p)),
                Err(e) => {
                    self.view_error = Some(e);
                    Box::new(|_| false)
                }
            }
        } else {
            let q = self.search.to_lowercase();
            Box::new(move |p| p.contains(&q))
        };
        let mut view: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| self.scope.is_none_or(|s| s == r.archive) && matcher(&r.path))
            .map(|(i, _)| i)
            .collect();
        let rows = &self.rows;
        match self.sort.0 {
            ArchiveSort::Path => view.sort_by(|&a, &b| rows[a].path.cmp(&rows[b].path)),
            ArchiveSort::Size => view.sort_by_key(|&i| rows[i].size),
            ArchiveSort::Archive => view.sort_by_key(|&i| (rows[i].archive, &rows[i].path)),
        }
        if self.sort.1 {
            view.reverse();
        }
        self.view = view;
        self.view_key = Some(key);
    }

    /// Sorts by `key`, or reverses the order when already sorted by it.
    pub(crate) fn sort_by(&mut self, key: ArchiveSort) {
        self.sort = if self.sort.0 == key {
            (key, !self.sort.1)
        } else {
            (key, false)
        };
    }

    /// The selected rows in view order.
    pub(crate) fn selected_rows(&self) -> Vec<usize> {
        self.view
            .iter()
            .copied()
            .filter(|i| self.selected.contains(i))
            .collect()
    }

    /// Lists the files of the open archives again.
    fn rebuild(&mut self) {
        self.rows = self
            .open
            .iter()
            .enumerate()
            .flat_map(|(i, a)| {
                a.files().map(move |(path, size)| ArchiveRow {
                    archive: i,
                    path: path.to_owned(),
                    size,
                })
            })
            .collect();
        self.selected.clear();
        self.anchor = None;
        self.generation += 1;
    }

    /// The files of the pack dialog the search matches (indices).
    pub(crate) fn pack_shown(&self) -> Result<Vec<usize>, String> {
        let p = &self.pack;
        if p.search.is_empty() {
            return Ok((0..p.files.len()).collect());
        }
        let re = crate::app::ui::replace::pattern(&p.search, p.regex, false)?;
        Ok(p.files
            .iter()
            .enumerate()
            .filter(|(_, f)| re.is_match(&f.name))
            .map(|(i, _)| i)
            .collect())
    }
}

/// Whether `path` is an archive the page opens.
pub(crate) fn is_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bsa") || e.eq_ignore_ascii_case("ba2"))
}

impl App {
    /// Opens archives on the archive page.
    pub(crate) fn open_archives(&mut self, paths: Vec<PathBuf>) {
        self.s.page = crate::settings::Page::Archives;
        for p in paths {
            if self.archives.open.iter().any(|a| a.path() == p) {
                continue;
            }
            self.background(move || {
                let r = Archive::open(&p).map_err(|e| e.to_string());
                Msg::ArchiveOpened(p, r)
            });
        }
    }

    pub(crate) fn open_archive_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("bsa/ba2", &["bsa", "ba2"])
            .pick_files()
        {
            self.open_archives(paths);
        }
    }

    /// An archive was read.
    pub(crate) fn archive_opened(&mut self, path: &Path, r: Result<Archive, String>) {
        match r {
            Ok(a) => {
                let n = a.files().count();
                self.log(format!("{}: {} ({n})", self.t(K::Opened), path.display()));
                self.archives.open.push(Arc::new(a));
                self.archives.rebuild();
            }
            Err(e) => self.notify(e),
        }
    }

    /// Closes archive `i` (`None`: all).
    pub(crate) fn close_archive(&mut self, i: Option<usize>) {
        if self.archives.task.is_some() {
            return;
        }
        match i {
            Some(i) if i < self.archives.open.len() => {
                self.archives.open.remove(i);
            }
            Some(_) => return,
            None => self.archives.open.clear(),
        }
        self.archives.scope = None;
        self.archives.rebuild();
    }

    /// Extracts `rows` into a folder the user picks, keeping their folders
    /// or not ([`Archives::keep_folders`]).
    pub(crate) fn extract_rows(&mut self, rows: Vec<usize>) {
        if rows.is_empty() || self.archives.task.is_some() {
            return;
        }
        let Some(dest) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let keep = self.archives.keep_folders;
        let jobs: Vec<(Arc<Archive>, String)> = rows
            .iter()
            .filter_map(|&i| self.archives.rows.get(i))
            .map(|r| (self.archives.open[r.archive].clone(), r.path.clone()))
            .collect();
        let done = Arc::new(AtomicUsize::new(0));
        self.archives.task = Some(ArchiveTask {
            label: self.t(K::Extracting).to_owned(),
            done: done.clone(),
            total: jobs.len(),
        });
        let label = self.t(K::Extracted).to_owned();
        self.background(move || {
            let mut errors = Vec::new();
            let total = jobs.len();
            for (archive, path) in jobs {
                if let Err(e) = extract_one(&archive, &path, &dest, keep) {
                    errors.push(e);
                }
                done.fetch_add(1, Ordering::Relaxed);
            }
            let ok = total - errors.len();
            Msg::ArchiveDone(format!("{label}: {ok}/{total} → {}", dest.display()), errors)
        });
    }

    /// Picks the folder to pack and lists its files, all ticked.
    pub(crate) fn pack_pick_source(&mut self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        match xbolt_bsa::write::files_under(&dir) {
            Ok(files) => {
                let p = &mut self.archives.pack;
                p.chosen = (0..files.len()).collect();
                p.files = files;
                if p.out.is_empty() {
                    let name = dir
                        .file_name()
                        .map_or_else(|| "archive".into(), |n| n.to_string_lossy());
                    p.out = dir
                        .with_file_name(format!("{name}.{}", p.format.extension()))
                        .display()
                        .to_string();
                }
                p.source = Some(dir);
            }
            Err(e) => self.notify(e.to_string()),
        }
    }

    /// Packs the ticked files of the pack dialog.
    pub(crate) fn pack_run(&mut self) {
        if self.archives.task.is_some() {
            return;
        }
        let p = &self.archives.pack;
        let files: Vec<PackFile> = p.chosen.iter().filter_map(|&i| p.files.get(i).cloned()).collect();
        if files.is_empty() || p.out.trim().is_empty() {
            return;
        }
        let (out, format, compress) = (PathBuf::from(p.out.trim()), p.format, p.compress);
        let done = Arc::new(AtomicUsize::new(0));
        self.archives.task = Some(ArchiveTask {
            label: self.t(K::Packing).to_owned(),
            done: done.clone(),
            total: files.len(),
        });
        let label = self.t(K::Packed).to_owned();
        self.background(move || {
            let progress = |n: usize| done.store(n, Ordering::Relaxed);
            match xbolt_bsa::write::pack(&files, &out, format, compress, &progress) {
                Ok(()) => Msg::ArchiveDone(format!("{label}: {} ({})", out.display(), files.len()), Vec::new()),
                Err(e) => Msg::ArchiveDone(format!("{label}: 0/{}", files.len()), vec![e.to_string()]),
            }
        });
    }

    /// Background archive work finished.
    pub(crate) fn archive_done(&mut self, msg: String, errors: Vec<String>) {
        self.archives.task = None;
        for e in errors {
            self.log(e);
        }
        self.notify(msg);
    }
}

/// Writes one file of `archive` under `dest`.
fn extract_one(archive: &Archive, path: &str, dest: &Path, keep_folders: bool) -> Result<(), String> {
    let bytes = archive
        .read(path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{path}: not found"))?;
    // Archive paths are relative and `/` separated: no `..` gets out of `dest`.
    let rel: PathBuf = path
        .split('/')
        .filter(|c| !c.is_empty() && *c != "." && *c != "..")
        .collect();
    let out = if keep_folders {
        dest.join(&rel)
    } else {
        dest.join(rel.file_name().unwrap_or_default())
    };
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))
}
