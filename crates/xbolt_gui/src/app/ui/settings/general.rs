//! General tab: the UI language, the tabs at start, and where xbolt keeps its data.

use super::path_row;
use crate::{
    app::App,
    glass::{Button, Switch, widgets},
    i18n::{CUSTOM_LANG, I18n, K},
};

impl App {
    pub(super) fn general_tab(&mut self, ui: &mut egui::Ui) {
        self.ui_language_section(ui);
        widgets::section_separator(ui);

        widgets::section_title(ui, self.i18n.t(K::Startup));
        ui.add(Switch::new(&mut self.s.restore_tabs, self.i18n.t(K::RestoreTabs)));
        widgets::section_separator(ui);

        let mut open_errors = Vec::new();
        let move_data = data_folder_ui(ui, &self.i18n, &mut open_errors);
        for e in open_errors {
            self.log(e);
        }
        if let Some(to) = move_data {
            self.move_data_folder(to);
        }
    }

    fn ui_language_section(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        widgets::section_title(ui, i18n.t(K::Language));
        let d = &mut self.s.display;
        let custom = i18n.t(K::UiLangCustom);
        ui.horizontal(|ui| {
            let shown = if d.ui_lang == CUSTOM_LANG {
                custom
            } else {
                d.ui_lang.as_str()
            };
            egui::ComboBox::from_id_salt("ui_lang")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for l in I18n::languages() {
                        ui.selectable_value(&mut d.ui_lang, l.clone(), l);
                    }
                    ui.separator();
                    ui.selectable_value(&mut d.ui_lang, CUSTOM_LANG.to_owned(), custom);
                });
            if ui
                .add(Button::new(i18n.t(K::ExportI18nTemplate)).small())
                .on_hover_text(i18n.t(K::UiLangCustomHover))
                .clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .set_file_name("en.json")
                    .add_filter("json", &["json"])
                    .save_file()
            {
                let _ = std::fs::write(p, I18n::template());
            }
        });
        if d.ui_lang == CUSTOM_LANG {
            ui.horizontal(|ui| {
                ui.label(i18n.t(K::UiLangFile));
                path_row(ui, &mut d.ui_lang_file, i18n.t(K::Browse), ("json", &["json"]));
            });
            ui.label(widgets::muted(ui, i18n.t(K::UiLangCustomHover)).size(11.5));
        }
    }

    /// Moves the data folder (settings, themes, game data, models) to the
    /// place of `to` and keeps using it there.
    fn move_data_folder(&mut self, to: crate::paths::Mode) {
        // What is in memory goes along.
        self.persist();
        match crate::paths::switch(to) {
            Ok((dir, true)) => self.notify(format!("{}: {}", self.t(K::StorageMoved), dir.display())),
            Ok((dir, false)) => self.notify(format!("{}: {}", self.t(K::StorageSwitched), dir.display())),
            Err(e) => self.notify(format!("{}: {e}", self.t(K::StorageNotMoved))),
        }
    }
}

/// Where the data folder is (portable or the user's), each mode's folder
/// with a button to open it; returns the mode to move it to, when another
/// is picked.
fn data_folder_ui(ui: &mut egui::Ui, i18n: &crate::i18n::I18n, errors: &mut Vec<String>) -> Option<crate::paths::Mode> {
    use crate::paths::{Mode, dir_of, mode};
    widgets::section_title(ui, i18n.t(K::Storage));
    let modes = [Mode::Portable, Mode::User];
    let current = mode();
    let mut i = usize::from(current == Mode::User);
    let labels = [i18n.t(K::StoragePortable), i18n.t(K::StorageUser)];
    let r = widgets::segmented(ui, "data_mode", &mut i, &labels, false);
    let hover = modes
        .iter()
        .zip(labels)
        .map(|(m, l)| {
            format!(
                "{l}: {}",
                dir_of(*m).map(|d| d.display().to_string()).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    r.on_hover_text(format!("{}\n\n{hover}", i18n.t(K::StorageHover)));
    // Each mode's folder, the one in use marked, and a button to open it.
    for (m, l) in modes.iter().zip(labels) {
        let Some(dir) = dir_of(*m) else { continue };
        ui.horizontal(|ui| {
            let mark = if *m == current { "●" } else { "○" };
            ui.label(widgets::muted(ui, format!("{mark} {l}: {}", dir.display())));
            let exists = dir.is_dir();
            if ui
                .add_enabled(exists, Button::new("📁").small().ghost())
                .on_hover_text(i18n.t(K::OpenFolder))
                .clicked()
                && let Err(e) = open::that_detached(&dir)
            {
                errors.push(format!("{}: {e}", dir.display()));
            }
        });
    }
    (modes[i] != current).then_some(modes[i])
}
