//! Local models (PLaMo 3 Translate): finding and downloading PFN's GGUF files
//! on Hugging Face, and running one in xbolt with llama.cpp: nothing to
//! install, as plamo-translate-desktop does.

use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
};

use tokio_util::sync::CancellationToken;
use xbolt_plamo::{
    catalog::ModelFile,
    hf::{Download, DownloadEvent},
};
use xbolt_translate::{ProviderConfig, ProviderKind};

use crate::app::{App, Log, Msg};

/// A download in progress.
pub(crate) struct DownloadJob {
    pub file: String,
    rx: Receiver<DownloadEvent>,
    cancel: CancellationToken,
    pub done: u64,
    pub total: u64,
}

/// State of the local model window.
#[derive(Default)]
pub(crate) struct LocalModel {
    /// PFN's GGUF files (and those of the extra repository).
    pub files: Vec<ModelFile>,
    pub listing: bool,
    /// The files were listed once (the window lists them when first shown).
    pub listed: bool,
    pub download: Option<DownloadJob>,
    /// The downloaded model whose deletion is to be confirmed.
    pub confirm_delete: Option<PathBuf>,
}

impl LocalModel {
    pub(crate) fn files_listed(&mut self, r: Result<Vec<ModelFile>, String>, log: &Log) {
        self.listing = false;
        self.listed = true;
        match r {
            Ok(f) => self.files = f,
            Err(e) => log.push(e),
        }
    }
}

/// Whether `file` was downloaded into [`models_dir`](crate::paths::models_dir).
pub(crate) fn is_downloaded(file: &ModelFile) -> bool {
    crate::paths::models_dir().join(file.file_name()).is_file()
}

/// The models folder of plamo-translate-desktop, if it is installed: its
/// downloads are listed too.
pub(crate) fn plamo_desktop_dir() -> Option<PathBuf> {
    let d = dirs::data_local_dir()?.join("plamo-translate-desktop/data/models");
    d.is_dir().then_some(d)
}

/// The folders whose models are listed: the downloads, plamo-translate-desktop's,
/// and those of the settings.
pub(crate) fn model_dirs(extra: &[String]) -> Vec<PathBuf> {
    let mut dirs = vec![crate::paths::models_dir()];
    dirs.extend(plamo_desktop_dir());
    dirs.extend(
        extra
            .iter()
            .map(|d| PathBuf::from(d.trim()))
            .filter(|d| !d.as_os_str().is_empty()),
    );
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(std::fs::canonicalize(d).unwrap_or_else(|_| d.clone())));
    dirs
}

/// The `.gguf` files of [`model_dirs`] (subfolders too: some apps keep one
/// folder per model).
pub(crate) fn local_models(extra: &[String]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for d in model_dirs(extra) {
        let mut stack = vec![d];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")) {
                    v.push(p);
                }
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Whether `a` and `b` name the same file (`./x` and `x` do).
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || std::fs::canonicalize(a)
            .ok()
            .is_some_and(|a| std::fs::canonicalize(b).ok() == Some(a))
}

/// `1.5 GB`.
pub(crate) fn human_size(n: u64) -> String {
    #[expect(clippy::cast_precision_loss, reason = "display")]
    let f = n as f64;
    match n {
        0..1_000_000 => format!("{:.0} KB", f / 1e3),
        1_000_000..1_000_000_000 => format!("{:.0} MB", f / 1e6),
        _ => format!("{:.2} GB", f / 1e9),
    }
}

impl App {
    /// Lists PFN's PLaMo 3 Translate files, and those of the extra repository.
    pub(crate) fn list_hf_files(&mut self) {
        if self.local.listing {
            return;
        }
        let (repo, token) = (self.s.local.repo.trim().to_owned(), self.s.local.hf_token.clone());
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.local.listing = true;
        self.rt.spawn(async move {
            let r = async {
                let mut files = xbolt_plamo::catalog::discover(&token).await?;
                if !repo.is_empty() && !files.iter().any(|f| f.repo.eq_ignore_ascii_case(&repo)) {
                    files.extend(xbolt_plamo::catalog::list_repo(&repo, &token).await?);
                }
                Ok::<_, xbolt_plamo::Error>(files)
            }
            .await
            .map_err(|e| format!("Hugging Face: {e}"));
            let _ = tx.send(Msg::HfFiles(r));
            ctx.request_repaint();
        });
    }

