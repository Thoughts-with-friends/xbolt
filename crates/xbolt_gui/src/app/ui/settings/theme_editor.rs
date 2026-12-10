//! The theme editor, after d-merge's:
//!
//! ```text
//! ┌─ Theme Editor ─────────────────────────────────┐
//! │  Preset:  [ocean           ▼] [Load] [⟳] [📁]  │
//! │  Save as: [my_ocean        ] [Save]             │
//! │  Status:  Saved "my_ocean".                     │
//! ├────────────────────────────────────────────────┤
//! │  ▼ Accents    accent [■] #0a84ff                │
//! │  ▶ Text                                         │
//! │  ▶ Glass …                                      │
//! └────────────────────────────────────────────────┘
//! ```
//!
//! Edits are previewed live; closing without saving restores the selected theme.

use egui::{Color32, RichText};

use crate::{
    app::App,
    glass::{Button, PRESETS, Palette, Switch, widgets},
    i18n::K,
};

/// The theme editor's state.
pub(crate) struct ThemeEditor {
    /// Built-in and user themes.
    names: Vec<String>,
    selected: usize,
    editing: Palette,
    save_name: String,
    /// A message, and whether it is an error.
    status: (String, bool),
}

impl ThemeEditor {
    pub(crate) fn new(current: &str, palette: Palette) -> Self {
        let names = Self::names();
        let selected = names.iter().position(|n| n == current).unwrap_or(0);
        let save_name = if PRESETS.contains(&current) {
            format!("my_{current}")
        } else {
            current.to_owned()
        };
        Self {
            names,
            selected,
            editing: palette,
            save_name,
            status: (String::new(), false),
        }
    }

    fn names() -> Vec<String> {
        PRESETS
            .iter()
            .map(|s| (*s).to_owned())
            .chain(Palette::user_themes())
            .collect()
    }

    fn load(&mut self, ctx: &egui::Context) {
        let Some(name) = self.names.get(self.selected).cloned() else {
            return;
        };
        match Palette::load(&name) {
            Ok((light, dark)) => {
                self.editing = if ctx.theme() == egui::Theme::Dark { dark } else { light };
                self.save_name = if PRESETS.contains(&name.as_str()) {
                    format!("my_{name}")
                } else {
                    name.clone()
                };
                self.status = (format!("Loaded \"{name}\"."), false);
            }
            Err(e) => self.status = (e, true),
        }
    }

    fn reload_dir(&mut self) {
        let cur = self.names.get(self.selected).cloned();
        self.names = Self::names();
        self.selected = cur.and_then(|c| self.names.iter().position(|n| *n == c)).unwrap_or(0);
        self.status = ("Directory reloaded.".into(), false);
    }
}

/// Opens a directory in the file manager.
fn open_dir(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(dir).spawn().map(drop)
}

impl App {
    pub(in crate::app) fn theme_editor_window(&mut self) {
        let Some(mut ed) = self.theme_editor.take() else { return };
        let before = ed.editing;
        let mut open = true;
        let mut saved = None;
        let ctx = self.ctx.clone();
        egui::Window::new(self.t(K::ThemeEdit).trim_end_matches('…').to_owned())
            .open(&mut open)
            .default_width(380.0)
            .default_height(560.0)
            .min_width(300.0)
            .resizable(true)
            .collapsible(false)
            .show(&ctx, |ui| saved = theme_editor_ui(ui, &mut ed, &self.i18n));
        if ed.editing != before {
            // Live preview.
            Palette::install(&self.ctx, ed.editing, ed.editing, self.s.display.glass_opacity);
        }
        if let Some(name) = saved {
            // The editor stays open; the saved theme becomes the selected one.
            self.s.display.theme = name;
            self.applied_display = None;
            Palette::install(&self.ctx, ed.editing, ed.editing, self.s.display.glass_opacity);
        }
        if open {
            self.theme_editor = Some(ed);
        } else {
            // Restore the selected theme.
            self.applied_display = None;
        }
    }
}

/// The editor's contents. Returns the name of a theme just saved.
fn theme_editor_ui(ui: &mut egui::Ui, ed: &mut ThemeEditor, i18n: &crate::i18n::I18n) -> Option<String> {
    let p = Palette::get(ui.ctx());
    let mut saved = None;
    egui::Grid::new("theme_editor_head")
        .num_columns(2)
        .spacing([8.0, 8.0])
        .show(ui, |ui| {
            ui.label(i18n.t(K::Preset));
            ui.horizontal(|ui| {
                let names = &ed.names;
                let mut sel = ed.selected;
                egui::ComboBox::from_id_salt("theme_editor_preset")
                    .width(180.0)
                    .selected_text(names.get(sel).map_or("", String::as_str))
                    .show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut sel, i, n);
                        }
                    });
                let changed = sel != ed.selected;
                ed.selected = sel;
                if changed || ui.add(Button::new(i18n.t(K::Load)).small()).clicked() {
                    ed.load(ui.ctx());
                }
                if ui
                    .add(Button::new("⟳").small().ghost())
                    .on_hover_text(i18n.t(K::Reload))
                    .clicked()
                {
                    ed.reload_dir();
                }
                if ui
                    .add(Button::new("📁").small().ghost())
                    .on_hover_text(crate::paths::themes_dir().display().to_string())
                    .clicked()
                    && let Err(e) = open_dir(&crate::paths::themes_dir())
                {
                    ed.status = (e.to_string(), true);
                }
            });
            ui.end_row();

            ui.label(i18n.t(K::SaveAs));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut ed.save_name).desired_width(180.0));
                if ui.add(Button::new(i18n.t(K::Save)).small().primary()).clicked() {
                    let name = ed.save_name.trim().to_owned();
                    if name.is_empty() || PRESETS.contains(&name.as_str()) {
                        ed.status = ("Choose a name other than the built-in themes.".into(), true);
                    } else {
                        match ed.editing.save(&name) {
                            Ok(_) => {
                                ed.names = ThemeEditor::names();
                                ed.selected = ed.names.iter().position(|n| *n == name).unwrap_or(0);
                                ed.status = (format!("Saved \"{name}\"."), false);
                                saved = Some(name);
                            }
                            Err(e) => ed.status = (e, true),
                        }
                    }
                }
            });
            ui.end_row();

            ui.label(i18n.t(K::Status));
            let color = if ed.status.1 { p.danger } else { p.ok };
            ui.label(RichText::new(&ed.status.0).color(color));
            ui.end_row();
        });
    widgets::hline(ui);
    ui.add_space(4.0);

    // Fills the window: its height is the user's, not the content's.
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add(Switch::new(&mut ed.editing.dark, "Dark"));
        ui.add_space(4.0);
        let mut colors = ed.editing.colors_mut();
        for (k, (title, fields)) in Palette::GROUPS.iter().enumerate() {
            egui::CollapsingHeader::new(*title).default_open(k == 0).show(ui, |ui| {
                egui::Grid::new(("theme_group", k))
                    .num_columns(3)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        for (name, doc, c) in colors.iter_mut().filter(|(n, _, _)| fields.contains(n)) {
                            ui.label(*name).on_hover_text(*doc);
                            color_edit(ui, c);
                            ui.label(RichText::new(Palette::hex(**c)).monospace().size(11.5).color(p.text2));
                            ui.end_row();
                        }
                    });
            });
            ui.add_space(2.0);
        }
    });
    saved
}

fn color_edit(ui: &mut egui::Ui, c: &mut Color32) -> bool {
    ui.color_edit_button_srgba(c).changed()
}
