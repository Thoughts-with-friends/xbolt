//! The main window, laid out like a macOS app:
//!
//! ```text
//! ┌ ● ● ●  xbolt  file.esp ─────────── toolbar ┐
//! │ sidebar │ search · status · table │ inspector │
//! └ status bar ────────────────────────────────┘
//! ```

mod archives;
mod inspector;
#[cfg(feature = "plamo")]
mod local_model;
mod log_window;
pub(super) mod replace;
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
        match self.s.page {
            crate::settings::Page::Translate => {
                self.start_translate();
                self.status_bar(ui);
                self.sidebar(ui);
                self.inspector(ui);
                egui::CentralPanel::no_frame().show(ui, |ui| self.main_area(ui));
            }
            crate::settings::Page::Archives => {
                self.archive_status(ui);
                self.archive_sidebar(ui);
                self.archive_preview_panel(ui);
                egui::CentralPanel::no_frame().show(ui, |ui| self.archive_main(ui));
            }
        }
        self.pack_window();
        self.settings_window();
        self.theme_editor_window();
        self.log_window();
        self.replace_window();
        #[cfg(feature = "plamo")]
        self.local_model_window();
        self.toast();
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
        // The click has its own id: the area's is registered with last
        // frame's rect, which differs once the text (and so the size) changes.
        let clicked = egui::Area::new(egui::Id::unique("xbolt_toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -40.0])
            .interactable(true)
            .show(&self.ctx, |ui| {
                ui.set_opacity(opacity);
                let r = egui::Frame::new()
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
                    .response;
                ui.interact(r.rect, ui.unique_id().with("dismiss"), egui::Sense::click())
                    .clicked()
            })
            .inner;
        if clicked {
            self.toast = None;
        }
        self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
