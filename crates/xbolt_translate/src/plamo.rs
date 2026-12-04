//! PLaMo 3 Translate (`pfnet/plamo-3-translate-*`), one text per request:
//!
//! - [`ProviderKind::Plamo`](crate::ProviderKind::Plamo): llama.cpp's
//!   `llama-server` at `base_url` (see [`xbolt_plamo::server`]).
//! - [`ProviderKind::PlamoInProcess`](crate::ProviderKind::PlamoInProcess): the
//!   model loaded in this process (feature `plamo`, see `xbolt_plamo::engine`).

use std::collections::HashMap;

use tokio_util::sync::CancellationToken;

use crate::{Error, Item, ProviderConfig, ProviderKind, Request};

impl From<xbolt_plamo::Error> for Error {
    fn from(e: xbolt_plamo::Error) -> Self {
        match e {
            xbolt_plamo::Error::Http(e) => Self::Http(e),
            xbolt_plamo::Error::Status { status, body } => Self::Status {
                status,
                body,
                retry_after: None,
            },
            xbolt_plamo::Error::Response(r) => Self::Response(r),
            e => Self::Config(e.to_string()),
        }
    }
}

/// Translates each text with one request.
pub(crate) async fn translate(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    req: &Request,
    batch: &[Item],
    cancel: &CancellationToken,
) -> Result<HashMap<usize, String>, Error> {
    let mut out = HashMap::new();
    for it in batch {
        let r = xbolt_plamo::Request {
            text: &it.text,
            source_lang: &req.source_lang,
            dest_lang: &req.dest_lang,
            glossary: &it.glossary,
        };
        let text = match cfg.kind {
            ProviderKind::PlamoInProcess => in_process(&r, cfg.max_tokens, cancel).await?,
            _ => {
                let generation = xbolt_plamo::server::Generation {
                    max_tokens: cfg.max_tokens,
                    temperature: cfg.temperature.unwrap_or(0.0),
                };
                xbolt_plamo::server::translate(http, &cfg.base_url, &r, generation).await?
            }
        };
        out.insert(it.id, text);
    }
    Ok(out)
}

#[cfg(feature = "plamo")]
async fn in_process(
    r: &xbolt_plamo::Request<'_>,
    max_tokens: u32,
    cancel: &CancellationToken,
) -> Result<String, Error> {
    let engine = xbolt_plamo::engine::current()
        .ok_or_else(|| Error::Config("no PLaMo model is loaded: load one in Local model".into()))?;
    Ok(engine.translate(r, max_tokens, cancel.clone()).await?)
}

#[cfg(not(feature = "plamo"))]
#[expect(clippy::unused_async, reason = "same signature as with the feature")]
async fn in_process(_: &xbolt_plamo::Request<'_>, _: u32, _: &CancellationToken) -> Result<String, Error> {
    Err(Error::Config(
        "this build of xbolt cannot run models itself (feature `plamo`); use llama-server".into(),
    ))
}
