//! Games tab: per game (mode) its languages, folders, vocabulary and
//! dictionaries; then the dictionary options and the glossary, shared by all.

use xbolt_core::Game;

use super::GRID_SPACING;
use crate::{
    app::App,
    glass::{Button, Switch, widgets},
    i18n::K,
    settings::{bdd_dir, bdd_files, dictionaries_dir, game_dir},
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

/// Opens a folder in the file manager, creating it first.
fn open_folder(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(dir).spawn().map(drop)
}

impl App {
    pub(super) fn games_tab(&mut self, ui: &mut egui::Ui) {
        let mut reload = false;
        let mut build = false;
        let mut import = false;
        let mut add_dir = false;
        let mut add_files = false;
        let mut import_bdd = false;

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
                && let Err(e) = open_folder(&game_dir(g))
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
                    // The databases are ticked below.
                    let bdd = bdd_dir();
                    for (i, f) in gs.dict_files.iter().enumerate() {
                        if std::path::Path::new(f).starts_with(&bdd) {
                            continue;
                        }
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

        ui.horizontal(|ui| {
            ui.label(i18n.t(K::BddTitle));
            import_bdd = ui
                .add(Button::new(i18n.t(K::BddImport)).small())
                .on_hover_text(i18n.t(K::BddImportHover))
                .clicked();
        });
        let bdd = bdd_files();
        if bdd.is_empty() {
            ui.label(widgets::muted(ui, i18n.t(K::BddNone)));
        }
        for p in bdd {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if xbolt_core::dict::eet::game(&p) == Some(game) {
                let mut on = true;
                ui.add_enabled(
                    false,
                    egui::Checkbox::new(&mut on, format!("{name}  ({})", i18n.t(K::BddAuto))),
                );
                continue;
            }
            let path = p.to_string_lossy().into_owned();
            let mut on = gs.dict_files.contains(&path);
            if ui
                .checkbox(&mut on, name)
                .on_hover_text(i18n.t(K::BddUseHover))
                .changed()
            {
                if on {
                    gs.dict_files.push(path);
                } else {
                    gs.dict_files.retain(|f| *f != path);
                }
                reload = true;
            }
        }
        ui.add(Switch::new(
            &mut self.s.only_matching_dicts,
            i18n.t(K::OnlyMatchingLanguages),
        ));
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
                .add_filter("sst/xml/cache/eet", &["sst", "xml", "cache", "eet"])
                .pick_files()
        {
            self.load_dictionary(game, crate::app::DictSource::Files(f), true);
        }
        if import_bdd {
            self.import_bdd_dialog();
        }
        if reload && self.loaded_games.contains(&game) {
            self.reload_dict(game);
        }
        if build {
            self.build_vocabulary(game);
        }
        if import {
            self.import_xtranslator_dialog();
        }
    }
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
