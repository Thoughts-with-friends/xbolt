//! The main area: search, status filter and the table of strings.
//!
//! Rows are selected like in a file manager: click, Ctrl+click to toggle,
//! Shift+click for a range, Ctrl+A for all shown. The context menu acts on the
//! selected rows.

use egui::{Align, Label, Layout, Margin, RichText, Sense};
use egui_extras::{Column, TableBuilder};
use xbolt_core::Status;

use crate::{
    app::{App, match_color, one_line, status_color, status_key},
    glass::{Button, Palette, Switch, widgets},
    i18n::K,
    settings::SortKey,
};

/// What the context menu of the rows asked for.
enum RowAction {
    Translate,
    SetStatus(Status),
    Reset,
    CopySource,
    CopyDest,
    SelectAll,
}

impl App {
    pub(super) fn main_area(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        if self.docs.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(self.i18n.t(K::Empty)).size(16.0).color(p.text2));
            });
            return;
        }
        let counts = self.status_counts().unwrap_or_default();
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    widgets::search_field(ui, &mut self.filter, self.i18n.t(K::Search), 240.0);
                    ui.add_space(4.0);
                    // Each status with its count; empty ones cannot be chosen.
                    let total: usize = counts.iter().sum();
                    let mut labels = vec![format!("{} {total}", self.i18n.t(K::All))];
                    let mut enabled = vec![true];
                    for (s, n) in Status::ALL.iter().zip(counts) {
                        labels.push(format!("{} {n}", self.i18n.t(status_key(*s))));
                        enabled.push(n > 0);
                    }
                    let mut i = self
                        .status_filter
                        .and_then(|s| Status::ALL.iter().position(|x| *x == s))
                        .map_or(0, |i| i + 1);
                    if widgets::segmented_with(ui, "status_filter", &mut i, &labels, &enabled, true).changed() {
                        self.status_filter = i.checked_sub(1).map(|k| Status::ALL[k]);
                    }
                    ui.add_space(4.0);
                    ui.add(Switch::new(
                        &mut self.only_translatable,
                        self.i18n.t(K::OnlyTranslatable),
                    ));
                    ui.add_space(4.0);
                    self.sort_combo(ui);
                    if ui
                        .add(Button::new(self.i18n.t(K::Replace)).small())
                        .on_hover_text("Ctrl+H")
                        .clicked()
                    {
                        self.open_replace();
                    }
                });
            });
        self.table(ui, &p);
    }

    fn sort_label(&self, k: SortKey) -> &str {
        self.i18n.t(match k {
            SortKey::Id => K::SortId,
            SortKey::Context => K::Context,
            SortKey::Source => K::Source,
            SortKey::Dest => K::Dest,
            SortKey::Length => K::SortLength,
            SortKey::Match => K::SortMatch,
        })
    }

    fn sort_combo(&mut self, ui: &mut egui::Ui) {
        let mut sort = self.s.sort;
        egui::ComboBox::from_id_salt("sort")
            .selected_text(format!("{}: {}", self.i18n.t(K::Sort), self.sort_label(sort.key)))
            .width(150.0)
            .show_ui(ui, |ui| {
                for k in SortKey::ALL {
                    ui.selectable_value(&mut sort.key, k, self.sort_label(k));
                }
            });
        let arrow = if sort.desc { "↓" } else { "↑" };
        let hover = self.i18n.t(if sort.desc { K::Descending } else { K::Ascending });
        if ui
            .add(crate::glass::Button::new(arrow).small().ghost())
            .on_hover_text(hover)
            .clicked()
        {
            sort.desc = !sort.desc;
        }
        self.s.sort = sort;
    }

    /// Sorts by `key`, or reverses the order when already sorted by it.
    fn sort_by(&mut self, key: SortKey) {
        let s = &mut self.s.sort;
        if s.key == key {
            s.desc = !s.desc;
        } else {
            s.key = key;
            s.desc = false;
        }
    }

    /// Selects row `id` as a click with the current modifiers does.
    fn click_row(&mut self, id: usize, modifiers: egui::Modifiers) {
        if modifiers.shift
            && let Some(anchor) = self.anchor
            && let (Some(a), Some(b)) = (
                self.view.iter().position(|&v| v == anchor),
                self.view.iter().position(|&v| v == id),
            )
        {
            if !modifiers.command {
                self.marked.clear();
            }
            self.marked.extend(self.view[a.min(b)..=a.max(b)].iter().copied());
        } else if modifiers.command {
            if !self.marked.remove(&id) {
                self.marked.insert(id);
            }
            self.anchor = Some(id);
        } else {
            self.marked.clear();
            self.marked.insert(id);
            self.anchor = Some(id);
        }
        self.selected = Some(id);
    }

    /// The selected rows, in table order.
    pub(crate) fn marked_ids(&self) -> Vec<usize> {
        self.view.iter().copied().filter(|i| self.marked.contains(i)).collect()
    }

    fn table(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let row_h = 26.0;
        // The sidebar may have switched the file earlier in this frame: the
        // rows must be the new file's.
        self.refresh_view();
        if self.marked_doc != self.cur {
            self.marked.clear();
            self.anchor = None;
            self.marked_doc = self.cur;
        }
        if let Some(s) = self.selected
            && self.marked.is_empty()
        {
            self.marked.insert(s);
        }
        let Some(doc) = self.docs.get(self.cur) else { return };
        let mut clicked = None;
        let mut action = None;
        let mut sort = None;
        let n_marked = self.marked.len();
        let mut table = TableBuilder::new(ui)
            .id_salt(("table", self.cur))
            .striped(false)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(22.0))
            .column(Column::initial(150.0).at_least(60.0).clip(true))
            .column(Column::initial(380.0).at_least(80.0).clip(true))
            .column(Column::remainder().at_least(80.0).clip(true));
        if let Some(r) = self
            .scroll_to
            .take()
            .and_then(|id| self.view.iter().position(|&v| v == id))
        {
            table = table.scroll_to_row(r, Some(Align::Center));
        }
        let sorted = self.s.sort;
        let head = |t: &str, k: SortKey| {
            let arrow = match (sorted.key == k, sorted.desc) {
                (false, _) => "",
                (true, false) => " ↑",
                (true, true) => " ↓",
            };
            RichText::new(format!("{t}{arrow}")).size(11.5).strong().color(p.text3)
        };
        let heads = [
            (head("#", SortKey::Id), SortKey::Id),
            (head(self.i18n.t(K::Context), SortKey::Context), SortKey::Context),
            (head(self.i18n.t(K::Source), SortKey::Source), SortKey::Source),
            (head(self.i18n.t(K::Dest), SortKey::Dest), SortKey::Dest),
        ];
        let i18n = &self.i18n;
        let marked = &self.marked;
        table
            .header(22.0, |mut h| {
                // The whole cell sorts (the table senses clicks: a label of its
                // own would lose them to the cell): ascending, then descending.
                for (text, key) in heads {
                    let (_, r) = h.col(|ui| {
                        ui.add(Label::new(text).selectable(false));
                    });
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.on_hover_text(i18n.t(K::Sort)).clicked() {
                        sort = Some(key);
                    }
                }
            })
            .body(|body| {
                body.rows(row_h, self.view.len(), |mut row| {
                    let id = self.view[row.index()];
                    let Some(e) = doc.entries.get(id) else { return };
                    row.set_selected(marked.contains(&id));
                    // Labels must not take the clicks of the row: not selectable,
                    // and only truncated ones sense hover (for their tooltip).
                    let cell = |ui: &mut egui::Ui, t: RichText| {
                        ui.add(Label::new(t).selectable(false).truncate());
                    };
                    row.col(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                        ui.painter()
                            .circle_filled(rect.center(), 4.0, status_color(e.status, p));
                    });
                    row.col(|ui| cell(ui, RichText::new(&e.context).monospace().size(11.0).color(p.text3)));
                    row.col(|ui| {
                        let c = if e.translatable { p.text } else { p.text3 };
                        cell(ui, RichText::new(one_line(&e.source)).color(c));
                    });
                    row.col(|ui| {
                        let c = if e.warning.is_some() {
                            p.warn
                        } else if e.status == Status::Untranslated {
                            p.text3
                        } else {
                            p.text
                        };
                        if let Some(pct) = e.match_percent {
                            ui.add(
                                Label::new(
                                    RichText::new(format!("{pct}%"))
                                        .size(10.5)
                                        .strong()
                                        .color(match_color(pct, p)),
                                )
                                .selectable(false),
                            );
                        }
                        cell(ui, RichText::new(one_line(&e.dest)).color(c));
                    });
                    let r = row.response();
                    if r.clicked() {
                        clicked = Some((id, click_modifiers(&r.ctx)));
                    }
                    if r.secondary_clicked() && !marked.contains(&id) {
                        clicked = Some((id, egui::Modifiers::NONE));
                    }
                    r.context_menu(|ui| {
                        if let Some(a) = row_menu(ui, i18n, n_marked.max(1)) {
                            action = Some(a);
                        }
                    });
                });
            });
        if let Some(k) = sort {
            self.sort_by(k);
        }
        if let Some((id, m)) = clicked {
            self.click_row(id, m);
        }
        let (up, down, all) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.modifiers.command && i.key_pressed(egui::Key::A),
            )
        });
        let editing = ui.ctx().memory(|m| m.focused().is_some());
        if !editing && all {
            action = Some(RowAction::SelectAll);
        }
        if let Some(a) = action {
            self.row_action(a);
        }
        // Keyboard navigation in the filtered list (Shift extends the selection).
        if let Some(sel) = self.selected
            && !editing
            && (up || down)
            && let Some(pos) = self.view.iter().position(|&v| v == sel)
        {
            let next = if down {
                (pos + 1).min(self.view.len() - 1)
            } else {
                pos.saturating_sub(1)
            };
            let id = self.view[next];
            let shift = ui.input(|i| i.modifiers.shift);
            self.click_row(
                id,
                egui::Modifiers {
                    shift,
                    ..egui::Modifiers::NONE
                },
            );
            self.scroll_to = Some(id);
        }
    }

    fn row_action(&mut self, a: RowAction) {
        let ids = self.marked_ids();
        let Some(doc) = self.docs.get_mut(self.cur) else { return };
        match a {
            RowAction::Translate => {
                // Asked for explicitly: validated strings are translated again, locked ones not.
                let ids: Vec<usize> = ids
                    .into_iter()
                    .filter(|&i| {
                        let e = &mut doc.entries[i];
                        if e.status == Status::Validated {
                            e.status = Status::Translated;
                        }
                        e.status != Status::Locked
                    })
                    .collect();
                self.translate(ids);
            }
            RowAction::SetStatus(s) => {
                for i in ids {
                    let e = &mut doc.entries[i];
                    e.status = if s == Status::Locked && e.status == Status::Locked {
                        Status::Translated
                    } else {
                        s
                    };
                }
                self.generation += 1;
            }
            RowAction::Reset => {
                for i in ids {
                    if doc.entries[i].status != Status::Locked {
                        doc.entries[i].reset();
                    }
                }
                self.generation += 1;
            }
            RowAction::CopySource | RowAction::CopyDest => {
                let dest = matches!(a, RowAction::CopyDest);
                let text: Vec<&str> = ids
                    .iter()
                    .map(|&i| {
                        if dest {
                            doc.entries[i].dest.as_str()
                        } else {
                            doc.entries[i].source.as_str()
                        }
                    })
                    .collect();
                self.ctx.copy_text(text.join("\n"));
            }
            RowAction::SelectAll => {
                self.marked = self.view.iter().copied().collect();
            }
        }
    }
}

