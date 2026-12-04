// SPDX-License-Identifier: MIT OR Apache-2.0
// SPDX-FileCopyrightText: 2026 Hideyuki Tanaka (plamo-translate-desktop, commit 3d69a11)
//! In-process inference with llama.cpp (feature `llama`).
//!
//! A model is loaded on its own worker thread, which owns the model and its
//! context (KV cache) and translates one request after the other: llama.cpp's
//! context borrows its model, so both live in that thread until the model is
//! unloaded. [`Engine`] is a handle to the thread; [`current`] is the model
//! translation requests use.
//!
//! The structure (one worker owning model and session, prompt segments mapped
//! to special token ids while text is tokenized without special-token parsing,
//! greedy decoding until `<|plamo:tag|>` or end of generation, the thread
//! counts) is adapted from `crates/engine/src/llama.rs` of
//! [plamo-translate-desktop](https://github.com/tanakh/plamo-translate-desktop)
//! (commit 3d69a11, MIT OR Apache-2.0, © 2026 Hideyuki Tanaka). See `NOTICE.md`.

use std::{
    collections::HashMap,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::Duration,
};

use llama_cpp_2::{
    context::{LlamaContext, params::LlamaContextParams},
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
    token::LlamaToken,
};
use tokio_util::sync::CancellationToken;

use crate::{
    Error, Result,
    prompt::{self, Request, Segment},
};

/// How to load a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineOptions {
    /// Context window in tokens (prompt and output), at most what the model was trained with.
    pub n_ctx: u32,
    /// Layers offloaded to the GPU (needs a GPU build: features `vulkan` or `cuda`).
    pub gpu_layers: u32,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            n_ctx: 4096,
            gpu_layers: 0,
        }
    }
}

/// What the worker is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum EngineState {
    /// Loading, `0.0..=1.0`.
    Loading(f32),
    Ready,
    Failed(String),
    Unloaded,
}

/// A prompt piece owned by a job.
enum Piece {
    Special(&'static str),
    Text(String),
}

struct Job {
    pieces: Vec<Piece>,
    max_tokens: u32,
    cancel: CancellationToken,
    reply: tokio::sync::oneshot::Sender<Result<String>>,
}

/// A model loaded (or loading) on its worker thread. Cloning gives another
/// handle to the same model.
#[derive(Clone)]
pub struct Engine {
    tx: Sender<Job>,
    state: Arc<Mutex<EngineState>>,
    alive: Arc<AtomicBool>,
    path: Arc<PathBuf>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("path", &self.path)
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

/// llama.cpp's process-wide state, started once.
fn backend() -> Result<&'static LlamaBackend> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            // llama.cpp logs every tensor to stderr otherwise.
            llama_cpp_2::send_logs_to_tracing(llama_cpp_2::LogOptions::default().with_logs_enabled(false));
            LlamaBackend::init().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| Error::Engine(e.clone()))
}

impl Engine {
    /// Starts loading the GGUF model at `path`. `notify` is called when the
    /// state changes (e.g. to repaint).
    pub fn load(path: &Path, options: EngineOptions, notify: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, rx) = channel();
        let engine = Self {
            tx,
            state: Arc::new(Mutex::new(EngineState::Loading(0.0))),
            alive: Arc::new(AtomicBool::new(true)),
            path: Arc::new(path.to_owned()),
        };
        let (state, alive, path) = (engine.state.clone(), engine.alive.clone(), engine.path.clone());
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(notify);
        let spawned = std::thread::Builder::new().name("llama.cpp".into()).spawn(move || {
            let r = run(&path, options, &rx, &state, &alive, &notify);
            set(
                &state,
                match r {
                    Ok(()) => EngineState::Unloaded,
                    Err(e) => EngineState::Failed(e.to_string()),
                },
            );
            notify();
        });
        if let Err(e) = spawned {
            set(&engine.state, EngineState::Failed(e.to_string()));
        }
        engine
    }

    pub fn state(&self) -> EngineState {
        self.state.lock().map_or(EngineState::Unloaded, |s| s.clone())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stops loading, or frees the model after the request being translated.
    pub fn unload(&self) {
        self.alive.store(false, Ordering::Relaxed);
    }

    /// Translates one text. Waits while the model is loading.
    ///
    /// # Errors
    /// When the model failed or was unloaded, the prompt is too long, or `cancel` fires.
    pub async fn translate(&self, req: &Request<'_>, max_tokens: u32, cancel: CancellationToken) -> Result<String> {
        let pieces = prompt::segments(req)?
            .into_iter()
            .map(|s| match s {
                Segment::Special(t) => Piece::Special(t),
                Segment::Text(t) => Piece::Text(t.into_owned()),
            })
            .collect();
        let (reply, rx) = tokio::sync::oneshot::channel();
        let gone = || Error::Engine(format!("the model is not loaded ({:?})", self.state()));
        self.tx
            .send(Job {
                pieces,
                max_tokens,
                cancel: cancel.clone(),
                reply,
            })
            .map_err(|_| gone())?;
        tokio::select! {
            () = cancel.cancelled() => Err(Error::Cancelled),
            r = rx => r.map_err(|_| gone())?,
        }
    }
}

fn set(state: &Mutex<EngineState>, s: EngineState) {
    if let Ok(mut g) = state.lock() {
        *g = s;
    }
}

/// Thread counts suited to this machine: prompt processing scales with
/// physical cores, generation is memory-bound and stops improving after a few.
fn threads() -> (i32, i32) {
    let logical = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let physical = i32::try_from(logical / 2).unwrap_or(4).max(1);
    (physical.min(8), physical)
}

