//! Local models (PLaMo 3 Translate): finding and downloading PFN's GGUF files
//! on Hugging Face, and running one in process (feature `plamo`) or with
//! llama.cpp's `llama-server`.

use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
};

use tokio_util::sync::CancellationToken;
use xbolt_plamo::{
    catalog::ModelFile,
    hf::{Download, DownloadEvent},
};
use xbolt_translate::{ProviderConfig, ProviderKind};

use crate::{
    app::{App, Log, Msg},
    settings::{MODELS_DIR, Runner},
};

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
    /// An installer of llama.cpp is running.
    pub installing: bool,
    server: Option<Child>,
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

    /// Whether `llama-server` is running (and was started here).
    pub(crate) fn server_running(&mut self) -> bool {
        self.server.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }
}

/// Whether `file` was downloaded into [`MODELS_DIR`].
pub(crate) fn is_downloaded(file: &ModelFile) -> bool {
    std::path::Path::new(MODELS_DIR).join(file.file_name()).is_file()
}

/// The downloaded models (`.gguf` files of [`MODELS_DIR`]).
pub(crate) fn local_models() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(MODELS_DIR)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")))
        .collect();
    v.sort();
    v
}

/// The package manager command that installs llama.cpp on this OS.
pub(crate) fn install_command() -> Option<(&'static str, Vec<&'static str>)> {
    if cfg!(windows) {
        Some((
            "winget",
            vec![
                "install",
                "--id",
                "ggml.llamacpp",
                "-e",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ],
        ))
    } else if cfg!(target_os = "macos") || which("brew").is_some() {
        Some(("brew", vec!["install", "llama.cpp"]))
    } else if which("apt-get").is_some() {
        // Needs root: pkexec asks for the password graphically.
        Some(("pkexec", vec!["apt-get", "install", "-y", "llama.cpp"]))
    } else {
        None
    }
}

/// `name` (`.exe` on Windows) in `PATH`.
fn which(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
}

/// Finds `llama-server`: in `PATH`, then where package managers put it
/// (this process's `PATH` predates an installation).
pub(crate) fn find_llama_server() -> Option<PathBuf> {
    if let Some(p) = which("llama-server") {
        return Some(p);
    }
    let exe = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    let mut dirs: Vec<PathBuf> = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/home/linuxbrew/.linuxbrew/bin"),
        PathBuf::from("/usr/bin"),
    ];
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let winget = local.join("Microsoft").join("WinGet");
        dirs.insert(0, winget.join("Links"));
        // Portable packages: `Packages/ggml.llamacpp_<source>/llama-server.exe` (maybe in a subdirectory).
        for e in std::fs::read_dir(winget.join("Packages"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if e.file_name().to_string_lossy().starts_with("ggml.llamacpp") {
                dirs.push(e.path());
                for sub in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                    dirs.push(sub.path());
                }
            }
        }
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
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

/// Runs a command, logging its output lines.
async fn run_logged(program: &str, args: &[&str], log: &Log) -> Result<(), String> {
    use tokio::io::AsyncBufReadExt as _;
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{program}: {e}"))?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    let pipe = |r: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>| {
        let log = log.clone();
        async move {
            let Some(r) = r else { return };
            let mut lines = tokio::io::BufReader::new(r).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                // winget draws progress with `\r`: keep the last state of a line.
                let l = l.rsplit('\r').next().unwrap_or_default().trim().to_owned();
                if !l.is_empty() && l.chars().any(char::is_alphanumeric) {
                    log.push(l);
                }
            }
        }
    };
    let out: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>> = out.map(|o| Box::new(o) as _);
    let err: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>> = err.map(|e| Box::new(e) as _);
    tokio::join!(pipe(out), pipe(err));
    let status = child.wait().await.map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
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
            dir: PathBuf::from(MODELS_DIR),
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
        let mut finished = false;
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
    }

    /// Installs llama.cpp with the OS package manager, then finds `llama-server`.
    pub(crate) fn install_server(&mut self) {
        let Some((program, args)) = install_command() else {
            self.log("no package manager found: install llama.cpp from https://github.com/ggml-org/llama.cpp/releases");
            return;
        };
        self.log(format!("> {program} {}", args.join(" ")));
        self.local.installing = true;
        self.busy += 1;
        let (tx, ctx, log) = (self.tx.clone(), self.ctx.clone(), self.log.clone());
        self.rt.spawn(async move {
            let r = run_logged(program, &args, &log).await;
            let r = r.map(|()| find_llama_server());
            let _ = tx.send(Msg::ServerInstalled(r));
            ctx.request_repaint();
        });
    }

    /// Starts `llama-server` with the selected model.
    pub(crate) fn start_server(&mut self) {
        self.stop_server();
        let l = &self.s.local;
        if l.model.trim().is_empty() {
            self.log("no model selected");
            return;
        }
        let mut cmd = Command::new(l.server_path.trim());
        cmd.args(["-m", l.model.trim()])
            .args(["--port", &l.port.to_string()])
            .args(["-c", &l.ctx_size.to_string()])
            .args(["-ngl", &l.gpu_layers.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        match cmd.spawn() {
            Ok(mut c) => {
                self.log(format!("llama-server started (pid {}) on port {}", c.id(), l.port));
                // Its messages (model loading, errors) go to the log.
                if let Some(err) = c.stderr.take() {
                    let (log, ctx) = (self.log.clone(), self.ctx.clone());
                    std::thread::spawn(move || {
                        use std::io::BufRead as _;
                        for line in std::io::BufReader::new(err).lines().map_while(Result::ok) {
                            log.push(format!("[llama-server] {line}"));
                            ctx.request_repaint();
                        }
                    });
                }
                self.local.server = Some(c);
            }
            Err(e) => self.log(format!("{}: {e}", l.server_path)),
        }
    }

    pub(crate) fn stop_server(&mut self) {
        if let Some(mut c) = self.local.server.take() {
            let _ = c.kill();
            let _ = c.wait();
            self.log("llama-server stopped");
        }
    }

    /// Selects the PLaMo provider of the runner, adding one if needed.
    pub(crate) fn use_plamo(&mut self) {
        let (kind, preset) = match self.s.local.runner() {
            Runner::InProcess => (ProviderKind::PlamoInProcess, ProviderConfig::plamo_in_process()),
            Runner::Server => (ProviderKind::Plamo, ProviderConfig::plamo(self.s.local.port)),
        };
        let i = match self.s.providers.iter().position(|p| p.kind == kind) {
            Some(i) => i,
            None => {
                self.s.providers.push(preset);
                self.s.providers.len() - 1
            }
        };
        if kind == ProviderKind::Plamo {
            self.s.providers[i].base_url = format!("http://127.0.0.1:{}", self.s.local.port);
        }
        self.s.active_provider = i;
    }

    /// Loads the selected model in process.
    #[cfg(feature = "plamo")]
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
    #[cfg(feature = "plamo")]
    pub(crate) fn unload_model(&mut self) {
        if xbolt_plamo::engine::current().is_some() {
            xbolt_plamo::engine::set_current(None);
            self.log("model unloaded");
        }
    }

    /// Loads the selected model on start, if the settings say so.
    pub(crate) fn autoload_model(&mut self) {
        #[cfg(feature = "plamo")]
        if self.s.local.autoload && self.s.local.runner() == Runner::InProcess && !self.s.local.model.is_empty() {
            self.load_model();
        }
    }
}
