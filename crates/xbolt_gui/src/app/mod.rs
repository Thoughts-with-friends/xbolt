//! Application state and the frame loop.
//!
//! - [`actions`]: what the app does (files, dictionaries, translation, display).
//! - [`ui`]: how it looks (title bar, sidebar, table, inspector, windows).

mod actions;
mod ui;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
};

use tokio_util::sync::CancellationToken;
use xbolt_core::{
    Document, Game, Status,
    dict::{Dictionary, Glossary},
};
use xbolt_translate::Event;

use crate::{
    glass::{Palette, chrome},
    i18n::{I18n, K},
    settings::{Settings, WindowGeometry},
};

/// Results of background work.
enum Msg {
    Opened(Result<Document, String>),
    /// The tabs of the last session, and the index of the current one.
    Restored(Vec<Result<Document, String>>, usize),
    /// A document read again (in another encoding).
    Reopened(PathBuf, Result<Document, String>),
    DictLoaded {
        game: Game,
        dict: Dictionary,
        errors: Vec<String>,
        /// Every dictionary file found, the unticked ones too.
        found: Vec<PathBuf>,
    },
    /// An xTranslator installation was copied.
    Imported(Result<actions::Imported, String>),
    /// The vocabulary of a game was built: log lines.
    VocabularyBuilt {
        game: Game,
        lines: Vec<String>,
    },
    /// Document `name` was written: its files and backups.
    Saved(String, Result<xbolt_core::SaveReport, String>),
    /// An archive was read, for the archive page.
    ArchiveOpened(PathBuf, Result<xbolt_bsa::Archive, String>),
    /// Archive work finished: the notice, and the errors.
    ArchiveDone(String, Vec<String>),
    Models(usize, Result<Vec<String>, String>),
    #[cfg(feature = "plamo")]
    HfFiles(Result<Vec<xbolt_plamo::catalog::ModelFile>, String>),
    /// Dictionary suggestions of an entry.
    Suggestions(SuggestionKey, Vec<actions::Suggestion>),
}

/// A running batch translation.
struct Job {
    doc: usize,
    rx: Receiver<Event>,
    cancel: CancellationToken,
    done: usize,
    total: usize,
    failed: usize,
    /// Cancel was requested; waiting for the job to stop.
    cancelling: bool,
}

/// Which rows the table shows.
#[derive(Clone, PartialEq, Default)]
struct ViewKey {
    doc: usize,
    filter: String,
    status: Option<Status>,
    only_translatable: bool,
    sort: crate::settings::TableSort,
    generation: u64,
}

/// Document, entry and dictionary generation of cached suggestions.
type SuggestionKey = (usize, usize, u64);

/// What to import as dictionary.
pub(crate) enum DictSource {
    Dir(PathBuf),
    Files(Vec<PathBuf>),
    /// Folders (dictionaries of other games skipped) and files (any game's).
    Many {
        dirs: Vec<PathBuf>,
        files: Vec<PathBuf>,
    },
}

/// The log, shared with the log window (its own OS window).
#[derive(Clone, Default)]
pub(crate) struct Log(Arc<RwLock<Vec<String>>>);

impl Log {
    pub(crate) fn push(&self, msg: String) {
        if let Ok(mut l) = self.0.write() {
            l.push(msg);
            if l.len() > 2000 {
                l.drain(..500);
            }
        }
    }

    pub(crate) fn last(&self) -> Option<String> {
        self.0.read().ok()?.last().cloned()
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut l) = self.0.write() {
            l.clear();
        }
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.0.read().map(|l| l.clone()).unwrap_or_default()
    }
}

pub(crate) struct App {
    pub(crate) s: Settings,
    pub(crate) i18n: I18n,
    ctx: egui::Context,
    rt: tokio::runtime::Runtime,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    busy: usize,
    /// Names of the documents being written.
    saving: Vec<String>,