/// The worker: loads the model, then translates jobs until unloaded.
fn run(
    path: &Path,
    options: EngineOptions,
    rx: &Receiver<Job>,
    state: &Arc<Mutex<EngineState>>,
    alive: &Arc<AtomicBool>,
    notify: &Arc<dyn Fn() + Send + Sync>,
) -> Result<()> {
    let backend = backend()?;
    let progress = {
        let (state, alive, notify) = (state.clone(), alive.clone(), notify.clone());
        move |p: f32| {
            set(&state, EngineState::Loading(p));
            notify();
            // Returning false aborts the load.
            alive.load(Ordering::Relaxed)
        }
    };
    let params = LlamaModelParams::default()
        .with_n_gpu_layers(options.gpu_layers)
        .with_progress_callback(progress);
    let model = LlamaModel::load_from_file(backend, path, &params).map_err(|e| Error::Engine(e.to_string()))?;
    if !alive.load(Ordering::Relaxed) {
        return Ok(());
    }

    let vocab = model.vocab();
    let mut specials = HashMap::new();
    for s in prompt::SPECIALS {
        match vocab.tokenize(s.as_bytes(), false, true)[..] {
            [id] => {
                specials.insert(*s, id);
            }
            _ => {
                return Err(Error::Engine(format!(
                    "{s} is not a token of this model: is it a PLaMo model?"
                )));
            }
        }
    }
    let stops: Vec<LlamaToken> = prompt::STOPS
        .iter()
        .filter_map(|s| vocab.tokenize(s.as_bytes(), false, true).first().copied())
        .collect();

    let n_ctx = options.n_ctx.clamp(512, model.n_ctx_train().max(512));
    let (n_threads, n_threads_batch) = threads();
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(n_ctx))
        .with_n_batch(n_ctx.min(2048))
        .with_n_threads(n_threads)
        .with_n_threads_batch(n_threads_batch);
    let mut ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| Error::Engine(e.to_string()))?;
    let mut batch = LlamaBatch::new(ctx.n_batch() as usize, 1);
    set(state, EngineState::Ready);
    notify();

    let worker = Worker {
        model: &model,
        specials,
        stops,
    };
    while alive.load(Ordering::Relaxed) {
        let job = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(j) => j,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if job.cancel.is_cancelled() || job.reply.is_closed() {
            continue;
        }
        let r = worker.generate(&mut ctx, &mut batch, &job);
        let _ = job.reply.send(r);
    }
    Ok(())
}

struct Worker<'m> {
    model: &'m LlamaModel,
    specials: HashMap<&'static str, LlamaToken>,
    stops: Vec<LlamaToken>,
}

impl Worker<'_> {
    fn generate(&self, ctx: &mut LlamaContext<'_>, batch: &mut LlamaBatch<'_>, job: &Job) -> Result<String> {
        let vocab = self.model.vocab();
        // The prompt starts with PLaMo's BOS token.
        let mut tokens = Vec::new();
        for p in &job.pieces {
            match p {
                Piece::Special(s) => tokens.extend(self.specials.get(s)),
                // Without special-token parsing: text cannot inject control tokens.
                Piece::Text(t) => vocab.tokenize_into(t.as_bytes(), &mut tokens, false, false),
            }
        }
        let n_ctx = ctx.n_ctx() as usize;
        if tokens.len() + 16 >= n_ctx {
            return Err(Error::PromptTooLong {
                tokens: tokens.len(),
                n_ctx,
            });
        }
        let engine = |e: &dyn std::fmt::Display| Error::Engine(e.to_string());

        ctx.clear_kv_cache();
        let n_batch = ctx.n_batch() as usize;
        let last = tokens.len() - 1;
        for (chunk_index, chunk) in tokens.chunks(n_batch).enumerate() {
            batch.clear();
            for (i, &t) in chunk.iter().enumerate() {
                let pos = chunk_index * n_batch + i;
                #[expect(clippy::cast_possible_truncation, clippy::cast_possible_wrap, reason = "pos < n_ctx")]
                batch.add(t, pos as i32, &[0], pos == last).map_err(|e| engine(&e))?;
            }
            ctx.decode(batch).map_err(|e| engine(&e))?;
        }

        let mut sampler = LlamaSampler::greedy();
        let mut out = Vec::new();
        for pos in (tokens.len()..).take(job.max_tokens as usize) {
            if job.cancel.is_cancelled() || job.reply.is_closed() {
                return Err(Error::Cancelled);
            }
            let token = sampler.sample(ctx, batch.n_tokens() - 1);
            if self.stops.contains(&token) || vocab.is_eog(token) || pos >= n_ctx {
                break;
            }
            vocab.token_to_piece_into(token, &mut out, false, None);
            batch.clear();
            #[expect(clippy::cast_possible_truncation, clippy::cast_possible_wrap, reason = "pos < n_ctx")]
            batch.add(token, pos as i32, &[0], true).map_err(|e| engine(&e))?;
            ctx.decode(batch).map_err(|e| engine(&e))?;
        }
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }
}

/// The model translation requests use.
static CURRENT: Mutex<Option<Engine>> = Mutex::new(None);

/// The model translation requests use, if any.
pub fn current() -> Option<Engine> {
    CURRENT.lock().ok()?.clone()
}

/// Sets the model translation requests use, unloading the previous one.
pub fn set_current(engine: Option<Engine>) {
    if let Ok(mut c) = CURRENT.lock() {
        if let Some(old) = c.take() {
            old.unload();
        }
        *c = engine;
    }
}
