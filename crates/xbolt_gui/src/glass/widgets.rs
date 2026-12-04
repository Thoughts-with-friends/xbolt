//! Glass widgets: macOS-like buttons, segmented controls, switches, list rows.

use egui::{
    Align2, Color32, CornerRadius, Frame, Margin, Response, RichText, Role, Sense, Stroke, StrokeKind, TextStyle, Ui,
    Widget, WidgetInfo, WidgetText, pos2, vec2,
};

use super::{
    Palette,
    paint::{gradient_rect, lighten},
};

/// The look of a [`Button`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Variant {
    /// A frosted control.
    #[default]
    Default,
    /// The accent gradient: the main action.
    Primary,
    /// No background until hovered.
    Ghost,
}

/// A push button.
pub(crate) struct Button {
    text: WidgetText,
    variant: Variant,
    danger: bool,
    small: bool,
    selected: bool,
}

impl Button {
    pub(crate) fn new(text: impl Into<WidgetText>) -> Self {
        Self {
            text: text.into(),
            variant: Variant::Default,
            danger: false,
            small: false,
            selected: false,
        }
    }

    pub(crate) const fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    /// Red text: destructive actions (combines with [`Self::ghost`]).
    pub(crate) const fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub(crate) const fn ghost(mut self) -> Self {
        self.variant = Variant::Ghost;
        self
    }

    pub(crate) const fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Shown pressed (a toggle that is on).
    pub(crate) const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = Palette::get(ui.ctx());
        let (h, pad, style) = if self.small {
            (22.0, 8.0, TextStyle::Small)
        } else {
            (28.0, 12.0, TextStyle::Button)
        };
        let galley = self
            .text
            .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, style);
        let size = vec2(galley.size().x + pad * 2.0, h);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), galley.text()));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let enabled = ui.is_enabled();
        let press = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("press"), resp.is_pointer_button_down_on(), 0.08);
        let rect = rect.shrink2(rect.size() * 0.02 * press);
        let hover = enabled && resp.hovered();
        let cr = CornerRadius::same(if self.small { 6 } else { 7 });
        let painter = ui.painter();
        let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.4) };
        let fg = if self.danger { p.danger } else { p.text };
        let text_color = match self.variant {
            Variant::Primary => {
                let (top, bottom) = if hover {
                    (lighten(p.accent, 0.3), lighten(p.accent, 0.1))
                } else {
                    (lighten(p.accent, 0.18), p.accent)
                };
                if enabled {
                    painter.add(
                        egui::Shadow {
                            offset: [0, 1],
                            blur: 3,
                            spread: 0,
                            color: p.accent.gamma_multiply(0.45),
                        }
                        .as_shape(rect, cr),
                    );
                }
                gradient_rect(painter, rect, cr, dim(top), dim(bottom));
                p.on_accent()
            }
            Variant::Ghost => {
                if hover || self.selected {
                    painter.rect_filled(rect, cr, p.fill2);
                }
                fg
            }
            Variant::Default => {
                let fill = if self.selected {
                    p.accent.gamma_multiply(0.28)
                } else if hover {
                    p.fill2
                } else {
                    p.control
                };
                let stroke = if self.selected {
                    p.accent.gamma_multiply(0.6)
                } else {
                    p.line_strong
                };
                painter.rect(rect, cr, dim(fill), Stroke::new(1.0, dim(stroke)), StrokeKind::Inside);
                fg
            }
        };
        let pos = rect.center() - galley.size() / 2.0;
        painter.galley(pos, galley, dim(text_color));
        resp
    }
}

/// A segmented control: one of `labels`, with a sliding thumb. Returns whether it changed.
pub(crate) fn segmented<S: AsRef<str>>(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut usize,
    labels: &[S],
    small: bool,
) -> Response {
    segmented_with(ui, id_salt, value, labels, &[], small)
}

