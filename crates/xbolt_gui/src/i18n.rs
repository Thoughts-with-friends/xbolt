//! Translations of the GUI itself.
//!
//! Each [`K`] has an English default. Other languages are JSON maps from the
//! `snake_case` key name to the text: `locales/<lang>.json` next to the
//! executable (or in the working directory) wins over the built-in ones.
//! "Export template" writes every key with its English text, to start a new language.

use std::{collections::HashMap, path::PathBuf};

macro_rules! keys {
    ($($key:ident => $en:literal,)*) => {
        /// A text of the GUI.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum K {
            $(#[doc = $en]$key,)*
        }

        impl K {
            pub(crate) const ALL: &[Self] = &[$(Self::$key,)*];

            /// The English text.
            pub(crate) const fn en(self) -> &'static str {
                match self { $(Self::$key => $en,)* }
            }
        }
    };
}

keys! {
    All => "All",
    AllDocuments => "All files",
    Anthropic => "Anthropic",
    ApiKey => "API key",
    ApiKeyHint => "Empty: read from the environment variable",
    Appearance => "Appearance",
    ApplyDictionary => "Apply dictionary",
    ApplyDictionaryHover => "Translates untranslated strings that have an exact match in the dictionary.",
    ApplyHeuristic => "Heuristic translation",
    ApplyHeuristicHover => "Translates untranslated strings from the most similar dictionary pairs (exact ones as translated, the others \"To review\"), showing how similar each was.",
    Backdrop => "Backdrop",
    BackgroundImage => "Background image",
    BaseUrl => "Base URL",
    Browse => "Browse…",
    Cancel => "Cancel",
    Cancelling => "Cancelling…",
    Candidates => "Dictionary candidates",
    Clear => "Clear",
    Close => "Close",
    Concurrency => "Concurrent requests",
    Context => "Context",
    ContextSize => "Context size",
    Copy => "Copy",
    CustomFont => "Font file",
    CustomTitleBar => "Own title bar",
    Delete => "Delete",
    Dest => "Translation",
    DestLanguage => "Target language",
    Dictionaries => "Dictionaries",
    Dictionary => "Dictionary",
    DictionaryEntries => "pairs",
    Display => "Display",
    Done => "Done",
    Download => "Download",
    Downloaded => "Downloaded models",
    Effort => "Effort",
    Empty => "Open files (esp/esm/esl, strings, txt/MCM, psc, pex) or drop them here.",
    Exact => "Exact",
    ExportI18nTemplate => "Export i18n template",
    ExportSst => "Export SST…",
    ExportXml => "Export XML…",
    File => "File",
    Files => "Files",
    Filter => "Filter",
    Folder => "Folder",
    Font => "Font",
    FontFamily => "Font family",
    FontMode => "Source",
    FontModeDefault => "Default",
    FontModeSystem => "System",
    GlassOpacity => "Glass opacity",
    Glossary => "Send glossary terms to LLMs",
    GlossaryTitle => "Glossary",
    GpuLayers => "GPU layers",
    HfToken => "Hugging Face token",
    ImportDictDir => "Import dictionary directory…",
    ImportDictFiles => "Import dictionary files…",
    JsonMode => "JSON mode (response_format)",
    Kind => "Type",
    Language => "UI language",
    Languages => "Languages",
    ListFiles => "List files",
    ListModels => "List models",
    Load => "Load",
    LocalModel => "Local model (PLaMo)",
    Lock => "Lock",
    Log => "Log",
    MaxChars => "Characters per request",
    MaxItems => "Strings per request",
    MaxTokens => "Max output tokens",
    MinInterval => "Min interval (ms)",
    Model => "Model",
    Name => "Name",
    NoFiles => "No files",
    NotTranslatable => "Probably an identifier: skipped by batch translation",
    OnlyMatchingLanguages => "Only dictionaries of this language pair",
    OnlyTranslatable => "Translatable only",
    Opacity => "Opacity",
    Open => "Open…",
    Overwrite => "Overwrite translated strings",
    Preset => "Preset",
    Prompt => "System prompt",
    Provider => "Translation service",
    Providers => "Translation services",
    RecentFiles => "Recent files",
    Reload => "Reload",
    Repository => "Repository",
    Reset => "Reset",
    ResetPrompt => "Default prompt",
    RestartNeeded => "Window options apply after a restart.",
    Save => "Save",
    SaveAs => "Save as…",
    Search => "Search",
    SelectString => "Select a string",
    Settings => "Settings",
    Shown => "shown",
    Source => "Source",
    SourceLanguage => "Source language",
    Status => "Status",
    StatusLocked => "Locked",
    StatusMachine => "Machine",
    StatusPartial => "To review",
    StatusTranslated => "Translated",
    StatusUntranslated => "Untranslated",
    StatusValidated => "Validated",
    Suggestions => "Suggestions",
    Temperature => "Temperature",
    Theme => "Theme",
    ThemeEdit => "Edit theme…",
    ThemeExport => "Export theme…",
    ThemeImport => "Import theme…",
    Timeout => "Timeout (s)",
    Translate => "Translate",
    TranslateFiltered => "Translate shown",
    TranslateFilteredHover => "Translates the shown untranslated strings with the selected service.",
    TranslateSelected => "Translate this",
    Transparent => "Transparent window",
    UsePlamo => "Use for translation",
    Validate => "Validate",
    Warning => "Warning",
    Window => "Window",
    WindowControls => "Window buttons",
    BuildVocabulary => "Build vocabulary from Strings",
    BuildVocabularyHover => "Pairs the game's string tables of the source and destination languages by id into a dictionary (the vocabulary), used by exact and heuristic matches.",
    Building => "Building…",
    DataFolder => "Data folder",
    DefaultVocabulary => "Defaults",
    ExtraDictFolders => "Other dictionary folders",
    Game => "Game",
    Games => "Games",
    ImportXTranslator => "Import xTranslator settings…",
    ImportXTranslatorHover => "Copies the dictionaries and vocabulary caches of each game of an xTranslator folder, and takes its languages, folders, vocabulary lists, recent files and service keys.",
    Importing => "Importing…",
    Mode => "Mode",
    ModeHover => "The game of this file: its dictionaries, encodings and string table names. Files opened next use it too.",
    OpenFolder => "Open folder",
    OwnDictionaries => "Own dictionaries",
    StringsFolder => "Strings folder",
    StringsFolderHint => "Empty: <Data folder>/Strings",
    Vocabulary => "Vocabulary",
    VocabularyHover => "The game's string tables, one base name per line (Skyrim for Skyrim_english.STRINGS).",
    Recommended => "Recommended",
    DownloadedMark => "Downloaded",
    MoreOptions => "More options",
    OtherRepository => "Other repository",
    PlamoLicense => "PLaMo models are published by Preferred Networks under their own license (PLaMo Community License).",
    CpuBuild => "This build runs on the CPU only (build with feature plamo-vulkan or plamo-cuda for the GPU).",
    LoadOnStart => "Load on start",
    Loading => "Loading",
    Ready => "Ready",
    NotLoaded => "Not loaded",
    Unload => "Unload",
    Sort => "Sort",
    SortId => "File order",
    SortLength => "Length (bytes)",
    Ascending => "Ascending",
    Descending => "Descending",
    CopySource => "Copy source",
    CopyDest => "Copy translation",
    SelectAll => "Select all",
    Cut => "Cut",
    Paste => "Paste",
    CloseAll => "Close all",
    RestoreTabs => "Reopen the files of the last session",
    Encoding => "Encoding",
    ReopenWithEncoding => "Reopen with encoding",
    ReopenHover => "Unsaved translations of the file are lost.",
    AutoDetect => "Automatic",
    LineEndings => "Line endings",
    ShowFiles => "Files",
    Applied => "applied",
    Checked => "checked",
    NoDictionaryLoaded => "No dictionary is loaded for this mode",
    NothingUntranslated => "No untranslated strings",
    BackupTitle => "Backup before saving",
    BackupOff => "Off",
    BackupBeside => "Beside the file",
    BackupFolder => "In a folder",
    BackupBesideHover => "Before the first save, copies the file to file.esp.bak beside it. Later saves keep that copy, so it stays the original.",
    BackupFolderHover => "Before every save, copies the file to the folder as file.esp.<time>.bak. The oldest copy, the original, is always kept; a file xbolt already wrote in this session is not copied again.",
    BackupKeep => "Keep",
    BackupKeepHover => "Backups kept per file (0: all).",
    BackupMade => "Backup",
    Saved => "Saved",
    About => "About",
    AboutDescription => "A translation tool for Bethesda game mods.",
    ReportIssue => "Report an issue",
    Releases => "Releases",
    LicenseLabel => "License",
    Credits => "Credits",
    CreditPlamo => "PLaMo 3 support adapted from plamo-translate-desktop by Hideyuki Tanaka (MIT)",
    CreditFormats => "Dictionary formats and record data from xTranslator by McGuffin (MPL-2.0); reads ESP-ESM Translator's dictionaries",
    BuildInfo => "Build",
    HeuristicMin => "Heuristic translation: least similarity",
    HeuristicMinHover => "Untranslated strings get the translation of the most similar dictionary pair at least this similar. Exact matches are marked translated, the others \"to review\", with their similarity shown in color.",
    HeuristicMatch => "Heuristic match",
    SaveAll => "Save all",
    ExportAllSst => "Export all as SST…",
    ExportAllXml => "Export all as XML…",
    Exported => "Exported",
    ImportMatchBy => "Match by",
    ImportFormIdRelaxed => "Form ID (relaxed) + source text",
    ImportFormIdStrict => "Form ID (strict) + source text",
    ImportFormId => "Form ID only",
    ImportStringsOnly => "Source text only",
    ImportEdidStrings => "Editor ID + source text",
    ImportEdid => "Editor ID only",
    Replacements => "Replacements in dictionary translations",
    ReplacementsHover => "Applied in order to every translation taken from a dictionary (apply, heuristic), outside tags.",
    AddReplacement => "+ Replacement",
    NotFound => "Not found",
    ExtraDictFiles => "Extra files",
    SaveEncoding => "Saves in",
    SaveEncodingHover => "The encoding the next save writes. Automatic: the game's for plugins and string tables, the one read for texts.",
    Automatic => "Automatic",
    FixedMcm => "MCM translations are always saved as UTF-16LE: the game reads no other encoding.",
    McmOverwriteSource => "MCM: also overwrite the source-language file",
    McmOverwriteSourceHover => "Saving MyMod_english.txt writes MyMod_japanese.txt, which a game in Japanese reads; this also writes the translation over MyMod_english.txt (backed up first), for a game run in English.",
    AutoApplyDict => "Apply the dictionary when a file is opened",
    AutoApplyDictHover => "Applies the mode's dictionary to each file as soon as it is opened (or once the dictionary is loaded), like the Apply dictionary button.",
    PickModelFile => "Choose a .gguf file…",
    PairPlugins => "From a translated plugin",
    PairPluginsHover => "Pairs the texts of a plugin (Morrowind.esm) with those of its translation (a Japanese Morrowind.esp), record by record, into a dictionary of this game.",
    PairSource => "The original plugin",
    PairDest => "Its translation",
    ShowInFolder => "Show in folder",
    OverwriteShort => "Overwrite",
    ApplyTools => "Apply",
    MatchFormIdRelaxed => "Form ID + text",
    MatchFormIdStrict => "Strict form ID + text",
    MatchFormId => "Form ID",
    MatchStringsOnly => "Text",
    MatchEdidStrings => "Editor ID + text",
    MatchEdid => "Editor ID",
    ApplyMatchHover => "Text: the dictionary's own matching (also with other markup and case). The others take a translation by where the string is: form ID or editor ID, record, field and occurrence. Translated plugins in the list (a Japanese esp of this file, say) are applied by these only. Without the text check, translations of changed texts come too, marked \"To review\".",
    SortMatch => "Match %",
    Storage => "Data of xbolt",
    StoragePortable => "Portable (beside xbolt)",
    StorageUser => "User folder",
    StorageHover => "Where settings, themes, game dictionaries and models are kept, whatever folder xbolt starts in (Open with…). Portable: the folder .xbolt beside the executable, carried with it. User: the user's data folder. Choosing the other moves the data there if that folder is empty, else uses the data already there.",
    StorageMoved => "Data folder moved",
    StorageNotMoved => "Data folder not moved",
    StorageSwitched => "Now using the data folder",
    DictUseAll => "All",
    DictUseNone => "None",
    DictApplySelection => "Reload with the ticked files",
    DictSelectionHover => "Only ticked dictionary files are used. Unticked ones are remembered per mode.",
    DictOtherLanguage => "other languages: not loaded",
    DictUnused => "not used",
    Replace => "Replace",
    Find => "Find",
    ReplaceWith => "Replace with",
    ReplaceWithHover => "With regex: $1, ${name} insert the groups of the match ($$: a dollar sign).",
    UseRegex => "Regex",
    MatchCase => "Match case",
    ReplaceIn => "In",
    ReplaceShown => "Shown",
    ReplaceSelected => "Selected",
    ReplaceMatches => "strings match",
    ReplaceAll => "Replace all",
    ReplaceAllHover => "Replaces in the translations. Locked and validated strings are left as they are.",
    ReplaceSkippedLocked => "locked or validated, left",
    TranslatePage => "Translate",
    ArchivesPage => "Archives",
    ArchivesEmpty => "Open .bsa/.ba2 archives or drop them here.",
    OpenArchives => "Open",
    PackArchive => "Pack",
    PackArchiveHover => "Makes an archive of a folder, or of the files of it ticked.",
    ExtractSelected => "Extract selected",
    ExtractShown => "Extract shown",
    ExtractShownHover => "Extracts every file the list shows (all of them, or those the search finds).",
    KeepFolders => "Keep folders",
    Extracting => "Extracting",
    Extracted => "Extracted",
    Packing => "Packing",
    Packed => "Packed",
    Opened => "Opened",
    FilePath => "File path",
    FileSize => "Size",
    Archive => "Archive",
    CopyPath => "Copy path",
    PackSource => "Folder",
    PackChosen => "files ticked",
    TickShown => "Tick shown",
    UntickShown => "Untick shown",
    PackFormat => "Format",
    PackCompress => "Compress the data",
    PackOutput => "Output",
    Pack => "Pack",
    DragOutUnsupported => "Dragging files out of the window is not supported on this system: choose a folder to extract them to.",
    ModelFolders => "Other model folders",
    ModelFoldersHover => "GGUF files of these folders (and their subfolders) are listed too, to use models another app downloaded. plamo-translate-desktop's folder is found by itself.",
    ModelPathHint => "Path of a .gguf file",
    DeleteModel => "Delete this downloaded model",
    DeleteModelConfirm => "Deletes the file for good (unloaded first if loaded).",
    ModelDeleted => "Model deleted",
    OpenWithDefault => "Open",
    OpenInTextEditor => "Open in text editor",
    OpenedWith => "Opened in a temporary folder",
    PreviewCut => "the start only",
    PreviewTooLarge => "Too large to preview: open it instead.",
    ExpandAll => "Expand all",
    CollapseAll => "Collapse all",
    ExtractWithPaths => "Extract with folders",
    ExtractFilesOnly => "Extract files only",
    RecentArchives => "Recent archives",
    General => "General",
    TranslationTab => "Translation",
    DictionaryUse => "Dictionary use",
    Startup => "Startup",
    UiLangCustom => "Custom (JSON file)",
    UiLangCustomHover => "Export the template, translate its texts, and choose the file under Custom. Missing keys stay in English.",
    UiLangFile => "Translation file",
    Writing => "Writing",
}

