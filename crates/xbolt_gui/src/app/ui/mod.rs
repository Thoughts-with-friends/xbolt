//! The main window, laid out like a macOS app:
//!
//! ```text
//! ┌ ● ● ●  xbolt  file.esp ─────────── toolbar ┐
//! │ sidebar │ search · status · table │ inspector │
//! └ status bar ────────────────────────────────┘
//! ```

mod inspector;
#[cfg(feature = "plamo")]
mod local_model;
mod log_window;
pub(super) mod settings;
mod sidebar;
mod status_bar;
mod table;
mod text_menu;
mod title_bar;

use super::App;
use crate::{glass::widgets, i18n::K};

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
        #[cfg(feature = "plamo")]
        self.local_model_window();
        self.import_window();
        self.toast();
    }

    /// The options of an import of a translation (see [`App::import_translation_dialog`]).
    fn import_window(&mut self) {
        use xbolt_core::dict::import::ImportMode;
        let Some(d) = &mut self.import else { return };
        let i18n = &self.i18n;
        let mut open = true;
        let mut run = false;
        let mut cancel = false;
        let doc = self.docs.get(d.doc).map(xbolt_core::Document::name).unwrap_or_default();
        egui::Window::new(i18n.t(K::ImportTranslation).trim_end_matches('…'))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(&self.ctx, |ui| {
                ui.set_width(380.0);
                egui::Grid::new("import_files")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(widgets::muted(ui, i18n.t(K::Dictionary)));
                        ui.label(
                            d.path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        )
                        .on_hover_text(d.path.display().to_string());
                        ui.end_row();
                        ui.label(widgets::muted(ui, "→"));
                        ui.label(&doc);
                        ui.end_row();
                    });
                ui.separator();
                ui.label(i18n.t(K::ImportMatchBy))
                    .on_hover_text(i18n.t(K::ImportModeHover));
                for m in ImportMode::ALL {
                    let k = match m {
                        ImportMode::FormIdRelaxed => K::ImportFormIdRelaxed,
                        ImportMode::FormIdStrict => K::ImportFormIdStrict,
                        ImportMode::FormId => K::ImportFormId,
                        ImportMode::StringsOnly => K::ImportStringsOnly,
                        ImportMode::EdidStrings => K::ImportEdidStrings,
                        ImportMode::Edid => K::ImportEdid,
                    };
                    ui.radio_value(&mut d.opts.mode, m, i18n.t(k));
                }
                ui.separator();
                ui.checkbox(&mut d.opts.overwrite, i18n.t(K::ImportOverwrite));
                ui.checkbox(&mut d.opts.reset, i18n.t(K::ImportReset));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    run = ui.add(crate::glass::Button::new(i18n.t(K::Import)).primary()).clicked();
                    cancel = ui.add(crate::glass::Button::new(i18n.t(K::Cancel))).clicked();
                });
            });
        if run && let Some(d) = self.import.take() {
            self.import_translation(d);
        } else if cancel || !open {
            self.import = None;
        }
    }

    /// The notice of [`App::notify`], bottom right above the status bar; it
    /// fades out after a few seconds or on a click.
    fn toast(&mut self) {
        const SHOWN: f64 = 6.0;
        const FADE: f64 = 0.4;
        let Some((text, since)) = &self.toast else { return };
        let now = self.ctx.input(|i| i.time);
        let age = now - since;
        if age > SHOWN {
            self.toast = None;
            return;
        }
        #[expect(clippy::cast_possible_truncation, reason = "an opacity")]
        let opacity = ((SHOWN - age) / FADE).min(1.0) as f32;
        let p = crate::glass::Palette::get(&self.ctx);
        let text = text.clone();
        let r = egui::Area::new(egui::Id::unique("xbolt_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -40.0])
            .interactable(true)
            .show(&self.ctx, |ui| {
                ui.set_opacity(opacity);
                egui::Frame::new()
                    .fill(p.sheet)
                    .stroke(egui::Stroke::new(1.0, p.glass_border))
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: p.shadow,
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.add(egui::Label::new(egui::RichText::new(text).color(p.text)).selectable(false));
                    })
            })
            .response;
        if r.interact(egui::Sense::click()).clicked() {
            self.toast = None;
        }
        self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
