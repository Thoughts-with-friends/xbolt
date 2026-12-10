//! Games tab: per game (mode) its languages, folders, vocabulary and
//! dictionaries; then the dictionary options and the glossary, shared by all.

use xbolt_core::Game;

use super::GRID_SPACING;
use crate::{
    app::App,
    glass::{Button, Switch, widgets},
    i18n::K,
    settings::{dictionaries_dir, game_dir},
};

fn lang_combo(ui: &mut egui::Ui, id: &str, value: &mut String) -> bool {
    let before = value.clone();
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.as_str())
        .show_ui(ui, |ui| {
            for l in xbolt_core::LANGUAGES {
                ui.selectable_value(value, (*l).to_owned(), *l);
            }
        });
    *value != before
}

/// `[ text edit ][Browse][✕]` for a folder.
fn folder_row(ui: &mut egui::Ui, value: &mut String, browse: &str, hint: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(value).desired_width(300.0).hint_text(hint));
        if ui.add(Button::new(browse).small()).clicked()
            && let Some(p) = rfd::FileDialog::new().pick_folder()
        {
            *value = p.display().to_string();
        }
        if ui.add(Button::new("✕").small().ghost()).clicked() {
            value.clear();
        }
    });
}

impl App {
    pub(super) fn games_tab(&mut self, ui: &mut egui::Ui) {
        let mut reload = false;
        let mut build = false;
        let mut pair = false;
        let mut import = false;
        let mut add_dir = false;
        let mut add_files = false;

        ui.horizontal(|ui| {
            widgets::section_title(ui, self.i18n.t(K::Game));
            let mut g = self.settings_game;
            egui::ComboBox::from_id_salt("settings_game")
                .selected_text(g.label())
                .width(150.0)
                .show_ui(ui, |ui| {
                    for x in Game::ALL {
                        ui.selectable_value(&mut g, x, x.label());
                    }
                });
            self.settings_game = g;
            if ui
                .add(Button::new(self.i18n.t(K::OpenFolder)).small().ghost())
                .on_hover_text(game_dir(g).display().to_string())
                .clicked()
                && let Err(e) = std::fs::create_dir_all(game_dir(g))
                    .map_err(|e| e.to_string())
                    .and_then(|()| crate::reveal::open_dir(&game_dir(g)))
            {
                self.log(e.to_string());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.importing {
                    K::Importing
                } else {
                    K::ImportXTranslator
                };
                import = ui
                    .add_enabled(!self.importing, Button::new(self.i18n.t(label)).small())
                    .on_hover_text(self.i18n.t(K::ImportXTranslatorHover))
                    .clicked();
            });
        });
        let game = self.settings_game;
        let i18n = &self.i18n;
        let building = self.vocab_building;
        let gs = self.s.game_mut(game);
        egui::Grid::new("game")
            .num_columns(2)
            .spacing(GRID_SPACING)
            .show(ui, |ui| {
                ui.label(i18n.t(K::SourceLanguage));
                reload |= lang_combo(ui, "src_lang", &mut gs.source_lang);
                ui.end_row();
                ui.label(i18n.t(K::DestLanguage));
                reload |= lang_combo(ui, "dst_lang", &mut gs.dest_lang);
                ui.end_row();
                ui.label(i18n.t(K::DataFolder));
                folder_row(ui, &mut gs.data_dir, i18n.t(K::Browse), "…/Skyrim Special Edition/Data");
                ui.end_row();
                ui.label(i18n.t(K::StringsFolder));
                folder_row(ui, &mut gs.strings_dir, i18n.t(K::Browse), i18n.t(K::StringsFolderHint));
                ui.end_row();
            });
        widgets::section_separator(ui);