/// The loaded GUI translation.
#[derive(Default)]
pub(crate) struct I18n {
    map: HashMap<K, String>,
}

/// The `ui_lang` of a translation read from a JSON file the user picked.
pub(crate) const CUSTOM_LANG: &str = "custom";

/// Built-in translations.
const BUILTIN: &[(&str, &str)] = &[("ja", include_str!("../locales/ja.json"))];

/// Directories searched for `locales/<lang>.json`.
fn locale_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("locales")];
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("locales")))
    {
        dirs.push(d);
    }
    dirs
}

impl I18n {
    /// The text of `key`.
    pub(crate) fn t(&self, key: K) -> &str {
        self.map.get(&key).map_or_else(|| key.en(), String::as_str)
    }

    /// Loads `lang`, or the JSON `file` when `lang` is [`CUSTOM_LANG`].
    pub(crate) fn load_with(lang: &str, file: &str) -> Result<Self, String> {
        if lang != CUSTOM_LANG {
            return Self::load(lang);
        }
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        Self::parse(&text).map_err(|e| format!("{file}: {e}"))
    }

    /// Loads `lang` (`en` is the built-in English).
    pub(crate) fn load(lang: &str) -> Result<Self, String> {
        if lang == "en" {
            return Ok(Self::default());
        }
        let text = locale_dirs()
            .into_iter()
            .map(|d| d.join(format!("{lang}.json")))
            .find_map(|p| std::fs::read_to_string(p).ok())
            .or_else(|| BUILTIN.iter().find(|(l, _)| *l == lang).map(|(_, t)| (*t).to_owned()))
            .ok_or_else(|| format!("no translation for `{lang}`"))?;
        Self::parse(&text)
    }

