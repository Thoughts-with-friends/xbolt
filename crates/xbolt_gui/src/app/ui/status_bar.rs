//! The status bar: activity, counts, progress, the last log line.

use std::sync::atomic::Ordering;

use egui::{Align, Layout, Margin, RichText};

use xbolt_core::Status;

use crate::{
    app::{App, one_line, status_color, status_key},
    glass::{Palette, widgets},
    i18n::K,
};

impl App {
    /// Entries per status ([`Status::ALL`] order) of the current document.
    pub(super) fn status_counts(&mut self) -> Option<[usize; 6]> {
        let doc = self.docs.get(self.cur)?;
        let key = (self.cur, self.generation);
        if let Some((k, c)) = self.counts
            && k == key
        {
            return Some(c);
        }
        let mut c = [0; 6];
        for e in &doc.entries {
            if let Some(i) = Status::ALL.iter().position(|s| *s == e.status) {
                c[i] += 1;
            }
        }
        self.counts = Some((key, c));
        Some(c)
    }

    /// The share of each status as a stacked bar (like xTranslator's), with percentages.
    fn status_shares(&self, ui: &mut egui::Ui, p: &Palette, counts: [usize; 6]) {
        let total: usize = counts.iter().sum();
        // Done first, untranslated last.
        let parts: Vec<(usize, egui::Color32)> = [4, 1, 5, 2, 3, 0]
            .iter()
            .map(|&i| (counts[i], status_color(Status::ALL[i], p)))
            .collect();
        let pct = |n: usize| {
            #[expect(clippy::cast_precision_loss, reason = "a percentage")]
            let v = if total == 0 {
                0.0
            } else {
                n as f32 * 100.0 / total as f32
            };
            v
        };
        let r = widgets::stacked_bar(ui, &parts, 220.0, 8.0);
        r.on_hover_ui(|ui| {
            egui::Grid::new("status_shares")
                .num_columns(3)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for (s, n) in Status::ALL.iter().zip(counts) {
                        ui.horizontal(|ui| {
                            widgets::dot(ui, status_color(*s, p), false);
                            ui.label(self.i18n.t(status_key(*s)));
                        });
                        ui.label(n.to_string());
                        ui.label(format!("{:.1}%", pct(n)));
                        ui.end_row();
                    }
                });
        });
        let done = total - counts[0];
        ui.label(
            RichText::new(format!("{:.1}%  {done}/{total}", pct(done)))
                .size(11.5)
                .color(p.text2),
        );
        // The main statuses, as xTranslator shows them (a count: few strings round to 0%).
        for (k, s) in [(2, Status::Machine), (3, Status::Partial)] {
            if counts[k] > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} {} ({:.1}%)",
                        self.i18n.t(status_key(s)),
                        counts[k],
                        pct(counts[k])
                    ))
                    .size(11.5)
                    .color(status_color(s, p)),
                );
            }
        }
    }

    /// The encoding and line endings of the current document; a click offers
    /// to read it again in another encoding.
    fn encoding_menu(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let Some(doc) = self.docs.get(self.cur) else { return };
        let forced = doc.forced_encoding;
        let text = format!("{} · {}", doc.encoding, doc.newlines.label());
        let hover = format!(
            "{}: {}{}\n{}: {}",
            self.i18n.t(K::Encoding),
            doc.encoding,
            if forced.is_some() { " ✎" } else { "" },
            self.i18n.t(K::LineEndings),
            doc.newlines.label()
        );
        let r = ui.add(
            egui::Label::new(
                RichText::new(text)
                    .size(11.5)
                    .color(if forced.is_some() { p.accent } else { p.text2 }),
            )
            .selectable(false)
            .sense(egui::Sense::click()),
        );
        let r = r.on_hover_text(hover);
        let mut choice = None;
        egui::Popup::menu(&r).gap(4.0).show(|ui| {
            ui.set_min_width(220.0);
            ui.label(RichText::new(self.i18n.t(K::ReopenWithEncoding)).strong());
            ui.label(widgets::muted(ui, self.i18n.t(K::ReopenHover)));
            ui.separator();
            if ui.radio(forced.is_none(), self.i18n.t(K::AutoDetect)).clicked() {
                choice = Some(None);
            }
            for e in xbolt_core::text::ENCODINGS {
                if ui.radio(forced == Some(*e), e.name()).clicked() {
                    choice = Some(Some(*e));
                }
            }
        });
        if let Some(c) = choice {
            self.reopen_with_encoding(self.cur, c);
        }
    }

    /// The encoding the next save writes; a click chooses another, when the
    /// kind of file allows it (the hover says why not).
    fn save_encoding_menu(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let Some(doc) = self.docs.get(self.cur) else { return };
        let dest_lang = self.s.game(doc.game).dest_lang;
        let auto = doc.auto_save_encoding(&dest_lang);
        let chosen = doc.save_encoding;
        let choices = doc.save_encodings();
        let shown = chosen.map_or(auto.as_str(), |e| e.label());
        let text = RichText::new(format!("{}: {shown}", self.i18n.t(K::SaveEncoding))).size(11.5);
        let choices = match choices {
            Ok(c) => c,
            Err(why) => {
                let reason = match why {
                    xbolt_core::FixedEncoding::Mcm => K::FixedMcm,
                };
                ui.add(egui::Label::new(text.color(p.text3)).selectable(false))
                    .on_hover_text(self.i18n.t(reason));
                return;
            }
        };
        let r = ui
            .add(
                egui::Label::new(text.color(if chosen.is_some() { p.accent } else { p.text2 }))
                    .selectable(false)
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(self.i18n.t(K::SaveEncodingHover));
        let mut pick = None;
        egui::Popup::menu(&r).gap(4.0).show(|ui| {
            ui.set_min_width(220.0);
            ui.label(RichText::new(self.i18n.t(K::SaveEncoding)).strong());
            ui.separator();
            if ui
                .radio(chosen.is_none(), format!("{} ({auto})", self.i18n.t(K::Automatic)))
                .clicked()
            {
                pick = Some(None);
            }
            for e in choices {
                if ui.radio(chosen == Some(e), e.label()).clicked() {
                    pick = Some(Some(e));
                }
            }
        });
        if let Some(c) = pick {
            self.docs[self.cur].save_encoding = c;
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = Palette::get(&self.ctx);
        egui::Panel::bottom("status_bar")
            .exact_size(28.0)
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(14, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let small = |t: String| RichText::new(t).size(11.5).color(p.text2);
                    let active = self.job.is_some() || self.busy > 0;
                    widgets::dot(ui, if active { p.ok } else { p.text3 }, active);
                    if let Some(counts) = self.status_counts() {
                        let doc = &self.docs[self.cur];
                        ui.label(small(doc.kind.label().to_owned()));
                        widgets::vsep(ui, 12.0);
                        self.encoding_menu(ui, &p);
                        widgets::vsep(ui, 12.0);
                        self.save_encoding_menu(ui, &p);
                        widgets::vsep(ui, 12.0);
                        self.status_shares(ui, &p, counts);
                        widgets::vsep(ui, 12.0);
                        ui.label(small(format!("{} {}", self.view.len(), self.i18n.t(K::Shown))));
                    }
                    if let Some(j) = &self.job {
                        widgets::vsep(ui, 12.0);
                        #[expect(clippy::cast_precision_loss, reason = "progress display")]
                        let frac = if j.total == 0 {
                            0.0
                        } else {
                            j.done as f32 / j.total as f32
                        };
                        widgets::progress(ui, frac, 160.0);
                        ui.label(small(format!("{}/{}", j.done, j.total)));
                        if j.failed > 0 {
                            ui.label(RichText::new(format!("✗ {}", j.failed)).size(11.5).color(p.danger));
                        }
                    } else if self.busy > self.saving.len() {
                        ui.spinner();
                    }
                    let mut cancel = false;
                    if let Some(h) = &self.heuristic {
                        widgets::vsep(ui, 12.0);
                        #[expect(clippy::cast_precision_loss, reason = "progress display")]
                        let frac = if h.total == 0 {
                            0.0
                        } else {
                            h.done as f32 / h.total as f32
                        };
                        ui.label(small(self.i18n.t(K::ApplyHeuristic).to_owned()));
                        widgets::progress(ui, frac, 120.0);
                        ui.label(small(format!("{}/{} (+{})", h.done, h.total, h.applied)));
                        cancel = ui
                            .add(crate::glass::Button::new("✕").small().ghost())
                            .on_hover_text(self.i18n.t(K::Cancel))
                            .clicked();
                    }
                    if cancel {
                        self.cancel_heuristic();
                    }
                    let mut cancel = false;
                    if let Some(j) = &self.dict_apply {
                        widgets::vsep(ui, 12.0);
                        #[expect(clippy::cast_precision_loss, reason = "progress display")]
                        let frac = if j.total == 0 {
                            0.0
                        } else {
                            j.done as f32 / j.total as f32
                        };
                        ui.label(small(self.i18n.t(K::ApplyDictionary).to_owned()));
                        widgets::progress(ui, frac, 120.0);
                        ui.label(small(format!("{}/{} (+{})", j.done, j.total, j.applied)));
                        cancel = ui
                            .add(crate::glass::Button::new("✕").small().ghost())
                            .on_hover_text(self.i18n.t(K::Cancel))
                            .clicked();
                    }
                    if cancel {
                        self.cancel_dict_apply();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Right to left: the last added is leftmost.
                        if !self.saving.is_empty() {
                            ui.label(small(format!(
                                "{}: {}",
                                self.i18n.t(K::Writing),
                                self.saving.join(", ")
                            )));
                            ui.spinner();
                            widgets::vsep(ui, 12.0);
                        }
                        ui.label(small(format!(
                            "{}: {} {}",
                            self.i18n.t(K::Dictionary),
                            self.dict().len(),
                            self.i18n.t(K::DictionaryEntries)
                        )));
                        if let Some(l) = self.log.last() {
                            widgets::vsep(ui, 12.0);
                            let r = ui.add(
                                egui::Label::new(small(one_line(&l)))
                                    .truncate()
                                    .sense(egui::Sense::click()),
                            );
                            if r.on_hover_text(self.i18n.t(K::Log)).clicked() {
                                self.show_log.store(true, Ordering::Relaxed);
                            }
                        }
                    });
                });
            });
    }
}
