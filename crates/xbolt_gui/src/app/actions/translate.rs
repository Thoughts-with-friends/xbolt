//! Batch translation with the selected service.

use std::sync::mpsc::channel;

use tokio_util::sync::CancellationToken;
use xbolt_core::Status;
use xbolt_translate::{Item, Request};

use crate::app::{App, Job, Msg};

impl App {
    pub(crate) const fn job_running(&self) -> bool {
        self.job.is_some()
    }

    /// Starts translating `ids` of the current document.
    pub(crate) fn translate(&mut self, ids: Vec<usize>) {
        if self.job.is_some() || ids.is_empty() {
            return;
        }
        let Some(cfg) = self.s.provider().cloned() else { return };
        let glossary = (self.s.use_glossary && (cfg.kind.is_llm() || cfg.kind.is_plamo()) && !self.dict().is_empty())
            .then(|| self.glossary());
        let gs = self.s.game(self.game());
        let terms = self.s.glossary_terms;
        let Some(doc) = self.docs.get(self.cur) else { return };
        let items: Vec<Item> = ids
            .into_iter()
            .filter_map(|id| {
                let e = doc.entries.get(id)?;
                (!e.source.trim().is_empty()).then(|| Item {
                    id,
                    text: e.source.clone(),
                    context: e.context.split(" [").next().unwrap_or_default().to_owned(),
                    glossary: glossary
                        .as_ref()
                        .map(|g| {
                            g.find(&e.source, terms)
                                .into_iter()
                                .map(|(s, d)| (s.to_owned(), d.to_owned()))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        let cancel = CancellationToken::new();
        let total = items.len();
        let req = Request {
            source_lang: gs.source_lang,
            dest_lang: gs.dest_lang,
            items,
        };
        // The built-in model loads on demand; requests wait for it.
        #[cfg(feature = "plamo")]
        if cfg.kind == xbolt_translate::ProviderKind::PlamoInProcess && !self.model_usable() {
            self.load_model();
        }
        let ctx = self.ctx.clone();
        xbolt_translate::spawn(self.rt.handle(), cfg, req, tx, cancel.clone(), move || {
            ctx.request_repaint()
        });
        self.job = Some(Job {
            doc: self.cur,
            rx,
            cancel,
            done: 0,
            total,
            failed: 0,
            cancelling: false,
        });
    }

    /// The shown entries that batch translation may change.
    pub(crate) fn translatable_in_view(&self) -> Vec<usize> {
        let Some(doc) = self.docs.get(self.cur) else {
            return Vec::new();
        };
        let overwrite = self.s.overwrite;
        self.view
            .iter()
            .copied()
            .filter(|&i| {
                let e = &doc.entries[i];
                e.is_open() && e.translatable && (overwrite || e.status == Status::Untranslated)
            })
            .collect()
    }

    pub(crate) fn cancel_job(&mut self) {
        if let Some(j) = &mut self.job {
            j.cancel.cancel();
            j.cancelling = true;
        }
    }

    /// Fetches the models of provider `index`.
    pub(crate) fn list_models(&mut self, index: usize) {
        let Some(cfg) = self.s.providers.get(index).cloned() else {
            return;
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.busy += 1;
        self.rt.spawn(async move {
            let r = xbolt_translate::list_models(&cfg).await.map_err(|e| e.to_string());
            let _ = tx.send(Msg::Models(index, r));
            ctx.request_repaint();
        });
    }
}
