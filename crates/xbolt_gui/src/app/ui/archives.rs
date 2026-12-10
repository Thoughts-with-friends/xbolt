//! The archive page, apart from the translation:
//!
//! ```text
//! ┌ [Translate|Archives]  Open… Pack… │ Extract selected · Extract shown [x] folders ┐
//! │ archives │ search [regex] · table: path, size, archive                           │
//! └ files · shown · selected · progress ─────────────────────────────────────────────┘
//! ```
//!
//! Rows are selected as in the translation table: click, Ctrl+click,
//! Shift+click, Ctrl+A.

use std::sync::atomic::Ordering;

use egui::{Align, Label, Layout, Margin, RichText, Sense};
use egui_extras::{Column, TableBuilder};
use xbolt_bsa::write::Format;

use crate::{
    app::{App, actions::ArchiveSort, short_path},
    glass::{Button, Palette, Switch, widgets},
    i18n::K,
};

/// What the tree of folders asked for.
enum TreeEvent {
    /// Show an archive (`None`: all) and a folder of it.
    Select(Option<usize>, Option<String>),
    /// Open or close a folder.
    Toggle(usize, String),
    /// Extract the files under a folder (empty: all) of an archive.
    /// The second value: under their paths (else each file alone).
    Extract(usize, String, bool),
    /// Drag a folder out of the window.
    Drag(usize, String),
    /// Open (`true`) or close a folder (empty: the archive) and all under it.
    ExpandAll(usize, String, bool),
}

/// The subfolders of `node`, indented by `depth`; the open ones with theirs.
#[expect(clippy::too_many_arguments, reason = "the state of one recursive draw")]
fn folder_rows(
    ui: &mut egui::Ui,
    node: &crate::app::actions::FolderNode,
    archive: usize,
    depth: usize,
    expanded: &std::collections::HashSet<(usize, String)>,
    current: (Option<usize>, Option<&str>),
    i18n: &crate::i18n::I18n,
    events: &mut Vec<TreeEvent>,
) {
    for (name, child) in &node.children {
        let open = expanded.contains(&(archive, child.path.clone()));
        ui.horizontal(|ui| {
            #[expect(clippy::cast_precision_loss, reason = "a small depth")]
            ui.add_space(8.0 + depth as f32 * 12.0);
            if child.children.is_empty() {
                ui.add_space(16.0);
            } else if ui
                .add(Button::new(if open { "▾" } else { "▸" }).small().ghost())
                .clicked()
            {
                events.push(TreeEvent::Toggle(archive, child.path.clone()));
            }
            let selected = current == (Some(archive), Some(child.path.as_str()));
            let r = ui
                .selectable_label(selected, format!("📁 {name}"))
                .interact(Sense::click_and_drag())
                .on_hover_text(format!("{} ({})", child.path, child.files));
            if r.clicked() {
                events.push(TreeEvent::Select(Some(archive), Some(child.path.clone())));
            }
            if r.double_clicked() && !child.children.is_empty() {
                events.push(TreeEvent::Toggle(archive, child.path.clone()));
            }
            if r.drag_started() {
                events.push(TreeEvent::Drag(archive, child.path.clone()));
            }
            r.context_menu(|ui| {
                for (k, keep) in [(K::ExtractWithPaths, true), (K::ExtractFilesOnly, false)] {
                    if ui.button(format!("{} ({})", i18n.t(k), child.files)).clicked() {
                        events.push(TreeEvent::Extract(archive, child.path.clone(), keep));
                    }
                }
                if !child.children.is_empty() {
                    ui.separator();
                    if ui.button(i18n.t(K::ExpandAll)).clicked() {
                        events.push(TreeEvent::ExpandAll(archive, child.path.clone(), true));
                    }
                    if ui.button(i18n.t(K::CollapseAll)).clicked() {
                        events.push(TreeEvent::ExpandAll(archive, child.path.clone(), false));
                    }
                }
            });
            ui.label(widgets::muted(ui, child.files.to_string()));
        });
        if open {
            folder_rows(ui, child, archive, depth + 1, expanded, current, i18n, events);
        }
    }
}

/// What the context menu of the rows asked for.
enum RowAction {
    /// Under their paths (else each file alone).
    Extract(bool),
    /// Open with the program of its kind (`true`: the text editor).
    Open(usize, bool),
    CopyPath,
    SelectAll,
}

