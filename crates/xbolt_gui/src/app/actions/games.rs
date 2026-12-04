//! Modes (games): building their vocabularies, and importing xTranslator.

use std::path::PathBuf;

use xbolt_core::{Document, Game, dict::vocabulary, xtranslator};
use xbolt_translate::ProviderKind;

use crate::{
    app::{App, Msg},
    settings::{cache_dir, dictionaries_dir, game_dir},
};

/// An xTranslator installation, its files copied.
pub(crate) struct Imported {
    profile: xtranslator::Profile,
    /// `(game, dictionaries, caches)` copied.
    copied: Vec<(Game, usize, usize)>,
}

/// Reads an xTranslator installation and copies its files into the games' folders.
fn import(root: PathBuf) -> Result<Imported, String> {
    let profile = xtranslator::read(&root).map_err(|e| e.to_string())?;
    let mut copied = Vec::new();
    for g in &profile.games {
        let d = xtranslator::copy_into(&g.dictionaries, &dictionaries_dir(g.game)).map_err(|e| e.to_string())?;
        let c = xtranslator::copy_into(&g.caches, &cache_dir(g.game)).map_err(|e| e.to_string())?;
        copied.push((g.game, d, c));
    }
    Ok(Imported { profile, copied })
}

/// `https://host/v1/chat/completions` → `https://host/v1`.
fn api_base(url: &str) -> String {
    let u = url.trim().trim_end_matches('/');
    u.strip_suffix("/chat/completions").unwrap_or(u).to_owned()
}

impl App {
    /// Builds the vocabulary of `game` from its string tables into its cache folder.
    pub(crate) fn build_vocabulary(&mut self, game: Game) {
        let mut gs = self.s.game(game);
        gs.vocabulary.retain(|n| !n.trim().is_empty());
        let (data, strings) = (gs.data_dir(), gs.strings_dir());
        if data.is_none() && strings.is_none() {
            self.log(format!("{game}: set the Data or Strings folder in Settings › Games"));
            return;
        }
        if gs.vocabulary.is_empty() {
            self.log(format!("{game}: the vocabulary has no string table"));
            return;
        }
        self.vocab_building = true;
        let from = strings
            .as_ref()
            .or(data.as_ref())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.log(format!("{game}: building the vocabulary from {from}"));
        self.background(move || {
            // Opening reads the index of every archive of `Data`.
            let source = match vocabulary::StringsSource::open(data.as_deref(), strings.as_deref()) {
                Ok(s) => s,
                Err(e) => {
                    return Msg::VocabularyBuilt {
                        game,
                        lines: vec![format!("{game}: {e}")],
                    };
                }
            };
            let built = vocabulary::build_all(
                &source,
                &gs.vocabulary,
                game,
                &gs.source_lang,
                &gs.dest_lang,
                &cache_dir(game),
            );
            let lines = built
                .into_iter()
                .map(|b| match b.result {
                    Ok((path, n)) => format!("{game}: {} → {} ({n})", b.name, path.display()),
                    Err(e) => format!("{game}: {}: {e}", b.name),
                })
                .collect();
            Msg::VocabularyBuilt { game, lines }
        });
    }

    /// Builds a dictionary of `game` from a plugin and its translation (a
    /// translated copy of the game's master, say) into its cache folder.
    pub(crate) fn pair_plugins_dialog(&mut self, game: Game) {
        let pick = |title: &str| {
            rfd::FileDialog::new()
                .set_title(title)
                .add_filter("esp/esm", &["esp", "esm", "esl"])
                .pick_file()
        };
        let Some(source) = pick(self.t(crate::i18n::K::PairSource)) else {
            return;
        };
        let Some(dest) = pick(self.t(crate::i18n::K::PairDest)) else {
            return;
        };
        let gs = self.s.game(game);
        self.vocab_building = true;
        self.log(format!("{game}: {} + {}", source.display(), dest.display()));
        self.background(move || {
            let line = (|| {
                let s = Document::open(&source, game, &gs.source_lang).map_err(|e| e.to_string())?;
                let d = Document::open(&dest, game, &gs.dest_lang).map_err(|e| e.to_string())?;
                let pairs = xbolt_core::dict::pair::pair(&s, &d);
                let stem = dest
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dir = cache_dir(game);
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let path = dir.join(vocabulary::cache_file_name(&stem, &gs.source_lang, &gs.dest_lang));
                std::fs::write(&path, vocabulary::cache_to_bytes(&pairs))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                Ok::<_, String>(format!("{game}: {} → {} ({})", d.name(), path.display(), pairs.len()))
            })()
            .unwrap_or_else(|e| format!("{game}: {e}"));
            Msg::VocabularyBuilt {
                game,
                lines: vec![line],
            }
        });
    }

