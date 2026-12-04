// SPDX-License-Identifier: MIT OR Apache-2.0
// SPDX-FileCopyrightText: 2026 Hideyuki Tanaka (plamo-translate-desktop, commit 3d69a11)
//! The PLaMo translation models on Hugging Face.
//!
//! PFN publishes one repository per size of PLaMo 3 Translate, named
//! `pfnet/plamo-3-translate-<size>-GGUF`, with the files
//! `plamo-3-translate-<size>-<quant>.gguf`. [`discover`] lists PFN's
//! repositories, keeps those of that shape and lists their files, so new sizes
//! and quantizations show up without a new xbolt. Other repositories (quantizations by
//! others) are listed with [`list_repo`].
//!
//! The discovery (search by author, the repository and file name patterns) and
//! the quality table are adapted from `crates/engine/src/discovery.rs` and
//! `crates/engine/src/models.rs` of
//! [plamo-translate-desktop](https://github.com/tanakh/plamo-translate-desktop)
//! (commit 3d69a11, MIT OR Apache-2.0, © 2026 Hideyuki Tanaka). See `NOTICE.md`.

use crate::{Result, hf};

const API: &str = "https://huggingface.co/api/models";
const AUTHOR: &str = "pfnet";
/// Model families of PFN with GGUF repositories.
const FAMILIES: &[&str] = &["plamo-3-translate"];

/// One downloadable GGUF file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFile {
    /// `owner/name`.
    pub repo: String,
    /// The file's path in the repository.
    pub path: String,
    /// Bytes.
    pub size: u64,
    /// Parameter count as written in the name (`2b`), if known.
    pub params: Option<String>,
    /// Quantization (`Q4_K_M`), if known.
    pub quant: Option<String>,
}

impl ModelFile {
    /// The file name (without folders).
    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// `2B · Q4_K_M`, or the file name.
    pub fn label(&self) -> String {
        match (&self.params, &self.quant) {
            (Some(p), Some(q)) => format!("{} · {q}", p.to_uppercase()),
            _ => self.file_name().to_owned(),
        }
    }

    /// Q4_K_M: the usual balance of size and quality (PFN's and plamo-translate-desktop's default).
    pub fn is_recommended(&self) -> bool {
        self.quant.as_deref() == Some("Q4_K_M")
    }

    /// The translation quality PFN publishes for this file.
    pub fn quality(&self) -> Option<Quality> {
        let stem = self.file_name().strip_suffix(".gguf")?;
        QUALITY.iter().find(|(id, _)| *id == stem).map(|(_, q)| *q)
    }

    /// The quality of the unquantized model of the same size.
    pub fn reference_quality(&self) -> Option<Quality> {
        let id = format!("plamo-3-translate-{}", self.params.as_deref()?);
        QUALITY.iter().find(|(i, _)| *i == id).map(|(_, q)| *q)
    }

    fn sort_key(&self) -> (u32, usize, u64) {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "ordering only")]
        let params = self
            .params
            .as_deref()
            .and_then(|p| p.trim_end_matches('b').parse::<f32>().ok())
            .map_or(u32::MAX, |b| (b * 10.0) as u32);
        let quant = self
            .quant
            .as_deref()
            .and_then(|q| QUANT_ORDER.iter().position(|x| *x == q))
            .unwrap_or(QUANT_ORDER.len());
        (params, quant, self.size)
    }
}

/// Quantizations from the largest (best) to the smallest.
const QUANT_ORDER: &[&str] = &[
    "BF16", "F16", "Q8_0", "Q6_K", "Q5_K_M", "Q5_K_S", "Q5_0", "Q4_K_M", "Q4_K_S", "Q4_0", "Q3_K_L", "Q3_K_M",
    "Q3_K_S", "Q2_K",
];

