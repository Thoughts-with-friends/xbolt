//! Machine translation services: DeepL and Google Translate.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::{Error, Item, ProviderConfig, Request, deepl_code, google_code};

async fn check(resp: reqwest::Response) -> Result<Value, Error> {
    let status = resp.status();
    if !status.is_success() {
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());
        let body: String = resp.text().await.unwrap_or_default().chars().take(300).collect();
        return Err(Error::Status {
            status: status.as_u16(),
            body,
            retry_after,
        });
    }
    Ok(resp.json().await?)
}

/// DeepL `/v2/translate`: one request per batch.
pub(crate) async fn deepl(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    req: &Request,
    batch: &[Item],
) -> Result<HashMap<usize, String>, Error> {
    let key = cfg.resolved_api_key();
    if key.is_empty() {
        return Err(Error::Config("no DeepL API key (set it, or DEEPL_API_KEY)".into()));
    }
    let base = if !cfg.base_url.trim().is_empty() {
        cfg.base_url.trim().trim_end_matches('/').to_owned()
    } else if key.ends_with(":fx") {
        "https://api-free.deepl.com".to_owned()
    } else {
        "https://api.deepl.com".to_owned()
    };
    let body = json!({
        "text": batch.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(),
        "source_lang": deepl_code(&req.source_lang, false),
        "target_lang": deepl_code(&req.dest_lang, true),
        "preserve_formatting": true,
    });
    let v = check(
        http.post(format!("{base}/v2/translate"))
            .header("Authorization", format!("DeepL-Auth-Key {key}"))
            .json(&body)
            .send()
            .await?,
    )
    .await?;
    let tr = v["translations"]
        .as_array()
        .ok_or_else(|| Error::Response(v.to_string()))?;
    if tr.len() != batch.len() {
        return Err(Error::Response(format!(
            "{} translations for {} texts",
            tr.len(),
            batch.len()
        )));
    }
    Ok(batch
        .iter()
        .zip(tr)
        .filter_map(|(i, t)| Some((i.id, t["text"].as_str()?.to_owned())))
        .collect())
}

/// Google Translate's free endpoint, one text per request.
pub(crate) async fn google(
    http: &reqwest::Client,
    req: &Request,
    batch: &[Item],
) -> Result<HashMap<usize, String>, Error> {
    let mut out = HashMap::new();
    for it in batch {
        let v = check(
            http.get("https://translate.googleapis.com/translate_a/single")
                .query(&[
                    ("client", "gtx"),
                    ("sl", &google_code(&req.source_lang)),
                    ("tl", &google_code(&req.dest_lang)),
                    ("dt", "t"),
                    ("q", &it.text),
                ])
                .send()
                .await?,
        )
        .await?;
        let text: String = v[0]
            .as_array()
            .map(|parts| parts.iter().filter_map(|p| p[0].as_str()).collect())
            .ok_or_else(|| Error::Response(v.to_string()))?;
        out.insert(it.id, text);
    }
    Ok(out)
}
