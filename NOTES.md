# Notes

Background for working on xbolt: what it was built from, what the file
formats are, and the decisions behind it. File formats are described in full in
the doc comment of the module that reads them; this file points there.

## Licensing

- xbolt is `MIT OR Apache-2.0` (`LICENSES/`), except the files written from
  xTranslator's source, which are under the MPL-2.0 (below).
- No GPL code is copied in. (d-merge's GUI, which xbolt's UI conventions resemble,
  is GPL: only ideas are shared, no code.)
- A file holding code adapted from someone else's project starts with
  `SPDX-License-Identifier` and `SPDX-FileCopyrightText` lines naming the
  origin, and the project's license is carried in a `NOTICE.md` next to it.
  Files of xbolt's own (or of the same author's projects) carry no SPDX header.
- Translation models, dictionaries and game files are never part of the
  repository or the release archives.

## References

### xTranslator

The tool xbolt reimplements (by McGuffin), MPL-2.0. Its behaviour was studied
from an installation and its files, and its file formats and some data from
its source ([MGuffin/xTranslator](https://github.com/MGuffin/xTranslator),
commit `9aa38d6`).

- **Licensing:** the MPL-2.0 is a file-level copyleft. The files written from
  its source are kept apart and stay under the MPL-2.0, with SPDX headers:
  - `xbolt_core`: `dict/sst.rs`, `dict/cache.rs`, `dict/xml.rs`,
    `papyrus_no_translation.rs`
  - `xbolt_core/NOTICE.md` says which xTranslator file each came from. The
    rest of the crate is MIT OR Apache-2.0; its license field (and
    `xbolt_gui`'s, which links it) is `(MIT OR Apache-2.0) AND MPL-2.0`.
  - The list of Skyrim's text fields (`xbolt_esp::defs`) is written by hand
    in xbolt_esp: which fields hold text is a fact of the game's file format.
  - New code taken from xTranslator goes into such files, never into the
    others.

- **Modes:** one per game (Skyrim LE, Skyrim SE/AE, Fallout 4, Fallout 76,
  Fallout NV, Starfield, Morrowind, Oblivion). Each mode has its own string encodings, string-table
  names and dictionaries. See `xbolt_core::game`.
- **Oblivion**: the same plugins as Skyrim's but with 20-byte record and
  group headers (no form version), found by `HEDR` at offset 20, and never
  localized. Its text fields differ (`FieldDefs::oblivion`): books keep their
  text in `DESC`, faction ranks are `FACT:MNAM`/`FNAM`, skill levels
  `SKIL:ANAM`/`JNAM`/`ENAM`/`MNAM`. Japanese translations are in Shift-JIS.
  Checked with Morroblivion and its Japanese translation: all seven plugins
  round trip byte for byte, and its master and translated plugin pair into
  41k pairs.
- **Morrowind** (`xbolt_esp::tes3`): `TES3` plugins have 16-byte record
  headers, 32-bit subrecord sizes, no groups and no form ids. Records are named
  by `NAME` (`INAM` for dialogue responses). Cell names and dialogue topics are
  ids that scripts refer to, so they are not offered for translation. OpenMW
  translates them with `<master>.cel`, `.top` and `.mrk` (`source<TAB>text`),
  which load as dictionaries. A translated copy of a master (a Japanese
  `Morrowind.esp`) pairs with the master by record id into a dictionary
  (Settings › Games › "From a translated plugin"), or is imported into the
  open master ("Import translation", any mode: the pairs are made for the
  open file, so by id, form id or source text alike; an `.sst` exported from
  the translation cannot do this, having no ids). Checked against
  Morrowind.esm and a Japanese translation: 29k pairs, and the dictionary
  translates 99% of Morrowind.esm. Japanese translations for OpenMW are UTF-8.
  `FACT:RNAM` is a 32-byte buffer, so a longer translation is cut.
- **Installation layout**, read by the importer (`xbolt_core::xtranslator`):
  - `UserDictionaries/<game>/*.sst, *.xml`
  - `Cache/<game>/*.cache`
  - `Data/<game>/vocabulary.txt`
  - `UserPrefs/<game>/prefs.ini`
  - `UserPrefs/commonPrefs.ini`
  - `UserPrefs/commonApiPrefs.ini` (holds API keys: never print or log it)
- **Formats:**
  - `.sst` dictionaries, versions 1 to 8: `xbolt_core::dict::sst`
  - XML dictionaries (`SSTXMLRessources`): `xbolt_core::dict::xml`
  - vocabulary caches (`SST2`): `xbolt_core::dict::vocabulary`
- **String ids in dictionaries:**
  - `.sst` pairs carry the form id as stored in the plugin (top byte: master
    index), the record and field, the field's 0-based occurrence, and the
    string table id.
  - XML pairs carry no form id; they have the editor id (`<EDID>`) and the
    occurrence as `<REC id="1" idMax="5">`.
  - The 0-based reading of the occurrence was checked by importing `.sst`
    files into the plugins they translated: it matches more strings than a
    1-based one.
  - "Import translation" matches by these (`xbolt_core::dict::import`).
- **Statuses:** untranslated, translated, machine, partial ("to review"),
  validated, locked. They match xTranslator's flags.
- **Heuristic translation:** fills untranslated strings from the closest
  dictionary pair, as xTranslator does, and shows how close it was in color:
  - exact match: 100%, marked translated
  - same words in other markup (books): 98%
  - differs in numbers only: 99%
  - otherwise by similarity (Levenshtein), down to a minimum set in the settings
    (70% by default)
  - anything below 100% is marked "to review"
- **Where a save writes:** over the opened file, so the translation is used at
  once (plugins, scripts, plain texts). MCM texts and string tables are read
  by the game in its language, so they go to the file of the destination
  language (`MyMod_japanese.txt`), as xTranslator does; an option also writes
  MCM texts over the source-language file. A save over the opened file is
  always backed up: with backups off, `file.bak` beside it is made once,
  keeping the original.
- **Backup before saving:** xTranslator's "Backup esp/esm" options:
  - simple mode (rename and save), which xbolt does as `file.esp.bak`, made once
  - advanced mode (a backup folder), which xbolt does as
    `<folder>/file.esp.<UTC time>.bak`, keeping the newest N
  - See `xbolt_core::Backup`.

### ESP-ESM Translator

The `BDD/*.eet` dictionaries.

- The format is documented in `xbolt_core::dict::eet` (`EET_` header, then
  `LINE` records of six length-prefixed UTF-8 strings).
- The file name gives the game and the languages: `BDD_SkyrimSE_EN-JA.eet`.
- `BDDOT_*` files are text-only, with no record or field.
- Files for games without a mode (Oblivion, Morrowind, Fallout 3) are skipped
  when a folder is loaded.
- Dictionary files picked by hand (`BDD_Oblivion.eet` for Oblivion's Skyrim
  port) are remembered per mode and loaded at start, like folders: no
  database is picked by its name.
- Checked against its shipped files: about 85k pairs for Skyrim SE and 183k for
  Starfield.

### Books of ported games

Ports change the markup of books, not their words. Oblivion's books in its
Skyrim port (`Oblivion.esm`) against `BDD_Oblivion.eet`:

- `<font face=1>` became `<font face='$SkyrimBooks'>`, `<font face=5>`
  became `$HandwrittenFont`, `<p>` and `<HR>` became `<br>`.
- `<IMG src="Book/x.dds">` became
  `<img src='img://textures/tes4/menus/Book/x.dds'>`.
- Only 62 of 578 books match exactly; 576 match with tags and whitespace
  ignored.

So books are also looked up by their words (`xbolt_core::dict::markup`), and
the translation gets the document's tags: which tag became which is learned
from the document's books the dictionary has. With it, 448 of the 531 texts
with tags get a translation, marked "to review" (translators often re-wrapped
lines, so the `<br>` count can differ). Texts of tags only (20 books of
pictures) have no words to match by: they would all match each other.

Each mode has replacement rules for dictionary translations, applied in
order outside tags (image paths have underscores): for a dictionary whose
spelling differs from the document's, such as a translation writing spaces as
`__` and `_`. None are set by default.

### plamo-translate-desktop

[tanakh/plamo-translate-desktop](https://github.com/tanakh/plamo-translate-desktop),
commit `3d69a11`, by Hideyuki Tanaka, under MIT OR Apache-2.0 (used under MIT).

- It is the base of the PLaMo 3 support: the PFML3 prompt, the llama.cpp
  worker, model discovery and the quality table.
- What went where is listed in `crates/xbolt_plamo/NOTICE.md`.
- The prompt format and quality figures originally come from Preferred Networks'
  model cards on Hugging Face: `pfnet/plamo-3-translate-{0.8b,2b,8b,31b}` and
  their `-GGUF` repositories.
- xbolt supports PLaMo 3 only. PLaMo 2 was dropped on purpose.
- Everything of PLaMo is behind feature `plamo`: without it, `xbolt_plamo` is
  not built, and there are no PLaMo providers, local model window or
  settings. (The provider kinds stay, and the local model settings are kept
  as they are, so a settings file of a `plamo` build still reads.)
- CI and releases build the `plamo` variants on Windows only.

### llama-cpp-rs

The `llama-cpp-2` crate is pinned to a git revision of
[utilityai/llama-cpp-rs](https://github.com/utilityai/llama-cpp-rs). The
crates.io release vendors a llama.cpp without the `plamo3` tokenizer.

Building it needs CMake, a C++ compiler and libclang:

- On Windows with Visual Studio, put its CMake on `PATH` and set
  `LIBCLANG_PATH` to its `VC/Tools/Llvm/x64/bin`.
- llama.cpp, a submodule of llama-cpp-rs, has paths longer than 260
  characters. Run `git config --global core.longpaths true`, and keep
  `git-fetch-with-cli` (`.cargo/config.toml`).

### Same author's projects

- **serde_bsa** of
  [serde-hkx-enhanced](https://github.com/SARDONYX-sard/serde-hkx-enhanced)
  (commit `8558e88`) is the base of `xbolt_bsa`'s BSA reader and `DataDir`,
  relicensed MIT OR Apache-2.0 for xbolt. The BA2 reader is new. The formats
  are described on UESP:
  [Skyrim](https://en.uesp.net/wiki/Skyrim_Mod:Archive_File_Format),
  [Fallout 4](https://en.uesp.net/wiki/Fallout4_Mod:Archive_File_Format).
- **[papyrus_analyzer](https://github.com/SARDONYX-sard/papyrus_analyzer)**
  provides `papyrus_lexer` and `papyrus_pex`, used for `.psc` and `.pex`
  strings (`xbolt_core::papyrus`).
- **d-merge** is the model for the CI shape: lint, test with nextest, build
  artifacts per platform, and release.
- **wheeler_re** is the model for:
  - actions pinned with `gh actions-lock` (`.github/workflows/actions.lock`,
    verified in CI)
  - local actions referenced as `$/.github/actions/...`
  - Rust installed with plain `rustup`

## Decisions

- **Settings:** stored in `./.xbolt/settings.json`, relative to the working
  directory.
- **Background work:** long work (dictionary loading, suggestions,
  heuristics, translation) runs off the UI thread.
  - Dictionaries of xTranslator's size (hundreds of thousands of pairs) build
    their word and number indexes in the background right after loading.
    Building them on the UI thread froze the window.
- **Encodings:**
  - Plugins are decoded per string: UTF-8 with a code-page fallback.
  - Text files are detected by BOM, then UTF-8, then the game's code page.
  - The encoding can be forced per file (status bar), and the forced encoding
    is also used to save.
  - The save encoding can be chosen per file too (status bar, "Saves in"). By
    default it is the game's for plugins and string tables, and the one read
    for texts and Papyrus sources. MCM `.txt` cannot change it (below), and
    the hover says why.
  - `.pex` strings are read and written by xbolt in the encoding chosen
    (forced to read, chosen to save; `PexStr`'s bytes are public), so no
    change to `papyrus_pex` was needed. Without one, they are `papyrus_pex`'s:
    UTF-8 when valid, else Windows-1252, and written as Windows-1252 with
    UTF-8 for characters it lacks. A translation the chosen encoding cannot
    hold fails the save rather than being written with substitutes.
  - MCM `.txt` files are always written as UTF-16LE, the only encoding the game
    reads for them.
- **Windows executable:** the icon and version information are embedded with
  `winresource` (`crates/xbolt_gui/build.rs`, `assets/icon.ico`). The icon is
  drawn in `assets/icon.svg`. `icon-256.png` and `icon.ico` are rendered from it.
