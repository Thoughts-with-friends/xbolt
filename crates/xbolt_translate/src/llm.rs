//! LLM providers: OpenAI-compatible chat completions and the Anthropic Messages API.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::{Error, Item, ProviderConfig, ProviderKind, Request};

const ANTHROPIC_VERSION: &str = "2026-10-21";
const ANTHROPIC_FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// The user message: glossary and items as JSON.
fn user_message(batch: &[Item]) -> String {
    let mut glossary: Vec<(&str, &str)> = Vec::new();
    for it in batch {
        for (s, d) in &it.glossary {
            if !glossary.iter().any(|(x, _)| x == s) {
                glossary.push((s, d));
            }
        }
    }
    let items: Vec<Value> = batch
        .iter()
        .map(|it| {
            if it.context.is_empty() {
                json!({ "id": it.id, "text": it.text })
            } else {
                json!({ "id": it.id, "context": it.context, "text": it.text })
            }
        })
        .collect();
    let glossary: Vec<Value> = glossary
        .iter()
        .map(|(s, d)| json!({ "source": s, "dest": d }))
        .collect();
    json!({ "glossary": glossary, "items": items }).to_string()
}

/// Extracts the JSON object of an answer: drops `<think>` blocks and code fences.
pub(crate) fn extract_json(answer: &str) -> Option<Value> {
    let mut s = answer;
    if let Some(end) = s.rfind("</think>") {
        s = &s[end + "</think>".len()..];
    }
    let start = s.find(['{', '['])?;
    let end = s.rfind(['}', ']'])?;
    serde_json::from_str(s.get(start..=end)?).ok()
}

/// Reads `{"items": [{"id", "text"}]}` (or a bare array) into a map.
pub(crate) fn parse_items(answer: &str, batch: &[Item]) -> Result<HashMap<usize, String>, Error> {
    let v =
        extract_json(answer).ok_or_else(|| Error::Response(format!("no JSON in the answer: {}", preview(answer))))?;
    let arr = match &v {
        Value::Array(a) => a,
        Value::Object(o) => match o.get("items").or_else(|| o.get("translations")) {
            Some(Value::Array(a)) => a,
            _ => return Err(Error::Response(format!("no `items` array: {}", preview(answer)))),
        },
        _ => return Err(Error::Response(preview(answer))),
    };
    let mut out = HashMap::new();
    for (k, it) in arr.iter().enumerate() {
        let text = it.get("text").or_else(|| it.get("translation")).and_then(Value::as_str);
        let id = it
            .get("id")
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .map(|v| v as usize)
            // Without ids, trust the order when the counts match.
            .or_else(|| (arr.len() == batch.len()).then(|| batch[k].id));
        if let (Some(id), Some(text)) = (id, text)
            && batch.iter().any(|b| b.id == id)
        {
            out.insert(id, text.to_owned());
        }
    }
    Ok(out)
}

fn preview(s: &str) -> String {
    let p: String = s.chars().take(200).collect();
    if p.len() < s.len() { format!("{p}…") } else { p }
}

async fn check(resp: reqwest::Response) -> Result<Value, Error> {
    let status = resp.status();
    if !status.is_success() {
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());
        let body = resp.text().await.unwrap_or_default();
        return Err(Error::Status {
            status: status.as_u16(),
            body: preview(&body),
            retry_after,
        });
    }
    Ok(resp.json().await?)
}

async fn openai(http: &reqwest::Client, cfg: &ProviderConfig, system: &str, user: &str) -> Result<String, Error> {
    if cfg.model.trim().is_empty() {
        return Err(Error::Config("no model selected".into()));
    }
    let mut body = json!({
        "model": cfg.model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
        "stream": false,
    });
    if let Some(t) = cfg.temperature {
        body["temperature"] = json!(t);
    }
    if cfg.max_tokens > 0 {
        body["max_tokens"] = json!(cfg.max_tokens);
    }
    if cfg.json_mode {
        body["response_format"] = json!({ "type": "json_object" });
    }
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let mut rb = http.post(url).json(&body);
    let key = cfg.resolved_api_key();
    if !key.is_empty() {
        rb = rb.bearer_auth(key);
    }
    let v = check(rb.send().await?).await?;
    let choice = &v["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err(Error::Response("the answer was cut by max_tokens".into()));
    }
    choice["message"]["content"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::Response(preview(&v.to_string())))
}

