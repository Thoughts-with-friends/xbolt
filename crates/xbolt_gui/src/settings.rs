//! Settings, stored as JSON in `settings.json` of the data folder ([`crate::paths`]).

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use xbolt_core::Game;
use xbolt_translate::ProviderConfig;

use crate::{
    fonts::FontSettings,
    glass::{Backdrop, WindowControls},
};

/// Look of the window.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct DisplaySettings {
    /// `en`, a language of `locales`, or [`crate::i18n::CUSTOM_LANG`]: `ui_lang_file`.
    pub ui_lang: String,
    /// The translation JSON used when `ui_lang` is custom.
    pub ui_lang_file: String,
    /// `system`, a built-in theme, a theme of the themes folder, or a JSON file path.
    pub theme: String,
    /// What is behind the glass.
    pub backdrop: Backdrop,
    /// The OS window is transparent (needed by the rounded corners and the OS backdrops). Restart to apply.
    pub transparent: bool,
    /// An own title bar instead of the OS one. Restart to apply.
    pub custom_title_bar: bool,
    /// Where the window buttons of the own title bar are.
    pub window_controls: WindowControls,
    /// Opacity of the glass, relative to the theme's.
    pub glass_opacity: f32,
    /// An image over the wallpaper.
    pub background_image: String,
    pub background_opacity: f32,
    pub font: FontSettings,
    pub zoom: f32,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            ui_lang: "en".into(),
            ui_lang_file: String::new(),
            theme: "system".into(),
            backdrop: Backdrop::Wallpaper,
            transparent: cfg!(not(target_os = "linux")),
            custom_title_bar: true,
            window_controls: WindowControls::default(),
            glass_opacity: 1.0,
            background_image: String::new(),
            background_opacity: 0.6,
            font: FontSettings::default(),
            zoom: 1.0,
        }
    }
}

/// Position and size of a window in logical pixels.
///
/// Updated every frame from [`egui::ViewportInfo`] (see [`update_window_geometry`])
/// and written to disk on exit so the window reopens in the same location.
///
/// Position and size are **only** updated when the window is not maximized,
/// to avoid saving the transient geometry produced during minimize/restore
/// cycles.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct WindowGeometry {
    /// X coordinate of the window's top-left corner (outer rect).
    pub pos_x: f32,
    /// Y coordinate of the window's top-left corner (outer rect).
    pub pos_y: f32,
    /// Inner width of the window (excludes OS decorations).
    pub width: f32,
    /// Inner height of the window (excludes title bar and OS decorations).
    pub height: f32,
    /// Whether the window was maximized when the application last closed.
    pub maximized: bool,
}

impl Default for WindowGeometry {
    #[inline]
    fn default() -> Self {
        Self {
            pos_x: 160.0,
            pos_y: 160.0,
            width: 720.0,
            height: 360.0,
            maximized: false,
        }
    }
}

impl WindowGeometry {
    /// The main window when nothing is saved yet.
    pub(crate) const MAIN: Self = Self {
        pos_x: 160.0,
        pos_y: 120.0,
        width: 1400.0,
        height: 860.0,
        maximized: false,
    };

    /// Whether the geometry can be shown: not the size or position of a
    /// minimized window (Windows moves those to -32000 and shrinks them).
    pub(crate) fn usable(&self) -> bool {
        let finite = [self.pos_x, self.pos_y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite());
        finite
            && self.width >= 320.0
            && self.height >= 200.0
            && (-1000.0..20000.0).contains(&self.pos_x)
            && (-1000.0..20000.0).contains(&self.pos_y)
    }

    /// Applies the geometry to a viewport builder.
    pub(crate) fn to_builder(&self, b: egui::ViewportBuilder) -> egui::ViewportBuilder {
        b.with_position(egui::pos2(self.pos_x, self.pos_y))
            .with_inner_size(egui::vec2(self.width, self.height))
            .with_maximized(self.maximized)
    }
}

