//! Services tab: translation services, their models and limits.

use xbolt_translate::{DEFAULT_SYSTEM_PROMPT, ProviderConfig, ProviderKind};

use super::GRID_SPACING;
use crate::{
    app::App,
    glass::{Button, Switch, widgets},
    i18n::K,
};

impl App {
    pub(super) fn providers_tab(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        let mut list_models = None;
        widgets::section_title(ui, i18n.t(K::Providers));
        ui.horizontal(|ui| {
            let names: Vec<String> = self.s.providers.iter().map(|p| p.name.clone()).collect();
            let mut a = self.s.active_provider.min(names.len().saturating_sub(1));
            egui::ComboBox::from_id_salt("prov_edit")
                .selected_text(names.get(a).cloned().unwrap_or_default())
                .width(220.0)
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut a, i, n);
                    }
                });
            self.s.active_provider = a;
            let add = ui.add(Button::new(format!("+ {}", i18n.t(K::Preset))).small());
            egui::Popup::menu(&add).gap(4.0).show(|ui| {
                for p in ProviderConfig::presets() {
                    if ui.button(&p.name).clicked() {
                        self.s.providers.push(p);
                        self.s.active_provider = self.s.providers.len() - 1;
                    }
                }
            });
            if self.s.providers.len() > 1 && ui.add(Button::new(i18n.t(K::Delete)).small().danger()).clicked() {
                self.s.providers.remove(self.s.active_provider);
                self.s.active_provider = self.s.active_provider.saturating_sub(1);
            }
        });
        widgets::section_separator(ui);

        let idx = self.s.active_provider;
        let models = self.models.get(&idx).cloned().unwrap_or_default();
        let Some(p) = self.s.providers.get_mut(idx) else { return };
        egui::Grid::new("prov")
            .num_columns(2)
            .spacing(GRID_SPACING)
            .show(ui, |ui| {
                ui.label(i18n.t(K::Name));
                ui.text_edit_singleline(&mut p.name);
                ui.end_row();

                ui.label(i18n.t(K::Kind));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("kind")
                        .selected_text(format!("{:?}", p.kind))
                        .show_ui(ui, |ui| {
                            for k in ProviderKind::ALL.into_iter().filter(|k| k.available()) {
                                ui.selectable_value(&mut p.kind, k, format!("{k:?}"));
                            }
                        });
                    // The model of the in-process service is set up there.
                    #[cfg(feature = "plamo")]
                    if p.kind == ProviderKind::PlamoInProcess
                        && ui
                            .add(Button::new(format!("{}…", i18n.t(K::LocalModel))).small())
                            .clicked()
                    {
                        self.show_local = true;
                    }
                });
                ui.end_row();

                if !matches!(p.kind, ProviderKind::GoogleFree | ProviderKind::PlamoInProcess) {
                    ui.label(i18n.t(K::BaseUrl));
                    ui.add(egui::TextEdit::singleline(&mut p.base_url).desired_width(320.0));
                    ui.end_row();
                    ui.label(i18n.t(K::ApiKey));
                    ui.add(
                        egui::TextEdit::singleline(&mut p.api_key)
                            .password(true)
                            .desired_width(320.0)
                            .hint_text(i18n.t(K::ApiKeyHint)),
                    );
                    ui.end_row();
                }
                if p.kind.is_llm() {
                    ui.label(i18n.t(K::Model));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut p.model).desired_width(220.0));
                        if !models.is_empty() {
                            egui::ComboBox::from_id_salt("models")
                                .selected_text("▾")
                                .width(40.0)
                                .show_ui(ui, |ui| {
                                    for m in &models {
                                        ui.selectable_value(&mut p.model, m.clone(), m);
                                    }
                                });
                        }
                        if ui.add(Button::new(i18n.t(K::ListModels)).small()).clicked() {
                            list_models = Some(idx);
                        }
                    });
                    ui.end_row();
                    ui.label(i18n.t(K::MaxTokens));
                    ui.add(egui::DragValue::new(&mut p.max_tokens).range(256..=128_000));
                    ui.end_row();
                }
                match p.kind {
                    ProviderKind::Anthropic => {
                        ui.label(i18n.t(K::Effort));
                        egui::ComboBox::from_id_salt("effort")
                            .selected_text(if p.effort.is_empty() { "default" } else { &p.effort })
                            .show_ui(ui, |ui| {
                                for e in ["", "low", "medium", "high", "xhigh", "max"] {
                                    ui.selectable_value(
                                        &mut p.effort,
                                        e.to_owned(),
                                        if e.is_empty() { "default" } else { e },
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label("Fallbacks");
                        ui.add(Switch::new(&mut p.anthropic_fallbacks, "fallbacks: \"default\""));
                        ui.end_row();
                    }
                    ProviderKind::OpenAiCompatible => {
                        ui.label(i18n.t(K::JsonMode));
                        ui.add(Switch::new(&mut p.json_mode, ""));
                        ui.end_row();
                        ui.label(i18n.t(K::Temperature));
                        ui.horizontal(|ui| {
                            let mut on = p.temperature.is_some();
                            ui.add(Switch::new(&mut on, ""));
                            let mut t = p.temperature.unwrap_or(0.2);
                            ui.add_enabled(on, egui::Slider::new(&mut t, 0.0..=2.0));
                            p.temperature = on.then_some(t);
                        });
                        ui.end_row();
                    }
                    _ => {}
                }
                ui.label(i18n.t(K::Concurrency));
                ui.add(egui::DragValue::new(&mut p.concurrency).range(1..=64));
                ui.end_row();
                ui.label(i18n.t(K::MaxItems));
                ui.add(egui::DragValue::new(&mut p.max_items).range(1..=500));
                ui.end_row();
                ui.label(i18n.t(K::MaxChars));
                ui.add(egui::DragValue::new(&mut p.max_chars).range(100..=200_000));
                ui.end_row();
                ui.label(i18n.t(K::MinInterval));
                ui.add(egui::DragValue::new(&mut p.min_interval_ms).range(0..=60_000));
                ui.end_row();
                ui.label(i18n.t(K::Timeout));
                ui.add(egui::DragValue::new(&mut p.timeout_secs).range(5..=3600));
                ui.end_row();
            });
        if p.kind.is_llm() {
            widgets::section_separator(ui);
            ui.horizontal(|ui| {
                widgets::section_title(ui, i18n.t(K::Prompt));
                if ui.add(Button::new(i18n.t(K::ResetPrompt)).small()).clicked() {
                    p.system_prompt = DEFAULT_SYSTEM_PROMPT.to_owned();
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut p.system_prompt)
                    .desired_width(f32::INFINITY)
                    .desired_rows(10)
                    .code_editor(),
            );
        }
        if let Some(i) = list_models {
            self.list_models(i);
        }
    }
}
