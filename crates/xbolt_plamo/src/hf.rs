//! Hugging Face model files: listing a repository and resumable downloads with progress.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    time::Duration,
};

use tokio::io::AsyncWriteExt as _;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, error::status_error};

const API: &str = "https://huggingface.co/api/models";

/// A file of a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HfFile {
    pub path: String,
    pub size: u64,
}

/// Progress of a download.
#[derive(Clone, Debug)]
pub enum DownloadEvent {
    Progress {
        done: u64,
        total: u64,
    },
    /// The file is complete at this path.
    Finished(PathBuf),
    Failed(String),
    Cancelled,
}

pub(crate) fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .user_agent(concat!("xbolt/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

pub(crate) fn auth(rb: reqwest::RequestBuilder, token: &str) -> reqwest::RequestBuilder {
    if token.trim().is_empty() {
        rb
    } else {
        rb.bearer_auth(token.trim())
    }
}

/// GETs JSON from the Hugging Face API.
pub(crate) async fn get_json(http: &reqwest::Client, url: &str, token: &str) -> Result<serde_json::Value> {
    let resp = auth(http.get(url), token).send().await?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    Ok(resp.json().await?)
}

/// The `.gguf` files of `repo` (`owner/name`), smallest first.
///
/// # Errors
/// On HTTP failure or an unexpected answer.
pub async fn list_gguf(repo: &str, token: &str) -> Result<Vec<HfFile>> {
    list_gguf_with(&client()?, repo, token).await
}

pub(crate) async fn list_gguf_with(http: &reqwest::Client, repo: &str, token: &str) -> Result<Vec<HfFile>> {
    let v = get_json(http, &format!("{API}/{}/tree/main", repo.trim()), token).await?;
    let mut files: Vec<HfFile> = v
        .as_array()
        .ok_or_else(|| Error::Response(v.to_string()))?
        .iter()
        .filter(|f| f["type"] == "file")
        .filter_map(|f| {
            let path = f["path"].as_str()?;
            let size = f["lfs"]["size"].as_u64().or_else(|| f["size"].as_u64()).unwrap_or(0);
            path.to_ascii_lowercase().ends_with(".gguf").then(|| HfFile {
                path: path.to_owned(),
                size,
            })
        })
        .collect();
    files.sort_by_key(|f| f.size);
    Ok(files)
}

/// What to download.
#[derive(Clone, Debug)]
pub struct Download {
    /// `owner/name`.
    pub repo: String,
    /// The file's path in the repository.
    pub file: String,
    /// Hugging Face token for gated models; empty for none.
    pub token: String,
    /// Where to save it.
    pub dir: PathBuf,
}

/// Downloads a file into its directory, resuming a previous `.part` download.
/// Events go to `tx`; `notify` is called after each (e.g. to repaint).
pub fn spawn_download(
    rt: &tokio::runtime::Handle,
    d: Download,
    tx: Sender<DownloadEvent>,
    cancel: CancellationToken,
    notify: impl Fn() + Send + Sync + 'static,
) -> tokio::task::JoinHandle<()> {
    rt.spawn(async move {
        let send = |e: DownloadEvent| {
            let _ = tx.send(e);
            notify();
        };
        let r = tokio::select! {
            () = cancel.cancelled() => { send(DownloadEvent::Cancelled); return; }
            r = download(&d.repo, &d.file, &d.token, &d.dir, &send) => r,
        };
        match r {
            Ok(p) => send(DownloadEvent::Finished(p)),
            Err(e) => send(DownloadEvent::Failed(e.to_string())),
        }
    })
}

async fn download(repo: &str, file: &str, token: &str, dir: &Path, send: &impl Fn(DownloadEvent)) -> Result<PathBuf> {
    let name = Path::new(file)
        .file_name()
        .map_or_else(|| file.to_owned(), |n| n.to_string_lossy().into_owned());
    let dest = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    tokio::fs::create_dir_all(dir).await.map_err(Error::io(dir))?;
    let have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);
    let url = format!("https://huggingface.co/{}/resolve/main/{file}", repo.trim());
    let mut rb = auth(client()?.get(url), token);
    if have > 0 {
        rb = rb.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut resp = rb.send().await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(status_error(resp).await);
    }
    // The server may ignore the range: then start over.
    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut done = if resumed { have } else { 0 };
    let total = done + resp.content_length().unwrap_or(0);
    let mut out = tokio::fs::OpenOptions::new()
        .create(true)
        .append(resumed)
        .write(true)
        .truncate(!resumed)
        .open(&part)
        .await
        .map_err(Error::io(&part))?;
    let mut last = std::time::Instant::now();
    while let Some(chunk) = resp.chunk().await? {
        out.write_all(&chunk).await.map_err(Error::io(&part))?;
        done += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(100) {
            last = std::time::Instant::now();
            send(DownloadEvent::Progress { done, total });
        }
    }
    out.flush().await.map_err(Error::io(&part))?;
    drop(out);
    send(DownloadEvent::Progress { done, total });
    tokio::fs::rename(&part, &dest).await.map_err(Error::io(&dest))?;
    Ok(dest)
}