/// Reads the geometry of `viewport_id` from egui into `geometry`.
pub(crate) fn update_window_geometry(
    ctx: &egui::Context,
    viewport_id: egui::ViewportId,
    geometry: &mut WindowGeometry,
) {
    // NOTE: Writing directly to `geometry` inside this closure would
    // deadlock (egui holds an internal lock during `input()`).
    let (pos, size, maximized) = ctx.input(|i| {
        let mut temp_pos = None;
        let mut temp_size = None;
        let mut temp_maximized = None;

        // A minimized window has no useful geometry: keep the last one.
        if let Some(info) = i.raw.viewports.get(&viewport_id)
            && info.minimized != Some(true)
        {
            temp_maximized = Some(info.maximized.unwrap_or(false));

            if let Some(inner_rect) = info.inner_rect {
                temp_size = Some(inner_rect.size());
            }

            if let Some(outer_rect) = info.outer_rect {
                temp_pos = Some(outer_rect.min);
            }
        }

        (temp_pos, temp_size, temp_maximized)
    });

    if !geometry.maximized {
        let mut g = geometry.clone();
        if let Some(pos) = pos {
            g.pos_x = pos.x;
            g.pos_y = pos.y;
        }
        if let Some(size) = size {
            g.width = size.x;
            g.height = size.y;
        }
        if g.usable() {
            *geometry = g;
        }
    }

    if let Some(maximized) = maximized {
        geometry.maximized = maximized;
    }
}

#[cfg(feature = "plamo")]
/// A local model (PLaMo 3 Translate), run in xbolt with llama.cpp.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct LocalModelSettings {
    /// Another Hugging Face repository of GGUF files, besides PFN's (optional).
    pub repo: String,
    /// Hugging Face token, for gated repositories.
    pub hf_token: String,
    /// The selected model file (any `.gguf`, typed or picked).
    pub model: String,
    /// Other folders of GGUF files listed with the downloaded ones (another
    /// app's models, to share them).
    pub model_dirs: Vec<String>,
    pub ctx_size: u32,
    /// Layers offloaded to the GPU (`-ngl`).
    pub gpu_layers: i32,
    /// Load the selected model on start (in process).
    pub autoload: bool,
}

#[cfg(feature = "plamo")]
impl Default for LocalModelSettings {
    fn default() -> Self {
        Self {
            repo: String::new(),
            hf_token: String::new(),
            model: String::new(),
            model_dirs: Vec::new(),
            ctx_size: 4096,
            gpu_layers: 99,
            autoload: false,
        }
    }
}

/// Settings of one game (xTranslator keeps them per mode too).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct GameSettings {
    pub source_lang: String,
    pub dest_lang: String,
    /// The game's `Data` folder.
    pub data_dir: String,
    /// The game's string tables, for the vocabulary. Empty: `<data_dir>/Strings`.
    pub strings_dir: String,
    /// Dictionary folders loaded besides the game's own (see [`dictionaries_dir`]).
    pub dict_dirs: Vec<String>,
    /// Dictionary files loaded besides, any game's (`BDD_Oblivion.eet` for
    /// Oblivion's Skyrim port).
    pub dict_files: Vec<String>,
    /// Dictionary files found but not loaded (unticked in the list of the
    /// mode's dictionaries). Empty: all are used.
    pub disabled_dicts: Vec<String>,
    /// String tables of the vocabulary (`Skyrim` for `Skyrim_english.STRINGS`).
    pub vocabulary: Vec<String>,
    /// Replacements (`from`, `to`), in order, in translations taken from
    /// dictionaries, outside tags (`__` → `　` for Japanese Oblivion).
    pub replacements: Vec<(String, String)>,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self::new(Game::default())
    }
}

impl GameSettings {
    pub(crate) fn new(game: Game) -> Self {
        Self {
            source_lang: "english".into(),
            dest_lang: "japanese".into(),
            data_dir: String::new(),
            strings_dir: String::new(),
            dict_dirs: Vec::new(),
            dict_files: Vec::new(),
            disabled_dicts: Vec::new(),
            vocabulary: game.default_vocabulary().iter().map(|s| (*s).to_owned()).collect(),
            replacements: Vec::new(),
        }
    }

