//! Find and replace in the translations of the current file, by text or by
//! regular expression, in every string, the strings shown, or the selected.
//!
//! ```text
//! ┌ Replace ────────────────────────────────────┐
//! │ Find     [ (\d+) gold          ]             │
//! │ Replace  [ $1 ゴールド          ]             │
//! │ [x] Regex  [ ] Match case                    │
//! │ In  [All | Shown | Selected]                 │
//! │ 12 strings match        [Replace all]        │
//! └──────────────────────────────────────────────┘
//! ```

use xbolt_core::Status;

use crate::{
    app::App,
    glass::{Button, widgets},
    i18n::K,
};

/// Which strings a replacement goes through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Every string of the file.
    #[default]
    All,
    /// The strings the table shows (search and status filter).
    Shown,
    /// The selected rows.
    Selected,
}

/// The state of the replace window.
#[derive(Default)]
pub(crate) struct Replace {
    pub open: bool,
    find: String,
    with: String,
    regex: bool,
    case: bool,
    scope: Scope,
    /// The matches counted for (inputs, document, generation), or the
    /// pattern's error.
    count: Option<(CountKey, Result<usize, String>)>,
}

type CountKey = (String, bool, bool, Scope, usize, u64, usize);

/// `find` as a regular expression: as written (`regex`) or literal.
pub(crate) fn pattern(find: &str, regex: bool, case: bool) -> Result<regex::Regex, String> {
    let src = if regex { find.to_owned() } else { regex::escape(find) };
    regex::RegexBuilder::new(&src)
        .case_insensitive(!case)
        .multi_line(true)
        .build()
        .map_err(|e| e.to_string())
}

/// `text` with the matches of `re` replaced: `$1`, `${name}` refer to groups
/// when `expand`, else `with` is taken as it is.
pub(crate) fn replace_in(text: &str, re: &regex::Regex, with: &str, expand: bool) -> Option<String> {
    if !re.is_match(text) {
        return None;
    }
    let out = if expand {
        re.replace_all(text, with)
    } else {
        re.replace_all(text, regex::NoExpand(with))
    };
    (out != text).then(|| out.into_owned())
}

impl App {
    /// The strings of the current file in `scope`.
    fn replace_ids(&self, scope: Scope) -> Vec<usize> {
        match scope {
            Scope::All => (0..self.docs.get(self.cur).map_or(0, |d| d.entries.len())).collect(),
            Scope::Shown => self.view.clone(),
            Scope::Selected => self.marked_ids(),
        }
    }

    /// Opens the replace window (Ctrl+H).
    pub(crate) fn open_replace(&mut self) {
        self.replace.open = true;
    }

    pub(in crate::app) fn replace_window(&mut self) {
        if !self.replace.open {
            return;
        }
        let mut open = true;
        let mut run = false;
        let ctx = self.ctx.clone();
        let key: CountKey = (
            self.replace.find.clone(),
            self.replace.regex,
            self.replace.case,
            self.replace.scope,
            self.cur,
            self.generation,
            self.marked.len(),
        );
        if self.replace.count.as_ref().is_none_or(|(k, _)| *k != key) {
            let count = if self.replace.find.is_empty() {
                Ok(0)
            } else {
                pattern(&self.replace.find, self.replace.regex, self.replace.case).map(|re| {
                    let doc = &self.docs.get(self.cur);
                    self.replace_ids(self.replace.scope)
                        .into_iter()
                        .filter(|&i| doc.is_some_and(|d| re.is_match(&d.entries[i].dest)))
                        .count()
                })
            };
            self.replace.count = Some((key, count));
        }
        let i18n = &self.i18n;
        let r = &mut self.replace;
        egui::Window::new(i18n.t(K::Replace))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(&ctx, |ui| {
                egui::Grid::new("replace_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(i18n.t(K::Find));
                        ui.add(
                            egui::TextEdit::singleline(&mut r.find)
                                .desired_width(260.0)
                                .code_editor(),
                        );
                        ui.end_row();
                        ui.label(i18n.t(K::ReplaceWith));
                        ui.add(
                            egui::TextEdit::singleline(&mut r.with)
                                .desired_width(260.0)
                                .code_editor(),
                        )
                        .on_hover_text(i18n.t(K::ReplaceWithHover));
                        ui.end_row();
                    });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut r.regex, i18n.t(K::UseRegex));
                    ui.checkbox(&mut r.case, i18n.t(K::MatchCase));
                });
                ui.horizontal(|ui| {
                    ui.label(i18n.t(K::ReplaceIn));
                    let scopes = [Scope::All, Scope::Shown, Scope::Selected];
                    let labels = [i18n.t(K::All), i18n.t(K::ReplaceShown), i18n.t(K::ReplaceSelected)];
                    let mut i = scopes.iter().position(|s| *s == r.scope).unwrap_or(0);
                    widgets::segmented(ui, "replace_scope", &mut i, &labels, true);
                    r.scope = scopes[i];
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let n = match r.count.as_ref().map(|(_, c)| c) {
                        Some(Ok(n)) => {
                            ui.label(widgets::muted(ui, format!("{n} {}", i18n.t(K::ReplaceMatches))));
                            *n
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ui.visuals().error_fg_color, e);
                            0
                        }
                        None => 0,
                    };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        run = ui
                            .add_enabled(n > 0, Button::new(i18n.t(K::ReplaceAll)).primary())
                            .on_hover_text(i18n.t(K::ReplaceAllHover))
                            .clicked();
                    });
                });
            });
        self.replace.open = open;
        if run {
            self.run_replace();
        }
    }

    /// Replaces in the translations of the scope. Locked and validated
    /// strings are left as they are, as by every batch action.
    fn run_replace(&mut self) {
        let r = &self.replace;
        let re = match pattern(&r.find, r.regex, r.case) {
            Ok(re) => re,
            Err(e) => {
                self.notify(e);
                return;
            }
        };
        let (with, expand) = (r.with.clone(), r.regex);
        let ids = self.replace_ids(r.scope);
        let Some(doc) = self.docs.get_mut(self.cur) else { return };
        let (mut changed, mut skipped) = (0, 0);
        for i in ids {
            let e = &mut doc.entries[i];
            let Some(new) = replace_in(&e.dest, &re, &with, expand) else {
                continue;
            };
            if !e.is_open() {
                skipped += 1;
                continue;
            }
            let status = if e.status == Status::Untranslated {
                Status::Translated
            } else {
                e.status
            };
            e.set_translation(new, status);
            changed += 1;
        }
        self.generation += 1;
        self.suggestions = None;
        let mut msg = format!("{}: {changed}", self.t(K::Replace));
        if skipped > 0 {
            msg.push_str(&format!(" ({skipped} {})", self.t(K::ReplaceSkippedLocked)));
        }
        self.notify(msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_literally_or_with_groups() {
        let re = pattern("(\\d+) gold", true, false).unwrap();
        assert_eq!(
            replace_in("Take 12 Gold, 3 gold", &re, "$1 ゴールド", true).as_deref(),
            Some("Take 12 ゴールド, 3 ゴールド")
        );
        // Literal: the dot and `$1` mean themselves.
        let re = pattern("a.b", false, true).unwrap();
        assert_eq!(replace_in("a.b axb", &re, "$1", false).as_deref(), Some("$1 axb"));
        assert!(pattern("a.b", false, true).unwrap().find("A.B").is_none());
        assert!(replace_in("none", &re, "x", false).is_none());
        assert!(pattern("(", true, true).is_err());
    }
}