        ui.horizontal(|ui| {
            widgets::section_title(ui, i18n.t(K::Vocabulary));
            if ui
                .add(Button::new(i18n.t(K::DefaultVocabulary)).small().ghost())
                .clicked()
            {
                gs.vocabulary = game.default_vocabulary().iter().map(|s| (*s).to_owned()).collect();
            }
            let label = if building { K::Building } else { K::BuildVocabulary };
            build = ui
                .add_enabled(!building, Button::new(i18n.t(label)).small().primary())
                .on_hover_text(i18n.t(K::BuildVocabularyHover))
                .clicked();
            pair = ui
                .add_enabled(!building, Button::new(i18n.t(K::PairPlugins)).small())
                .on_hover_text(i18n.t(K::PairPluginsHover))
                .clicked();
        });
        let mut text = gs.vocabulary.join("\n");
        let r = ui.add(
            egui::TextEdit::multiline(&mut text)
                .desired_width(f32::INFINITY)
                .desired_rows(5)
                .code_editor()
                .hint_text("Skyrim\nDawnguard"),
        );
        if r.on_hover_text(i18n.t(K::VocabularyHover)).changed() {
            // Empty lines stay while editing; building skips them.
            gs.vocabulary = text.split('\n').map(|l| l.trim_end_matches('\r').to_owned()).collect();
        }
        widgets::section_separator(ui);

        replacements_ui(ui, &mut gs.replacements, i18n);
        widgets::section_separator(ui);

        widgets::section_title(ui, i18n.t(K::Dictionaries));
        egui::Grid::new("game_dicts")
            .num_columns(2)
            .spacing(GRID_SPACING)
            .show(ui, |ui| {
                ui.label(i18n.t(K::OwnDictionaries));
                ui.label(widgets::muted(ui, dictionaries_dir(game).display().to_string()));
                ui.end_row();
                ui.label(i18n.t(K::ExtraDictFolders));
                ui.vertical(|ui| {
                    let mut remove = None;
                    for (i, d) in gs.dict_dirs.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.add(Button::new("✕").small().ghost()).clicked() {
                                remove = Some(i);
                            }
                            ui.label(d);
                        });
                    }
                    if let Some(i) = remove {
                        gs.dict_dirs.remove(i);
                        reload = true;
                    }
                    add_dir = ui
                        .add(Button::new(format!("+ {}", i18n.t(K::Folder))).small())
                        .clicked();
                });
                ui.end_row();
                ui.label(i18n.t(K::ExtraDictFiles));
                ui.vertical(|ui| {
                    let mut remove = None;
                    for (i, f) in gs.dict_files.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.add(Button::new("✕").small().ghost()).clicked() {
                                remove = Some(i);
                            }
                            ui.label(f);
                        });
                    }
                    if let Some(i) = remove {
                        gs.dict_files.remove(i);
                        reload = true;
                    }
                    add_files = ui.add(Button::new(format!("+ {}", i18n.t(K::Files))).small()).clicked();
                });
                ui.end_row();
            });

        ui.add(Switch::new(
            &mut self.s.only_matching_dicts,
            i18n.t(K::OnlyMatchingLanguages),
        ));
        ui.add(Switch::new(&mut self.s.auto_apply_dict, i18n.t(K::AutoApplyDict)))
            .on_hover_text(i18n.t(K::AutoApplyDictHover));
        ui.add(Switch::new(&mut self.s.overwrite, i18n.t(K::Overwrite)));
        ui.horizontal(|ui| {
            ui.label(i18n.t(K::HeuristicMin));
            ui.add(
                egui::Slider::new(&mut self.s.heuristic_min, 50..=100)
                    .suffix("%")
                    .clamping(egui::SliderClamping::Always),
            )
            .on_hover_text(i18n.t(K::HeuristicMinHover));
        });
        widgets::section_separator(ui);

        widgets::section_title(ui, i18n.t(K::BackupTitle));
        backup_ui(ui, &mut self.s.backup, i18n);
        ui.add(Switch::new(
            &mut self.s.mcm_overwrite_source,
            i18n.t(K::McmOverwriteSource),
        ))
        .on_hover_text(i18n.t(K::McmOverwriteSourceHover));
        widgets::section_separator(ui);

        let mut open_errors = Vec::new();
        let move_data = data_folder_ui(ui, i18n, &mut open_errors);
        widgets::section_separator(ui);

        widgets::section_title(ui, i18n.t(K::GlossaryTitle));
        ui.horizontal(|ui| {
            ui.add(Switch::new(&mut self.s.use_glossary, i18n.t(K::Glossary)));
            ui.add_enabled(
                self.s.use_glossary,
                egui::DragValue::new(&mut self.s.glossary_terms).range(1..=200),
            );
        });

        if add_dir && let Some(d) = rfd::FileDialog::new().pick_folder() {
            self.load_dictionary(game, crate::app::DictSource::Dir(d), true);
        }
        if add_files
            && let Some(f) = rfd::FileDialog::new()
                .add_filter(crate::app::DICT_FILTER.0, crate::app::DICT_FILTER.1)
                .pick_files()
        {
            self.load_dictionary(game, crate::app::DictSource::Files(f), true);
        }
        if reload && self.loaded_games.contains(&game) {
            self.reload_dict(game);
        }
        if build {
            self.build_vocabulary(game);
        }
        if pair {
            self.pair_plugins_dialog(game);
        }
        if import {
            self.import_xtranslator_dialog();
        }
        for e in open_errors {
            self.log(e);
        }
        if let Some(to) = move_data {
            self.move_data_folder(to);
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
fn data_folder_ui(
    ui: &mut egui::Ui,
    i18n: &crate::i18n::I18n,
    errors: &mut Vec<String>,
) -> Option<crate::paths::Mode> {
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

/// Text replacements in translations taken from dictionaries.
fn replacements_ui(ui: &mut egui::Ui, rules: &mut Vec<(String, String)>, i18n: &crate::i18n::I18n) {
    ui.horizontal(|ui| {
        widgets::section_title(ui, i18n.t(K::Replacements));
        ui.label(widgets::muted(ui, "ⓘ"))
            .on_hover_text(i18n.t(K::ReplacementsHover));
        if ui.add(Button::new(i18n.t(K::AddReplacement)).small().ghost()).clicked() {
            rules.push((String::new(), String::new()));
        }
    });
    let mut remove = None;
    for (i, (from, to)) in rules.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(from).desired_width(120.0).code_editor());
            ui.label("→");
            // Spaces are invisible: the hover shows the text quoted.
            ui.add(egui::TextEdit::singleline(to).desired_width(120.0).code_editor())
                .on_hover_text(format!("{to:?}"));
            if ui.add(Button::new("✕").small().ghost()).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        rules.remove(i);
    }
}

