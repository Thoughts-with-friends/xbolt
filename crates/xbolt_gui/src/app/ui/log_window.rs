//! The log, in its own OS window whose geometry is remembered.

use std::sync::{Arc, atomic::Ordering};

use egui::RichText;

use crate::{
    app::App,
    glass::{Button, chrome},
    i18n::K,
    settings::update_window_geometry,
};

impl App {
    /// Renders the deferred log viewport. Closing it hides it.
    pub(super) fn log_window(&self) {
        if !self.show_log.load(Ordering::Relaxed) {
            return;
        }
        let show = Arc::clone(&self.show_log);
        let log = self.log.clone();
        let geometry = Arc::clone(&self.log_window);
        let builder = {
            let g = self.log_window.read().map(|g| g.clone()).unwrap_or_default();
            g.to_builder(egui::ViewportBuilder::default())
                .with_title(format!("xbolt — {}", self.t(K::Log)))
                .with_transparent(self.s.display.transparent)
                .with_resizable(true)
        };
        let (t_clear, t_copy) = (self.t(K::Clear).to_owned(), self.t(K::Copy).to_owned());
        let surface_backdrop = self.s.display.backdrop;
        let transparent = self.s.display.transparent;
        let id = egui::ViewportId::from_hash_of("log_window");
        self.ctx.show_viewport_deferred(id, builder, move |ui, _class| {
            let ctx = ui.ctx().clone();
            if let Ok(mut g) = geometry.write() {
                update_window_geometry(&ctx, id, &mut g);
            }
            chrome::paint_window(
                &ctx,
                &chrome::Surface {
                    // The OS backdrop is only applied to the main window.
                    backdrop: if surface_backdrop.is_os() {
                        crate::glass::Backdrop::Wallpaper
                    } else {
                        surface_backdrop
                    },
                    transparent,
                    custom_frame: false,
                    image: None,
                },
            );
            egui::CentralPanel::no_frame().show(ui, |ui| {
                egui::Frame::NONE.inner_margin(10).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.add(Button::new(&t_clear)).clicked() {
                            log.clear();
                        }
                        if ui.add(Button::new(&t_copy)).clicked() {
                            ui.ctx().copy_text(log.lines().join("\n"));
                        }
                    });
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for l in log.lines() {
                                ui.label(RichText::new(l).monospace());
                            }
                        });
                });
            });
            if ctx.input(|i| i.viewport().close_requested()) {
                show.store(false, Ordering::Relaxed);
            }
        });
    }
}
