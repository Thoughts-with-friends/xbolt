//! The inspector: the selected string, its translation, and dictionary suggestions.

use egui::{Margin, RichText};
use xbolt_core::Status;

use super::text_menu::text_edit_with_menu;
use crate::{
    app::{App, match_color, one_line, status_color, status_key},
    glass::{Button, Palette, widgets},
    i18n::K,
};

impl App {
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        egui::Panel::right("inspector")
            .resizable(true)
            .default_size(380.0)
            .size_range(280.0..=720.0)
            .frame(egui::Frame::NONE.inner_margin(Margin::same(10)))
            .show(ui, |ui| {
                let valid = self
                    .selected
                    .filter(|&id| self.docs.get(self.cur).is_some_and(|d| id < d.entries.len()));
                self.selected = valid;
                let Some(id) = valid else {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(self.i18n.t(K::SelectString)).color(p.text3));
                    });
                    return;
                };
                let view_h = ui.available_height();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.inspect(ui, &p, id, view_h));
            });
    }

    fn inspect(&mut self, ui: &mut egui::Ui, p: &Palette, id: usize, view_h: f32) {
        let suggestions = self.suggestions_of(id);
        let searching = suggestions.is_none();
        let suggestions = suggestions.unwrap_or_default();
        let job_running = self.job_running();
        let i18n = &self.i18n;
        let e = &mut self.docs[self.cur].entries[id];
        let mut changed = false;
        let mut next = false;
        let mut translate_this = false;

        widgets::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                widgets::badge(ui, i18n.t(status_key(e.status)), status_color(e.status, p));
                if let Some(pct) = e.match_percent {
                    widgets::badge(
                        ui,
                        &format!("{} {pct}%", i18n.t(K::HeuristicMatch)),
                        match_color(pct, p),
                    );
                }
                ui.label(RichText::new(&e.context).monospace().size(11.5).color(p.text2));
                if let Some(edid) = &e.edid {
                    ui.label(RichText::new(edid).monospace().size(11.5).color(p.text3));
                }
            });
            if !e.translatable {
                ui.label(
                    RichText::new(i18n.t(K::NotTranslatable))
                        .italics()
                        .size(11.5)
                        .color(p.text3),
                );
            }
            if let Some(w) = &e.warning {
                ui.label(RichText::new(format!("⚠ {}: {w}", i18n.t(K::Warning))).color(p.warn));
            }
        });
        ui.add_space(8.0);

        widgets::section_label(ui, &i18n.t(K::Source).to_uppercase());
        // Books run for pages: both texts scroll inside their cards, sized
        // after the panel so the page itself rarely has to.
        widgets::card(ui, |ui| {
            text_box(ui, "source", (view_h * 0.3).clamp(80.0, 400.0), |ui| {
                text_edit_with_menu(
                    ui,
                    ui.make_persistent_id("source_text"),
                    &mut e.source,
                    false,
                    i18n,
                    |t| t.frame(egui::Frame::NONE).desired_width(f32::INFINITY).desired_rows(3),
                );
            });
        });
        ui.add_space(8.0);

        widgets::section_label(ui, &i18n.t(K::Dest).to_uppercase());
        let (r, menu_changed) = widgets::card(ui, |ui| {
            text_box(ui, "dest", (view_h * 0.4).clamp(120.0, 560.0), |ui| {
                text_edit_with_menu(ui, ui.make_persistent_id("dest_text"), &mut e.dest, true, i18n, |t| {
                    t.frame(egui::Frame::NONE).desired_width(f32::INFINITY).desired_rows(5)
                })
            })
        })
        .inner;
        if r.changed() || menu_changed {
            changed = true;
            let d = e.dest.clone();
            e.set_translation(d, Status::Translated);
        }
        // Ctrl+Enter: validate and go to the next row.
        if r.has_focus() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
            next = true;
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Button::new(i18n.t(K::Validate)).primary())
                .on_hover_text("Ctrl+Enter")
                .clicked()
                || next
            {
                let d = e.dest.clone();
                e.set_translation(d, Status::Validated);
                changed = true;
            }
            if ui
                .add(Button::new(i18n.t(K::Lock)).selected(e.status == Status::Locked))
                .clicked()
            {
                e.status = if e.status == Status::Locked {
                    Status::Translated
                } else {
                    Status::Locked
                };
                changed = true;
            }
            if ui
                .add_enabled(!job_running, Button::new(i18n.t(K::TranslateSelected)))
                .clicked()
            {
                translate_this = true;
            }
            if ui.add(Button::new(i18n.t(K::Reset)).danger().ghost()).clicked() {
                e.reset();
                changed = true;
            }
        });

        if searching {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(widgets::muted(ui, i18n.t(K::Suggestions)));
            });
        }
        if !suggestions.is_empty() {
            ui.add_space(10.0);
            widgets::section_label(ui, &i18n.t(K::Suggestions).to_uppercase());
            for s in suggestions.iter() {
                let r = widgets::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a percentage")]
                        let pct = (s.score * 100.0).round() as u32;
                        let color = if s.source.is_none() { p.accent } else { p.warn };
                        let label = if s.source.is_none() {
                            i18n.t(K::Exact).to_owned()
                        } else {
                            format!("{pct}%")
                        };
                        widgets::badge(ui, &label, color);
                        ui.add(egui::Label::new(one_line(&s.dest)).wrap());
                    });
                    if let Some(src) = &s.source {
                        ui.label(RichText::new(one_line(src)).size(11.0).color(p.text3));
                    }
                })
                .response;
                let mut r = ui.interact(r.rect, r.id.with(("pick", &s.dest)), egui::Sense::click());
                // Only texts the card cuts short get a tooltip, and a bounded one.
                if s.dest.contains('\n') || s.dest.chars().count() > 60 {
                    r = r.on_hover_text(crate::app::preview(&s.dest, 600));
                }
                if r.hovered() {
                    ui.painter().rect_stroke(
                        r.rect,
                        egui::CornerRadius::same(10),
                        egui::Stroke::new(1.0, p.accent.gamma_multiply(0.6)),
                        egui::StrokeKind::Inside,
                    );
                }
                if r.clicked() {
                    e.set_translation(s.dest.clone(), Status::Translated);
                    changed = true;
                }
                ui.add_space(4.0);
            }
        }

        if changed {
            self.generation += 1;
        }
        if translate_this {
            // A single string ignores the status filter and the lock.
            let e = &mut self.docs[self.cur].entries[id];
            if !e.is_open() {
                e.status = Status::Translated;
            }
            self.translate(vec![id]);
        }
        if next
            && let Some(pos) = self.view.iter().position(|&v| v == id)
            && let Some(&n) = self.view.get(pos + 1)
        {
            self.selected = Some(n);
            self.scroll_to = Some(n);
        }
    }
}

/// A scrolling box for a long text: the frame stays put around it, and its
/// scroll bar is solid and always there (a floating one sits on the text, where
/// a drag selects instead of scrolling).
fn text_box<R>(ui: &mut egui::Ui, id: &str, max_height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        ui.spacing_mut().scroll.bar_width = 12.0;
        // A solid handle is painted with the widgets' `bg_fill`, the same in
        // every state in the glass themes: give it one per state (only
        // `bg_fill` changes, which the frameless text field does not use).
        let p = crate::glass::Palette::get(ui.ctx());
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = p.text3;
        w.hovered.bg_fill = p.text2;
        w.active.bg_fill = p.accent;
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(max_height)
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, add)
            .inner
    })
    .inner
}