    /// The `Data` folder, if set.
    pub(crate) fn data_dir(&self) -> Option<PathBuf> {
        let d = self.data_dir.trim();
        (!d.is_empty()).then(|| PathBuf::from(d))
    }

    /// A folder of loose string tables searched before `Data`, if set.
    pub(crate) fn strings_dir(&self) -> Option<PathBuf> {
        let d = self.strings_dir.trim();
        (!d.is_empty()).then(|| PathBuf::from(d))
    }
}

/// The folder of a game's own data: `games/<game>` of the data folder.
pub(crate) fn game_dir(game: Game) -> PathBuf {
    crate::paths::games_dir().join(game.dir_name())
}

/// The game's own dictionaries (xTranslator's `UserDictionaries/<game>`), always loaded.
pub(crate) fn dictionaries_dir(game: Game) -> PathBuf {
    game_dir(game).join("UserDictionaries")
}

/// The game's vocabulary caches (xTranslator's `Cache/<game>`), always loaded.
pub(crate) fn cache_dir(game: Game) -> PathBuf {
    game_dir(game).join("Cache")
}

/// The page the main window shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Page {
    /// Translating files.
    #[default]
    Translate,
    /// Browsing, extracting and packing `.bsa`/`.ba2` archives.
    Archives,
}

/// What the table is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum SortKey {
    /// File order.
    #[default]
    Id,
    Context,
    Source,
    Dest,
    /// Bytes of the source text (UTF-8).
    Length,
    /// The match percentage of heuristic translations; rows without one last.
    Match,
}

impl SortKey {
    pub(crate) const ALL: [Self; 6] = [
        Self::Id,
        Self::Context,
        Self::Source,
        Self::Dest,
        Self::Length,
        Self::Match,
    ];
}

/// The order of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct TableSort {
    pub key: SortKey,
    pub desc: bool,
}

/// A file open in a tab, reopened at the next start.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct OpenFile {
    pub path: String,
    pub game: Game,
    /// The encoding chosen for it (`Shift_JIS`), if not the game's.
    pub encoding: Option<String>,
    /// The encoding chosen to save it in (`UTF-8 BOM`), if not the automatic one.
    pub save_encoding: Option<String>,
}

/// All settings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// The mode of files opened next.
    pub game: Game,
    /// The page shown.
    pub page: Page,
    pub games: BTreeMap<Game, GameSettings>,
    pub display: DisplaySettings,
    pub providers: Vec<ProviderConfig>,
    pub active_provider: usize,
    pub use_glossary: bool,
    pub glossary_terms: usize,
    pub only_matching_dicts: bool,
    pub overwrite: bool,
    /// Apply the dictionary to a file as soon as it is opened.
    pub auto_apply_dict: bool,
    /// The main window (`None`: not saved yet).
    pub window: Option<WindowGeometry>,
    pub log_window: WindowGeometry,
    pub show_log: bool,
    #[cfg(feature = "plamo")]
    pub local: LocalModelSettings,
    /// The local model settings of a build with feature `plamo`, kept as they are.
    #[cfg(not(feature = "plamo"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    local: Option<serde_json::Value>,
    /// Recently opened documents, newest first.
    pub recent_files: Vec<String>,
    /// Recently opened archives (bsa/ba2), newest first.
    pub recent_archives: Vec<String>,
    /// The tabs of the last session, and the current one.
    pub open_files: Vec<OpenFile>,
    pub current_file: usize,
    /// Reopen the tabs of the last session.
    pub restore_tabs: bool,
    pub sort: TableSort,
    /// How "Apply dictionary" matches strings: by source text (the
    /// dictionary's own matching), or by where they are (form id, editor id).
    pub apply_match: xbolt_core::dict::import::ImportMode,
    /// The least similarity (%) of a dictionary pair heuristic translation uses.
    pub heuristic_min: u8,
    /// What a save keeps of the files it overwrites.
    pub backup: xbolt_core::Backup,
    /// MCM translations: also write over the source-language file
    /// (`MyMod_english.txt`), for a game run in that language.
    pub mcm_overwrite_source: bool,
    /// Before modes, these were shared by all games: read once into the mode's settings.
    #[serde(skip_serializing)]
    source_lang: Option<String>,
    #[serde(skip_serializing)]
    dest_lang: Option<String>,
    #[serde(skip_serializing)]
    dict_dirs: Option<Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            game: Game::default(),
            page: Page::default(),
            games: BTreeMap::new(),
            display: DisplaySettings::default(),
            providers: ProviderConfig::presets(),
            active_provider: 0,
            use_glossary: true,
            glossary_terms: 30,
            only_matching_dicts: true,
            overwrite: false,
            auto_apply_dict: true,
            window: None,
            log_window: WindowGeometry::default(),
            show_log: false,
            #[cfg(feature = "plamo")]
            local: LocalModelSettings::default(),
            #[cfg(not(feature = "plamo"))]
            local: None,
            recent_files: Vec::new(),
            recent_archives: Vec::new(),
            open_files: Vec::new(),
            current_file: 0,
            restore_tabs: true,
            sort: TableSort::default(),
            backup: xbolt_core::Backup::default(),
            mcm_overwrite_source: false,
            heuristic_min: 70,
            apply_match: xbolt_core::dict::import::ImportMode::StringsOnly,
            source_lang: None,
            dest_lang: None,
            dict_dirs: None,
        }
    }
}

