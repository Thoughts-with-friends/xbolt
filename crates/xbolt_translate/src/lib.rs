//! Asynchronous batch translation.
//!
//! [`spawn`] splits the items into batches (by count and characters), sends
//! them concurrently (bounded by [`ProviderConfig::concurrency`], spaced by
//! [`ProviderConfig::min_interval_ms`]) and reports each result as an
//! [`Event`] on a channel, so a GUI can poll it every frame.
//!
//! Providers:
//! - OpenAI-compatible chat completions: OpenAI, and local servers such as
//!   Ollama, LM Studio, llama.cpp, vLLM, KoboldCpp.
//! - Anthropic Messages API.
//! - DeepL.
//! - Google Translate (free endpoint, one string per request).
//! - With feature `plamo`: PLaMo 3 Translate, in this process (one string per
//!   request).

mod config;
mod lang;
mod llm;
mod mt;
#[cfg(feature = "plamo")]
mod plamo;

use std::{
    collections::HashMap,
    sync::{Arc, mpsc::Sender},
    time::Duration,
};

use tokio::sync::{Mutex, Semaphore};
use tokio_util::sync::CancellationToken;

pub use self::{
    config::{DEFAULT_SYSTEM_PROMPT, ProviderConfig, ProviderKind},
    lang::{deepl_code, google_code},
};

/// A text to translate.
#[derive(Clone, Debug, Default)]
pub struct Item {
    /// Caller's id, echoed in [`Event`]s.
    pub id: usize,
    pub text: String,
    /// Where the text appears (`BOOK:FULL`, `$MCM_KEY`, ...), to help LLMs.
    pub context: String,
    /// `(source, dest)` terms found in the text.
    pub glossary: Vec<(String, String)>,
}

/// A batch translation job.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub source_lang: String,
    pub dest_lang: String,
    pub items: Vec<Item>,
}

/// Progress of a job.
#[derive(Clone, Debug)]
pub enum Event {
    Translated { id: usize, text: String },
    Failed { id: usize, error: String },
    Progress { done: usize, total: usize },
    Log(String),
    Finished { cancelled: bool },
}

/// Errors of one request.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HTTP: {0}")]
    Http(#[from] reqwest::Error),
    #[error("HTTP {status}: {body}")]
    Status {
        status: u16,
        body: String,
        retry_after: Option<u64>,
    },
    #[error("unexpected response: {0}")]
    Response(String),
    #[error("refused by the model: {0}")]
    Refusal(String),
    #[error("{0}")]
    Config(String),
}

impl Error {
    /// Whether retrying may help (rate limits, server errors, network).
    fn is_transient(&self) -> bool {
        match self {
            Self::Http(e) => e.is_timeout() || e.is_connect() || e.is_request(),
            Self::Status { status, .. } => *status == 429 || *status >= 500,
            _ => false,
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Status {
                retry_after: Some(s), ..
            } => Some(Duration::from_secs(*s)),
            _ => None,
        }
    }
}