/// The modifiers held when the mouse button was released (a key may be
/// released in the same frame, before it is processed).
pub(super) fn click_modifiers(ctx: &egui::Context) -> egui::Modifiers {
    ctx.input(|i| {
        i.events
            .iter()
            .rev()
            .find_map(|e| match e {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                    ..
                } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(i.modifiers)
    })
}

/// The context menu of the rows; `n` rows are selected.
fn row_menu(ui: &mut egui::Ui, i18n: &crate::i18n::I18n, n: usize) -> Option<RowAction> {
    ui.set_min_width(200.0);
    let suffix = if n > 1 { format!(" ({n})") } else { String::new() };
    let item = |ui: &mut egui::Ui, k: K| ui.button(format!("{}{suffix}", i18n.t(k))).clicked();
    let mut a = None;
    if item(ui, K::Translate) {
        a = Some(RowAction::Translate);
    }
    ui.separator();
    if item(ui, K::Validate) {
        a = Some(RowAction::SetStatus(Status::Validated));
    }
    if item(ui, K::Lock) {
        a = Some(RowAction::SetStatus(Status::Locked));
    }
    if item(ui, K::Reset) {
        a = Some(RowAction::Reset);
    }
    ui.separator();
    if item(ui, K::CopySource) {
        a = Some(RowAction::CopySource);
    }
    if item(ui, K::CopyDest) {
        a = Some(RowAction::CopyDest);
    }
    if ui.button(i18n.t(K::SelectAll)).on_hover_text("Ctrl+A").clicked() {
        a = Some(RowAction::SelectAll);
    }
    a
}