impl Settings {
    /// Loads the settings; defaults when missing or invalid.
    pub(crate) fn load() -> (Self, Option<String>) {
        let path = crate::paths::settings_file();
        match std::fs::read_to_string(&path) {
            Ok(t) => {
                let (mut s, error) = Self::parse(&t);
                if s.providers.is_empty() {
                    s.providers = ProviderConfig::presets();
                }
                s.migrate();
                (s, error.map(|e| format!("{}: {e}", path.display())))
            }
            Err(_) => (Self::default(), None),
        }
    }

    /// Reads settings, even those of another version or build: a value that
    /// does not read is left at its default (an item of a list is left out)
    /// rather than losing every setting.
    fn parse(text: &str) -> (Self, Option<String>) {
        let error = match serde_json::from_str::<Self>(text) {
            Ok(s) => return (s, None),
            Err(e) => e.to_string(),
        };
        let Ok(serde_json::Value::Object(fields)) = serde_json::from_str::<serde_json::Value>(text) else {
            return (Self::default(), Some(error));
        };
        let reads = |v: &serde_json::Value| serde_json::from_value::<Self>(v.clone()).is_ok();
        let mut s = serde_json::to_value(Self::default()).unwrap_or_default();
        let mut skipped = Vec::new();
        for (key, value) in fields {
            let mut trial = s.clone();
            trial[&key] = value.clone();
            if !reads(&trial) {
                let serde_json::Value::Array(items) = value else {
                    skipped.push(key);
                    continue;
                };
                // Keep the items that read on their own.
                let mut kept = Vec::new();
                for item in items {
                    trial[&key] = serde_json::Value::Array(vec![item.clone()]);
                    if reads(&trial) {
                        kept.push(item);
                    }
                }
                trial[&key] = serde_json::Value::Array(kept);
                skipped.push(key);
            }
            s = trial;
        }
        match serde_json::from_value::<Self>(s) {
            Ok(s) => (s, Some(format!("{error} (not read: {})", skipped.join(", ")))),
            Err(_) => (Self::default(), Some(error)),
        }
    }

