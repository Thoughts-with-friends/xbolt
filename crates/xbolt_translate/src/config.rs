/// The kind of translation service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ProviderKind {
    /// `POST {base_url}/chat/completions` (OpenAI, Ollama, LM Studio, llama.cpp, vLLM, ...).
    OpenAiCompatible,
    /// `POST {base_url}/v1/messages`.
    Anthropic,
    DeepL,
    GoogleFree,
    /// PLaMo 3 Translate on llama.cpp's `llama-server` at `base_url` (feature `plamo`).
    Plamo,
    /// PLaMo 3 Translate loaded in this process (feature `plamo`).
    PlamoInProcess,
}

impl ProviderKind {
    pub const ALL: [Self; 6] = [
        Self::OpenAiCompatible,
        Self::Anthropic,
        Self::DeepL,
        Self::GoogleFree,
        Self::Plamo,
        Self::PlamoInProcess,
    ];

    /// Whether this build can use the provider. (The PLaMo kinds stay without
    /// feature `plamo`, so settings written by a build with it still read.)
    pub const fn available(self) -> bool {
        !self.is_plamo() || cfg!(feature = "plamo")
    }

    /// Whether the provider is a PLaMo model.
    pub const fn is_plamo(self) -> bool {
        matches!(self, Self::Plamo | Self::PlamoInProcess)
    }
}

impl ProviderKind {
    /// Whether the provider is an LLM (prompted, uses the glossary).
    pub const fn is_llm(self) -> bool {
        matches!(self, Self::OpenAiCompatible | Self::Anthropic)
    }
}

/// The default system prompt. `{source_lang}` and `{dest_lang}` are replaced.
pub const DEFAULT_SYSTEM_PROMPT: &str = "\
You translate text of a Bethesda game mod (Skyrim) from {source_lang} to {dest_lang}.
The user sends JSON: {\"glossary\": [{\"source\", \"dest\"}], \"items\": [{\"id\", \"context\", \"text\"}]}.
`context` tells where the text appears (BOOK:FULL is a book title, INFO:NAM1 a spoken line, MGEF:DNAM a magic effect description, $KEY an MCM menu text).
Rules:
- Translate every item's text naturally for players, in the tone of the game.
- Keep unchanged: tags such as <Alias=Player>, <mag>, <dur>, <font ...>, HTML tags, format specifiers (%s, %d, %.1f), {placeholders}, [brackets], $KEYS and numbers.
- Keep line breaks exactly where they are; do not add or remove any.
- Use the glossary translations for the terms it lists.
- Do not explain or comment.
Reply with JSON only: {\"items\": [{\"id\": <id>, \"text\": \"<translation>\"}]} with every id of the request.";

/// A translation service and its limits. Serialized in the GUI settings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    /// Display name.
    pub name: String,
    pub kind: ProviderKind,
    /// OpenAI-compatible: up to `/v1` (`http://localhost:11434/v1`). Anthropic: the host.
    /// DeepL: empty for automatic (free keys end with `:fx`).
    pub base_url: String,
    /// Empty: read from the environment (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `DEEPL_API_KEY`).
    pub api_key: String,
    pub model: String,
    /// Anthropic `output_config.effort` (`low`..`max`); empty for the model default.
    pub effort: String,
    /// Anthropic: retry refusals on another model server-side (`fallbacks: "default"`).
    pub anthropic_fallbacks: bool,
    /// OpenAI-compatible: send `response_format: json_object`.
    pub json_mode: bool,
    /// OpenAI-compatible: sampling temperature; `None` to omit.
    pub temperature: Option<f32>,
    pub max_tokens: u32,
    pub system_prompt: String,
    /// Concurrent requests.
    pub concurrency: usize,
    /// Items per request.
    pub max_items: usize,
    /// Characters per request.
    pub max_chars: usize,
    /// Minimum delay between request starts.
    pub min_interval_ms: u64,
    pub timeout_secs: u64,
    pub max_retries: u32,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            name: "OpenAI".into(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: "https://api.openai.com/v1".into(),
            api_key: String::new(),
            model: String::new(),
            effort: String::new(),
            anthropic_fallbacks: true,
            json_mode: true,
            temperature: None,
            max_tokens: 16000,
            system_prompt: DEFAULT_SYSTEM_PROMPT.into(),
            concurrency: 4,
            max_items: 40,
            max_chars: 6000,
            min_interval_ms: 200,
            timeout_secs: 300,
            max_retries: 3,
        }
    }
}

