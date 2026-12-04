//! A game's `Data` directory as one virtual file system.
//!
//! Derived from `serde_bsa` (serde-hkx-enhanced, commit 8558e88); archives of
//! the Fallouts and Starfield (`.ba2`) are added.
//!
//! Loose files override archives, as in the game. Archives are opened in an
//! approximation of the game's load order: the base game archives first,
//! then the official DLCs, then every other archive alphabetically.
//!
//! Extra loose directories laid out like `Data` (e.g. a cache of extracted
//! files) can be layered on top with [`DataDir::with_overlay`].

use std::path::{Path, PathBuf};

use crate::{ArchiveSet, Error, Result, normalize};

#[derive(Debug)]
pub struct DataDir {
    /// Loose file roots, highest priority first.
    roots: Vec<PathBuf>,
    archives: ArchiveSet,
}

/// Base game / DLC archive name prefixes, in load order.
const LOAD_ORDER: &[&str] = &[
    "skyrim - ",
    "update",
    "dawnguard",
    "hearthfires",
    "dragonborn",
    "fallout4 - ",
    "dlcrobot",
    "dlcworkshop01",
    "dlccoast",
    "dlcworkshop02",
    "dlcworkshop03",
    "dlcnukaworld",
    "seventysix - ",
    "starfield - ",
    "constellation",
    "oldmars",
    "shatteredspace",
];

fn load_order_key(name: &str) -> (usize, String) {
    let lower = name.to_lowercase();
    let rank = LOAD_ORDER
        .iter()
        .position(|prefix| lower.starts_with(prefix))
        .unwrap_or(LOAD_ORDER.len());
    (rank, lower)
}

impl DataDir {
    /// Opens `root` (a `Data` directory) and every `*.bsa` and `*.ba2` directly in it.
    ///
    /// # Errors
    /// If the directory cannot be listed or an archive cannot be opened.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let mut archives: Vec<PathBuf> = std::fs::read_dir(&root)
            .map_err(Error::io(&root))?
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("bsa") || ext.eq_ignore_ascii_case("ba2"))
            })
            .collect();
        archives.sort_by_key(|path| load_order_key(&path.file_name().unwrap_or_default().to_string_lossy()));

        Ok(Self {
            archives: ArchiveSet::open(&archives)?,
            roots: vec![root],
        })
    }

    /// Adds a loose directory that takes priority over everything else.
    #[must_use]
    pub fn with_overlay(mut self, root: impl Into<PathBuf>) -> Self {
        self.roots.insert(0, root.into());
        self
    }

    /// The `Data` directory (lowest priority loose root).
    pub fn root(&self) -> &Path {
        self.roots.last().map_or_else(|| Path::new(""), PathBuf::as_path)
    }

    pub const fn archives(&self) -> &ArchiveSet {
        &self.archives
    }

    /// Reads a file (`strings/skyrim_english.strings`), loose files first.
    /// Loose names are matched ignoring case, as on Windows.
    ///
    /// # Errors
    /// If reading or decompression fails.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let relative = normalize(path);
        for root in &self.roots {
            if let Some(loose) = find_ignoring_case(root, &relative) {
                return std::fs::read(&loose).map(Some).map_err(Error::io(&loose));
            }
        }
        self.archives.read(path)
    }

    /// Normalized paths of every file under `prefix` (e.g. `strings/`),
    /// from archives and loose files, sorted and deduplicated.
    pub fn paths_under(&self, prefix: &str) -> Vec<String> {
        let prefix = normalize(prefix);
        let mut paths: Vec<String> = self
            .archives
            .paths()
            .filter(|p| p.starts_with(&prefix))
            .map(str::to_owned)
            .collect();

        for root in &self.roots {
            let mut stack = vec![root.join(&prefix)];
            while let Some(dir) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.filter_map(std::result::Result::ok) {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if let Ok(relative) = path.strip_prefix(root) {
                        paths.push(normalize(&relative.to_string_lossy()));
                    }
                }
            }
        }

        paths.sort_unstable();
        paths.dedup();
        paths
    }
}

/// `root/relative` (lowercase, `/` separated) with any letter case on disk.
fn find_ignoring_case(root: &Path, relative: &str) -> Option<PathBuf> {
    let exact = root.join(relative);
    if exact.is_file() {
        return Some(exact);
    }
    let mut dir = root.to_path_buf();
    for part in relative.split('/') {
        let next = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == part)
        })?;
        dir = next;
    }
    dir.is_file().then_some(dir)
}