    fn parse(text: &str) -> Result<Self, String> {
        let raw: HashMap<String, String> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        for k in K::ALL {
            if let Some(v) = raw.get(&name(*k)) {
                map.insert(*k, v.clone());
            }
        }
        Ok(Self { map })
    }

    /// The available languages: `en`, the built-in ones and `locales/*.json`.
    pub(crate) fn languages() -> Vec<String> {
        let mut out: Vec<String> = std::iter::once("en".to_owned())
            .chain(BUILTIN.iter().map(|(l, _)| (*l).to_owned()))
            .collect();
        for d in locale_dirs() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "json")
                    && let Some(s) = p.file_stem().and_then(|s| s.to_str())
                    && s != CUSTOM_LANG
                    && !out.iter().any(|l| l == s)
                {
                    out.push(s.to_owned());
                }
            }
        }
        out
    }

    /// Every key with its English text, as pretty JSON.
    pub(crate) fn template() -> String {
        let map: std::collections::BTreeMap<String, &str> = K::ALL.iter().map(|k| (name(*k), k.en())).collect();
        serde_json::to_string_pretty(&map).unwrap_or_default()
    }
}

/// The `snake_case` name of a key.
fn name(k: K) -> String {
    serde_json::to_string(&k)
        .unwrap_or_default()
        .trim_matches('"')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_translations_cover_known_keys_only() {
        for (lang, text) in BUILTIN {
            let raw: HashMap<String, String> = serde_json::from_str(text).unwrap();
            let names: Vec<String> = K::ALL.iter().map(|k| name(*k)).collect();
            for key in raw.keys() {
                assert!(names.contains(key), "{lang}.json: unknown key `{key}`");
            }
            for n in &names {
                assert!(raw.contains_key(n), "{lang}.json: missing key `{n}`");
            }
        }
    }

    #[test]
    fn template_round_trips() {
        let i = I18n::parse(&I18n::template()).unwrap();
        assert_eq!(i.t(K::Save), "Save");
    }
}
