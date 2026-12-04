//! The window itself: its glass surface, the OS backdrop (acrylic, mica,
//! vibrancy), and, for a window without OS decorations, a macOS title bar
//! (traffic lights, dragging) and resize edges.

use egui::{Color32, CornerRadius, CursorIcon, Rect, ResizeDirection, Sense, Stroke, Ui, ViewportCommand, pos2, vec2};

use super::{Palette, paint};

/// What is behind the glass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Backdrop {
    /// The desktop, untouched (needs a transparent window).
    Clear,
    /// A painted wallpaper of soft color blobs.
    #[default]
    Wallpaper,
    /// The desktop blurred by the OS: acrylic on Windows, vibrancy on macOS.
    Blur,
    /// Windows 11 mica.
    Mica,
}

impl Backdrop {
    pub(crate) const ALL: [Self; 4] = [Self::Wallpaper, Self::Blur, Self::Mica, Self::Clear];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Wallpaper => "Wallpaper",
            Self::Blur => {
                if cfg!(target_os = "macos") {
                    "Vibrancy"
                } else {
                    "Acrylic"
                }
            }
            Self::Mica => "Mica",
        }
    }

    /// Whether the OS draws it.
    pub(crate) const fn is_os(self) -> bool {
        matches!(self, Self::Blur | Self::Mica)
    }
}

/// Applies an OS backdrop to the window (and removes the others).
///
/// # Errors
/// When the platform does not support it.
pub(crate) fn apply_backdrop(window: &eframe::Frame, backdrop: Backdrop, p: &Palette) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let _ = window_vibrancy::clear_acrylic(window);
        let _ = window_vibrancy::clear_mica(window);
        match backdrop {
            Backdrop::Blur => {
                let [r, g, b, _] = p.wall_base.to_srgba_unmultiplied();
                window_vibrancy::apply_acrylic(window, Some((r, g, b, 96))).map_err(|e| e.to_string())
            }
            Backdrop::Mica => window_vibrancy::apply_mica(window, Some(p.dark)).map_err(|e| e.to_string()),
            _ => Ok(()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        // The material follows the system's appearance, not the palette.
        let _ = p;
        let _ = window_vibrancy::clear_vibrancy(window);
        match backdrop {
            Backdrop::Blur | Backdrop::Mica => window_vibrancy::apply_vibrancy(
                window,
                window_vibrancy::NSVisualEffectMaterial::UnderWindowBackground,
                None,
                Some(12.0),
            )
            .map_err(|e| e.to_string()),
            _ => Ok(()),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (window, p);
        if backdrop.is_os() {
            Err("OS backdrops need Windows or macOS".into())
        } else {
            Ok(())
        }
    }
}

/// Where the window buttons are, without OS decorations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum WindowControls {
    /// Minimize, maximize and close on the right.
    #[default]
    Windows,
    /// Traffic lights on the left.
    Mac,
}

/// Windows caption buttons (minimize, maximize/restore, close), right to left.
/// Call in a right-to-left layout; they fill the height of the row.
pub(crate) fn caption_buttons(ui: &mut Ui) {
    let p = Palette::get(ui.ctx());
    let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let h = ui.available_height();
    let prev = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    for k in 0..3 {
        let (rect, resp) = ui.allocate_exact_size(vec2(46.0, h), Sense::click());
        let painter = ui.painter();
        let close = k == 0;
        let hover = resp.hovered();
        let mut fg = p.text;
        if hover {
            let bg = if close {
                Color32::from_rgb(0xc4, 0x2b, 0x1c)
            } else {
                p.fill2
            };
            let cr = if close {
                CornerRadius {
                    ne: 12,
                    ..CornerRadius::ZERO
                }
            } else {
                CornerRadius::ZERO
            };
            let cr = if maximized { CornerRadius::ZERO } else { cr };
            painter.rect_filled(rect, cr, bg);
            if close {
                fg = Color32::WHITE;
            }
        }
        let c = rect.center();
        let s = Stroke::new(1.0, fg);
        match k {
            0 => {
                painter.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
                painter.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], s);
            }
            1 if maximized => {
                painter.rect_stroke(
                    Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0)),
                    1,
                    s,
                    egui::StrokeKind::Middle,
                );
                painter.line_segment([c + vec2(-2.0, -5.0), c + vec2(5.0, -5.0)], s);
                painter.line_segment([c + vec2(5.0, -5.0), c + vec2(5.0, 2.0)], s);
            }
            1 => {
                painter.rect_stroke(
                    Rect::from_center_size(c, vec2(10.0, 10.0)),
                    1,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
            _ => {
                painter.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
            }
        }
        if resp.clicked() {
            let cmd = match k {
                0 => ViewportCommand::Close,
                1 => ViewportCommand::Maximized(!maximized),
                _ => ViewportCommand::Minimized(true),
            };
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
    ui.spacing_mut().item_spacing.x = prev;
}

/// How the window surface is painted.
pub(crate) struct Surface<'a> {
    pub backdrop: Backdrop,
    /// The OS window is transparent: the corners can be rounded.
    pub transparent: bool,
    /// No OS decorations: rounded corners, a hairline border.
    pub custom_frame: bool,
    /// An image over the wallpaper, and its opacity.
    pub image: Option<(&'a egui::TextureHandle, f32)>,
}

/// Paints the window's background and glass. Returns the window rect.
pub(crate) fn paint_window(ctx: &egui::Context, s: &Surface<'_>) -> Rect {
    let p = Palette::get(ctx);
    let rect = ctx.content_rect();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let radius: u8 = if s.transparent && s.custom_frame && !maximized {
        12
    } else {
        0
    };
    let cr = CornerRadius::same(radius);
    let painter = ctx.layer_painter(egui::LayerId::background());
    let os = s.backdrop.is_os() && s.transparent;
    if s.backdrop == Backdrop::Wallpaper || !s.transparent {
        let tex = paint::wallpaper_texture(ctx, &p);
        paint::cover_image(&painter, rect, cr, &tex, Color32::WHITE);
    }
    if let Some((tex, opacity)) = s.image {
        paint::cover_image(
            &painter,
            rect,
            cr,
            tex,
            Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0)),
        );
    }
    // Under an OS backdrop, the glass is a lighter tint: the OS already frosts it.
    let fill = if os { p.glass.gamma_multiply(0.55) } else { p.glass };
    painter.rect_filled(rect, cr, fill);
    if s.custom_frame && radius > 0 {
        painter.rect_stroke(
            rect.shrink(0.5),
            cr,
            Stroke::new(1.0, p.glass_border),
            egui::StrokeKind::Inside,
        );
        let r = f32::from(radius);
        painter.hline(
            (rect.left() + r)..=(rect.right() - r),
            rect.top() + 1.0,
            Stroke::new(1.0, p.glass_hi.gamma_multiply(0.6)),
        );
    }
    rect
}

