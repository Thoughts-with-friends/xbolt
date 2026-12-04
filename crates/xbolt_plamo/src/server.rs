//! Translation through llama.cpp's `llama-server` running a PLaMo model.
//!
//! `POST /v1/chat/completions` with the PFML3 prompt as the user message. The
//! chat template of PFN's GGUF files renders a user message starting with
//! `<|plamo:tag|>dataset<|plamo:msg|>translation` verbatim after the BOS token,
//! so the server adds BOS and the generation stops where the template says.

use serde_json::json;

use crate::{
    Error, Result,
    error::status_error,
    prompt::{self, Request, Segment},
};

/// Generation settings.
#[derive(Clone, Copy, Debug)]
pub struct Generation {
    pub max_tokens: u32,
    pub temperature: f32,
}

/// Translates one text with the server at `base_url` (`http://127.0.0.1:8080`).
///
/// # Errors
/// On HTTP failure or an unexpected answer.
pub async fn translate(
    http: &reqwest::Client,
    base_url: &str,
    req: &Request<'_>,
    generation: Generation,
) -> Result<String> {
    let base = base_url.trim().trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    let segments = prompt::segments(req)?;
    // The template adds the BOS token itself.
    let text = prompt::render(
        segments
            .strip_prefix(&[Segment::Special(prompt::BOS)])
            .unwrap_or(&segments),
    );
    let body = json!({
        "messages": [{"role": "user", "content": text}],
        "max_tokens": generation.max_tokens,
        "temperature": generation.temperature,
        "stream": false,
    });
    let url = format!("{base}/v1/chat/completions");
    let resp = http.post(url).json(&body).send().await?;
    if !resp.status().is_success() {
        return Err(status_error(resp).await);
    }
    let v: serde_json::Value = resp.json().await?;
    let text = v["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| Error::Response(v.to_string()))?;
    Ok(text.trim_end_matches('\n').to_owned())
}