    pub(crate) fn import_xtranslator_dialog(&mut self) {
        let Some(root) = rfd::FileDialog::new().set_title("xTranslator").pick_folder() else {
            return;
        };
        self.importing = true;
        self.log(format!("importing {}", root.display()));
        self.background(move || Msg::Imported(import(root)));
    }

    /// Takes the settings of an imported xTranslator installation.
    pub(crate) fn imported(&mut self, r: Result<Imported, String>) {
        self.importing = false;
        let Imported { profile, copied } = match r {
            Ok(i) => i,
            Err(e) => {
                self.log(e);
                return;
            }
        };
        for g in &profile.games {
            let s = self.s.game_mut(g.game);
            if let Some(l) = &g.source_lang {
                s.source_lang.clone_from(l);
            }
            if let Some(l) = &g.dest_lang {
                s.dest_lang.clone_from(l);
            }
            if let Some(d) = &g.data_dir {
                s.data_dir.clone_from(d);
            }
            if let Some(d) = &g.strings_dir {
                s.strings_dir.clone_from(d);
            }
            if !g.vocabulary.is_empty() {
                s.vocabulary.clone_from(&g.vocabulary);
            }
            // Oldest first, so that the newest ends first.
            for f in g.recent.iter().rev() {
                self.s.add_recent(std::path::Path::new(f));
            }
            if g.regex_pairs > 0 {
                self.log(format!(
                    "{}: {} search/replace patterns were not imported",
                    g.game, g.regex_pairs
                ));
            }
        }
        for (game, dicts, caches) in copied {
            self.log(format!(
                "{game}: {dicts} dictionaries, {caches} vocabulary caches → {}",
                game_dir(game).display()
            ));
            if self.loaded_games.contains(&game) {
                self.reload_dict(game);
            }
        }
        if profile
            .ui_lang
            .as_deref()
            .is_some_and(|l| l.eq_ignore_ascii_case("japanese"))
        {
            self.s.display.ui_lang = "ja".into();
        }
        self.import_services(&profile.api);
        if let Some(g) = profile.games.first() {
            self.settings_game = g.game;
        }
        self.persist();
    }

    /// Fills the services of xTranslator's API settings, keeping what is set here.
    fn import_services(&mut self, api: &xtranslator::ApiPrefs) {
        let providers = &mut self.s.providers;
        if let Some(key) = &api.deepl_key
            && let Some(p) = providers
                .iter_mut()
                .find(|p| p.kind == ProviderKind::DeepL && p.api_key.is_empty())
        {
            p.api_key.clone_from(key);
            self.log.push("DeepL: API key imported".into());
        }
        if let Some((url, model)) = &api.ollama {
            let base = api_base(url);
            if let Some(p) = providers
                .iter_mut()
                .find(|p| p.kind == ProviderKind::OpenAiCompatible && p.base_url == base)
            {
                if p.model.is_empty() {
                    p.model.clone_from(model);
                }
            } else {
                providers.push(xbolt_translate::ProviderConfig {
                    name: "Ollama (xTranslator)".into(),
                    kind: ProviderKind::OpenAiCompatible,
                    base_url: base,
                    model: model.clone(),
                    ..xbolt_translate::ProviderConfig::default()
                });
            }
            self.log.push(format!("Ollama: {model}"));
        }
        if let Some((url, key, model)) = &api.openai {
            let base = api_base(url);
            if let Some(p) = providers
                .iter_mut()
                .find(|p| p.kind == ProviderKind::OpenAiCompatible && p.base_url == base)
            {
                if p.api_key.is_empty() {
                    p.api_key.clone_from(key);
                }
                if p.model.is_empty() {
                    p.model.clone_from(model);
                }
                self.log.push("OpenAI: API key imported".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bases() {
        assert_eq!(
            api_base("http://localhost:11434/v1/chat/completions"),
            "http://localhost:11434/v1"
        );
        assert_eq!(api_base("https://api.openai.com/v1/"), "https://api.openai.com/v1");
    }
}
