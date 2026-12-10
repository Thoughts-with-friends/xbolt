//! The title bar: traffic lights, the title, and the toolbar.

use std::sync::atomic::Ordering;

use egui::{Align, Layout, Margin, RichText};

use crate::{
    app::{App, DictSource},
    glass::{Button, Palette, WindowControls, chrome, widgets},
    i18n::K,
};

impl App {
    /// The own title bar (without OS decorations), then the toolbar.
    pub(super) fn title_bar(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        let d = &self.s.display;
        if d.custom_title_bar {
            let mac = d.window_controls == WindowControls::Mac;
            egui::Panel::top("title_bar")
                .exact_size(34.0)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.inner_margin(Margin {
                    left: if mac { 14 } else { 12 },
                    ..Margin::ZERO
                }))
                .show(ui, |ui| {
                    // Everything but the buttons moves the window: the labels sense nothing.
                    chrome::drag_region(ui, ui.max_rect());
                    ui.horizontal_centered(|ui| {
                        if mac {
                            chrome::traffic_lights(ui);
                            ui.add_space(12.0);
                        }
                        ui.add(egui::Label::new(RichText::new("xbolt").strong().size(12.5)).selectable(false));
                        ui.add(
                            egui::Label::new(
                                RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                    .size(11.0)
                                    .color(p.text3),
                            )
                            .selectable(false),
                        );
                        let sub = self.docs.get(self.cur).map_or_else(
                            || {
                                let g = self.s.game(self.s.game);
                                format!("{} · {} → {}", self.s.game.label(), g.source_lang, g.dest_lang)
                            },
                            |d| d.path.display().to_string(),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(sub).size(11.5).color(p.text2))
                                .selectable(false)
                                .truncate(),
                        );
                        if !mac {
                            ui.with_layout(Layout::right_to_left(Align::Min), chrome::caption_buttons);
                        }
                    });
                });
        }
        egui::Panel::top("toolbar")
            .exact_size(44.0)
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(12, 0)))
            .show(ui, |ui| {
                if self.s.display.custom_title_bar {
                    chrome::drag_region(ui, ui.max_rect());
                }
                ui.horizontal_centered(|ui| self.toolbar(ui));
            });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        use crate::settings::Page;
        ui.spacing_mut().item_spacing.x = 6.0;
        // The pages: translation, and archives apart from it.
        let pages = [Page::Translate, Page::Archives];
        let labels = [self.i18n.t(K::TranslatePage), self.i18n.t(K::ArchivesPage)];
        let mut i = pages.iter().position(|p| *p == self.s.page).unwrap_or(0);
        widgets::segmented(ui, "page", &mut i, &labels, true);
        self.s.page = pages[i];
        widgets::vsep(ui, 18.0);
        let translate = self.s.page == Page::Translate;
        if translate {
            let file = ui.add(Button::new(format!("{} ▾", self.i18n.t(K::File))).ghost());
            egui::Popup::menu(&file).gap(4.0).show(|ui| self.file_menu(ui));
            let dict = ui.add(Button::new(format!("{} ▾", self.i18n.t(K::Dictionary))).ghost());
            egui::Popup::menu(&dict).gap(4.0).show(|ui| self.dictionary_menu(ui));
            widgets::vsep(ui, 18.0);
            self.mode_combo(ui);
            widgets::vsep(ui, 18.0);
            self.apply_tools(ui);
        } else {
            self.archive_toolbar(ui);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Right to left: the last added is leftmost.
            if ui
                .add(Button::new("☰").ghost())
                .on_hover_text(self.i18n.t(K::Log))
                .clicked()
            {
                let show = &self.show_log;
                show.store(!show.load(Ordering::Relaxed), Ordering::Relaxed);
            }
            if ui
                .add(Button::new("⚙").ghost().selected(self.show_settings))
                .on_hover_text(self.i18n.t(K::Settings))
                .clicked()
            {
                self.show_settings = !self.show_settings;
                self.settings_game = self.game();
            }
            widgets::vsep(ui, 18.0);
            if !translate {
                return;
            }

            match &self.job {
                Some(j) if j.cancelling => {
                    ui.add_enabled(false, Button::new(self.i18n.t(K::Cancelling)).danger());
                }
                Some(_) => {
                    if ui.add(Button::new(self.i18n.t(K::Cancel)).danger()).clicked() {
                        self.cancel_job();
                    }
                }
                None => {
                    let ids = self.translatable_in_view();
                    let label = format!("{} ({})", self.i18n.t(K::TranslateFiltered), ids.len());
                    if ui
                        .add_enabled(!ids.is_empty(), Button::new(label).primary())
                        .on_hover_text(self.i18n.t(K::TranslateFilteredHover))
                        .clicked()
                    {
                        self.translate(ids);
                    }
                }
            }
            let names: Vec<String> = self.s.providers.iter().map(|p| p.name.clone()).collect();
            let mut active = self.s.active_provider.min(names.len().saturating_sub(1));
            egui::ComboBox::from_id_salt("provider")
                .selected_text(names.get(active).cloned().unwrap_or_default())
                .width(170.0)
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut active, i, n);
                    }
                });
            self.s.active_provider = active;
        });
    }

    /// What fills the current file's translations: the dictionary, the
    /// heuristic, an import; and how (the files' all at once are in the
    /// Dictionary menu). In a narrow window, in a menu.
    fn apply_tools(&mut self, ui: &mut egui::Ui) {
        /// About the width of the tools, and of the right side of the toolbar.
        const TOOLS: f32 = 560.0;
        const RIGHT: f32 = 420.0;
        if ui.available_width() >= TOOLS + RIGHT {
            self.apply_tools_ui(ui);
        } else {
            let b = ui.add(Button::new(format!("{} ▾", self.i18n.t(K::ApplyTools))).ghost());
            egui::Popup::menu(&b)
                .gap(4.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| ui.vertical(|ui| self.apply_tools_ui(ui)));
        }
    }

    fn apply_tools_ui(&mut self, ui: &mut egui::Ui) {
        use xbolt_core::dict::import::ImportMode;
        let has_doc = !self.docs.is_empty();
        let idle = self.heuristic.is_none();
        let label = |m: ImportMode| match m {
            ImportMode::FormIdRelaxed => (K::MatchFormIdRelaxed, K::ImportFormIdRelaxed),
            ImportMode::FormIdStrict => (K::MatchFormIdStrict, K::ImportFormIdStrict),
            ImportMode::FormId => (K::MatchFormId, K::ImportFormId),
            ImportMode::StringsOnly => (K::MatchStringsOnly, K::ImportStringsOnly),
            ImportMode::EdidStrings => (K::MatchEdidStrings, K::ImportEdidStrings),
            ImportMode::Edid => (K::MatchEdid, K::ImportEdid),
        };
        let i18n = &self.i18n;
        let mode = &mut self.s.apply_match;
        let hover = format!(
            "{}: {}\n\n{}",
            i18n.t(K::ImportMatchBy),
            i18n.t(label(*mode).1),
            i18n.t(K::ApplyMatchHover)
        );
        egui::ComboBox::from_id_salt("apply_match")
            .selected_text(i18n.t(label(*mode).0))
            .width(110.0)
            .show_ui(ui, |ui| {
                ui.label(widgets::muted(ui, i18n.t(K::ImportMatchBy)));
                // Text first: the dictionary's own matching.
                ui.selectable_value(mode, ImportMode::StringsOnly, i18n.t(label(ImportMode::StringsOnly).1));
                ui.separator();
                for m in ImportMode::ALL.into_iter().filter(|m| *m != ImportMode::StringsOnly) {
                    ui.selectable_value(mode, m, i18n.t(label(m).1));
                }
            })
            .response
            .on_hover_text(hover);
        if ui
            .add_enabled(has_doc, Button::new(self.i18n.t(K::ApplyDictionary)))
            .on_hover_text(self.i18n.t(K::ApplyDictionaryHover))
            .clicked()
        {
            self.apply_dictionary(false);
        }
        if ui
            .add_enabled(has_doc && idle, Button::new(self.i18n.t(K::ApplyHeuristic)))
            .on_hover_text(self.i18n.t(K::ApplyHeuristicHover))
            .clicked()
        {
            self.apply_heuristic(false);
        }
        ui.checkbox(&mut self.s.overwrite, self.i18n.t(K::OverwriteShort))
            .on_hover_text(self.i18n.t(K::Overwrite));
    }

    fn file_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(200.0);
        let has_doc = !self.docs.is_empty();
        if ui
            .add(egui::Button::new(self.i18n.t(K::Open)).shortcut_text("Ctrl+O"))
            .clicked()
        {
            self.open_dialog();
        }
        match recent_menu(ui, &self.i18n, K::RecentFiles, &self.s.recent_files) {
            Some(RecentPick::Clear) => self.s.recent_files.clear(),
            Some(RecentPick::Open(p)) if p.exists() => self.open_paths(vec![p]),
            Some(RecentPick::Open(p)) => {
                self.log(format!("{}: not found", p.display()));
                self.s.recent_files.retain(|x| std::path::Path::new(x) != p);
            }
            None => {}
        }
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::Save)).shortcut_text("Ctrl+S"))
            .clicked()
        {
            self.save_current(false);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::SaveAs)))
            .clicked()
        {
            self.save_current(true);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::SaveAll)))
            .clicked()
        {
            self.save_all();
        }
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::CloseAll)))
            .clicked()
        {
            self.close_all();
        }
        ui.checkbox(&mut self.s.restore_tabs, self.i18n.t(K::RestoreTabs));
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::ExportSst)))
            .clicked()
        {
            self.export_dictionary(self.cur, false);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::ExportXml)))
            .clicked()
        {
            self.export_dictionary(self.cur, true);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::ExportAllSst)))
            .clicked()
        {
            self.export_all(false);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new(self.i18n.t(K::ExportAllXml)))
            .clicked()
        {
            self.export_all(true);
        }
    }

    /// The mode of the current file (and of files opened next).
    fn mode_combo(&mut self, ui: &mut egui::Ui) {
        let cur = self.game();
        let mut g = cur;
        egui::ComboBox::from_id_salt("mode")
            .selected_text(g.label())
            .width(120.0)
            .show_ui(ui, |ui| {
                for x in xbolt_core::Game::ALL {
                    ui.selectable_value(&mut g, x, x.label());
                }
            })
            .response
            .on_hover_text(self.i18n.t(K::ModeHover));
        if g != cur {
            if self.docs.is_empty() {
                self.s.game = g;
                self.ensure_dict(g);
            } else {
                self.set_doc_game(self.cur, g);
            }
        }
    }

    fn dictionary_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(260.0);
        let game = self.game();
        if ui.button(self.i18n.t(K::ImportDictDir)).clicked()
            && let Some(d) = rfd::FileDialog::new().pick_folder()
        {
            self.load_dictionary(game, DictSource::Dir(d), true);
        }
        if ui.button(self.i18n.t(K::ImportDictFiles)).clicked()
            && let Some(f) = rfd::FileDialog::new()
                .add_filter(crate::app::DICT_FILTER.0, crate::app::DICT_FILTER.1)
                .pick_files()
        {
            self.load_dictionary(game, DictSource::Files(f), true);
        }
        if ui
            .add_enabled(!self.vocab_building, egui::Button::new(self.i18n.t(K::BuildVocabulary)))
            .on_hover_text(self.i18n.t(K::BuildVocabularyHover))
            .clicked()
        {
            self.build_vocabulary(game);
        }
        if ui
            .add_enabled(!self.importing, egui::Button::new(self.i18n.t(K::ImportXTranslator)))
            .on_hover_text(self.i18n.t(K::ImportXTranslatorHover))
            .clicked()
        {
            self.import_xtranslator_dialog();
        }
        ui.checkbox(&mut self.s.only_matching_dicts, self.i18n.t(K::OnlyMatchingLanguages));
        ui.separator();
        if ui
            .button(format!(
                "{} ({})",
                self.i18n.t(K::ApplyDictionary),
                self.i18n.t(K::AllDocuments)
            ))
            .clicked()
        {
            self.apply_dictionary(true);
        }
        let idle = self.heuristic.is_none();
        if ui
            .add_enabled(
                idle,
                egui::Button::new(format!(
                    "{} ({})",
                    self.i18n.t(K::ApplyHeuristic),
                    self.i18n.t(K::AllDocuments)
                )),
            )
            .clicked()
        {
            self.apply_heuristic(true);
        }
        ui.checkbox(&mut self.s.overwrite, self.i18n.t(K::Overwrite));
        ui.separator();
        if ui.button(self.i18n.t(K::Clear)).clicked() {
            self.clear_dictionary();
        }
    }
}

/// What was picked in a recent list's submenu.
pub(super) enum RecentPick {
    Open(std::path::PathBuf),
    Clear,
}

/// A submenu of the recent paths `list`, titled `title`; off when empty.
pub(super) fn recent_menu(
    ui: &mut egui::Ui,
    i18n: &crate::i18n::I18n,
    title: K,
    list: &[String],
) -> Option<RecentPick> {
    let mut pick = None;
    ui.add_enabled_ui(!list.is_empty(), |ui| {
        ui.menu_button(i18n.t(title).to_owned(), |ui| {
            ui.set_min_width(320.0);
            for (i, f) in list.iter().enumerate() {
                let path = std::path::Path::new(f);
                let label = format!("{}  {}", i + 1, crate::app::short_path(path));
                if ui.button(label).on_hover_text(f).clicked() {
                    pick = Some(RecentPick::Open(path.to_path_buf()));
                }
            }
            ui.separator();
            if ui.button(i18n.t(K::Clear)).clicked() {
                pick = Some(RecentPick::Clear);
            }
        });
    });
    pick
}
