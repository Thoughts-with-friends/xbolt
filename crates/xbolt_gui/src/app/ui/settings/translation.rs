//! Translation tab: how dictionaries are applied, the glossary sent to
//! services, and what a save keeps. Shared by all games.

use crate::{
    app::App,
    glass::{Button, Switch, widgets},
    i18n::K,
};

impl App {
    pub(super) fn translation_tab(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        widgets::section_title(ui, i18n.t(K::DictionaryUse));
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

        widgets::section_title(ui, i18n.t(K::GlossaryTitle));
        ui.horizontal(|ui| {
            ui.add(Switch::new(&mut self.s.use_glossary, i18n.t(K::Glossary)));
            ui.add_enabled(
                self.s.use_glossary,
                egui::DragValue::new(&mut self.s.glossary_terms).range(1..=200),
            );
        });
        widgets::section_separator(ui);

        widgets::section_title(ui, i18n.t(K::BackupTitle));
        backup_ui(ui, &mut self.s.backup, i18n);
        ui.add(Switch::new(
            &mut self.s.mcm_overwrite_source,
            i18n.t(K::McmOverwriteSource),
        ))
        .on_hover_text(i18n.t(K::McmOverwriteSourceHover));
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
