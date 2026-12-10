//! The sidebar: open files and dictionaries.

use egui::Margin;

use crate::{
    app::{App, DictSource, short_path},
    glass::{Button, Palette, widgets},
    i18n::K,
};

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        egui::Panel::left("sidebar")
            .resizable(true)
            .default_size(236.0)
            .size_range(180.0..=420.0)
            .frame(egui::Frame::NONE.fill(p.fill).inner_margin(Margin::symmetric(8, 8)))
            .show(ui, |ui| {
                let mut close_all = false;
                ui.horizontal(|ui| {
                    widgets::section_label(ui, &format!("  {}", self.i18n.t(K::Files).to_uppercase()));
                    if !self.docs.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close_all = ui
                                .add(Button::new("✕").small().ghost())
                                .on_hover_text(self.i18n.t(K::CloseAll))
                                .clicked();
                        });
                    }
                });
                if close_all {
                    self.close_all();
                }
                let mut select = None;
                let mut close = None;
                // A file's context menu action: (file, action).
                let mut action: Option<(usize, FileAction)> = None;
                let mut mode = None;
                egui::ScrollArea::vertical()
                    .id_salt("docs")
                    .max_height(ui.available_height() * 0.55)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if self.docs.is_empty() {
                            ui.label(widgets::muted(ui, format!("  {}", self.i18n.t(K::NoFiles))));
                        }
                        for (i, d) in self.docs.iter().enumerate() {
                            let done = d.translated_count();
                            let total = d.entries.len();
                            let pct = (done * 100).checked_div(total).unwrap_or(100);
                            let sub = format!("{} · {} · {done}/{total}", d.game.label(), d.kind.label());
                            let r = widgets::nav_item(ui, i == self.cur, &d.name(), &sub, Some(&format!("{pct}%")))
                                .on_hover_text(d.path.display().to_string());
                            if r.clicked() {
                                select = Some(i);
                            }
                            if r.middle_clicked() {
                                close = Some(i);
                            }
                            r.context_menu(|ui| {
                                ui.menu_button(self.i18n.t(K::Mode), |ui| {
                                    for g in xbolt_core::Game::ALL {
                                        if ui.radio(d.game == g, g.label()).clicked() {
                                            mode = Some((i, g));
                                        }
                                    }
                                });
                                ui.separator();
                                for (a, k, enabled) in [
                                    (FileAction::Save, K::Save, true),
                                    (FileAction::SaveAs, K::SaveAs, true),
                                    (FileAction::ExportSst, K::ExportSst, true),
                                    (FileAction::ExportXml, K::ExportXml, true),
                                ] {
                                    if ui.add_enabled(enabled, egui::Button::new(self.i18n.t(k))).clicked() {
                                        action = Some((i, a));
                                    }
                                }
                                if ui.button(self.i18n.t(K::ShowInFolder)).clicked()
                                    && let Err(e) = crate::reveal::reveal_file(&d.path)
                                {
                                    self.log(e);
                                }
                                ui.separator();
                                if ui.button(self.i18n.t(K::Close)).clicked() {
                                    close = Some(i);
                                }
                            });
                        }
                    });
                if let Some((i, g)) = mode {
                    self.set_doc_game(i, g);
                }
                if let Some(i) = select {
                    self.cur = i;
                    self.selected = None;
                }
                match action {
                    Some((i, FileAction::Save)) => self.save_doc(i, false),
                    Some((i, FileAction::SaveAs)) => self.save_doc(i, true),
                    Some((i, FileAction::ExportSst)) => self.export_dictionary(i, false),
                    Some((i, FileAction::ExportXml)) => self.export_dictionary(i, true),
                    None => {}
                }
                if let Some(i) = close {
                    self.close_doc(i);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    widgets::section_label(
                        ui,
                        &format!(
                            "  {} · {}",
                            self.i18n.t(K::Dictionaries).to_uppercase(),
                            self.game().label()
                        ),
                    );
                });
                ui.horizontal(|ui| {
                    if ui
                        .add(Button::new(format!("+ {}", self.i18n.t(K::Folder))).small())
                        .clicked()
                        && let Some(d) = rfd::FileDialog::new().pick_folder()
                    {
                        self.load_dictionary(self.game(), DictSource::Dir(d), true);
                    }
                    if ui
                        .add(Button::new(format!("+ {}", self.i18n.t(K::Files))).small())
                        .clicked()
                        && let Some(f) = rfd::FileDialog::new()
                            .add_filter(crate::app::DICT_FILTER.0, crate::app::DICT_FILTER.1)
                            .pick_files()
                    {
                        self.load_dictionary(self.game(), DictSource::Files(f), true);
                    }
                });
                ui.add_space(4.0);
                self.dictionary_files(ui);
            });
    }
}