/// The color the OS window is cleared to.
pub(crate) fn clear_color(p: &Palette, transparent: bool) -> [f32; 4] {
    if transparent {
        [0.0; 4]
    } else {
        p.wall_base.to_normalized_gamma_f32()
    }
}

/// macOS traffic lights: close, minimize, maximize.
pub(crate) fn traffic_lights(ui: &mut Ui) {
    let size = vec2(12.0 * 3.0 + 8.0 * 2.0, 14.0);
    let (rect, group) = ui.allocate_exact_size(size, Sense::hover());
    let hovered = ui.rect_contains_pointer(rect.expand(4.0));
    let colors = [
        Color32::from_rgb(0xff, 0x5f, 0x57),
        Color32::from_rgb(0xfe, 0xbc, 0x2e),
        Color32::from_rgb(0x28, 0xc8, 0x40),
    ];
    let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let focused = ui.ctx().input(|i| i.viewport().focused.unwrap_or(true));
    for (k, color) in colors.into_iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "3 buttons")]
        let c = pos2(rect.left() + 6.0 + k as f32 * 20.0, rect.center().y);
        let r = Rect::from_center_size(c, vec2(14.0, 14.0));
        let resp = ui.interact(r, group.id.with(k), Sense::click());
        let painter = ui.painter();
        let color = if focused || hovered {
            color
        } else {
            Color32::from_gray(128).gamma_multiply(0.5)
        };
        painter.circle_filled(c, 6.0, color);
        painter.circle_stroke(c, 6.0, Stroke::new(0.5, Color32::from_black_alpha(50)));
        if hovered {
            let s = Stroke::new(1.2, Color32::from_black_alpha(150));
            match k {
                0 => {
                    painter.line_segment([c + vec2(-2.5, -2.5), c + vec2(2.5, 2.5)], s);
                    painter.line_segment([c + vec2(-2.5, 2.5), c + vec2(2.5, -2.5)], s);
                }
                1 => {
                    painter.line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 0.0)], s);
                }
                _ => {
                    painter.line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 0.0)], s);
                    painter.line_segment([c + vec2(0.0, -3.0), c + vec2(0.0, 3.0)], s);
                }
            }
        }
        if resp.clicked() {
            let cmd = match k {
                0 => ViewportCommand::Close,
                1 => ViewportCommand::Minimized(true),
                _ => ViewportCommand::Maximized(!maximized),
            };
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
}

/// Makes `rect` move the window when dragged, and maximize it when double-clicked.
/// Call before adding the widgets on top of it.
pub(crate) fn drag_region(ui: &Ui, rect: Rect) {
    let resp = ui.interact(rect, ui.scope_id().with("drag_region"), Sense::click_and_drag());
    if resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
}

/// Invisible edges and corners that resize a window without decorations.
/// Call last, so they are on top.
pub(crate) fn resize_edges(ui: &Ui, rect: Rect) {
    if ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let e = 5.0;
    let c = 12.0;
    let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    let zones = [
        (
            Rect::from_min_max(pos2(l, t), pos2(l + c, t + c)),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNorthWest,
        ),
        (
            Rect::from_min_max(pos2(r - c, t), pos2(r, t + c)),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNorthEast,
        ),
        (
            Rect::from_min_max(pos2(l, b - c), pos2(l + c, b)),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeSouthWest,
        ),
        (
            Rect::from_min_max(pos2(r - c, b - c), pos2(r, b)),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeSouthEast,
        ),
        (
            Rect::from_min_max(pos2(l + c, t), pos2(r - c, t + e)),
            ResizeDirection::North,
            CursorIcon::ResizeVertical,
        ),
        (
            Rect::from_min_max(pos2(l + c, b - e), pos2(r - c, b)),
            ResizeDirection::South,
            CursorIcon::ResizeVertical,
        ),
        (
            Rect::from_min_max(pos2(l, t + c), pos2(l + e, b - c)),
            ResizeDirection::West,
            CursorIcon::ResizeHorizontal,
        ),
        (
            Rect::from_min_max(pos2(r - e, t + c), pos2(r, b - c)),
            ResizeDirection::East,
            CursorIcon::ResizeHorizontal,
        ),
    ];
    for (k, (zone, dir, cursor)) in zones.into_iter().enumerate() {
        let resp = ui.interact(zone, egui::Id::unique(("resize_edge", k)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}
