//! Plugins and their string tables on disk.

use std::path::{Path, PathBuf};

use xbolt_esp::{Encoding, StringList, StringsFile};

use crate::{Error, Result};

/// Finds `Strings/<stem>_<language>.<EXT>` next to a plugin, ignoring case
/// (the game ships upper and lower case names).
pub fn find_table(plugin: &Path, language: &str, list: StringList) -> Option<PathBuf> {
    let expected = list.path_for(plugin, language);
    if expected.is_file() {
        return Some(expected);
    }
    let dir = expected.parent()?;
    let name = expected.file_name()?.to_string_lossy().to_lowercase();
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == name)
    })
}

/// Loads the three string tables of a localized plugin. A missing STRINGS
/// table is an error; missing DL/IL tables are empty.
///
/// # Errors
/// When the STRINGS table is missing or a table is malformed.
pub fn load_tables(plugin: &Path, language: &str, enc: Encoding) -> Result<[Option<StringsFile>; 3]> {
    let mut out: [Option<StringsFile>; 3] = [None, None, None];
    for list in StringList::ALL {
        match find_table(plugin, language, list) {
            Some(p) => {
                let t = StringsFile::read(&p, enc).map_err(|source| Error::Plugin {
                    path: p.clone(),
                    source,
                })?;
                out[list as usize] = Some(t);
            }
            None if list == StringList::Strings => {
                return Err(Error::MissingStrings {
                    path: plugin.to_owned(),
                    expected: list.path_for(plugin, language),
                });
            }
            None => {}
        }
    }
    Ok(out)
}