    /// Saves the settings.
    pub(crate) fn save(&self) -> Result<(), String> {
        let path = &crate::paths::settings_file();
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Moves the settings of before modes into the current mode.
    fn migrate(&mut self) {
        // PLaMo 2 is no longer supported: drop its old default repository.
        #[cfg(feature = "plamo")]
        if self.local.repo.contains("plamo-2") {
            self.local.repo.clear();
        }
        // PLaMo on llama-server is no longer supported: the built-in one replaces it.
        for p in &mut self.providers {
            if p.kind == xbolt_translate::ProviderKind::Plamo {
                *p = xbolt_translate::ProviderConfig::plamo_in_process();
            }
        }
        let (src, dst, dirs) = (self.source_lang.take(), self.dest_lang.take(), self.dict_dirs.take());
        if src.is_none() && dst.is_none() && dirs.is_none() {
            return;
        }
        let g = self.game_mut(self.game);
        if let Some(l) = src {
            g.source_lang = l;
        }
        if let Some(l) = dst {
            g.dest_lang = l;
        }
        if let Some(d) = dirs {
            g.dict_dirs = d;
        }
    }

    /// The settings of `game`.
    pub(crate) fn game(&self, game: Game) -> GameSettings {
        self.games
            .get(&game)
            .cloned()
            .unwrap_or_else(|| GameSettings::new(game))
    }

    /// The settings of `game`, to change.
    pub(crate) fn game_mut(&mut self, game: Game) -> &mut GameSettings {
        self.games.entry(game).or_insert_with(|| GameSettings::new(game))
    }

    /// Puts `path` first in the recent files.
    pub(crate) fn add_recent(&mut self, path: &Path) {
        push_recent(&mut self.recent_files, path);
    }

    /// Puts `path` first in the recent archives.
    pub(crate) fn add_recent_archive(&mut self, path: &Path) {
        push_recent(&mut self.recent_archives, path);
    }

    /// The selected translation service.
    pub(crate) fn provider(&self) -> Option<&ProviderConfig> {
        self.providers.get(self.active_provider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_shared_language_settings_into_the_mode() {
        let json = r#"{"source_lang":"english","dest_lang":"french","dict_dirs":["D:/dicts"]}"#;
        let mut s: Settings = serde_json::from_str(json).unwrap();
        s.migrate();
        let g = s.game(Game::SkyrimSE);
        assert_eq!((g.source_lang.as_str(), g.dest_lang.as_str()), ("english", "french"));
        assert_eq!(g.dict_dirs, ["D:/dicts"]);
        // Saved per game only.
        let out = serde_json::to_string(&s).unwrap();
        assert!(!out.contains("\"source_lang\":\"english\",\"dest_lang\":\"french\",\"display\""));
        let back: Settings = serde_json::from_str(&out).unwrap();
        assert_eq!(back.game(Game::SkyrimSE).dest_lang, "french");
        assert_eq!(back.game(Game::Fallout4).vocabulary[0], "Fallout4");
    }
}

#[cfg(test)]
mod load_tests {
    use super::*;

    #[test]
    fn a_bad_value_does_not_lose_the_others() {
        let s = Settings {
            show_log: true,
            glossary_terms: 77,
            ..Settings::default()
        };
        let mut v = serde_json::to_value(&s).unwrap();
        // A provider kind and a value this build does not know.
        v["providers"][1]["kind"] = "NotAKind".into();
        v["display"] = 5.into();
        v["window"] = serde_json::json!({ "pos_x": 10.0, "pos_y": 20.0, "width": 900.0, "height": 600.0 });
        let (back, error) = Settings::parse(&v.to_string());
        assert!(error.is_some_and(|e| e.contains("display")));
        assert!(back.show_log);
        assert_eq!(back.glossary_terms, 77);
        assert_eq!(back.providers.len(), s.providers.len() - 1);
        assert_eq!(back.display, DisplaySettings::default());
        assert!(back.window.is_some_and(|w| w.usable() && w.width == 900.0));
    }

    #[test]
    fn a_minimized_window_is_not_restored() {
        let mut g = WindowGeometry::MAIN;
        assert!(g.usable());
        (g.pos_x, g.pos_y, g.width, g.height) = (-32000.0, -32000.0, 160.0, 28.0);
        assert!(!g.usable());
    }
}

/// Puts `path` first in a recent list, at most 15 long.
fn push_recent(list: &mut Vec<String>, path: &Path) {
    const MAX: usize = 15;
    let s = path.display().to_string();
    list.retain(|p| *p != s);
    list.insert(0, s);
    list.truncate(MAX);
}
