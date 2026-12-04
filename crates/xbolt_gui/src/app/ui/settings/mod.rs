//! The settings window, after d-merge's: tabs of sections.
//!
//! ```text
//! ┌ Settings ─────────────────────────────────────┐
//! │ [Games] [Services] [Display]                   │
//! │ Games:    per game languages, folders, vocab.  │
//! │ Services:  translation services and limits     │
//! │ Display:   UI language, theme, glass, font, bg │
//! └────────────────────────────────────────────────┘
//! ```

mod about;
mod display;
mod games;
mod providers;
mod theme_editor;

pub(crate) use self::theme_editor::ThemeEditor;
use crate::{
    app::App,
    glass::{Button, widgets},
    i18n::K,
};

/// Spacing of the settings grids.
const GRID_SPACING: [f32; 2] = [12.0, 8.0];

/// A tab of the settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Games,
    Providers,
    Display,
    About,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Games, Self::Providers, Self::Display, Self::About];

    const fn key(self) -> K {
        match self {
            Self::Games => K::Games,
            Self::Providers => K::Providers,
            Self::Display => K::Display,
            Self::About => K::About,
        }
    }
}

impl App {
    pub(in crate::app) fn settings_window(&mut self) {
        let mut open = self.show_settings;
        let ctx = self.ctx.clone();
        egui::Window::new(self.t(K::Settings).to_owned())
            .open(&mut open)
            .default_size([660.0, 560.0])
            .collapsible(false)
            .resizable(true)
            .show(&ctx, |ui| {
                let labels: Vec<&str> = Tab::ALL.iter().map(|t| self.i18n.t(t.key())).collect();
                let mut i = Tab::ALL.iter().position(|t| *t == self.settings_tab).unwrap_or(0);
                ui.vertical_centered(|ui| widgets::segmented(ui, "settings_tab", &mut i, &labels, false));
                self.settings_tab = Tab::ALL[i];
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .id_salt("settings_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.settings_tab {
                        Tab::Games => self.games_tab(ui),
                        Tab::Providers => self.providers_tab(ui),
                        Tab::Display => self.display_tab(ui),
                        Tab::About => self.about_tab(ui),
                    });
            });
        if self.show_settings && !open {
            self.persist();
        }
        self.show_settings = open;
    }
}

/// `[ text edit ][Browse][✕]`. Returns whether a new path was picked or cleared.
fn path_row(ui: &mut egui::Ui, value: &mut String, browse: &str, filter: (&str, &[&str])) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(value).desired_width(300.0));
        if ui.add(Button::new(browse).small()).clicked()
            && let Some(p) = rfd::FileDialog::new().add_filter(filter.0, filter.1).pick_file()
        {
            *value = p.display().to_string();
            changed = true;
        }
        if ui.add(Button::new("✕").small().ghost()).clicked() {
            value.clear();
            changed = true;
        }
    });
    changed
}