/// [`segmented`] where segment `i` can be chosen only if `enabled[i]` (missing: enabled).
pub(crate) fn segmented_with<S: AsRef<str>>(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut usize,
    labels: &[S],
    enabled: &[bool],
    small: bool,
) -> Response {
    let on = |i: usize| enabled.get(i).copied().unwrap_or(true);
    let p = Palette::get(ui.ctx());
    let style = if small { TextStyle::Small } else { TextStyle::Button };
    let (h, pad) = if small { (22.0, 10.0) } else { (28.0, 14.0) };
    let galleys: Vec<_> = labels
        .iter()
        .map(|l| {
            WidgetText::from(RichText::new(l.as_ref()).strong()).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                style.clone(),
            )
        })
        .collect();
    let seg_w = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max) + pad * 2.0;
    #[expect(clippy::cast_precision_loss, reason = "few segments")]
    let n = labels.len().max(1) as f32;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(seg_w * n + 4.0, h), Sense::click());
    let id = ui.make_persistent_id(id_salt);
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped index")]
        let i = (((pos.x - rect.left() - 2.0) / seg_w).floor().max(0.0) as usize).min(labels.len().saturating_sub(1));
        if i != *value && on(i) {
            *value = i;
            resp.mark_changed();
        }
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(8), p.fill2);
        #[expect(clippy::cast_precision_loss, reason = "few segments")]
        let x = ui.ctx().animate_value_with_time(id, *value as f32, 0.2);
        let thumb = egui::Rect::from_min_size(
            pos2(rect.left() + 2.0 + x * seg_w, rect.top() + 2.0),
            vec2(seg_w, h - 4.0),
        );
        painter.add(
            egui::Shadow {
                offset: [0, 1],
                blur: 3,
                spread: 0,
                color: p.shadow.gamma_multiply(0.5),
            }
            .as_shape(thumb, 6),
        );
        let thumb_fill = if p.dark {
            lighten(p.wall_base, 0.22)
        } else {
            Color32::WHITE
        };
        painter.rect(
            thumb,
            CornerRadius::same(6),
            thumb_fill,
            Stroke::new(0.5, p.line_strong),
            StrokeKind::Inside,
        );
        let hover_i = resp
            .hover_pos()
            .map(|pos| ((pos.x - rect.left() - 2.0) / seg_w).floor());
        for (i, g) in galleys.into_iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "few segments")]
            let fi = i as f32;
            let c =
                egui::Rect::from_min_size(pos2(rect.left() + 2.0 + fi * seg_w, rect.top()), vec2(seg_w, h)).center();
            let color = if !on(i) && i != *value {
                p.text3.gamma_multiply(0.6)
            } else if i == *value || hover_i == Some(fi) {
                p.text
            } else {
                p.text2
            };
            painter.galley(c - g.size() / 2.0, g, color);
        }
    }
    resp
}

/// A macOS switch with a label on its right.
pub(crate) struct Switch<'a> {
    on: &'a mut bool,
    label: WidgetText,
}

impl<'a> Switch<'a> {
    pub(crate) fn new(on: &'a mut bool, label: impl Into<WidgetText>) -> Self {
        Self {
            on,
            label: label.into(),
        }
    }
}

impl Widget for Switch<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = Palette::get(ui.ctx());
        let galley = self
            .label
            .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, TextStyle::Body);
        let track = vec2(30.0, 18.0);
        let gap = if galley.size().x > 0.0 { 8.0 } else { 0.0 };
        let size = vec2(track.x + gap + galley.size().x, track.y.max(galley.size().y));
        let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
        if resp.clicked() {
            *self.on = !*self.on;
            resp.mark_changed();
        }
        resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *self.on, galley.text()));
        if ui.is_rect_visible(rect) {
            let t = ui.ctx().animate_bool_with_time(resp.id, *self.on, 0.18);
            let tr = egui::Rect::from_min_size(pos2(rect.left(), rect.center().y - track.y / 2.0), track);
            let painter = ui.painter();
            let fill = super::paint::lerp(p.fill2, p.ok, t);
            let enabled = ui.is_enabled();
            let fill = if enabled { fill } else { fill.gamma_multiply(0.4) };
            painter.rect(
                tr,
                CornerRadius::same(9),
                fill,
                Stroke::new(0.5, p.line_strong),
                StrokeKind::Inside,
            );
            let knob_x = egui::lerp((tr.left() + 9.0)..=(tr.right() - 9.0), t);
            let c = pos2(knob_x, tr.center().y);
            painter.circle_filled(c + vec2(0.0, 0.5), 7.5, Color32::from_black_alpha(50));
            painter.circle_filled(c, 7.0, Color32::WHITE);
            let text_color = if enabled { p.text2 } else { p.text3 };
            painter.galley(
                pos2(tr.right() + gap, rect.center().y - galley.size().y / 2.0),
                galley,
                text_color,
            );
        }
        resp
    }
}

/// A search field: a magnifier and a frameless text edit on a soft fill.
pub(crate) fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let p = Palette::get(ui.ctx());
    Frame::new()
        .fill(p.fill2)
        .corner_radius(7)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                let painter = ui.painter();
                let stroke = Stroke::new(1.4, p.text2);
                painter.circle_stroke(r.center() - vec2(1.0, 1.0), 4.2, stroke);
                painter.line_segment([r.center() + vec2(2.0, 2.0), r.center() + vec2(5.5, 5.5)], stroke);
                let resp = ui.add(
                    egui::TextEdit::singleline(text)
                        .frame(egui::Frame::NONE)
                        .hint_text(RichText::new(hint).color(p.text3))
                        .desired_width(width - 40.0),
                );
                if !text.is_empty() && ui.add(Button::new("✕").ghost().small()).clicked() {
                    text.clear();
                }
                resp
            })
            .inner
        })
        .inner
}

