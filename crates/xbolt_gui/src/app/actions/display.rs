//! The look: theme, fonts, zoom, OS backdrop, background image.

use crate::{
    app::App,
    glass::{Palette, chrome},
    i18n::I18n,
};

impl App {
    /// Applies the display settings when they changed.
    pub(crate) fn apply_display(&mut self) {
        let d = self.s.display.clone();
        if self.applied_display.as_ref() == Some(&d) {
            return;
        }
        let prev = self.applied_display.replace(d.clone());
        match Palette::load(&d.theme) {
            Ok((light, dark)) => Palette::install(&self.ctx, light, dark, d.glass_opacity),
            Err(e) => {
                self.log(e);
                Palette::install(&self.ctx, Palette::light(), Palette::dark(), d.glass_opacity);
            }
        }
        self.ctx.set_zoom_factor(d.zoom.clamp(0.5, 3.0));
        if prev
            .as_ref()
            .is_some_and(|p| (&p.ui_lang, &p.ui_lang_file) != (&d.ui_lang, &d.ui_lang_file))
            // A custom file path is typed a letter at a time: wait for a file.
            && (d.ui_lang != crate::i18n::CUSTOM_LANG || std::path::Path::new(&d.ui_lang_file).is_file())
        {
            match I18n::load_with(&d.ui_lang, &d.ui_lang_file) {
                Ok(i) => self.i18n = i,
                Err(e) => self.log(e),
            }
        }
        if prev.as_ref().is_some_and(|p| p.font != d.font)
            && let Err(e) = crate::fonts::set_fonts(&self.ctx, &d.font)
        {
            self.log(e);
        }
    }

    /// Applies the OS backdrop when it (or the light/dark mode) changed.
    pub(crate) fn apply_backdrop(&mut self, frame: &eframe::Frame) {
        let p = Palette::get(&self.ctx);
        let want = (self.s.display.backdrop, p.dark);
        if self.applied_backdrop == Some(want) {
            return;
        }
        let was_os = self.applied_backdrop.is_some_and(|(b, _)| b.is_os());
        self.applied_backdrop = Some(want);
        if !want.0.is_os() && !was_os {
            return;
        }
        if want.0.is_os() && !self.s.display.transparent {
            self.log("OS backdrops need a transparent window (Settings → Display), then a restart.");
            return;
        }
        if let Err(e) = chrome::apply_backdrop(frame, want.0, &p) {
            self.log(format!("backdrop {}: {e}", want.0.label()));
        }
    }

    /// The background image, loaded when its path changed.
    pub(crate) fn background_texture(&mut self) -> Option<egui::TextureHandle> {
        let path = self.s.display.background_image.trim().to_owned();
        if path.is_empty() {
            self.background = None;
            return None;
        }
        if self.background.as_ref().is_none_or(|(p, _)| *p != path) {
            match image::open(&path) {
                Ok(img) => {
                    let img = img.to_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                    let tex = self.ctx.load_texture("background", ci, egui::TextureOptions::LINEAR);
                    self.background = Some((path, tex));
                }
                Err(e) => {
                    self.log(format!("{path}: {e}"));
                    self.s.display.background_image.clear();
                    return None;
                }
            }
        }
        self.background.as_ref().map(|(_, t)| t.clone())
    }
}