impl App {
    /// The tools of the archive page, in the toolbar.
    pub(super) fn archive_toolbar(&mut self, ui: &mut egui::Ui) {
        let file = ui.add(Button::new(format!("{} ▾", self.i18n.t(K::File))).ghost());
        egui::Popup::menu(&file).gap(4.0).show(|ui| self.archive_file_menu(ui));
        if ui
            .add(Button::new(self.i18n.t(K::PackArchive)).ghost())
            .on_hover_text(self.i18n.t(K::PackArchiveHover))
            .clicked()
        {
            self.archives.pack.open = true;
        }
        widgets::vsep(ui, 18.0);
        let idle = self.archives.task.is_none();
        let selected = self.archives.selected_rows();
        let label = format!("{} ({})", self.i18n.t(K::ExtractSelected), selected.len());
        if ui
            .add_enabled(idle && !selected.is_empty(), Button::new(label).primary())
            .clicked()
        {
            self.extract_rows(selected, self.archives.keep_folders);
        }
        let shown = self.archives.view.clone();
        let label = format!("{} ({})", self.i18n.t(K::ExtractShown), shown.len());
        if ui
            .add_enabled(idle && !shown.is_empty(), Button::new(label))
            .on_hover_text(self.i18n.t(K::ExtractShownHover))
            .clicked()
        {
            self.extract_rows(shown, self.archives.keep_folders);
        }
        ui.add(Switch::new(
            &mut self.archives.keep_folders,
            self.i18n.t(K::KeepFolders),
        ));
    }

    fn archive_file_menu(&mut self, ui: &mut egui::Ui) {
        use super::title_bar::{RecentPick, recent_menu};
        ui.set_min_width(200.0);
        if ui.button(self.i18n.t(K::OpenArchives)).clicked() {
            self.open_archive_dialog();
        }
        match recent_menu(ui, &self.i18n, K::RecentArchives, &self.s.recent_archives) {
            Some(RecentPick::Clear) => self.s.recent_archives.clear(),
            Some(RecentPick::Open(p)) if p.exists() => self.open_archives(vec![p]),
            Some(RecentPick::Open(p)) => {
                self.log(format!("{}: not found", p.display()));
                self.s.recent_archives.retain(|x| std::path::Path::new(x) != p);
            }
            None => {}
        }
        ui.separator();
        let idle = self.archives.task.is_none();
        if ui
            .add_enabled(
                idle && !self.archives.open.is_empty(),
                egui::Button::new(self.i18n.t(K::CloseAll)),
            )
            .clicked()
        {
            self.close_archive(None);
        }
    }