    pub(crate) fn download_model(&mut self, file: &ModelFile) {
        if self.local.download.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let cancel = CancellationToken::new();
        let d = Download {
            repo: file.repo.clone(),
            file: file.path.clone(),
            token: self.s.local.hf_token.clone(),
            dir: crate::paths::models_dir(),
        };
        let ctx = self.ctx.clone();
        xbolt_plamo::hf::spawn_download(self.rt.handle(), d, tx, cancel.clone(), move || ctx.request_repaint());
        self.local.download = Some(DownloadJob {
            file: file.path.clone(),
            rx,
            cancel,
            done: 0,
            total: 0,
        });
    }

    pub(crate) fn cancel_download(&self) {
        if let Some(d) = &self.local.download {
            d.cancel.cancel();
        }
    }

    pub(crate) fn poll_local(&mut self) {
        let (mut finished, mut load) = (false, false);
        if let Some(d) = &mut self.local.download {
            while let Ok(ev) = d.rx.try_recv() {
                match ev {
                    DownloadEvent::Progress { done, total } => {
                        d.done = done;
                        d.total = total;
                    }
                    DownloadEvent::Finished(p) => {
                        self.log.push(format!("downloaded {}", p.display()));
                        self.s.local.model = p.display().to_string();
                        finished = true;
                        load = true;
                    }
                    DownloadEvent::Failed(e) => {
                        self.log.push(format!("{}: {e}", d.file));
                        finished = true;
                    }
                    DownloadEvent::Cancelled => finished = true,
                }
            }
        }
        if finished {
            self.local.download = None;
        }
        if load {
            self.load_model();
        }
    }

    /// Whether the selected model is loaded or loading.
    pub(crate) fn model_usable(&self) -> bool {
        use xbolt_plamo::engine::EngineState;
        xbolt_plamo::engine::current().is_some_and(|e| {
            matches!(e.state(), EngineState::Ready | EngineState::Loading(_))
                && same_file(e.path(), std::path::Path::new(self.s.local.model.trim()))
        })
    }

    /// Selects `path` and loads it, unless it is loaded already.
    pub(crate) fn select_model(&mut self, path: &std::path::Path) {
        self.s.local.model = path.display().to_string();
        if !self.model_usable() {
            self.load_model();
        }
    }

    /// Selects the built-in PLaMo provider, adding one if needed.
    pub(crate) fn use_plamo(&mut self) {
        let i = match self
            .s
            .providers
            .iter()
            .position(|p| p.kind == ProviderKind::PlamoInProcess)
        {
            Some(i) => i,
            None => {
                self.s.providers.push(ProviderConfig::plamo_in_process());
                self.s.providers.len() - 1
            }
        };
        self.s.active_provider = i;
    }

    /// Loads the selected model in process.
    pub(crate) fn load_model(&mut self) {
        use xbolt_plamo::engine::{Engine, EngineOptions, set_current};
        let l = &self.s.local;
        let path = PathBuf::from(l.model.trim());
        if !path.is_file() {
            self.log(format!("model not found: {}", path.display()));
            return;
        }
        let options = EngineOptions {
            n_ctx: l.ctx_size,
            gpu_layers: l.gpu_layers.max(0).unsigned_abs(),
        };
        let ctx = self.ctx.clone();
        self.log(format!("loading {}", path.display()));
        set_current(Some(Engine::load(&path, options, move || ctx.request_repaint())));
    }

    /// Frees the model loaded in process.
    pub(crate) fn unload_model(&mut self) {
        if xbolt_plamo::engine::current().is_some() {
            xbolt_plamo::engine::set_current(None);
            self.log("model unloaded");
        }
    }

    /// Deletes a model xbolt downloaded, unloading it first if it is loaded.
    pub(crate) fn delete_model(&mut self, path: &std::path::Path) {
        self.local.confirm_delete = None;
        if xbolt_plamo::engine::current().is_some_and(|e| same_file(e.path(), path)) {
            self.unload_model();
        }
        // Compared before the file is gone (they are compared canonical).
        let selected = same_file(std::path::Path::new(self.s.local.model.trim()), path);
        match std::fs::remove_file(path) {
            Ok(()) => {
                if selected {
                    self.s.local.model.clear();
                }
                self.notify(format!("{}: {}", self.t(crate::i18n::K::ModelDeleted), path.display()));
            }
            Err(e) => self.notify(format!("{}: {e}", path.display())),
        }
    }

    /// Loads the selected model on start, if the settings say so.
    pub(crate) fn autoload_model(&mut self) {
        if self.s.local.autoload && !self.s.local.model.is_empty() {
            self.load_model();
        }
    }
}