    docs: Vec<Document>,
    cur: usize,
    /// Dictionaries per game, loaded when a file of the game is first shown.
    dicts: std::collections::BTreeMap<Game, Arc<Dictionary>>,
    loaded_games: std::collections::HashSet<Game>,
    /// The dictionary files of each mode, used or not (see
    /// [`GameSettings::disabled_dicts`](crate::settings::GameSettings)).
    dict_found: std::collections::BTreeMap<Game, Vec<PathBuf>>,
    /// The search of the list of dictionary files.
    dict_search: String,
    /// The ticked dictionary files changed since they were loaded.
    dict_selection_changed: bool,
    /// Files opened before their mode's dictionary was loaded: it is applied
    /// to them when it is ([`Settings::auto_apply_dict`](crate::settings::Settings)).
    auto_apply: Vec<PathBuf>,
    glossary: Option<((Game, u64), Arc<Glossary>)>,
    dict_generation: u64,
    job: Option<Job>,
    /// Files saves of this session wrote: not backed up again.
    written: std::collections::HashSet<PathBuf>,
    heuristic: Option<actions::HeuristicJob>,
    dict_apply: Option<actions::DictApplyJob>,
    /// Documents waiting for the dictionary job (path, applied on opening).
    dict_apply_queue: Vec<(PathBuf, bool)>,
    /// The translation page was shown: its dictionaries, model and tabs are loaded.
    translate_started: bool,

    filter: String,
    status_filter: Option<Status>,
    only_translatable: bool,
    view: Vec<usize>,
    view_key: Option<ViewKey>,
    /// Bumped when entries change, to refresh the view.
    generation: u64,
    selected: Option<usize>,
    /// The selected rows (with `selected`, the one inspected), of document `marked_doc`.
    marked: std::collections::BTreeSet<usize>,
    marked_doc: usize,
    /// Where a Shift+click range starts.
    anchor: Option<usize>,
    scroll_to: Option<usize>,

    log: Log,
    /// The import of a translation being set up.
    /// A short notice shown over the window: (text, when shown).
    toast: Option<(String, f64)>,
    show_log: Arc<AtomicBool>,
    log_window: Arc<RwLock<WindowGeometry>>,
    show_settings: bool,
    /// The archive page.
    archives: actions::Archives,
    /// The find and replace window.
    replace: ui::replace::Replace,
    settings_tab: ui::settings::Tab,
    theme_editor: Option<ui::settings::ThemeEditor>,
    models: std::collections::HashMap<usize, Vec<String>>,
    /// Suggestions of the inspected entry: (doc, entry, dictionary generation).
    suggestions: Option<(SuggestionKey, Arc<Vec<actions::Suggestion>>)>,
    /// Suggestions being computed.
    suggestions_pending: Option<SuggestionKey>,
    background: Option<(String, egui::TextureHandle)>,
    applied_display: Option<crate::settings::DisplaySettings>,
    /// Entries per status of the current document: (document, generation).
    counts: Option<((usize, u64), [usize; 6])>,
    /// The game the Games tab of the settings shows.
    settings_game: Game,
    /// Building a vocabulary, or importing xTranslator.
    vocab_building: bool,
    importing: bool,
    /// The local model window.
    #[cfg(feature = "plamo")]
    show_local: bool,
    #[cfg(feature = "plamo")]
    local: actions::LocalModel,
    /// The OS backdrop applied, and for which palette mode.
    applied_backdrop: Option<(crate::glass::Backdrop, bool)>,
}

