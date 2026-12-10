//! Color tokens of the glass look (macOS-like translucent surfaces), and how
//! they become egui's [`egui::Style`].
//!
//! A theme is a JSON [`Palette`] with colors as `#RRGGBB` or `#RRGGBBAA`
//! (not premultiplied): the built-in presets, or files in
//! [`themes_dir`](crate::paths::themes_dir) (`<name>.json`) or anywhere else.

use egui::{Color32, CornerRadius, FontId, Margin, Shadow, Stroke, Style, TextStyle, Theme, Visuals, vec2};

/// `#RRGGBB(AA)` (de)serialization of colors.
mod hex {
    use egui::Color32;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(crate) fn to_string(c: Color32) -> String {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Color32> {
        let s = s.trim().trim_start_matches('#');
        let byte = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
        match s.len() {
            6 => Some(Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Color32::from_rgba_unmultiplied(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }

    pub(crate) fn serialize<S: Serializer>(c: &Color32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&to_string(*c))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Color32, D::Error> {
        let s = String::deserialize(d)?;
        parse(&s).ok_or_else(|| D::Error::custom(format!("not a #RRGGBB(AA) color: {s}")))
    }
}

macro_rules! palette {
    ($($name:ident: $doc:literal,)*) => {
        /// The colors of a theme.
        #[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        pub(crate) struct Palette {
            /// Dark text on light surfaces, or the reverse.
            pub dark: bool,
            $(#[doc = $doc] #[serde(with = "hex")] pub $name: Color32,)*
        }

        impl Palette {
            /// Every color with its name and description, for an editor.
            pub(crate) fn colors_mut(&mut self) -> Vec<(&'static str, &'static str, &mut Color32)> {
                vec![$((stringify!($name), $doc, &mut self.$name),)*]
            }
        }
    };
}

palette! {
    accent: "Selection, primary buttons, links.",
    danger: "Errors, destructive actions.",
    warn: "Warnings.",
    ok: "Success, switches.",
    text: "Primary text.",
    text2: "Secondary text.",
    text3: "Tertiary text: captions, placeholders.",
    line: "Hairlines between areas.",
    line_strong: "Borders of controls.",
    glass: "The window's frosted surface.",
    glass_strong: "Popups and menus.",
    sheet: "Dialogs (nearly opaque).",
    glass_border: "Edge of glass surfaces.",
    glass_hi: "Highlight along the top edge of glass.",
    shadow: "Shadow of floating surfaces.",
    fill: "Panels, cards.",
    fill2: "Inputs, hovered rows.",
    control: "Buttons and other controls.",
    sel: "Selected list rows.",
    wall1: "Wallpaper blob, top left.",
    wall2: "Wallpaper blob, top right.",
    wall3: "Wallpaper blob, bottom right.",
    wall4: "Wallpaper blob, bottom left.",
    wall_base: "Wallpaper base color.",
}

impl Default for Palette {
    fn default() -> Self {
        Self::dark()
    }
}

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0..=1 alpha")]
    let a = (a * 255.0 + 0.5) as u8;
    // Unmultiplied, like CSS `rgba()`.
    let f = a as u32;
    Color32::from_rgba_premultiplied(
        ((r as u32 * f + 127) / 255) as u8,
        ((g as u32 * f + 127) / 255) as u8,
        ((b as u32 * f + 127) / 255) as u8,
        a,
    )
}

/// Names of the built-in themes. `system` follows the OS light/dark mode.
pub(crate) const PRESETS: &[&str] = &["system", "light", "dark", "sardonyx", "ocean", "forest", "rose"];

impl Palette {
    /// macOS-like light glass.
    pub(crate) const fn light() -> Self {
        Self {
            dark: false,
            accent: Color32::from_rgb(0x0a, 0x84, 0xff),
            danger: Color32::from_rgb(0xff, 0x45, 0x3a),
            warn: Color32::from_rgb(0xd9, 0x7f, 0x00),
            ok: Color32::from_rgb(0x30, 0xd1, 0x58),
            text: Color32::from_rgb(0x1d, 0x1d, 0x1f),
            text2: rgba(29, 29, 31, 0.62),
            text3: rgba(29, 29, 31, 0.38),
            line: rgba(0, 0, 0, 0.08),
            line_strong: rgba(0, 0, 0, 0.14),
            glass: rgba(255, 255, 255, 0.52),
            glass_strong: rgba(246, 246, 250, 0.82),
            sheet: rgba(248, 248, 251, 0.94),
            glass_border: rgba(255, 255, 255, 0.65),
            glass_hi: rgba(255, 255, 255, 0.9),
            shadow: rgba(30, 40, 80, 0.30),
            fill: rgba(0, 0, 0, 0.05),
            fill2: rgba(0, 0, 0, 0.08),
            control: rgba(255, 255, 255, 0.75),
            sel: rgba(10, 132, 255, 0.9),
            wall1: Color32::from_rgb(0xa7, 0xc7, 0xff),
            wall2: Color32::from_rgb(0xf7, 0xb2, 0xd9),
            wall3: Color32::from_rgb(0xff, 0xd5, 0x9e),
            wall4: Color32::from_rgb(0xb6, 0xf0, 0xde),
            wall_base: Color32::from_rgb(0xe9, 0xec, 0xf5),
        }
    }

    /// macOS-like dark glass.
    pub(crate) const fn dark() -> Self {
        Self {
            dark: true,
            accent: Color32::from_rgb(0x0a, 0x84, 0xff),
            danger: Color32::from_rgb(0xff, 0x45, 0x3a),
            warn: Color32::from_rgb(0xff, 0x9f, 0x0a),
            ok: Color32::from_rgb(0x30, 0xd1, 0x58),
            text: Color32::from_rgb(0xf5, 0xf5, 0xf7),
            text2: rgba(245, 245, 247, 0.62),
            text3: rgba(245, 245, 247, 0.36),
            line: rgba(255, 255, 255, 0.08),
            line_strong: rgba(255, 255, 255, 0.14),
            glass: rgba(40, 40, 48, 0.5),
            glass_strong: rgba(28, 28, 34, 0.86),
            sheet: rgba(30, 30, 36, 0.94),
            glass_border: rgba(255, 255, 255, 0.12),
            glass_hi: rgba(255, 255, 255, 0.18),
            shadow: rgba(0, 0, 0, 0.55),
            fill: rgba(255, 255, 255, 0.06),
            fill2: rgba(255, 255, 255, 0.1),
            control: rgba(255, 255, 255, 0.1),
            sel: rgba(10, 132, 255, 0.9),
            wall1: Color32::from_rgb(0x1b, 0x3a, 0x8a),
            wall2: Color32::from_rgb(0x6b, 0x1f, 0x5c),
            wall3: Color32::from_rgb(0x8a, 0x4a, 0x12),
            wall4: Color32::from_rgb(0x0f, 0x5a, 0x4a),
            wall_base: Color32::from_rgb(0x0d, 0x0f, 0x1a),
        }
    }

    /// A built-in theme. `system` is resolved by the caller.
    pub(crate) fn preset(name: &str) -> Option<Self> {
        let accent = |mut p: Self, c: Color32| {
            p.accent = c;
            p.sel = c.gamma_multiply(0.9);
            p
        };
        Some(match name {
            "light" => Self::light(),
            "dark" => Self::dark(),
            "sardonyx" => Self {
                wall1: Color32::from_rgb(0x7a, 0x2e, 0x1a),
                wall2: Color32::from_rgb(0x5a, 0x1f, 0x3c),
                wall3: Color32::from_rgb(0x8a, 0x5a, 0x12),
                wall4: Color32::from_rgb(0x3b, 0x2a, 0x1f),
                wall_base: Color32::from_rgb(0x12, 0x0d, 0x0c),
                glass: rgba(44, 36, 34, 0.5),
                ..accent(Self::dark(), Color32::from_rgb(0xe8, 0x74, 0x3b))
            },
            "ocean" => Self {
                wall1: Color32::from_rgb(0x0d, 0x3b, 0x66),
                wall2: Color32::from_rgb(0x14, 0x50, 0x6e),
                wall3: Color32::from_rgb(0x1b, 0x6b, 0x73),
                wall4: Color32::from_rgb(0x0f, 0x3a, 0x4a),
                wall_base: Color32::from_rgb(0x07, 0x10, 0x19),
                glass: rgba(30, 40, 52, 0.5),
                ..accent(Self::dark(), Color32::from_rgb(0x2f, 0xb3, 0xd9))
            },
            "forest" => Self {
                wall1: Color32::from_rgb(0x1f, 0x5a, 0x2e),
                wall2: Color32::from_rgb(0x4a, 0x5a, 0x12),
                wall3: Color32::from_rgb(0x0f, 0x4a, 0x3a),
                wall4: Color32::from_rgb(0x2a, 0x3b, 0x1f),
                wall_base: Color32::from_rgb(0x0b, 0x12, 0x0c),
                glass: rgba(32, 42, 34, 0.5),
                ..accent(Self::dark(), Color32::from_rgb(0x30, 0xd1, 0x58))
            },
            "rose" => Self {
                wall1: Color32::from_rgb(0xff, 0xc2, 0xd4),
                wall2: Color32::from_rgb(0xe0, 0xc3, 0xff),
                wall3: Color32::from_rgb(0xff, 0xd8, 0xb8),
                wall4: Color32::from_rgb(0xff, 0xe6, 0xee),
                wall_base: Color32::from_rgb(0xf6, 0xec, 0xf0),
                ..accent(Self::light(), Color32::from_rgb(0xff, 0x37, 0x5f))
            },
            _ => return None,
        })
    }

    /// The light and dark palettes of a theme: a preset name, the stem of a
    /// file in [`themes_dir`](crate::paths::themes_dir), or a JSON file path.
    ///
    /// # Errors
    /// When the file cannot be read or parsed.
    pub(crate) fn load(theme: &str) -> Result<(Self, Self), String> {
        if theme.is_empty() || theme == "system" {
            return Ok((Self::light(), Self::dark()));
        }
        if let Some(p) = Self::preset(theme) {
            return Ok((p, p));
        }
        let mut path = std::path::PathBuf::from(theme);
        if path.extension().is_none() {
            path = crate::paths::themes_dir().join(format!("{theme}.json"));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let p: Self = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok((p, p))
    }

    /// Themes in [`themes_dir`](crate::paths::themes_dir) (file stems).
    pub(crate) fn user_themes() -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(crate::paths::themes_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension()? != "json" {
                    return None;
                }
                Some(p.file_stem()?.to_string_lossy().into_owned())
            })
            .collect();
        out.sort();
        out
    }

    /// Saves as `<themes_dir>/<name>.json`.
    ///
    /// # Errors
    /// On I/O errors.
    pub(crate) fn save(&self, name: &str) -> Result<std::path::PathBuf, String> {
        std::fs::create_dir_all(crate::paths::themes_dir()).map_err(|e| e.to_string())?;
        let path = crate::paths::themes_dir().join(format!("{name}.json"));
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    /// Groups of [`Self::colors_mut`] for an editor: (title, field names).
    pub(crate) const GROUPS: [(&'static str, &'static [&'static str]); 5] = [
        ("Accents", &["accent", "danger", "warn", "ok"]),
        ("Text", &["text", "text2", "text3"]),
        (
            "Glass",
            &["glass", "glass_strong", "sheet", "glass_border", "glass_hi", "shadow"],
        ),
        ("Surfaces", &["fill", "fill2", "control", "sel", "line", "line_strong"]),
        ("Wallpaper", &["wall1", "wall2", "wall3", "wall4", "wall_base"]),
    ];

    /// The color as `#RRGGBB(AA)`.
    pub(crate) fn hex(c: Color32) -> String {
        hex::to_string(c)
    }

    /// The palette of the current frame.
    pub(crate) fn get(ctx: &egui::Context) -> Self {
        let theme = ctx.theme();
        ctx.data(|d| d.get_temp::<(Self, Self)>(egui::Id::NULL))
            .map_or_else(Self::dark, |(l, d)| if theme == Theme::Dark { d } else { l })
    }

    /// The accent's text color (white or black).
    pub(crate) fn on_accent(&self) -> Color32 {
        let [r, g, b, _] = self.accent.to_array();
        let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        if luma > 186.0 { Color32::BLACK } else { Color32::WHITE }
    }

    fn style(&self, base: &Style) -> Style {
        let mut s = base.clone();
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        let r7 = CornerRadius::same(7);
        v.override_text_color = Some(self.text);
        v.weak_text_color = Some(self.text3);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = self.sheet;
        v.window_stroke = Stroke::new(1.0, self.glass_border);
        v.window_corner_radius = CornerRadius::same(12);
        v.window_shadow = Shadow {
            offset: [0, 18],
            blur: 48,
            spread: 0,
            color: self.shadow,
        };
        v.popup_shadow = Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: self.shadow.gamma_multiply(0.7),
        };
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = self.fill2;
        v.text_edit_bg_color = Some(self.fill2);
        v.faint_bg_color = self.fill;
        v.selection.bg_fill = self.accent.gamma_multiply(0.38);
        v.selection.stroke = Stroke::new(1.0, self.accent);
        v.hyperlink_color = self.accent;
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.danger;
        v.slider_trailing_fill = true;
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        v.indent_has_left_vline = false;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = Color32::TRANSPARENT;
        w.noninteractive.weak_bg_fill = self.fill;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text2);
        w.inactive.bg_fill = self.fill2;
        w.inactive.weak_bg_fill = self.control;
        w.inactive.bg_stroke = Stroke::new(1.0, self.line);
        w.inactive.fg_stroke = Stroke::new(1.0, self.text);
        w.hovered.bg_fill = self.fill2;
        w.hovered.weak_bg_fill = self.fill2;
        w.hovered.bg_stroke = Stroke::new(1.0, self.line_strong);
        w.hovered.fg_stroke = Stroke::new(1.5, self.text);
        w.active.bg_fill = self.fill2;
        w.active.weak_bg_fill = self.fill2;
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
        w.active.fg_stroke = Stroke::new(2.0, self.text);
        w.open.bg_fill = self.fill2;
        w.open.weak_bg_fill = self.fill2;
        w.open.bg_stroke = Stroke::new(1.0, self.line_strong);
        w.open.fg_stroke = Stroke::new(1.0, self.text);
        for x in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            x.corner_radius = r7;
            x.expansion = 0.0;
        }
        s.visuals = v;

        let sp = &mut s.spacing;
        sp.item_spacing = vec2(8.0, 6.0);
        sp.button_padding = vec2(10.0, 4.0);
        sp.interact_size.y = 24.0;
        sp.menu_margin = Margin::same(6);
        sp.window_margin = Margin::same(14);
        sp.combo_width = 160.0;
        // The hit area of a scroll bar is `bar_width` wide: keep it wide enough to grab,
        // and draw it thin until hovered.
        sp.scroll.floating = true;
        sp.scroll.bar_width = 14.0;
        sp.scroll.floating_width = 4.0;
        sp.scroll.handle_min_length = 24.0;
        sp.scroll.dormant_handle_opacity = 0.5;

        s.text_styles = [
            (TextStyle::Heading, FontId::proportional(17.0)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        s
    }

    /// Installs a theme: `light` and `dark` palettes for the OS modes (the
    /// same palette twice for a fixed theme). `opacity` scales the glass.
    pub(crate) fn install(ctx: &egui::Context, mut light: Self, mut dark: Self, opacity: f32) {
        for p in [&mut light, &mut dark] {
            let [r, g, b, a] = p.glass.to_srgba_unmultiplied();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to 0..=255"
            )]
            let a = (f32::from(a) * opacity.clamp(0.0, 2.0)).clamp(0.0, 255.0).round() as u8;
            p.glass = Color32::from_rgba_unmultiplied(r, g, b, a);
        }
        let base = ctx.global_style();
        ctx.set_style_of(Theme::Light, light.style(&base));
        ctx.set_style_of(Theme::Dark, dark.style(&base));
        // A fixed theme decides the mode; two palettes follow the OS.
        let pref = if light == dark {
            if light.dark {
                egui::ThemePreference::Dark
            } else {
                egui::ThemePreference::Light
            }
        } else {
            egui::ThemePreference::System
        };
        ctx.set_theme(pref);
        ctx.data_mut(|d| d.insert_temp(egui::Id::NULL, (light, dark)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        // Translucent colors are stored premultiplied: the channels may round.
        let back = hex::parse("#0a84ff28").unwrap();
        assert_eq!(back.a(), 0x28);
        assert_eq!(hex::to_string(Color32::from_rgb(10, 132, 255)), "#0a84ff");
        assert_eq!(hex::parse("#ffffff"), Some(Color32::WHITE));
    }

    #[test]
    fn palette_json_round_trip() {
        let p = Palette::preset("sardonyx").unwrap();
        let json = serde_json::to_string(&p).unwrap();
        let q: Palette = serde_json::from_str(&json).unwrap();
        assert_eq!(Palette::hex(p.accent), Palette::hex(q.accent));
        assert!(q.dark);
    }
}