/// Translation quality published on the model cards (higher is better).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// PFN Translation Benchmark, English ↔ Japanese.
    pub pftb: f32,
    /// SaaS benchmark, English → Japanese.
    pub saas: f32,
    /// WMT24++ COMET-22, English → Japanese.
    pub wmt24pp: f32,
    /// FLORES+ chrF++, Japanese ↔ 14 languages.
    pub flores_ja: f32,
    /// FLORES+ chrF++, English ↔ 14 languages.
    pub flores_en: f32,
}

const fn q(pftb: f32, saas: f32, wmt24pp: f32, flores_ja: f32, flores_en: f32) -> Quality {
    Quality {
        pftb,
        saas,
        wmt24pp,
        flores_ja,
        flores_en,
    }
}

/// The "accuracy changes from quantization" tables of PFN's GGUF model cards,
/// as plamo-translate-desktop records them. Keys are file stems, and
/// `family-size` for the unquantized (BF16) reference.
#[rustfmt::skip]
const QUALITY: &[(&str, Quality)] = &[
    ("plamo-3-translate-0.8b",        q(0.5862, 0.5530, 0.8724, 36.08, 54.44)),
    ("plamo-3-translate-0.8b-Q4_K_M", q(0.5832, 0.5451, 0.8716, 35.90, 54.47)),
    ("plamo-3-translate-0.8b-Q4_0",   q(0.5853, 0.5500, 0.8723, 34.97, 54.11)),
    ("plamo-3-translate-0.8b-Q3_K_M", q(0.5798, 0.5520, 0.8710, 35.32, 54.15)),
    ("plamo-3-translate-0.8b-Q2_K",   q(0.5620, 0.5397, 0.8659, 33.56, 51.15)),
    ("plamo-3-translate-2b",          q(0.6061, 0.5612, 0.8780, 37.02, 55.74)),
    ("plamo-3-translate-2b-Q4_K_M",   q(0.6062, 0.5602, 0.8774, 37.00, 55.76)),
    ("plamo-3-translate-2b-Q4_0",     q(0.6069, 0.5604, 0.8791, 36.12, 55.62)),
    ("plamo-3-translate-2b-Q3_K_M",   q(0.6053, 0.5644, 0.8789, 36.81, 55.59)),
    ("plamo-3-translate-2b-Q2_K",     q(0.5977, 0.5610, 0.8777, 36.45, 55.02)),
    ("plamo-3-translate-8b",          q(0.6119, 0.5750, 0.8805, 37.45, 56.22)),
    ("plamo-3-translate-8b-Q4_K_M",   q(0.6100, 0.5765, 0.8802, 37.39, 56.18)),
    ("plamo-3-translate-8b-Q3_K_M",   q(0.6019, 0.5707, 0.8826, 37.20, 55.93)),
    ("plamo-3-translate-8b-Q2_K",     q(0.5989, 0.5676, 0.8791, 36.54, 55.31)),
    ("plamo-3-translate-31b",         q(0.6244, 0.5786, 0.8799, 37.81, 56.61)),
    ("plamo-3-translate-31b-Q4_K_M",  q(0.6237, 0.5770, 0.8810, 37.84, 56.55)),
    ("plamo-3-translate-31b-Q3_K_M",  q(0.6223, 0.5780, 0.8813, 37.78, 56.54)),
    ("plamo-3-translate-31b-Q2_K",    q(0.6126, 0.5745, 0.8801, 37.36, 56.16)),
];

/// `pfnet/plamo-3-translate-2b-GGUF` → (`plamo-3-translate`, `2b`).
fn parse_repo(id: &str) -> Option<(&str, &str)> {
    let name = id.strip_prefix(AUTHOR)?.strip_prefix('/')?.strip_suffix("-GGUF")?;
    let (family, size) = name.rsplit_once('-')?;
    let digits = size.strip_suffix('b')?;
    let is_size = !digits.is_empty() && digits.parse::<f32>().is_ok();
    (is_size && FAMILIES.contains(&family)).then_some((family, size))
}