    /// The open archives, left.
    pub(super) fn archive_sidebar(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        egui::Panel::left("archive_sidebar")
            .resizable(true)
            .default_size(236.0)
            .size_range(180.0..=420.0)
            .frame(egui::Frame::NONE.fill(p.fill).inner_margin(Margin::symmetric(8, 8)))
            .show(ui, |ui| {
                let mut close = None;
                let mut extract = None;
                ui.horizontal(|ui| {
                    widgets::section_label(ui, &format!("  {}", self.i18n.t(K::ArchivesPage).to_uppercase()));
                    if !self.archives.open.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(Button::new("✕").small().ghost())
                                .on_hover_text(self.i18n.t(K::CloseAll))
                                .clicked()
                            {
                                close = Some(None);
                            }
                        });
                    }
                });
                let a = &mut self.archives;
                let total = a.rows.len().to_string();
                if widgets::nav_item(ui, a.scope.is_none(), self.i18n.t(K::All), "", Some(&total)).clicked() {
                    a.scope = None;
                    a.folder = None;
                }
                let mut events = Vec::new();
                egui::ScrollArea::vertical()
                    .id_salt("archives")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, arc) in a.open.iter().enumerate() {
                            let n = a.trees.get(i).map_or(0, |t| t.files).to_string();
                            let dir = arc.path().parent().map(short_path).unwrap_or_default();
                            let active = a.scope == Some(i) && a.folder.is_none();
                            let r = widgets::nav_item(ui, active, &short_path(arc.path()), &dir, Some(&n))
                                .on_hover_text(arc.path().display().to_string());
                            if r.clicked() {
                                events.push(TreeEvent::Select(Some(i), None));
                            }
                            if r.middle_clicked() {
                                close = Some(Some(i));
                            }
                            r.context_menu(|ui| {
                                for (k, keep) in [(K::ExtractWithPaths, true), (K::ExtractFilesOnly, false)] {
                                    if ui.button(format!("{} ({n})", self.i18n.t(k))).clicked() {
                                        events.push(TreeEvent::Extract(i, String::new(), keep));
                                    }
                                }
                                ui.separator();
                                if ui.button(self.i18n.t(K::ExpandAll)).clicked() {
                                    events.push(TreeEvent::ExpandAll(i, String::new(), true));
                                }
                                if ui.button(self.i18n.t(K::CollapseAll)).clicked() {
                                    events.push(TreeEvent::ExpandAll(i, String::new(), false));
                                }
                                ui.separator();
                                if ui.button(self.i18n.t(K::ShowInFolder)).clicked() {
                                    let _ = crate::reveal::reveal_file(arc.path());
                                }
                                if ui.button(self.i18n.t(K::Close)).clicked() {
                                    close = Some(Some(i));
                                }
                            });
                            if let Some(tree) = a.trees.get(i) {
                                let current = (a.scope, a.folder.as_deref());
                                folder_rows(ui, tree, i, 0, &a.expanded, current, &self.i18n, &mut events);
                            }
                        }
                    });
                for e in events {
                    match e {
                        TreeEvent::Select(scope, folder) => {
                            a.scope = scope;
                            a.folder = folder;
                        }
                        TreeEvent::Toggle(i, path) => {
                            if !a.expanded.remove(&(i, path.clone())) {
                                a.expanded.insert((i, path));
                            }
                        }
                        TreeEvent::Extract(i, path, keep) => extract = Some((a.rows_under(i, &path), keep)),
                        TreeEvent::ExpandAll(i, path, open) => a.expand_all(i, &path, open),
                        TreeEvent::Drag(i, path) => {
                            a.drag_out = Some(crate::app::actions::DragOut {
                                rows: a.rows_under(i, &path),
                                folder: Some(path),
                            });
                        }
                    }
                }
                if let Some(i) = close {
                    self.close_archive(i);
                }
                if let Some((rows, keep)) = extract {
                    self.extract_rows(rows, keep);
                }
            });
    }

    /// Counts and progress, bottom.
    pub(super) fn archive_status(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("archive_status")
            .exact_size(26.0)
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(12, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let a = &self.archives;
                    ui.label(widgets::muted(
                        ui,
                        format!(
                            "{} {} · {} {} · {} {}",
                            a.rows.len(),
                            self.i18n.t(K::Files).to_lowercase(),
                            a.view.len(),
                            self.i18n.t(K::ReplaceShown).to_lowercase(),
                            a.selected.len(),
                            self.i18n.t(K::ReplaceSelected).to_lowercase(),
                        ),
                    ));
                    if let Some(t) = &a.task {
                        let done = t.done.load(Ordering::Relaxed);
                        #[expect(clippy::cast_precision_loss, reason = "a fraction")]
                        let frac = done as f32 / t.total.max(1) as f32;
                        ui.add_space(8.0);
                        ui.label(format!("{} {done}/{}", t.label, t.total));
                        widgets::progress(ui, frac, 160.0);
                        self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    } else if let Some(l) = self.log.last() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(Label::new(widgets::muted(ui, crate::app::one_line(&l))).truncate());
                        });
                    }
                });
            });
    }

    /// Search and the table of files.
    pub(super) fn archive_main(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        if self.archives.open.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(self.i18n.t(K::ArchivesEmpty)).size(16.0).color(p.text2));
            });
            return;
        }
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let a = &mut self.archives;
                    widgets::search_field(ui, &mut a.search, self.i18n.t(K::Search), 320.0);
                    ui.checkbox(&mut a.regex, self.i18n.t(K::UseRegex));
                    if let Some(e) = &a.view_error {
                        ui.colored_label(p.danger, crate::app::preview(e, 120)).on_hover_text(e);
                    }
                });
            });
        self.archives.refresh_view();
        self.archive_table(ui, &p);
    }

    fn archive_table(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let (up, down, all) = self.ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.modifiers.command && i.key_pressed(egui::Key::A),
            )
        });
        let a = &mut self.archives;
        if all && !self.ctx.egui_wants_keyboard_input() {
            a.selected = a.view.iter().copied().collect();
        }
        if (up || down)
            && !self.ctx.egui_wants_keyboard_input()
            && let Some(cur) = a.anchor.and_then(|r| a.view.iter().position(|&v| v == r))
        {
            let next = if up {
                cur.saturating_sub(1)
            } else {
                (cur + 1).min(a.view.len() - 1)
            };
            a.selected.clear();
            a.selected.insert(a.view[next]);
            a.anchor = Some(a.view[next]);
        }

        let mut clicked: Option<(usize, egui::Modifiers)> = None;
        let mut dragged = None;
        let mut sort = None;
        let mut action = None;
        let n_selected = a.selected.len();
        let i18n = &self.i18n;
        let head = |t: &str, k: ArchiveSort| {
            let arrow = match (a.sort.0 == k, a.sort.1) {
                (false, _) => "",
                (true, false) => " ↑",
                (true, true) => " ↓",
            };
            RichText::new(format!("{t}{arrow}")).size(11.5).strong().color(p.text3)
        };
        let heads = [
            (head(i18n.t(K::FilePath), ArchiveSort::Path), ArchiveSort::Path),
            (head(i18n.t(K::FileSize), ArchiveSort::Size), ArchiveSort::Size),
            (head(i18n.t(K::Archive), ArchiveSort::Archive), ArchiveSort::Archive),
        ];
        let names: Vec<String> = a.open.iter().map(|x| short_path(x.path())).collect();
        let mut table = TableBuilder::new(ui);
        if std::mem::take(&mut a.scroll_top) {
            table = table.scroll_to_row(0, Some(Align::TOP));
        }
        table
            .id_salt("archive_table")
            .striped(false)
            .resizable(true)
            .sense(Sense::click_and_drag())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(200.0).clip(true))
            .column(Column::initial(90.0).at_least(60.0))
            .column(Column::initial(200.0).at_least(80.0).clip(true))
            .header(22.0, |mut h| {
                for (text, key) in heads {
                    let (_, r) = h.col(|ui| {
                        ui.add(Label::new(text).selectable(false));
                    });
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        sort = Some(key);
                    }
                }
            })
            .body(|body| {
                body.rows(24.0, a.view.len(), |mut row| {
                    let id = a.view[row.index()];
                    let r = &a.rows[id];
                    row.set_selected(a.selected.contains(&id));
                    let cell = |ui: &mut egui::Ui, t: RichText| {
                        ui.add(Label::new(t).selectable(false).truncate());
                    };
                    row.col(|ui| cell(ui, RichText::new(&r.path).color(p.text)));
                    row.col(|ui| cell(ui, RichText::new(human_bytes(r.size)).color(p.text2)));
                    row.col(|ui| cell(ui, RichText::new(&names[r.archive]).color(p.text3)));
                    let resp = row.response();
                    if resp.drag_started() {
                        dragged = Some(id);
                    }
                    if resp.clicked() {
                        clicked = Some((id, super::table::click_modifiers(&resp.ctx)));
                    }
                    if resp.secondary_clicked() && !a.selected.contains(&id) {
                        clicked = Some((id, egui::Modifiers::NONE));
                    }
                    resp.context_menu(|ui| {
                        let suffix = format!(" ({})", n_selected.max(1));
                        for (k, keep) in [(K::ExtractWithPaths, true), (K::ExtractFilesOnly, false)] {
                            if ui.button(format!("{}{suffix}", i18n.t(k))).clicked() {
                                action = Some(RowAction::Extract(keep));
                            }
                        }
                        ui.separator();
                        if ui.button(i18n.t(K::OpenWithDefault)).clicked() {
                            action = Some(RowAction::Open(id, false));
                        }
                        if ui.button(i18n.t(K::OpenInTextEditor)).clicked() {
                            action = Some(RowAction::Open(id, true));
                        }
                        ui.separator();
                        if ui.button(format!("{}{suffix}", i18n.t(K::CopyPath))).clicked() {
                            action = Some(RowAction::CopyPath);
                        }
                        if ui.button(i18n.t(K::SelectAll)).on_hover_text("Ctrl+A").clicked() {
                            action = Some(RowAction::SelectAll);
                        }
                    });
                });
            });
        if let Some(k) = sort {
            a.sort_by(k);
        }
        // Dragged out of the window: the selected files, or the one dragged.
        if let Some(id) = dragged {
            if !a.selected.contains(&id) {
                a.selected.clear();
                a.selected.insert(id);
                a.anchor = Some(id);
            }
            a.drag_out = Some(crate::app::actions::DragOut {
                rows: a.selected_rows(),
                folder: None,
            });
        }
        if let Some((id, m)) = clicked {
            if m.shift
                && let Some(anchor) = a.anchor
                && let (Some(x), Some(y)) = (
                    a.view.iter().position(|&v| v == anchor),
                    a.view.iter().position(|&v| v == id),
                )
            {
                a.selected = a.view[x.min(y)..=x.max(y)].iter().copied().collect();
            } else if m.command {
                if !a.selected.remove(&id) {
                    a.selected.insert(id);
                }
                a.anchor = Some(id);
            } else {
                a.selected.clear();
                a.selected.insert(id);
                a.anchor = Some(id);
            }
        }
        match action {
            Some(RowAction::Extract(keep)) => {
                let rows = self.archives.selected_rows();
                self.extract_rows(rows, keep);
            }
            Some(RowAction::CopyPath) => {
                let a = &self.archives;
                let text: Vec<&str> = a.selected_rows().iter().map(|&i| a.rows[i].path.as_str()).collect();
                self.ctx.copy_text(text.join("\n"));
            }
            Some(RowAction::Open(id, text)) => self.open_row_with(id, text),
            Some(RowAction::SelectAll) => {
                self.archives.selected = self.archives.view.iter().copied().collect();
            }
            None => {}
        }
    }

    /// The preview of the file selected (the last clicked), right.
    pub(super) fn archive_preview_panel(&mut self, ui: &mut egui::Ui) {
        let a = &self.archives;
        let Some(id) = a.anchor.filter(|id| a.selected.len() == 1 && a.selected.contains(id)) else {
            return;
        };
        self.ensure_preview(id);
        let p = Palette::get(&self.ctx);
        let mut open = None;
        egui::Panel::right("archive_preview")
            .resizable(true)
            .default_size(380.0)
            .size_range(240.0..=900.0)
            .frame(egui::Frame::NONE.fill(p.fill).inner_margin(Margin::symmetric(10, 8)))
            .show(ui, |ui| {
                let a = &self.archives;
                let Some(row) = a.rows.get(id) else { return };
                ui.add(Label::new(RichText::new(short_path(std::path::Path::new(&row.path))).strong()).truncate())
                    .on_hover_text(&row.path);
                ui.horizontal(|ui| {
                    ui.label(widgets::muted(ui, human_bytes(row.size)));
                    if ui.add(Button::new(self.i18n.t(K::OpenWithDefault)).small()).clicked() {
                        open = Some(false);
                    }
                    if ui.add(Button::new(self.i18n.t(K::OpenInTextEditor)).small()).clicked() {
                        open = Some(true);
                    }
                });
                ui.separator();
                let Some((_, preview)) = &a.preview else { return };
                use crate::app::actions::Preview;
                match preview {
                    Preview::Text { text, cut, encoding } => {
                        ui.label(widgets::muted(
                            ui,
                            if *cut {
                                format!("{encoding} · {}", self.i18n.t(K::PreviewCut))
                            } else {
                                encoding.clone()
                            },
                        ));
                        egui::ScrollArea::both()
                            .id_salt("preview_text")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add(
                                    Label::new(RichText::new(text.as_str()).monospace().size(12.0)).selectable(true),
                                );
                            });
                    }
                    Preview::Image(tex) => {
                        let [w, h] = tex.resolution();
                        ui.label(widgets::muted(ui, format!("{w} × {h}")));
                        egui::ScrollArea::both().id_salt("preview_image").show(ui, |ui| {
                            ui.add(
                                egui::Image::new(tex)
                                    .max_width(ui.available_width())
                                    .maintain_aspect_ratio(true),
                            );
                        });
                    }
                    Preview::Hex(hex) | Preview::Error(hex) => {
                        egui::ScrollArea::both()
                            .id_salt("preview_hex")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add(Label::new(RichText::new(hex.as_str()).monospace().size(11.5)).selectable(true));
                            });
                    }
                    Preview::TooLarge => {
                        ui.label(widgets::muted(ui, self.i18n.t(K::PreviewTooLarge)));
                    }
                }
            });
        if let Some(text) = open {
            self.open_row_with(id, text);
        }
    }

    /// The window that packs a folder, or the ticked files of it.
    pub(super) fn pack_window(&mut self) {
        if !self.archives.pack.open {
            return;
        }
        let mut open = true;
        let (mut pick, mut run, mut browse_out) = (false, false, false);
        let shown = self.archives.pack_shown();
        let busy = self.archives.task.is_some();
        let ctx = self.ctx.clone();
        let i18n = &self.i18n;
        let p = &mut self.archives.pack;
        egui::Window::new(i18n.t(K::PackArchive))
            .open(&mut open)
            .collapsible(false)
            .default_size([560.0, 520.0])
            .show(&ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(i18n.t(K::PackSource));
                    let src = p.source.as_ref().map(|s| s.display().to_string()).unwrap_or_default();
                    ui.label(widgets::muted(ui, src));
                    pick = ui.add(Button::new(i18n.t(K::Browse)).small()).clicked();
                });
                ui.horizontal(|ui| {
                    widgets::search_field(ui, &mut p.search, i18n.t(K::Search), 260.0);
                    ui.checkbox(&mut p.regex, i18n.t(K::UseRegex));
                });
                let shown = match &shown {
                    Ok(s) => s.as_slice(),
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                        &[][..]
                    }
                };
                ui.horizontal(|ui| {
                    ui.label(widgets::muted(
                        ui,
                        format!("{}/{} {}", p.chosen.len(), p.files.len(), i18n.t(K::PackChosen)),
                    ));
                    if ui.add(Button::new(i18n.t(K::TickShown)).small()).clicked() {
                        p.chosen.extend(shown.iter().copied());
                    }
                    if ui.add(Button::new(i18n.t(K::UntickShown)).small()).clicked() {
                        for i in shown {
                            p.chosen.remove(i);
                        }
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("pack_files")
                    .max_height(260.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, 20.0, shown.len(), |ui, range| {
                        for &i in &shown[range] {
                            let mut on = p.chosen.contains(&i);
                            if ui.checkbox(&mut on, &p.files[i].name).changed() {
                                if on {
                                    p.chosen.insert(i);
                                } else {
                                    p.chosen.remove(&i);
                                }
                            }
                        }
                    });
                ui.separator();
                egui::Grid::new("pack_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(i18n.t(K::PackFormat));
                        let before = p.format;
                        egui::ComboBox::from_id_salt("pack_format")
                            .selected_text(p.format.label())
                            .show_ui(ui, |ui| {
                                for f in Format::ALL {
                                    ui.selectable_value(&mut p.format, f, f.label());
                                }
                            });
                        if before != p.format {
                            // Keep the output's extension in step.
                            let out = std::path::Path::new(&p.out).with_extension(p.format.extension());
                            p.out = out.display().to_string();
                        }
                        ui.end_row();
                        ui.label(i18n.t(K::PackCompress));
                        ui.checkbox(&mut p.compress, "");
                        ui.end_row();
                        ui.label(i18n.t(K::PackOutput));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut p.out).desired_width(320.0));
                            browse_out = ui.add(Button::new(i18n.t(K::Browse)).small()).clicked();
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = !busy && !p.chosen.is_empty() && !p.out.trim().is_empty();
                    run = ui.add_enabled(ready, Button::new(i18n.t(K::Pack)).primary()).clicked();
                });
            });
        self.archives.pack.open = open;
        if pick {
            self.pack_pick_source();
        }
        if browse_out {
            let p = &mut self.archives.pack;
            let ext = p.format.extension();
            if let Some(f) = rfd::FileDialog::new()
                .add_filter(ext, &[ext])
                .set_file_name(
                    std::path::Path::new(&p.out)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
                .save_file()
            {
                p.out = f.display().to_string();
            }
        }
        if run {
            self.pack_run();
        }
    }
}

/// `1.2 MiB`.
fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    #[expect(clippy::cast_precision_loss, reason = "for display")]
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}
