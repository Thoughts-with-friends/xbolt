/// `(game language, DeepL source code, DeepL target code, Google code)`.
const CODES: &[(&str, &str, &str, &str)] = &[
    ("english", "EN", "EN-US", "en"),
    ("japanese", "JA", "JA", "ja"),
    ("chinese", "ZH", "ZH-HANS", "zh-CN"),
    ("korean", "KO", "KO", "ko"),
    ("french", "FR", "FR", "fr"),
    ("german", "DE", "DE", "de"),
    ("italian", "IT", "IT", "it"),
    ("spanish", "ES", "ES", "es"),
    ("polish", "PL", "PL", "pl"),
    ("russian", "RU", "RU", "ru"),
    ("czech", "CS", "CS", "cs"),
    ("portuguese", "PT", "PT-PT", "pt"),
    ("brazilian", "PT", "PT-BR", "pt"),
    ("turkish", "TR", "TR", "tr"),
    ("danish", "DA", "DA", "da"),
    ("finnish", "FI", "FI", "fi"),
    ("norwegian", "NB", "NB", "no"),
    ("swedish", "SV", "SV", "sv"),
    ("greek", "EL", "EL", "el"),
    ("hungarian", "HU", "HU", "hu"),
    ("ukrainian", "UK", "UK", "uk"),
    ("arabic", "AR", "AR", "ar"),
];

fn find(lang: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    CODES.iter().find(|c| c.0.eq_ignore_ascii_case(lang))
}

/// The DeepL code of a game language: as a source (`target == false`) or a target.
/// Unknown names are passed through upper-cased.
pub fn deepl_code(lang: &str, target: bool) -> String {
    find(lang).map_or_else(|| lang.to_uppercase(), |c| if target { c.2 } else { c.1 }.to_owned())
}

/// The Google Translate code of a game language. Unknown names are passed through.
pub fn google_code(lang: &str) -> String {
    find(lang).map_or_else(|| lang.to_owned(), |c| c.3.to_owned())
}
