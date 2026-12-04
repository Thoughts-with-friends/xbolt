//! Display tab: UI language, appearance (theme, glass, window), font, background.

use super::{GRID_SPACING, ThemeEditor, path_row};
use crate::{
    app::App,
    fonts::FontMode,
    glass::{Backdrop, Button, PRESETS, Palette, Switch, THEMES_DIR, WindowControls, widgets},
    i18n::{I18n, K},
};

impl App {
    pub(super) fn display_tab(&mut self, ui: &mut egui::Ui) {
        self.ui_language_section(ui);
        widgets::section_separator(ui);
        self.appearance_section(ui);
        widgets::section_separator(ui);
        self.font_section(ui);
        widgets::section_separator(ui);
        self.background_section(ui);
    }

    fn ui_language_section(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        widgets::section_title(ui, i18n.t(K::Language));
        let d = &mut self.s.display;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("ui_lang")
                .selected_text(d.ui_lang.as_str())
                .show_ui(ui, |ui| {
                    for l in I18n::languages() {
                        ui.selectable_value(&mut d.ui_lang, l.clone(), l);
                    }
                });
            if ui.add(Button::new(i18n.t(K::ExportI18nTemplate)).small()).clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .set_file_name("en.json")
                    .add_filter("json", &["json"])
                    .save_file()
            {
                let _ = std::fs::write(p, I18n::template());
            }
        });
    }

    fn appearance_section(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        widgets::section_title(ui, i18n.t(K::Appearance));
        let mut edit = false;
        let mut export = false;
        let mut import = None;
        let d = &mut self.s.display;
        egui::Grid::new("appearance")
            .num_columns(2)
            .spacing(GRID_SPACING)
            .show(ui, |ui| {
                ui.label(i18n.t(K::Theme));
                ui.horizontal(|ui| {
                    let user = Palette::user_themes();
                    egui::ComboBox::from_id_salt("theme")
                        .selected_text(crate::app::short_path(std::path::Path::new(&d.theme)))
                        .show_ui(ui, |ui| {
                            for t in PRESETS.iter().map(|s| (*s).to_owned()).chain(user) {
                                ui.selectable_value(&mut d.theme, t.clone(), t);
                            }
                        });
                    if ui.add(Button::new(i18n.t(K::ThemeEdit)).small()).clicked() {
                        edit = true;
                    }
                    if ui.add(Button::new(i18n.t(K::ThemeImport)).small()).clicked() {
                        import = rfd::FileDialog::new().add_filter("json", &["json"]).pick_file();
                    }
                    if ui.add(Button::new(i18n.t(K::ThemeExport)).small()).clicked() {
                        export = true;
                    }
                });
                ui.end_row();

                ui.label(i18n.t(K::Backdrop));
                let labels: Vec<&str> = Backdrop::ALL.iter().map(|b| b.label()).collect();
                let mut i = Backdrop::ALL.iter().position(|b| *b == d.backdrop).unwrap_or(0);
                if widgets::segmented(ui, "backdrop", &mut i, &labels, true).changed() {
                    d.backdrop = Backdrop::ALL[i];
                }
                ui.end_row();

                ui.label(i18n.t(K::GlassOpacity));
                ui.add(egui::Slider::new(&mut d.glass_opacity, 0.0..=2.0).fixed_decimals(2));
                ui.end_row();

                ui.label(i18n.t(K::Window));
                ui.vertical(|ui| {
                    ui.add(Switch::new(&mut d.transparent, i18n.t(K::Transparent)));
                    ui.add(Switch::new(&mut d.custom_title_bar, i18n.t(K::CustomTitleBar)));
                    ui.add_enabled_ui(d.custom_title_bar, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(i18n.t(K::WindowControls));
                            let all = [WindowControls::Windows, WindowControls::Mac];
                            let mut i = all.iter().position(|w| *w == d.window_controls).unwrap_or(0);
                            if widgets::segmented(ui, "window_controls", &mut i, &["Windows", "macOS"], true).changed()
                            {
                                d.window_controls = all[i];
                            }
                        });
                    });
                    ui.label(widgets::muted(ui, i18n.t(K::RestartNeeded)).size(11.5));
                });
                ui.end_row();

                ui.label("Zoom");
                ui.add(egui::Slider::new(&mut d.zoom, 0.5..=3.0).fixed_decimals(2));
                ui.end_row();
            });

        if let Some(src) = import {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let dst = std::path::Path::new(THEMES_DIR).join(format!("{stem}.json"));
            let r = std::fs::create_dir_all(THEMES_DIR).and_then(|()| std::fs::copy(&src, &dst));
            match r {
                Ok(_) => self.s.display.theme = stem,
                Err(e) => self.log(format!("{}: {e}", dst.display())),
            }
        }
        if export
            && let Some(p) = rfd::FileDialog::new()
                .set_file_name("theme.json")
                .add_filter("json", &["json"])
                .save_file()
        {
            let text = serde_json::to_string_pretty(&Palette::get(&self.ctx)).unwrap_or_default();
            if let Err(e) = std::fs::write(&p, text) {
                self.log(format!("{}: {e}", p.display()));
            }
        }
        if edit {
            self.theme_editor = Some(ThemeEditor::new(&self.s.display.theme, Palette::get(&self.ctx)));
        }
    }

    fn font_section(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        widgets::section_title(ui, i18n.t(K::Font));
        let font = &mut self.s.display.font;
        egui::Grid::new("font")
            .num_columns(2)
            .spacing(GRID_SPACING)
            .show(ui, |ui| {
                ui.label(i18n.t(K::FontMode));
                let modes = [FontMode::Default, FontMode::System, FontMode::File];
                let labels = [
                    i18n.t(K::FontModeDefault),
                    i18n.t(K::FontModeSystem),
                    i18n.t(K::CustomFont),
                ];
                let mut i = modes.iter().position(|m| *m == font.mode).unwrap_or(0);
                if widgets::segmented(ui, "font_mode", &mut i, &labels, true).changed() {
                    font.mode = modes[i];
                }
                ui.end_row();
                match font.mode {
                    FontMode::Default => {}
                    FontMode::System => {
                        ui.label(i18n.t(K::FontFamily));
                        font_family_combo(ui, &mut font.name, i18n.t(K::Search));
                        ui.end_row();
                    }
                    FontMode::File => {
                        ui.label(i18n.t(K::CustomFont));
                        path_row(ui, &mut font.path, i18n.t(K::Browse), ("font", &["ttf", "otf", "ttc"]));
                        ui.end_row();
                    }
                }
            });
    }

    fn background_section(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        widgets::section_title(ui, i18n.t(K::BackgroundImage));
        let d = &mut self.s.display;
        egui::Grid::new("background")
            .num_columns(2)
            .spacing(GRID_SPACING)
            .show(ui, |ui| {
                ui.label(i18n.t(K::File));
                path_row(
                    ui,
                    &mut d.background_image,
                    i18n.t(K::Browse),
                    ("image", &["png", "jpg", "jpeg", "webp"]),
                );
                ui.end_row();
                ui.label(i18n.t(K::Opacity));
                ui.add(egui::Slider::new(&mut d.background_opacity, 0.0..=1.0).fixed_decimals(2));
                ui.end_row();
            });
    }
}

/// A combo box of the system font families, with a search field.
fn font_family_combo(ui: &mut egui::Ui, name: &mut String, hint: &str) {
    let id = egui::Id::unique("font_family_search");
    egui::ComboBox::from_id_salt("font_family")
        .selected_text(if name.is_empty() { "—" } else { name.as_str() })
        .width(260.0)
        .height(320.0)
        .show_ui(ui, |ui| {
            let mut q: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            widgets::search_field(ui, &mut q, hint, 240.0);
            let needle = q.to_lowercase();
            for f in crate::fonts::font_families()
                .iter()
                .filter(|f| f.to_lowercase().contains(&needle))
            {
                ui.selectable_value(name, f.clone(), f);
            }
            ui.data_mut(|d| d.insert_temp(id, q));
        });
}
