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

/// A folder of an archive, for the tree.
#[derive(Default)]
pub(crate) struct FolderNode {
    /// `meshes/actors/` (empty for the root).
    pub path: String,
    /// Files under it, in all its subfolders.
    pub files: usize,
    pub children: std::collections::BTreeMap<String, FolderNode>,
}

impl FolderNode {
    /// The folders of `paths`.
    fn build<'a>(paths: impl Iterator<Item = &'a str>) -> Self {
        let mut root = Self::default();
        for p in paths {
            root.files += 1;
            let mut node = &mut root;
            let mut prefix = String::new();
            let dirs = p.rsplit_once('/').map_or("", |(d, _)| d);
            for part in dirs.split('/').filter(|d| !d.is_empty()) {
                prefix.push_str(part);
                prefix.push('/');
                node = node.children.entry(part.to_owned()).or_insert_with(|| Self {
                    path: prefix.clone(),
                    ..Self::default()
                });
                node.files += 1;
            }
        }
        root
    }
}

/// Files to drag out of the window, extracted first.
pub(crate) struct DragOut {
    pub rows: Vec<usize>,
    /// A folder dragged: the files are put under its name (the path before
    /// it is left out). `None`: files dragged, laid out as extraction does.
    #[cfg_attr(
        not(any(windows, target_os = "macos")),
        expect(dead_code, reason = "dragging out is not supported: extracted as usual")
    )]
    pub folder: Option<String>,
}

/// The state of the archive page.
#[derive(Default)]
pub(crate) struct Archives {
    pub open: Vec<Arc<Archive>>,
    pub rows: Vec<ArchiveRow>,
    /// The archive the list shows (`None`: all).
    pub scope: Option<usize>,
    /// The folder of it the list shows (`meshes/`), with its subfolders.
    pub folder: Option<String>,
    /// The folders of each archive.
    pub trees: Vec<FolderNode>,
    /// The folders open in the tree: (archive, folder).
    pub expanded: std::collections::HashSet<(usize, String)>,
    /// The list shows other files: scroll it back to the top (else a short
    /// list stays scrolled past its end, and looks empty).
    pub scroll_top: bool,
    /// The preview of a row (its index).
    pub preview: Option<(usize, super::Preview)>,
    /// A drag out of the window, started this frame.
    pub drag_out: Option<DragOut>,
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

type ViewKey = (Option<usize>, Option<String>, String, bool, (ArchiveSort, bool), u64);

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
        let key: ViewKey = (
            self.scope,
            self.folder.clone(),
            self.search.clone(),
            self.regex,
            self.sort,
            self.generation,
        );
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        // Only reordered: the rows stay where they are.
        let moved = self
            .view_key
            .as_ref()
            .is_none_or(|k| (&k.0, &k.1, &k.2, k.3, k.5) != (&key.0, &key.1, &key.2, key.3, key.5));
        self.scroll_top |= moved;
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
            .filter(|(_, r)| {
                self.scope.is_none_or(|s| s == r.archive)
                    && self.folder.as_ref().is_none_or(|f| r.path.starts_with(f.as_str()))
                    && matcher(&r.path)
            })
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
        self.trees = self.open.iter().map(|a| FolderNode::build(a.paths())).collect();
        self.selected.clear();
        self.anchor = None;
        self.folder = None;
        self.expanded.clear();
        self.preview = None;
        self.generation += 1;
    }

    /// Opens (`open`) or closes, in the tree of archive `archive`, the folder
    /// `folder` (`meshes/`; empty: the archive) and every folder under it.
    pub(crate) fn expand_all(&mut self, archive: usize, folder: &str, open: bool) {
        if !open {
            self.expanded.retain(|(a, p)| *a != archive || !p.starts_with(folder));
            return;
        }
        let Some(mut node) = self.trees.get(archive) else {
            return;
        };
        for part in folder.split('/').filter(|p| !p.is_empty()) {
            let Some(n) = node.children.get(part) else { return };
            node = n;
        }
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            if !n.path.is_empty() && !n.children.is_empty() {
                self.expanded.insert((archive, n.path.clone()));
            }
            stack.extend(n.children.values());
        }
    }

    /// The rows of archive `archive` under `folder` (`meshes/`).
    pub(crate) fn rows_under(&self, archive: usize, folder: &str) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.archive == archive && r.path.starts_with(folder))
            .map(|(i, _)| i)
            .collect()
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
                self.s.add_recent_archive(path);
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

    /// Extracts `rows` into a folder the user picks, under their paths in
    /// the archive (`keep`) or each file alone.
    pub(crate) fn extract_rows(&mut self, rows: Vec<usize>, keep: bool) {
        if rows.is_empty() || self.archives.task.is_some() {
            return;
        }
        let Some(dest) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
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
                let layout = if keep { Layout::Folders(None) } else { Layout::Flat };
                if let Err(e) = extract_one(&archive, &path, &dest, &layout) {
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

/// Where an extracted file goes under the destination.
enum Layout<'a> {
    /// Its path in the archive, without the given start (a folder's parent).
    Folders(Option<&'a str>),
    /// Its file name only.
    Flat,
}

/// Writes one file of `archive` under `dest`.
fn extract_one(archive: &Archive, path: &str, dest: &Path, layout: &Layout<'_>) -> Result<(), String> {
    let bytes = archive
        .read(path)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{path}: not found"))?;
    let shown = match layout {
        Layout::Folders(Some(strip)) => path.strip_prefix(strip).unwrap_or(path),
        Layout::Folders(None) => path,
        Layout::Flat => path.rsplit('/').next().unwrap_or(path),
    };
    // Archive paths are relative and `/` separated: no `..` gets out of `dest`.
    let rel: PathBuf = shown
        .split('/')
        .filter(|c| !c.is_empty() && *c != "." && *c != "..")
        .collect();
    let out = dest.join(rel);
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))
}