/// The backup a save makes (xTranslator's "Backup esp/esm").
fn backup_ui(ui: &mut egui::Ui, backup: &mut xbolt_core::Backup, i18n: &crate::i18n::I18n) {
    use xbolt_core::Backup;
    let mut mode = match backup {
        Backup::Off => 0,
        Backup::Beside => 1,
        Backup::Folder { .. } => 2,
    };
    let labels = [i18n.t(K::BackupOff), i18n.t(K::BackupBeside), i18n.t(K::BackupFolder)];
    let r = widgets::segmented(ui, "backup_mode", &mut mode, &labels, false);
    let hover = match mode {
        1 => i18n.t(K::BackupBesideHover),
        2 => i18n.t(K::BackupFolderHover),
        _ => "",
    };
    if !hover.is_empty() {
        r.on_hover_text(hover);
    }
    match (mode, &*backup) {
        (0, Backup::Off) | (1, Backup::Beside) | (2, Backup::Folder { .. }) => {}
        (0, _) => *backup = Backup::Off,
        (1, _) => *backup = Backup::Beside,
        _ => {
            *backup = Backup::Folder {
                dir: std::path::PathBuf::new(),
                keep: 10,
            };
        }
    }
    if let Backup::Folder { dir, keep } = backup {
        ui.horizontal(|ui| {
            let shown = if dir.as_os_str().is_empty() {
                "—".to_owned()
            } else {
                dir.display().to_string()
            };
            ui.add(egui::Label::new(shown).truncate());
            if ui.add(Button::new(i18n.t(K::Browse)).small()).clicked()
                && let Some(d) = rfd::FileDialog::new().pick_folder()
            {
                *dir = d;
            }
        });
        ui.horizontal(|ui| {
            ui.label(i18n.t(K::BackupKeep));
            ui.add(egui::DragValue::new(keep).range(0..=1000))
                .on_hover_text(i18n.t(K::BackupKeepHover));
        });
    }
}