async fn anthropic(http: &reqwest::Client, cfg: &ProviderConfig, system: &str, user: &str) -> Result<String, Error> {
    let key = cfg.resolved_api_key();
    if key.is_empty() {
        return Err(Error::Config("no API key (set it, or ANTHROPIC_API_KEY)".into()));
    }
    let mut body = json!({
        "model": if cfg.model.trim().is_empty() { "claude-opus-5-5" } else { cfg.model.trim() },
        "max_tokens": if cfg.max_tokens > 0 { cfg.max_tokens } else { 16000 },
        "system": system,
        "messages": [{ "role": "user", "content": user }],
    });
    if !cfg.effort.trim().is_empty() {
        body["output_config"] = json!({ "effort": cfg.effort.trim() });
    }
    let base = if cfg.base_url.trim().is_empty() {
        "https://api.anthropic.com"
    } else {
        cfg.base_url.trim()
    };
    let mut rb = http
        .post(format!("{}/v1/messages", base.trim_end_matches('/')))
        .header("x-api-key", key)
        .header("anthropic-version", ANTHROPIC_VERSION);
    if cfg.anthropic_fallbacks {
        body["fallbacks"] = json!("default");
        rb = rb.header("anthropic-beta", ANTHROPIC_FALLBACK_BETA);
    }
    let v = check(rb.json(&body).send().await?).await?;
    match v["stop_reason"].as_str() {
        Some("refusal") => {
            let d = &v["stop_details"];
            return Err(Error::Refusal(format!(
                "{} {}",
                d["category"].as_str().unwrap_or_default(),
                d["explanation"].as_str().unwrap_or_default()
            )));
        }
        Some("max_tokens") => return Err(Error::Response("the answer was cut by max_tokens".into())),
        _ => {}
    }
    let text: String = v["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    if text.is_empty() {
        return Err(Error::Response(preview(&v.to_string())));
    }
    Ok(text)
}

/// Translates a batch with an LLM.
pub(crate) async fn translate(
    http: &reqwest::Client,
    cfg: &ProviderConfig,
    req: &Request,
    batch: &[Item],
) -> Result<HashMap<usize, String>, Error> {
    let system = cfg.system_prompt_for(&req.source_lang, &req.dest_lang);
    let user = user_message(batch);
    let answer = match cfg.kind {
        ProviderKind::Anthropic => anthropic(http, cfg, &system, &user).await?,
        _ => openai(http, cfg, &system, &user).await?,
    };
    parse_items(&answer, batch)
}

/// Lists model ids (`GET /models`).
pub(crate) async fn list_models(http: &reqwest::Client, cfg: &ProviderConfig) -> Result<Vec<String>, Error> {
    let key = cfg.resolved_api_key();
    let rb = match cfg.kind {
        ProviderKind::Anthropic => {
            let base = if cfg.base_url.trim().is_empty() {
                "https://api.anthropic.com"
            } else {
                cfg.base_url.trim()
            };
            http.get(format!("{}/v1/models?limit=100", base.trim_end_matches('/')))
                .header("x-api-key", key)
                .header("anthropic-version", ANTHROPIC_VERSION)
        }
        ProviderKind::OpenAiCompatible => {
            let rb = http.get(format!("{}/models", cfg.base_url.trim_end_matches('/')));
            if key.is_empty() { rb } else { rb.bearer_auth(key) }
        }
        _ => return Ok(Vec::new()),
    };
    let v = check(rb.send().await?).await?;
    let mut ids: Vec<String> = v["data"]
        .as_array()
        .or_else(|| v["models"].as_array())
        .map(|a| {
            a.iter()
                .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch() -> Vec<Item> {
        vec![
            Item {
                id: 3,
                text: "a".into(),
                ..Item::default()
            },
            Item {
                id: 7,
                text: "b".into(),
                ..Item::default()
            },
        ]
    }

    #[test]
    fn parses_items_with_noise() {
        let a = "<think>hmm {not json}</think>\n```json\n{\"items\":[{\"id\":7,\"text\":\"B\"},{\"id\":\"3\",\"text\":\"A\"}]}\n```";
        let m = parse_items(a, &batch()).unwrap();
        assert_eq!(m[&3], "A");
        assert_eq!(m[&7], "B");
    }

    #[test]
    fn falls_back_to_order() {
        let m = parse_items(r#"[{"text":"A"},{"text":"B"}]"#, &batch()).unwrap();
        assert_eq!((m[&3].as_str(), m[&7].as_str()), ("A", "B"));
    }

    #[test]
    fn user_message_dedups_glossary() {
        let mut b = batch();
        b[0].glossary = vec![("Whiterun".into(), "ホワイトラン".into())];
        b[1].glossary = b[0].glossary.clone();
        let v: Value = serde_json::from_str(&user_message(&b)).unwrap();
        assert_eq!(v["glossary"].as_array().unwrap().len(), 1);
        assert_eq!(v["items"][1]["id"], 7);
    }
}