impl App {
    /// The dictionary files of the current mode, each with a tick: only the
    /// ticked ones are used. Changes apply on a reload, not at each tick
    /// (loading takes a while).
    fn dictionary_files(&mut self, ui: &mut egui::Ui) {
        let game = self.game();
        let mut search = std::mem::take(&mut self.dict_search);
        let dict = self.dict();
        let found = self.dict_found.get(&game).map_or(&[][..], Vec::as_slice);
        let disabled: std::collections::HashSet<&str> = self
            .s
            .games
            .get(&game)
            .map(|g| g.disabled_dicts.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let loaded: std::collections::HashMap<&std::path::Path, &xbolt_core::dict::DictFile> =
            dict.files.iter().map(|f| (f.path.as_path(), f)).collect();
        ui.label(widgets::muted(
            ui,
            format!(
                "  {} {} · {}/{} {}",
                dict.len(),
                self.i18n.t(K::DictionaryEntries),
                dict.files.len(),
                found.len().max(dict.files.len()),
                self.i18n.t(K::Files).to_lowercase()
            ),
        ))
        .on_hover_text(self.i18n.t(K::DictSelectionHover));

        // (path, use it) changes, and "all"/"none".
        let mut toggled: Vec<(String, bool)> = Vec::new();
        let mut set_all: Option<bool> = None;
        // The files are many (xTranslator keeps one per mod): listed on demand.
        egui::CollapsingHeader::new(self.i18n.t(K::ShowFiles))
            .id_salt("dict_files")
            .default_open(false)
            .show_unindented(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::search_field(ui, &mut search, self.i18n.t(K::Search), 120.0);
                    if ui.add(Button::new(self.i18n.t(K::DictUseAll)).small()).clicked() {
                        set_all = Some(true);
                    }
                    if ui.add(Button::new(self.i18n.t(K::DictUseNone)).small()).clicked() {
                        set_all = Some(false);
                    }
                });
                let q = search.to_lowercase();
                let rows: Vec<&std::path::PathBuf> = found
                    .iter()
                    .filter(|p| q.is_empty() || p.to_string_lossy().to_lowercase().contains(&q))
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt("dicts")
                    .auto_shrink([false, false])
                    .show_rows(ui, 40.0, rows.len(), |ui, range| {
                        for path in &rows[range] {
                            let key = path.to_string_lossy();
                            let mut used = !disabled.contains(key.as_ref());
                            let (sub, count) = match loaded.get(path.as_path()) {
                                Some(f) => (
                                    f.languages
                                        .as_ref()
                                        .map(|(a, b)| format!("{a} → {b}"))
                                        .unwrap_or_default(),
                                    Some(f.entries.to_string()),
                                ),
                                None if used => (self.i18n.t(K::DictOtherLanguage).to_owned(), None),
                                None => (self.i18n.t(K::DictUnused).to_owned(), None),
                            };
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut used, "").changed() {
                                    toggled.push((key.clone().into_owned(), used));
                                }
                                let r = widgets::nav_item(ui, false, &short_path(path), &sub, count.as_deref())
                                    .on_hover_text(path.display().to_string());
                                if r.clicked() {
                                    toggled.push((key.clone().into_owned(), !used));
                                }
                            });
                        }
                    });
            });

        self.dict_search = search;
        let gs = self.s.game_mut(game);
        if let Some(all) = set_all {
            let before = gs.disabled_dicts.len();
            gs.disabled_dicts = if all {
                Vec::new()
            } else {
                found.iter().map(|p| p.to_string_lossy().into_owned()).collect()
            };
            self.dict_selection_changed |= before != gs.disabled_dicts.len();
        }
        for (path, used) in toggled {
            gs.disabled_dicts.retain(|p| *p != path);
            if !used {
                gs.disabled_dicts.push(path);
            }
            self.dict_selection_changed = true;
        }
        if self.dict_selection_changed
            && ui
                .add(Button::new(self.i18n.t(K::DictApplySelection)).small().primary())
                .clicked()
        {
            self.reload_dict(game);
        }
    }
}

/// What a file's context menu asked for.
#[derive(Clone, Copy)]
enum FileAction {
    Save,
    SaveAs,
    ExportSst,
    ExportXml,
}