/// Builds an HTTP client for a provider.
fn client(cfg: &ProviderConfig) -> Result<reqwest::Client, Error> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(cfg.timeout_secs.max(5)))
        .user_agent(concat!("xbolt/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

/// Translates a batch with retries for transient errors. Returns the texts by item id.
async fn translate_batch(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    req: &Request,
    batch: &[Item],
    cancel: &CancellationToken,
) -> Result<HashMap<usize, String>, Error> {
    let mut attempt = 0;
    loop {
        let r = match cfg.kind {
            ProviderKind::OpenAiCompatible | ProviderKind::Anthropic => llm::translate(http, cfg, req, batch).await,
            ProviderKind::DeepL => mt::deepl(http, cfg, req, batch).await,
            ProviderKind::GoogleFree => mt::google(http, req, batch).await,
            #[cfg(feature = "plamo")]
            ProviderKind::PlamoInProcess => plamo::translate(req, batch, cfg.max_tokens, cancel).await,
            #[cfg(not(feature = "plamo"))]
            ProviderKind::PlamoInProcess => Err(Error::Config(
                "this build of xbolt has no PLaMo support (feature `plamo`)".into(),
            )),
            ProviderKind::Plamo => Err(Error::Config(
                "PLaMo on llama-server is no longer supported: use PLaMo (built-in)".into(),
            )),
        };
        match r {
            Err(e) if e.is_transient() && attempt < cfg.max_retries => {
                attempt += 1;
                let wait = e.retry_after().unwrap_or(Duration::from_secs(2u64.pow(attempt)));
                tokio::select! {
                    () = cancel.cancelled() => return Err(e),
                    () = tokio::time::sleep(wait) => {}
                }
            }
            r => return r,
        }
    }
}

/// Splits items into batches of at most `max_items` items and about `max_chars` characters.
fn batches(items: &[Item], max_items: usize, max_chars: usize) -> Vec<Vec<Item>> {
    let mut out = Vec::new();
    let mut cur: Vec<Item> = Vec::new();
    let mut chars = 0;
    for it in items {
        let n = it.text.chars().count();
        if !cur.is_empty() && (cur.len() >= max_items.max(1) || chars + n > max_chars.max(1)) {
            out.push(std::mem::take(&mut cur));
            chars = 0;
        }
        chars += n;
        cur.push(it.clone());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Starts a job on `rt`. Events go to `tx`; `notify` is called after each
/// event (e.g. to request a repaint). Cancel with `cancel`.
pub fn spawn(
    rt: &tokio::runtime::Handle,
    cfg: ProviderConfig,
    req: Request,
    tx: Sender<Event>,
    cancel: CancellationToken,
    notify: impl Fn() + Send + Sync + 'static,
) -> tokio::task::JoinHandle<()> {
    rt.spawn(async move {
        let notify = Arc::new(notify);
        let send = {
            let notify = Arc::clone(&notify);
            move |e: Event| {
                let _ = tx.send(e);
                notify();
            }
        };
        let total = req.items.len();
        let http = match client(&cfg) {
            Ok(c) => c,
            Err(e) => {
                send(Event::Log(format!("error: {e}")));
                send(Event::Finished { cancelled: false });
                return;
            }
        };
        let (max_items, max_chars) = match cfg.kind {
            ProviderKind::GoogleFree | ProviderKind::Plamo | ProviderKind::PlamoInProcess => (1, usize::MAX),
            _ => (cfg.max_items, cfg.max_chars),
        };
        let all = batches(&req.items, max_items, max_chars);
        send(Event::Log(format!(
            "{total} strings in {} requests via {}",
            all.len(),
            cfg.name
        )));
        let cfg = Arc::new(cfg);
        let req = Arc::new(Request {
            items: Vec::new(),
            ..req
        });
        let sem = Arc::new(Semaphore::new(cfg.concurrency.max(1)));
        let next_slot = Arc::new(Mutex::new(tokio::time::Instant::now()));
        let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut set = tokio::task::JoinSet::new();
        for batch in all {
            let (cfg, req, sem, next_slot, done, http, cancel) = (
                cfg.clone(),
                req.clone(),
                sem.clone(),
                next_slot.clone(),
                done.clone(),
                http.clone(),
                cancel.clone(),
            );
            let send = send.clone();
            set.spawn(async move {
                let Ok(_permit) = sem.acquire().await else { return };
                if cancel.is_cancelled() {
                    return;
                }
                // Space request starts by `min_interval_ms`.
                let wait_until = {
                    let mut slot = next_slot.lock().await;
                    let now = tokio::time::Instant::now();
                    let at = (*slot).max(now);
                    *slot = at + Duration::from_millis(cfg.min_interval_ms);
                    at
                };
                tokio::select! {
                    () = cancel.cancelled() => return,
                    () = tokio::time::sleep_until(wait_until) => {}
                }
                let result = tokio::select! {
                    () = cancel.cancelled() => return,
                    r = translate_batch(&http, &cfg, &req, &batch, &cancel) => r,
                };
                let mut missing: Vec<&Item> = Vec::new();
                match result {
                    Ok(mut map) => {
                        for it in &batch {
                            match map.remove(&it.id) {
                                Some(t) => send(Event::Translated { id: it.id, text: t }),
                                None => missing.push(it),
                            }
                        }
                    }
                    Err(e) if batch.len() > 1 && !matches!(e, Error::Config(_)) => {
                        send(Event::Log(format!(
                            "batch of {} failed ({e}); retrying one by one",
                            batch.len()
                        )));
                        missing.extend(batch.iter());
                    }
                    Err(e) => {
                        for it in &batch {
                            send(Event::Failed {
                                id: it.id,
                                error: e.to_string(),
                            });
                        }
                        let n = done.fetch_add(batch.len(), std::sync::atomic::Ordering::Relaxed) + batch.len();
                        send(Event::Progress { done: n, total });
                        return;
                    }
                }
                // Items the batch answer lacked: one request each.
                for it in &missing {
                    if cancel.is_cancelled() {
                        return;
                    }
                    let one = std::slice::from_ref(*it);
                    match translate_batch(&http, &cfg, &req, one, &cancel).await {
                        Ok(mut m) => match m.remove(&it.id).or_else(|| m.into_values().next()) {
                            Some(t) => send(Event::Translated { id: it.id, text: t }),
                            None => send(Event::Failed {
                                id: it.id,
                                error: "no translation in the answer".into(),
                            }),
                        },
                        Err(e) => send(Event::Failed {
                            id: it.id,
                            error: e.to_string(),
                        }),
                    }
                }
                let n = done.fetch_add(batch.len(), std::sync::atomic::Ordering::Relaxed) + batch.len();
                send(Event::Progress { done: n, total });
            });
        }
        // On cancel, abort every request at once: a batch may be in its
        // one-by-one retries, or waiting for a slow server.
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    set.abort_all();
                    while set.join_next().await.is_some() {}
                    break;
                }
                r = set.join_next() => if r.is_none() { break },
            }
        }
        send(Event::Finished {
            cancelled: cancel.is_cancelled(),
        });
    })
}

/// Lists the models of an OpenAI-compatible or Anthropic endpoint.
///
/// # Errors
/// On HTTP failure or an unexpected answer.
pub async fn list_models(cfg: &ProviderConfig) -> Result<Vec<String>, Error> {
    llm::list_models(&client(cfg)?, cfg).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cancelling stops a job whose requests never get an answer.
    #[test]
    fn cancel_aborts_pending_requests() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        // A server that accepts connections and never answers.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for c in listener.incoming() {
                held.push(c);
            }
        });
        let cfg = ProviderConfig {
            base_url: format!("http://127.0.0.1:{port}/v1"),
            api_key: "x".into(),
            model: "m".into(),
            max_items: 1,
            concurrency: 2,
            min_interval_ms: 0,
            ..ProviderConfig::default()
        };
        let items = (0..20)
            .map(|id| Item {
                id,
                text: format!("t{id}"),
                ..Item::default()
            })
            .collect();
        let req = Request {
            source_lang: "english".into(),
            dest_lang: "japanese".into(),
            items,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = CancellationToken::new();
        let _job = spawn(rt.handle(), cfg, req, tx, cancel.clone(), || {});
        std::thread::sleep(Duration::from_millis(300));
        cancel.cancel();
        let start = std::time::Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Event::Finished { cancelled }) => {
                    assert!(cancelled);
                    break;
                }
                Ok(_) => {}
                Err(e) => panic!("not finished: {e}"),
            }
        }
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn batching() {
        let items: Vec<Item> = (0..5)
            .map(|i| Item {
                id: i,
                text: "x".repeat(i * 10 + 1),
                ..Item::default()
            })
            .collect();
        let b = batches(&items, 2, 1000);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 1]);
        let b = batches(&items, 10, 25);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1, 1, 1]);
    }
}
