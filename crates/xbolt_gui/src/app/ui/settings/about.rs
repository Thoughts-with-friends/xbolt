//! About tab: version, links, credits.

use egui::RichText;

use crate::{app::App, glass::widgets, i18n::K};

const REPO: &str = env!("CARGO_PKG_REPOSITORY");

impl App {
    pub(super) fn about_tab(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.i18n;
        let p = crate::glass::Palette::get(ui.ctx());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if let Some(icon) = icon(ui.ctx()) {
                ui.add(egui::Image::new(&icon).fit_to_exact_size(egui::vec2(64.0, 64.0)));
            }
            ui.vertical(|ui| {
                ui.label(RichText::new("xbolt").size(22.0).strong());
                ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).color(p.text2));
                ui.label(i18n.t(K::AboutDescription));
            });
        });
        widgets::section_separator(ui);

        egui::Grid::new("about_links")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                ui.label(i18n.t(K::Repository));
                ui.hyperlink_to(REPO.trim_start_matches("https://"), REPO);
                ui.end_row();
                ui.label(i18n.t(K::ReportIssue));
                ui.hyperlink_to("Issues", format!("{REPO}/issues"));
                ui.end_row();
                ui.label(i18n.t(K::Releases));
                ui.hyperlink_to("Releases", format!("{REPO}/releases"));
                ui.end_row();
                ui.label(i18n.t(K::LicenseLabel));
                ui.hyperlink_to(env!("CARGO_PKG_LICENSE"), format!("{REPO}/tree/main/LICENSES"));
                ui.end_row();
                ui.label(i18n.t(K::BuildInfo));
                ui.label(build_info());
                ui.end_row();
            });
        widgets::section_separator(ui);

        widgets::section_title(ui, i18n.t(K::Credits));
        #[cfg(feature = "plamo")]
        ui.horizontal_wrapped(|ui| {
            ui.label(i18n.t(K::CreditPlamo));
            ui.hyperlink_to("NOTICE", format!("{REPO}/blob/main/crates/xbolt_plamo/NOTICE.md"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(i18n.t(K::CreditFormats));
            ui.hyperlink_to("NOTICE", format!("{REPO}/blob/main/crates/xbolt_core/NOTICE.md"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(widgets::muted(ui, "Built with"));
            ui.hyperlink_to("egui", "https://github.com/emilk/egui");
            ui.hyperlink_to("llama.cpp", "https://github.com/ggml-org/llama.cpp");
        });
    }
}

/// `windows x86_64 · plamo`: the platform and the optional features built in.
fn build_info() -> String {
    let mut parts = vec![format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)];
    for (on, name) in [
        (cfg!(feature = "plamo"), "plamo"),
        (cfg!(feature = "plamo-vulkan"), "vulkan"),
        (cfg!(feature = "plamo-cuda"), "cuda"),
        (cfg!(debug_assertions), "debug"),
    ] {
        if on {
            parts.push(name.to_owned());
        }
    }
    parts.join(" · ")
}

/// The app icon as a texture, loaded once.
fn icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("xbolt_about_icon");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let img = image::load_from_memory(include_bytes!("../../../../../../assets/icon-256.png"))
        .ok()?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let t = ctx.load_texture(
        "xbolt_icon",
        egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}
