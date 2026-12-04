//! Fonts, after d-merge's: the UI font is egui's default, a system family or a
//! font file ([`FontMode`]). egui's fonts lack CJK glyphs and some symbols, so
//! a system CJK font and a symbol font are appended as fallbacks.
//!
//! Loaded font bytes are cached for the lifetime of the process.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

use egui::{Context, FontData, FontDefinitions, FontFamily};
use font_kit::source::SystemSource;

/// How the UI font is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FontMode {
    /// egui's font, with the system CJK font as fallback.
    #[default]
    Default,
    /// A system font family ([`FontSettings::name`]).
    System,
    /// A font file ([`FontSettings::path`]).
    File,
}

/// The UI font.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct FontSettings {
    pub mode: FontMode,
    /// The family of [`FontMode::System`].
    pub name: String,
    /// The file of [`FontMode::File`].
    pub path: String,
}

/// System fonts with CJK glyphs, tried in order.
const CJK_FILES: &[&str] = &[
    "C:/Windows/Fonts/YuGothM.ttc",
    "C:/Windows/Fonts/meiryo.ttc",
    "C:/Windows/Fonts/msgothic.ttc",
    "C:/Windows/Fonts/malgun.ttf",
    "C:/Windows/Fonts/msyh.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
];

/// System fonts tried (in order) for symbols missing in the UI font.
const SYMBOL_FAMILIES: [&str; 5] = [
    "Segoe UI Symbol",
    "DejaVu Sans",
    "Noto Sans Symbols 2",
    "Noto Sans Symbols",
    "Symbola",
];

static CJK_FONT: OnceLock<Option<Arc<Vec<u8>>>> = OnceLock::new();
static SYMBOL_FONT: OnceLock<Option<Arc<Vec<u8>>>> = OnceLock::new();
static FONT_FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
static FONT_CACHE: OnceLock<Mutex<HashMap<FontKey, Arc<Vec<u8>>>>> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum FontKey {
    System(String),
    File(PathBuf),
}

/// All system font families, sorted (cached).
pub(crate) fn font_families() -> &'static [String] {
    FONT_FAMILIES.get_or_init(|| {
        let mut families = SystemSource::new().all_families().unwrap_or_default();
        families.sort_unstable();
        families.dedup();
        families
    })
}

/// Applies the font settings. On failure the default font is applied and the error returned.
///
/// # Errors
/// When the family or file cannot be loaded.
pub(crate) fn set_fonts(ctx: &Context, font: &FontSettings) -> Result<(), String> {
    let user = match font.mode {
        FontMode::Default => Ok(None),
        FontMode::System if font.name.is_empty() => Err("no system font family selected".to_owned()),
        FontMode::System => system_font(&font.name).map(Some),
        FontMode::File if font.path.trim().is_empty() => Err("no font file selected".to_owned()),
        FontMode::File => font_file(Path::new(font.path.trim())).map(Some),
    };
    match user {
        Ok(bytes) => {
            ctx.set_fonts(definitions(bytes));
            Ok(())
        }
        Err(e) => {
            ctx.set_fonts(definitions(None));
            Err(e)
        }
    }
}

fn cached(key: FontKey, load: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Arc<Vec<u8>>, String> {
    let cache = FONT_CACHE.get_or_init(Mutex::default);
    if let Some(b) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return Ok(b);
    }
    let bytes = Arc::new(load()?);
    if let Ok(mut c) = cache.lock() {
        c.insert(key, Arc::clone(&bytes));
    }
    Ok(bytes)
}

fn system_font(family: &str) -> Result<Arc<Vec<u8>>, String> {
    cached(FontKey::System(family.to_owned()), || {
        let fam = SystemSource::new()
            .select_family_by_name(family)
            .map_err(|_| format!("system font family not found: {family}"))?;
        let handle = fam
            .fonts()
            .first()
            .ok_or_else(|| format!("no fonts in the family {family}"))?;
        let font = handle.load().map_err(|e| format!("{family}: {e}"))?;
        font.copy_font_data()
            .map(|a| a.to_vec())
            .ok_or_else(|| format!("{family}: cannot copy the font data"))
    })
}

fn font_file(path: &Path) -> Result<Arc<Vec<u8>>, String> {
    let canonical = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    cached(FontKey::File(canonical.clone()), || {
        std::fs::read(&canonical).map_err(|e| format!("{}: {e}", canonical.display()))
    })
}

/// egui's fonts with `user` first, then the CJK and symbol fallbacks.
///
/// In the monospace family the user font only comes first if it is
/// monospaced: otherwise columns would not line up.
fn definitions(user: Option<Arc<Vec<u8>>>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    if let Some(bytes) = user {
        let mono = font_kit::font::Font::from_bytes(Arc::clone(&bytes), 0).is_ok_and(|f| f.is_monospace());
        defs.font_data
            .insert("user_font".into(), FontData::from_owned(bytes.to_vec()).into());
        defs.families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "user_font".into());
        let list = defs.families.entry(FontFamily::Monospace).or_default();
        list.insert(usize::from(!mono).min(list.len()), "user_font".into());
    }
    let cjk = CJK_FONT.get_or_init(|| CJK_FILES.iter().find_map(|p| std::fs::read(p).ok()).map(Arc::new));
    let symbol = SYMBOL_FONT.get_or_init(load_symbol_font);
    for (name, bytes) in [("cjk_fallback", cjk), ("symbol_fallback", symbol)] {
        let Some(bytes) = bytes else { continue };
        defs.font_data
            .insert(name.into(), FontData::from_owned(bytes.to_vec()).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            defs.families.entry(family).or_default().push(name.into());
        }
    }
    defs
}

fn load_symbol_font() -> Option<Arc<Vec<u8>>> {
    let source = SystemSource::new();
    SYMBOL_FAMILIES.iter().find_map(|name| {
        let family = source.select_family_by_name(name).ok()?;
        let font = family.fonts().first()?.load().ok()?;
        font.copy_font_data()
    })
}
