//! The local model window: PLaMo 3 Translate GGUF files from Hugging Face,
//! and loading one in xbolt (llama.cpp).

use egui::RichText;

use crate::{
    app::{
        App,
        actions::{human_size, is_downloaded, local_models},
    },
    glass::{Button, Palette, widgets},
    i18n::K,
};

/// The hover text of a model file: PFN's published quality.
fn quality_hover(f: &xbolt_plamo::catalog::ModelFile) -> String {
    let mut s = format!("{}/{}", f.repo, f.path);
    if let Some(q) = f.quality() {
        s += &format!(
            "\n\nPFN benchmarks (higher is better):\n  PFTB en↔ja  {:.4}\n  SaaS en→ja  {:.4}\n  WMT24++ en→ja  {:.4}\n  FLORES+ ja↔14  {:.2}\n  FLORES+ en↔14  {:.2}",
            q.pftb, q.saas, q.wmt24pp, q.flores_ja, q.flores_en
        );
        if let Some(r) = f.reference_quality().filter(|r| *r != q) {
            s += &format!("\nUnquantized: PFTB {:.4}, WMT24++ {:.4}", r.pftb, r.wmt24pp);
        }
    }
    s
}

impl App {
    pub(super) fn local_model_window(&mut self) {
        if !self.show_local {
            return;
        }
        let mut open = true;
        let ctx = self.ctx.clone();
        egui::Window::new(self.t(K::LocalModel).to_owned())
            .open(&mut open)
            .default_size([620.0, 560.0])
            .collapsible(false)
            .show(&ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.local_model_ui(ui));
            });
        self.show_local = open;
    }

    fn local_model_ui(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        let mut list = false;
        let mut download = None;
        if !self.local.listed && !self.local.listing {
            list = true;
        }
        ui.horizontal(|ui| {
            widgets::section_title(ui, "PLaMo 3 Translate (Hugging Face)");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                list |= ui
                    .add_enabled(!self.local.listing, Button::new(self.i18n.t(K::Reload)).small())
                    .clicked();
                if self.local.listing {
                    ui.spinner();
                }
            });
        });
        let downloading = self.local.download.as_ref().map(|d| d.file.clone());
        for f in &self.local.files {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(f.label()).strong())
                        .on_hover_text(quality_hover(f));
                    widgets::badge(ui, &human_size(f.size), p.text2);
                    if f.is_recommended() {
                        widgets::badge(ui, self.i18n.t(K::Recommended), p.accent);
                    }
                    if !f.repo.starts_with("pfnet/") {
                        widgets::badge(ui, &f.repo, p.text3);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_downloaded(f) {
                            widgets::badge(ui, self.i18n.t(K::DownloadedMark), p.ok);
                        } else if ui
                            .add_enabled(
                                downloading.is_none(),
                                Button::new(self.i18n.t(K::Download)).small().primary(),
                            )
                            .clicked()
                        {
                            download = Some(f.clone());
                        }
                    });
                });
                if downloading.as_deref() == Some(&f.path)
                    && let Some(d) = &self.local.download
                {
                    ui.horizontal(|ui| {
                        #[expect(clippy::cast_precision_loss, reason = "progress display")]
                        let frac = if d.total == 0 {
                            0.0
                        } else {
                            d.done as f32 / d.total as f32
                        };
                        widgets::progress(ui, frac, ui.available_width() - 200.0);
                        ui.label(
                            RichText::new(format!("{} / {}", human_size(d.done), human_size(d.total)))
                                .size(11.5)
                                .color(p.text2),
                        );
                        if ui
                            .add(Button::new(self.i18n.t(K::Cancel)).small().danger().ghost())
                            .clicked()
                        {
                            self.cancel_download();
                        }
                    });
                }
            });
            ui.add_space(4.0);
        }
        ui.collapsing(self.i18n.t(K::MoreOptions).to_owned(), |ui| {
            egui::Grid::new("hf")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(self.i18n.t(K::OtherRepository));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.s.local.repo)
                            .desired_width(280.0)
                            .hint_text("owner/plamo-3-translate-…-GGUF"),
                    );
                    ui.end_row();
                    ui.label(self.i18n.t(K::HfToken));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.s.local.hf_token)
                            .password(true)
                            .desired_width(280.0)
                            .hint_text("hf_…"),
                    );
                    ui.end_row();
                });
        });
        if list {
            self.list_hf_files();
        }
        if let Some(f) = download {
            self.download_model(&f);
        }
        ui.label(widgets::muted(ui, self.i18n.t(K::PlamoLicense)));
        widgets::section_separator(ui);

        widgets::section_title(ui, self.i18n.t(K::Downloaded));
        let models = local_models(&self.s.local.model_dirs);
        if models.is_empty() {
            ui.label(widgets::muted(ui, crate::paths::models_dir().display().to_string()));
        }
        let mut select = None;
        let mut delete = None;
        let ours = crate::paths::models_dir();
        for m in models {
            let s = m.display().to_string();
            let name = crate::app::short_path(&m);
            let dir = m.parent().map(|d| d.display().to_string()).unwrap_or_default();
            let size = std::fs::metadata(&m).map(|x| human_size(x.len())).unwrap_or_default();
            // Only xbolt's own downloads can be deleted, not other apps' models.
            let own = m.starts_with(&ours);
            ui.horizontal(|ui| {
                if own {
                    if self.local.confirm_delete.as_ref() == Some(&m) {
                        if ui
                            .add(Button::new(self.i18n.t(K::Delete)).small().danger())
                            .on_hover_text(self.i18n.t(K::DeleteModelConfirm))
                            .clicked()
                        {
                            delete = Some(m.clone());
                        }
                        if ui.add(Button::new(self.i18n.t(K::Cancel)).small().ghost()).clicked() {
                            self.local.confirm_delete = None;
                        }
                    } else if ui
                        .add(Button::new("🗑").small().ghost())
                        .on_hover_text(self.i18n.t(K::DeleteModel))
                        .clicked()
                    {
                        self.local.confirm_delete = Some(m.clone());
                    }
                }
                if widgets::nav_item(ui, self.s.local.model == s, &name, &dir, Some(&size))
                    .on_hover_text(&s)
                    .clicked()
                {
                    select = Some(m);
                }
            });
        }
        if let Some(m) = delete {
            self.delete_model(&m);
        }

        // Folders of other apps' models (plamo-translate-desktop's is found
        // by itself), and a path typed or picked.
        ui.add_space(4.0);
        ui.label(widgets::muted(ui, self.i18n.t(K::ModelFolders)))
            .on_hover_text(self.i18n.t(K::ModelFoldersHover));
        if let Some(d) = crate::app::actions::plamo_desktop_dir() {
            ui.label(widgets::muted(ui, format!("  ✓ {}", d.display())));
        }
        let mut remove = None;
        for (i, d) in self.s.local.model_dirs.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(widgets::muted(ui, format!("  {d}")));
                if ui.add(Button::new("✕").small().ghost()).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.s.local.model_dirs.remove(i);
        }
        ui.horizontal(|ui| {
            if ui
                .add(Button::new(format!("+ {}", self.i18n.t(K::Folder))).small().ghost())
                .clicked()
                && let Some(d) = rfd::FileDialog::new().pick_folder()
            {
                let d = d.display().to_string();
                if !self.s.local.model_dirs.contains(&d) {
                    self.s.local.model_dirs.push(d);
                }
            }
            if ui
                .add(Button::new(self.i18n.t(K::PickModelFile)).small().ghost())
                .clicked()
            {
                select = rfd::FileDialog::new().add_filter("GGUF", &["gguf"]).pick_file();
            }
        });
        ui.horizontal(|ui| {
            let path = &mut self.s.local.model;
            ui.add(
                egui::TextEdit::singleline(path)
                    .desired_width(360.0)
                    .hint_text(self.i18n.t(K::ModelPathHint)),
            );
            let file = std::path::PathBuf::from(path.trim());
            if ui
                .add_enabled(file.is_file(), Button::new(self.i18n.t(K::Load)).small())
                .clicked()
            {
                select = Some(file);
            }
        });
        if let Some(m) = select {
            self.select_model(&m);
        }
        widgets::section_separator(ui);

        widgets::section_title(ui, self.i18n.t(K::Model));
        self.in_process_ui(ui, p);
    }

    fn in_process_ui(&mut self, ui: &mut egui::Ui, p: Palette) {
        use xbolt_plamo::engine::EngineState;

        use crate::glass::Switch;
        let l = &mut self.s.local;
        egui::Grid::new("engine")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(self.i18n.t(K::Model));
                ui.label(widgets::muted(
                    ui,
                    if l.model.is_empty() { "—" } else { l.model.as_str() },
                ));
                ui.end_row();
                ui.label(self.i18n.t(K::ContextSize));
                ui.add(egui::DragValue::new(&mut l.ctx_size).range(512..=131_072).speed(64));
                ui.end_row();
                ui.label(self.i18n.t(K::GpuLayers));
                ui.add_enabled(
                    cfg!(any(feature = "plamo-vulkan", feature = "plamo-cuda")),
                    egui::DragValue::new(&mut l.gpu_layers).range(0..=999),
                )
                .on_disabled_hover_text(self.i18n.t(K::CpuBuild));
                ui.end_row();
                ui.label("");
                ui.add(Switch::new(&mut l.autoload, self.i18n.t(K::LoadOnStart)));
                ui.end_row();
            });
        ui.add_space(6.0);
        let engine = xbolt_plamo::engine::current();
        let state = engine
            .as_ref()
            .map_or(EngineState::Unloaded, xbolt_plamo::engine::Engine::state);
        let loaded_path = engine.as_ref().map(|e| e.path().display().to_string());
        let (mut load, mut unload) = (false, false);
        ui.horizontal(|ui| {
            let (color, text) = match &state {
                EngineState::Loading(f) => (p.warn, format!("{} {:.0}%", self.i18n.t(K::Loading), f * 100.0)),
                EngineState::Ready => (
                    p.ok,
                    format!(
                        "{} · {}",
                        self.i18n.t(K::Ready),
                        engine
                            .as_ref()
                            .map(|e| crate::app::short_path(e.path()))
                            .unwrap_or_default()
                    ),
                ),
                EngineState::Failed(e) => (p.danger, e.clone()),
                EngineState::Unloaded => (p.text3, self.i18n.t(K::NotLoaded).to_owned()),
            };
            widgets::dot(ui, color, matches!(state, EngineState::Ready));
            ui.label(widgets::muted(ui, text));
        });
        if let EngineState::Loading(f) = state {
            widgets::progress(ui, f, ui.available_width());
        }
        ui.horizontal(|ui| {
            let selected_loaded = loaded_path.as_deref() == Some(self.s.local.model.as_str())
                && matches!(state, EngineState::Ready | EngineState::Loading(_));
            load = ui
                .add_enabled(
                    !self.s.local.model.is_empty() && !selected_loaded,
                    Button::new(self.i18n.t(K::Load)),
                )
                .clicked();
            unload = ui
                .add_enabled(
                    engine.is_some() && state != EngineState::Unloaded,
                    Button::new(self.i18n.t(K::Unload)).danger(),
                )
                .clicked();
            if ui.add(Button::new(self.i18n.t(K::UsePlamo)).primary()).clicked() {
                self.use_plamo();
            }
        });
        if load {
            self.load_model();
        }
        if unload {
            self.unload_model();
        }
    }
}