impl App {
    /// Drags the files of [`Archives::drag_out`] out of the window: they are
    /// extracted into a temporary folder first, and dropped where the drag
    /// ends (Explorer, Finder) by the OS.
    pub(crate) fn drag_out(&mut self, frame: &eframe::Frame) {
        let Some(d) = self.archives.drag_out.take() else { return };
        #[cfg(any(windows, target_os = "macos"))]
        {
            match self.extract_for_drag(&d) {
                Ok(items) if !items.is_empty() => {
                    let r = drag::start_drag(
                        frame,
                        drag::DragItem::Files(items),
                        drag::Image::Raw(drag_image()),
                        |_, _| {},
                        drag::Options::default(),
                    );
                    if let Err(e) = r {
                        self.notify(e.to_string());
                    }
                }
                Ok(_) => {}
                Err(e) => self.notify(e),
            }
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            // No drag out of a winit window here: extract where the user picks.
            let _ = frame;
            self.notify(self.t(K::DragOutUnsupported).to_owned());
            self.extract_rows(d.rows, self.archives.keep_folders);
        }
    }

    /// Extracts the files of `d` into a new temporary folder; returns what
    /// is directly in it (the files, or the folders they are in).
    #[cfg(any(windows, target_os = "macos"))]
    fn extract_for_drag(&self, d: &DragOut) -> Result<Vec<PathBuf>, String> {
        let base = std::env::temp_dir().join("xbolt_drag");
        // The files of earlier drags were copied by now.
        let _ = std::fs::remove_dir_all(&base);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_nanos());
        let dir = base.join(nanos.to_string());
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // A folder keeps its name: the path before it is left out.
        let parent = d.folder.as_deref().map(|f| {
            let f = f.trim_end_matches('/');
            f.rfind('/').map_or("", |i| &f[..=i])
        });
        let layout = match parent {
            Some(p) => Layout::Folders(Some(p)),
            None if self.archives.keep_folders => Layout::Folders(None),
            None => Layout::Flat,
        };
        for &i in &d.rows {
            let Some(r) = self.archives.rows.get(i) else { continue };
            extract_one(&self.archives.open[r.archive], &r.path, &dir, &layout)?;
        }
        let mut items: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        items.sort();
        Ok(items)
    }
}

/// The picture under the cursor while dragging out: the icon, small.
#[cfg(any(windows, target_os = "macos"))]
fn drag_image() -> Vec<u8> {
    static ICON: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = image::load_from_memory(include_bytes!("../../../../../assets/icon-256.png"))
            .map(|i| i.thumbnail(64, 64))
            .and_then(|i| i.write_to(&mut out, image::ImageFormat::Png));
        out.into_inner()
    });
    ICON.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_count_the_files_under_them() {
        let t = FolderNode::build(["a/b/x.nif", "a/y.nif", "c/z.dds", "root.txt"].into_iter());
        assert_eq!(t.files, 4);
        let a = &t.children["a"];
        assert_eq!((a.path.as_str(), a.files), ("a/", 2));
        assert_eq!(a.children["b"].path, "a/b/");
        assert_eq!(t.children["c"].files, 1);
        assert_eq!(t.children.len(), 2);
    }

    #[test]
    fn expands_and_collapses_a_subtree() {
        let mut a = Archives::new();
        a.trees = vec![FolderNode::build(["a/b/c/x", "a/y", "d/e/z"].into_iter())];
        a.expand_all(0, "a/", true);
        let mut open: Vec<_> = a.expanded.iter().map(|(_, p)| p.as_str()).collect();
        open.sort_unstable();
        // Folders without subfolders have nothing to open.
        assert_eq!(open, ["a/", "a/b/"]);
        a.expand_all(0, "", true);
        assert!(a.expanded.contains(&(0, "d/".to_owned())));
        a.expand_all(0, "a/", false);
        let open: Vec<_> = a.expanded.iter().map(|(_, p)| p.as_str()).collect();
        assert_eq!(open, ["d/"]);
    }
}
