//! Games (xTranslator's "modes"): each has its own string encodings, string
//! table names and dictionaries.

use xbolt_esp::Encoding;

/// Language names and the codes of the Fallouts' and Starfield's file names.
const CODES: &[(&str, &str)] = &[
    ("english", "en"),
    ("french", "fr"),
    ("spanish", "es"),
    ("german", "de"),
    ("italian", "it"),
    ("polish", "pl"),
    ("brazilian", "ptbr"),
    ("russian", "ru"),
    ("japanese", "ja"),
    ("korean", "ko"),
    ("chinese", "cn"),
    ("czech", "cs"),
    ("hungarian", "hu"),
    ("arabic", "ar"),
    ("turkish", "tr"),
    ("thai", "th"),
    ("finnish", "fi"),
];

/// The language name of a name or a file name code, lower case: `ja` and
/// `Japanese` → `japanese`, `zhhans` → `chinese`. Unknown values are kept.
pub fn language_name(lang: &str) -> String {
    let l = lang.trim().to_ascii_lowercase();
    match l.as_str() {
        "portuguese" | "brazilian" => return l,
        "zhhans" | "zhhant" => return "chinese".into(),
        "esmx" => return "spanish".into(),
        _ => {}
    }
    CODES
        .iter()
        .find(|(_, code)| *code == l)
        .map_or(l, |(name, _)| (*name).to_owned())
}

/// A game. The names are xTranslator's folder names (`UserDictionaries/SkyrimSE`, ...).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Game {
    /// Skyrim (2011, "Legendary Edition").
    Skyrim,
    /// Skyrim Special Edition and Anniversary Edition.
    #[default]
    SkyrimSE,
    Fallout4,
    Fallout76,
    FalloutNV,
    Starfield,
    /// Morrowind (`TES3` plugins, read by the original engine or OpenMW).
    Morrowind,
    /// Oblivion (20-byte record headers).
    Oblivion,
}

impl Game {
    pub const ALL: [Self; 8] = [
        Self::Skyrim,
        Self::SkyrimSE,
        Self::Fallout4,
        Self::Fallout76,
        Self::FalloutNV,
        Self::Starfield,
        Self::Morrowind,
        Self::Oblivion,
    ];

    /// The folder name xTranslator uses for the game.
    pub const fn dir_name(self) -> &'static str {
        match self {
            Self::Skyrim => "Skyrim",
            Self::SkyrimSE => "SkyrimSE",
            Self::Fallout4 => "Fallout4",
            Self::Fallout76 => "Fallout76",
            Self::FalloutNV => "FalloutNV",
            Self::Starfield => "Starfield",
            Self::Morrowind => "Morrowind",
            Self::Oblivion => "Oblivion",
        }
    }

    /// The game for an xTranslator folder name (case is ignored).
    pub fn from_dir_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.dir_name().eq_ignore_ascii_case(name))
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Skyrim => "Skyrim LE",
            Self::SkyrimSE => "Skyrim SE/AE",
            Self::Fallout4 => "Fallout 4",
            Self::Fallout76 => "Fallout 76",
            Self::FalloutNV => "Fallout NV",
            Self::Starfield => "Starfield",
            Self::Morrowind => "Morrowind",
            Self::Oblivion => "Oblivion",
        }
    }

    /// How the game reads and writes the texts of `lang`, after xTranslator's
    /// `Data/<game>/codepage.txt`.
    pub fn encoding(self, lang: &str) -> Encoding {
        match self {
            // Japanese translations of Morrowind (for OpenMW) are UTF-8.
            Self::Skyrim | Self::FalloutNV | Self::Morrowind => Encoding::legacy(lang),
            // The Japanese translations of Oblivion are in Shift-JIS.
            Self::Oblivion if lang.eq_ignore_ascii_case("japanese") => Encoding {
                primary: encoding_rs::SHIFT_JIS,
                fallback: encoding_rs::SHIFT_JIS,
            },
            Self::Oblivion => Encoding::legacy(lang),
            Self::Fallout4 | Self::Fallout76 if lang.eq_ignore_ascii_case("english") => Encoding::legacy(lang),
            _ => Encoding::for_language(lang),
        }
    }

    /// The language as string table names spell it: `english` for Skyrim
    /// (`Skyrim_english.STRINGS`), `en` for the Fallouts and Starfield
    /// (`Fallout4_en.STRINGS`). Unknown names are kept.
    pub fn file_lang(self, lang: &str) -> String {
        let lang = language_name(lang);
        if matches!(self, Self::Skyrim | Self::SkyrimSE) {
            return lang;
        }
        if lang == "chinese" && self == Self::Starfield {
            return "zhhans".into();
        }
        CODES
            .iter()
            .find(|(name, _)| *name == lang)
            .map_or(lang, |(_, code)| (*code).to_owned())
    }

    /// The game's own string tables (base names in `Data/Strings`), the source
    /// of its vocabulary, after xTranslator's `Data/<game>/vocabulary.txt`.
    pub const fn default_vocabulary(self) -> &'static [&'static str] {
        match self {
            Self::Skyrim | Self::SkyrimSE => &["Update", "Dawnguard", "Skyrim", "HearthFires", "Dragonborn"],
            Self::Fallout4 => &[
                "Fallout4",
                "DLCRobot",
                "DLCworkshop01",
                "DLCCoast",
                "DLCworkshop02",
                "DLCworkshop03",
                "DLCNukaWorld",
            ],
            Self::Fallout76 => &["SeventySix"],
            // Not localized: no string tables.
            Self::FalloutNV | Self::Morrowind | Self::Oblivion => &[],
            Self::Starfield => &[
                "Starfield",
                "Constellation",
                "OldMars",
                "BlueprintShips-Starfield",
                "ShatteredSpace",
            ],
        }
    }
}

impl std::fmt::Display for Game {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(Game::from_dir_name("skyrimse"), Some(Game::SkyrimSE));
        assert_eq!(Game::Fallout4.file_lang("japanese"), "ja");
        assert_eq!(Game::SkyrimSE.file_lang("Japanese"), "japanese");
        assert_eq!(Game::Starfield.file_lang("chinese"), "zhhans");
        assert_eq!(Game::Fallout4.file_lang("portuguese"), "portuguese");
        assert_eq!(Game::Fallout4.file_lang("brazilian"), "ptbr");
        assert_eq!(language_name("JA"), "japanese");
        assert_eq!(language_name("zhhans"), "chinese");
        assert_eq!(language_name("klingon"), "klingon");
    }

    #[test]
    fn encodings() {
        assert_eq!(Game::Skyrim.encoding("english").primary, encoding_rs::WINDOWS_1252);
        assert_eq!(Game::Skyrim.encoding("japanese").primary, encoding_rs::UTF_8);
        assert_eq!(Game::SkyrimSE.encoding("english").primary, encoding_rs::UTF_8);
        assert_eq!(Game::Fallout4.encoding("english").primary, encoding_rs::WINDOWS_1252);
        assert_eq!(Game::Fallout4.encoding("russian").primary, encoding_rs::UTF_8);
    }
}