impl App {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, s: Settings, load_error: Option<String>) -> Self {
        let (tx, rx) = channel();
        let i18n = I18n::load_with(&s.display.ui_lang, &s.display.ui_lang_file).unwrap_or_default();
        #[expect(clippy::expect_used, reason = "nothing works without a runtime")]
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let show_log = Arc::new(AtomicBool::new(s.show_log));
        let log_window = Arc::new(RwLock::new(s.log_window.clone()));
        let mut app = Self {
            s,
            i18n,
            ctx: cc.egui_ctx.clone(),
            rt,
            tx,
            rx,
            busy: 0,
            saving: Vec::new(),
            docs: Vec::new(),
            cur: 0,
            dicts: std::collections::BTreeMap::new(),
            loaded_games: std::collections::HashSet::new(),
            dict_found: std::collections::BTreeMap::new(),
            dict_search: String::new(),
            dict_selection_changed: false,
            auto_apply: Vec::new(),
            glossary: None,
            dict_generation: 0,
            job: None,
            written: std::collections::HashSet::new(),
            heuristic: None,
            dict_apply: None,
            dict_apply_queue: Vec::new(),
            translate_started: false,
            filter: String::new(),
            status_filter: None,
            only_translatable: false,
            view: Vec::new(),
            view_key: None,
            generation: 0,
            selected: None,
            marked: std::collections::BTreeSet::new(),
            marked_doc: 0,
            anchor: None,
            scroll_to: None,
            log: Log::default(),
            toast: None,
            show_log,
            log_window,
            show_settings: false,
            replace: ui::replace::Replace::default(),
            archives: actions::Archives::new(),
            settings_tab: ui::settings::Tab::default(),
            theme_editor: None,
            models: std::collections::HashMap::new(),
            suggestions: None,
            suggestions_pending: None,
            background: None,
            applied_display: None,
            applied_backdrop: None,
            counts: None,
            settings_game: Game::default(),
            vocab_building: false,
            importing: false,
            #[cfg(feature = "plamo")]
            show_local: false,
            #[cfg(feature = "plamo")]
            local: actions::LocalModel::default(),
        };
        if let Some(e) = load_error {
            app.log(e);
        }
        if let Err(e) = crate::fonts::set_fonts(&app.ctx, &app.s.display.font) {
            app.log(e);
        }
        // eframe restores its own copy of the window (an old one could be a
        // minimized window's, tiny in the corner): the settings' wins.
        if cc
            .storage
            .and_then(|s| s.get_string(EFRAME_WINDOW_KEY))
            .is_some_and(|w| !w.is_empty())
        {
            let g = app
                .s
                .window
                .clone()
                .filter(WindowGeometry::usable)
                .unwrap_or(WindowGeometry::MAIN);
            app.ctx
                .send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(g.pos_x, g.pos_y)));
            app.ctx
                .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(g.width, g.height)));
            app.ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(g.maximized));
        }
        app.settings_game = app.s.game;
        // On the archive page nothing of translation is loaded until it is needed.
        if app.s.page == crate::settings::Page::Translate {
            app.start_translate();
        }
        // Files given on the command line (or dropped on the executable).
        let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        app.open_paths(args);
        app
    }

    /// Loads what the translation page needs, once: the dictionary of the
    /// mode, the local model, the tabs of the last session.
    pub(crate) fn start_translate(&mut self) {
        if std::mem::replace(&mut self.translate_started, true) {
            return;
        }
        self.ensure_dict(self.s.game);
        #[cfg(feature = "plamo")]
        self.autoload_model();
        self.restore_tabs();
    }

    pub(crate) fn t(&self, k: K) -> &str {
        self.i18n.t(k)
    }

    fn log(&self, msg: impl Into<String>) {
        self.log.push(msg.into());
    }

    /// Logs `msg` and shows it as a notice for a few seconds: for the outcome
    /// of an action the user waits for.
    fn notify(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.log(msg.clone());
        self.toast = Some((msg, self.ctx.input(|i| i.time)));
    }

    /// Runs `f` on a worker thread and sends its result.
    fn background(&mut self, f: impl FnOnce() -> Msg + Send + 'static) {
        self.busy += 1;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        rayon::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    /// Ctrl+O opens, Ctrl+S saves, Ctrl+H finds and replaces.
    fn shortcuts(&mut self) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let (open, save, replace) = self.ctx.input_mut(|i| {
            (
                i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O)),
                i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S)),
                i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::H)),
            )
        });
        if replace && !self.docs.is_empty() {
            self.open_replace();
        }
        if open {
            self.open_dialog();
        }
        if save {
            self.save_current(false);
        }
    }

    /// Follows the main window's position and size, for the next start.
    fn track_window(&mut self) {
        let mut g = self.s.window.clone().unwrap_or(WindowGeometry::MAIN);
        crate::settings::update_window_geometry(&self.ctx, egui::ViewportId::ROOT, &mut g);
        if self.s.window.as_ref() != Some(&g) {
            self.s.window = Some(g);
        }
    }

    fn persist(&mut self) {
        if let Ok(g) = self.log_window.read() {
            self.s.log_window = g.clone();
        }
        self.s.show_log = self.show_log.load(Ordering::Relaxed);
        // Tabs never restored (the archive page only) are kept as they were.
        if self.translate_started {
            self.s.open_files = self.open_files();
            self.s.current_file = self.cur;
        }
        if let Err(e) = self.s.save() {
            self.log(e);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        #[cfg(feature = "plamo")]
        xbolt_plamo::engine::set_current(None);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.apply_display();
        self.apply_backdrop(frame);
        self.poll();
        self.track_window();
        self.shortcuts();
        self.refresh_view();
        let image = self.background_texture();
        let d = &self.s.display;
        let rect = chrome::paint_window(
            &self.ctx,
            &chrome::Surface {
                backdrop: d.backdrop,
                transparent: d.transparent,
                custom_frame: d.custom_title_bar,
                image: image.as_ref().map(|t| (t, d.background_opacity)),
            },
        );
        self.draw(ui);
        self.drag_out(frame);
        if self.s.display.custom_title_bar {
            chrome::resize_edges(ui, rect);
        }
        if self.job.is_some()
            || self.heuristic.is_some()
            || self.dict_apply.is_some()
            || self.busy > 0
            || self.archives.task.is_some()
        {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        chrome::clear_color(&Palette::get(&self.ctx), self.s.display.transparent)
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // The settings keep the window, not eframe (see `App::new`).
        storage.set_string(EFRAME_WINDOW_KEY, String::new());
        self.persist();
    }
}

/// The dictionary files the file dialogs offer: xTranslator's, ESP-ESM
/// Translator's, vocabulary caches, OpenMW's, and translated plugins.
pub(crate) const DICT_FILTER: (&str, &[&str]) = (
    "sst/xml/cache/eet/esp/esm",
    &["sst", "xml", "cache", "eet", "esp", "esm", "esl", "cel", "top", "mrk"],
);

/// Where eframe stores the main window.
const EFRAME_WINDOW_KEY: &str = "window";

/// The color of a status.
pub(crate) fn status_color(s: Status, p: &Palette) -> egui::Color32 {
    use egui::Color32;
    match s {
        Status::Untranslated => p.text3,
        Status::Translated => p.ok,
        Status::Machine => Color32::from_rgb(0xbf, 0x5a, 0xf2),
        Status::Partial => p.warn,
        Status::Validated => p.accent,
        Status::Locked => Color32::from_rgb(0xff, 0xd6, 0x0a),
    }
}

/// The color of a heuristic match's similarity: red when far, through
/// orange, to green when exact (as xTranslator colors its matches).
pub(crate) fn match_color(percent: u8, p: &Palette) -> egui::Color32 {
    let t = |a: f32, b: f32| ((f32::from(percent) - a) / (b - a)).clamp(0.0, 1.0);
    if percent >= 85 {
        p.warn.lerp_to_gamma(p.ok, t(85.0, 100.0))
    } else {
        p.danger.lerp_to_gamma(p.warn, t(60.0, 85.0))
    }
}

/// The label key of a status.
pub(crate) const fn status_key(s: Status) -> K {
    match s {
        Status::Untranslated => K::StatusUntranslated,
        Status::Translated => K::StatusTranslated,
        Status::Machine => K::StatusMachine,
        Status::Partial => K::StatusPartial,
        Status::Validated => K::StatusValidated,
        Status::Locked => K::StatusLocked,
    }
}

/// A one-line preview of a text.
pub(crate) fn one_line(s: &str) -> String {
    let mut out: String = s.chars().take(300).collect();
    if out.contains(['\n', '\r']) {
        out = out.replace("\r\n", " ⏎ ").replace(['\n', '\r'], " ⏎ ");
    }
    out
}

/// At most `max` characters of a text, for tooltips.
pub(crate) fn preview(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_owned(),
    }
}

/// The file name of a path, for display.
pub(crate) fn short_path(p: &Path) -> String {
    p.file_name()
        .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}
