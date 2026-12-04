//! The main window, laid out like a macOS app:
//!
//! ```text
//! ┌ ● ● ●  xbolt  file.esp ─────────── toolbar ┐
//! │ sidebar │ search · status · table │ inspector │
//! └ status bar ────────────────────────────────┘
//! ```

mod inspector;
mod local_model;
mod log_window;
pub(super) mod settings;
mod sidebar;
mod status_bar;
mod table;
mod text_menu;
mod title_bar;

use super::App;

impl App {
    pub(super) fn draw(&mut self, ui: &mut egui::Ui) {
        self.title_bar(ui);
        self.status_bar(ui);
        self.sidebar(ui);
        self.inspector(ui);
        egui::CentralPanel::no_frame().show(ui, |ui| self.main_area(ui));
        self.settings_window();
        self.theme_editor_window();
        self.log_window();
        self.local_model_window();
    }
}