impl ProviderConfig {
    /// Ready-made configurations.
    pub fn presets() -> Vec<Self> {
        let local = |name: &str, url: &str| Self {
            name: name.into(),
            base_url: url.into(),
            json_mode: false,
            temperature: Some(0.2),
            concurrency: 1,
            max_items: 20,
            max_chars: 3000,
            min_interval_ms: 0,
            timeout_secs: 900,
            ..Self::default()
        };
        vec![
            Self::default(),
            Self {
                name: "Anthropic (Claude)".into(),
                kind: ProviderKind::Anthropic,
                base_url: "https://api.anthropic.com".into(),
                model: "claude-opus-5-5".into(),
                effort: "medium".into(),
                json_mode: false,
                ..Self::default()
            },
            local("Ollama (local)", "http://localhost:11434/v1"),
            local("LM Studio (local)", "http://localhost:1234/v1"),
            local("llama.cpp server (local)", "http://localhost:8080/v1"),
            Self {
                name: "DeepL".into(),
                kind: ProviderKind::DeepL,
                base_url: String::new(),
                max_items: 50,
                max_chars: 9000,
                min_interval_ms: 500,
                ..Self::default()
            },
            Self {
                name: "Google (free)".into(),
                kind: ProviderKind::GoogleFree,
                base_url: String::new(),
                concurrency: 1,
                max_items: 1,
                min_interval_ms: 1500,
                ..Self::default()
            },
            Self::plamo(8080),
            Self::plamo_in_process(),
        ]
        .into_iter()
        .filter(|p| p.kind.available())
        .collect()
    }

    /// PLaMo loaded in xbolt (feature `plamo`).
    pub fn plamo_in_process() -> Self {
        Self {
            name: "PLaMo (built-in)".into(),
            kind: ProviderKind::PlamoInProcess,
            base_url: String::new(),
            ..Self::plamo(0)
        }
    }

    /// PLaMo on a local `llama-server` at `port`.
    pub fn plamo(port: u16) -> Self {
        Self {
            name: "PLaMo (llama-server)".into(),
            kind: ProviderKind::Plamo,
            base_url: format!("http://127.0.0.1:{port}"),
            json_mode: false,
            temperature: Some(0.0),
            max_tokens: 1024,
            concurrency: 1,
            max_items: 1,
            min_interval_ms: 0,
            timeout_secs: 600,
            ..Self::default()
        }
    }

    /// The API key, or the provider's environment variable.
    pub fn resolved_api_key(&self) -> String {
        if !self.api_key.trim().is_empty() {
            return self.api_key.trim().to_owned();
        }
        let var = match self.kind {
            ProviderKind::OpenAiCompatible => "OPENAI_API_KEY",
            ProviderKind::Anthropic => "ANTHROPIC_API_KEY",
            ProviderKind::DeepL => "DEEPL_API_KEY",
            ProviderKind::GoogleFree | ProviderKind::Plamo | ProviderKind::PlamoInProcess => return String::new(),
        };
        std::env::var(var).unwrap_or_default()
    }

    /// The system prompt with languages filled in.
    pub fn system_prompt_for(&self, source_lang: &str, dest_lang: &str) -> String {
        let p = if self.system_prompt.trim().is_empty() {
            DEFAULT_SYSTEM_PROMPT
        } else {
            &self.system_prompt
        };
        p.replace("{source_lang}", source_lang)
            .replace("{dest_lang}", dest_lang)
    }
}
