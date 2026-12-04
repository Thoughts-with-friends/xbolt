//! PLaMo 3 Translate (`pfnet/plamo-3-translate-*`) loaded in this process
//! (see `xbolt_plamo::engine`), one text per request.

use std::collections::HashMap;

use tokio_util::sync::CancellationToken;

use crate::{Error, Item, Request};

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

/// Translates each text with the loaded model.
pub(crate) async fn translate(
    req: &Request,
    batch: &[Item],
    max_tokens: u32,
    cancel: &CancellationToken,
) -> Result<HashMap<usize, String>, Error> {
    let engine = xbolt_plamo::engine::current()
        .ok_or_else(|| Error::Config("no PLaMo model is loaded: load one in Local model".into()))?;
    let mut out = HashMap::new();
    for it in batch {
        let r = xbolt_plamo::Request {
            text: &it.text,
            source_lang: &req.source_lang,
            dest_lang: &req.dest_lang,
            glossary: &it.glossary,
        };
        out.insert(it.id, engine.translate(&r, max_tokens, cancel.clone()).await?);
    }
    Ok(out)
}