/// A sidebar row: a title, a caption, a count; filled with the selection color when active.
pub(crate) fn nav_item(ui: &mut Ui, active: bool, title: &str, sub: &str, count: Option<&str>) -> Response {
    let p = Palette::get(ui.ctx());
    let w = ui.available_width();
    let h = if sub.is_empty() { 26.0 } else { 38.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let cr = CornerRadius::same(7);
        if active {
            painter.rect_filled(rect, cr, p.sel);
        } else if resp.hovered() {
            painter.rect_filled(rect, cr, p.fill2);
        }
        let (fg, fg2) = if active {
            (p.on_accent(), p.on_accent().gamma_multiply(0.75))
        } else {
            (p.text, p.text3)
        };
        let mut right = rect.right() - 8.0;
        if let Some(c) = count {
            let font = egui::FontId::proportional(11.0);
            let g = painter.layout_no_wrap(c.to_owned(), font, fg);
            let br = egui::Rect::from_min_size(
                pos2(right - g.size().x - 12.0, rect.center().y - 8.0),
                vec2(g.size().x + 12.0, 16.0),
            );
            let bg = if active { Color32::from_white_alpha(64) } else { p.fill2 };
            painter.rect_filled(br, CornerRadius::same(8), bg);
            painter.galley(br.center() - g.size() / 2.0, g, fg);
            right = br.left() - 6.0;
        }
        let clip = egui::Rect::from_min_max(rect.min, pos2(right, rect.max.y));
        let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
        let x = rect.left() + 8.0;
        if sub.is_empty() {
            painter.text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(13.0),
                fg,
            );
        } else {
            painter.text(
                pos2(x, rect.top() + 11.0),
                Align2::LEFT_CENTER,
                title,
                egui::FontId::proportional(13.0),
                fg,
            );
            painter.text(
                pos2(x, rect.top() + 27.0),
                Align2::LEFT_CENTER,
                sub,
                egui::FontId::proportional(11.0),
                fg2,
            );
        }
    }
    resp
}

/// A small capsule label in `color` on a soft background of it.
pub(crate) fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let font = egui::FontId::proportional(11.0);
    let g = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 18.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), color.gamma_multiply(0.18));
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    resp
}

/// A small, bold, faint caption above a group (`FILES`).
pub(crate) fn section_label(ui: &mut Ui, text: &str) {
    let p = Palette::get(ui.ctx());
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(11.0).strong().color(p.text3));
}

/// A section title in a settings tab.
pub(crate) fn section_title(ui: &mut Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong().size(15.0));
    ui.add_space(2.0);
}

/// A hairline with some space around it.
pub(crate) fn section_separator(ui: &mut Ui) {
    ui.add_space(6.0);
    hline(ui);
    ui.add_space(6.0);
}

/// A full-width hairline.
pub(crate) fn hline(ui: &mut Ui) {
    let p = Palette::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.line));
}

/// A vertical hairline between toolbar groups.
pub(crate) fn vsep(ui: &mut Ui, height: f32) {
    let p = Palette::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(9.0, height), Sense::hover());
    ui.painter()
        .vline(r.center().x, r.y_range(), Stroke::new(1.0, p.line_strong));
}

/// A card: a panel on the glass.
pub(crate) fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let p = Palette::get(ui.ctx());
    Frame::new()
        .fill(p.fill)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(10)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
}

/// A thin capsule progress bar.
pub(crate) fn progress(ui: &mut Ui, frac: f32, width: f32) -> Response {
    let p = Palette::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let cr = CornerRadius::same(3);
    ui.painter().rect_filled(rect, cr, p.fill2);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut done = rect;
        done.set_width((rect.width() * f).max(6.0));
        gradient_rect(ui.painter(), done, cr, lighten(p.accent, 0.25), p.accent);
    }
    resp
}

/// A status dot, glowing when `glow`.
pub(crate) fn dot(ui: &mut Ui, color: Color32, glow: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
    if glow {
        ui.painter().circle_filled(r.center(), 5.5, color.gamma_multiply(0.3));
    }
    ui.painter().circle_filled(r.center(), 3.5, color);
}

/// A secondary text.
pub(crate) fn muted(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(Palette::get(ui.ctx()).text2)
}

/// A stacked bar of shares (`(count, color)`), like a disk usage bar.
pub(crate) fn stacked_bar(ui: &mut Ui, parts: &[(usize, Color32)], width: f32, height: f32) -> Response {
    let p = Palette::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "small radius")]
    let r = (height / 2.0).round() as u8;
    ui.painter().rect_filled(rect, CornerRadius::same(r), p.fill2);
    let total: usize = parts.iter().map(|(n, _)| n).sum();
    let shown: Vec<_> = parts.iter().filter(|(n, _)| *n > 0).collect();
    let mut x = rect.left();
    for (k, (n, color)) in shown.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a share")]
        let w = rect.width() * *n as f32 / total as f32;
        let seg = egui::Rect::from_min_max(pos2(x, rect.top()), pos2((x + w).min(rect.right()), rect.bottom()));
        // Only the ends of the bar are round.
        let (first, last) = (k == 0, k + 1 == shown.len());
        let cr = CornerRadius {
            nw: if first { r } else { 0 },
            sw: if first { r } else { 0 },
            ne: if last { r } else { 0 },
            se: if last { r } else { 0 },
        };
        ui.painter().rect_filled(seg, cr, *color);
        x += w;
    }
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(r),
        Stroke::new(0.5, p.line_strong),
        StrokeKind::Inside,
    );
    resp
}