/// Guesses the size and quantization of a file name
/// (`plamo-3-translate-2b-Q4_K_M.gguf`).
fn parse_file(path: &str) -> (Option<String>, Option<String>) {
    let stem = path.rsplit('/').next().unwrap_or(path);
    let stem = stem.strip_suffix(".gguf").unwrap_or(stem);
    let mut parts = stem.rsplit('-');
    let quant = parts
        .next()
        .filter(|q| {
            let u = q.to_ascii_uppercase();
            (u.starts_with('Q') || u.starts_with("IQ") || u.starts_with('F') || u.starts_with("BF"))
                && q.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .map(str::to_owned);
    let params = parts
        .next()
        .filter(|p| p.strip_suffix('b').is_some_and(|d| d.parse::<f32>().is_ok()))
        .map(str::to_owned);
    (params, quant)
}

fn files_of(repo: &str, files: Vec<hf::HfFile>) -> impl Iterator<Item = ModelFile> + '_ {
    files.into_iter().map(move |f| {
        let (params, quant) = parse_file(&f.path);
        ModelFile {
            repo: repo.to_owned(),
            path: f.path,
            size: f.size,
            params,
            quant,
        }
    })
}

/// Lists the GGUF files of PFN's PLaMo 3 Translate repositories, smallest model first.
///
/// # Errors
/// On HTTP failure or an unexpected answer.
pub async fn discover(token: &str) -> Result<Vec<ModelFile>> {
    let http = hf::client()?;
    let v = hf::get_json(
        &http,
        &format!("{API}?author={AUTHOR}&search=translate&limit=500"),
        token,
    )
    .await?;
    let ids: Vec<String> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .filter(|id| parse_repo(id).is_some())
        .map(str::to_owned)
        .collect();
    // A few repositories: one request after the other.
    let mut out = Vec::new();
    for id in &ids {
        out.extend(files_of(id, hf::list_gguf_with(&http, id, token).await?));
    }
    out.sort_by_key(ModelFile::sort_key);
    Ok(out)
}

/// Lists the GGUF files of any repository (`owner/name`).
///
/// # Errors
/// On HTTP failure or an unexpected answer.
pub async fn list_repo(repo: &str, token: &str) -> Result<Vec<ModelFile>> {
    let files = hf::list_gguf(repo, token).await?;
    let mut out: Vec<ModelFile> = files_of(repo.trim(), files).collect();
    out.sort_by_key(ModelFile::sort_key);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repositories() {
        assert_eq!(
            parse_repo("pfnet/plamo-3-translate-2b-GGUF"),
            Some(("plamo-3-translate", "2b"))
        );
        assert_eq!(
            parse_repo("pfnet/plamo-3-translate-0.8b-GGUF"),
            Some(("plamo-3-translate", "0.8b"))
        );
        for id in [
            "pfnet/plamo-3-translate-2b",
            "pfnet/plamo-3-translate-8b-FP8",
            "other/plamo-3-translate-2b-GGUF",
        ] {
            assert_eq!(parse_repo(id), None, "{id}");
        }
    }

    #[test]
    fn files() {
        assert_eq!(
            parse_file("plamo-3-translate-2b-Q4_K_M.gguf"),
            (Some("2b".into()), Some("Q4_K_M".into()))
        );
        assert_eq!(parse_file("other-Q4_0.gguf"), (None, Some("Q4_0".into())));
        let f = ModelFile {
            repo: "pfnet/plamo-3-translate-2b-GGUF".into(),
            path: "plamo-3-translate-2b-Q4_K_M.gguf".into(),
            size: 1,
            params: Some("2b".into()),
            quant: Some("Q4_K_M".into()),
        };
        assert_eq!(f.label(), "2B · Q4_K_M");
        assert!(f.is_recommended());
        assert!(f.quality().is_some() && f.reference_quality().is_some());
    }
}
