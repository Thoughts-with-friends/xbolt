//! Themes: built-in presets or `egui::Visuals` JSON files, made translucent
//! by the panel opacity so a transparent window or a background image shows through.

use egui::{Color32, Visuals};

/// Built-in theme names.
pub(crate) const PRESETS: &[&str] = &["dark", "light", "sardonyx", "ocean"];

fn preset(name: &str) -> Visuals {
    match name {
        "light" => Visuals::light(),
        "sardonyx" => {
            let mut v = Visuals::dark();
            let accent = Color32::from_rgb(0xD9, 0x6C, 0x3B);
            v.selection.bg_fill = accent.linear_multiply(0.6);
            v.selection.stroke.color = accent;
            v.hyperlink_color = accent;
            v.panel_fill = Color32::from_rgb(0x16, 0x12, 0x12);
            v.window_fill = Color32::from_rgb(0x1C, 0x17, 0x16);
            v.extreme_bg_color = Color32::from_rgb(0x0E, 0x0B, 0x0B);
            v.faint_bg_color = Color32::from_rgb(0x22, 0x1C, 0x1A);
            v
        }
        "ocean" => {
            let mut v = Visuals::dark();
            let accent = Color32::from_rgb(0x4F, 0xA3, 0xD1);
            v.selection.bg_fill = accent.linear_multiply(0.5);
            v.selection.stroke.color = accent;
            v.hyperlink_color = accent;
            v.panel_fill = Color32::from_rgb(0x0E, 0x16, 0x20);
            v.window_fill = Color32::from_rgb(0x12, 0x1C, 0x28);
            v.extreme_bg_color = Color32::from_rgb(0x08, 0x0F, 0x16);
            v.faint_bg_color = Color32::from_rgb(0x16, 0x22, 0x30);
            v
        }
        _ => Visuals::dark(),
    }
}

/// The visuals of `theme` (a preset name or a JSON file), or an error message.
pub(crate) fn load(theme: &str) -> Result<Visuals, String> {
    if PRESETS.contains(&theme) || theme.is_empty() {
        return Ok(preset(theme));
    }
    let text = std::fs::read_to_string(theme).map_err(|e| format!("{theme}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{theme}: {e}"))
}

fn with_alpha(c: Color32, opacity: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=255"
    )]
    let a = (f32::from(a) * opacity.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Applies `visuals` with fills scaled by `opacity`.
pub(crate) fn apply(ctx: &egui::Context, mut visuals: Visuals, opacity: f32) {
    visuals.panel_fill = with_alpha(visuals.panel_fill, opacity);
    visuals.window_fill = with_alpha(visuals.window_fill, opacity.max(0.6));
    visuals.extreme_bg_color = with_alpha(visuals.extreme_bg_color, opacity);
    visuals.faint_bg_color = with_alpha(visuals.faint_bg_color, opacity);
    visuals.widgets.noninteractive.bg_fill = with_alpha(visuals.widgets.noninteractive.bg_fill, opacity);
    ctx.set_visuals(visuals);
}

/// The current visuals as JSON, to edit and import.
pub(crate) fn export(ctx: &egui::Context) -> String {
    serde_json::to_string_pretty(&ctx.global_style().visuals).unwrap_or_default()
}
