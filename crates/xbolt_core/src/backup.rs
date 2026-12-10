//! Backups of the files a save overwrites, as xTranslator's "Backup esp/esm"
//! option makes them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Where a save keeps the file it overwrites.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Backup {
    /// No backup.
    Off,
    /// `file.esp.bak` beside the file, made once: later saves keep it, so it
    /// stays the original (xTranslator's simple mode).
    #[default]
    Beside,
    /// `<dir>/file.esp.<UTC time>.bak` at every save, keeping the newest
    /// `keep` of each file (0: all) and the oldest, the original
    /// (xTranslator's advanced mode). An empty `dir` is the folder `backup`
    /// beside the file.
    Folder { dir: PathBuf, keep: usize },
}

impl Backup {
    /// Backs up `path` before it is overwritten. Returns the backup made, if any.
    ///
    /// # Errors
    /// When copying fails, or an old backup cannot be removed.
    pub fn make(&self, path: &Path) -> Result<Option<PathBuf>> {
        if !path.is_file() {
            return Ok(None);
        }
        let Some(name) = path.file_name() else { return Ok(None) };
        match self {
            Self::Off => Ok(None),
            Self::Beside => {
                let mut bak = name.to_owned();
                bak.push(".bak");
                let bak = path.with_file_name(bak);
                if bak.exists() {
                    return Ok(None);
                }
                std::fs::copy(path, &bak).map_err(Error::io(&bak))?;
                Ok(Some(bak))
            }
            Self::Folder { dir, keep } => {
                // No folder chosen yet: `backup` beside the file.
                let dir = if dir.as_os_str().is_empty() {
                    &path.with_file_name("backup")
                } else {
                    dir
                };
                std::fs::create_dir_all(dir).map_err(Error::io(dir))?;
                let name = name.to_string_lossy();
                let bak = dir.join(format!("{name}.{}.bak", timestamp(std::time::SystemTime::now())));
                std::fs::copy(path, &bak).map_err(Error::io(&bak))?;
                if *keep > 0 {
                    prune(dir, &name, *keep)?;
                }
                Ok(Some(bak))
            }
        }
    }
}

/// Removes the oldest backups of `name` in `dir` beyond `keep`, but not the
/// oldest of all: the file before xbolt first wrote it.
fn prune(dir: &Path, name: &str, keep: usize) -> Result<()> {
    let prefix = format!("{name}.");
    let mut baks: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(Error::io(dir))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.strip_prefix(&prefix)
                    .and_then(|rest| rest.strip_suffix(".bak"))
                    .is_some_and(is_timestamp)
            })
        })
        .collect();
    // The timestamps sort as text.
    baks.sort();
    let old = baks.len().saturating_sub(keep);
    for p in baks[..old].iter().skip(1) {
        std::fs::remove_file(p).map_err(Error::io(p))?;
    }
    Ok(())
}

/// `20261204-031600Z`: UTC, sorting as text.
fn timestamp(t: std::time::SystemTime) -> String {
    let secs = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 16 && b[8] == b'-' && b[15] == b'Z' && b[..8].iter().chain(&b[9..15]).all(u8::is_ascii_digit)
}

/// The date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
const fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_354_160);
        assert_eq!(timestamp(t), "20261204-031600Z");
        assert_eq!(timestamp(std::time::UNIX_EPOCH), "19700101-000000Z");
        assert!(is_timestamp("20261204-031600Z"));
        assert!(!is_timestamp("20261204-031600"));
    }

    #[test]
    fn beside_keeps_the_original() {
        let dir = std::env::temp_dir().join(format!("xbolt_backup_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.esp");
        std::fs::write(&f, "original").unwrap();
        assert!(Backup::Beside.make(&f).unwrap().is_some());
        std::fs::write(&f, "translated").unwrap();
        assert!(Backup::Beside.make(&f).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(dir.join("a.esp.bak")).unwrap(), "original");

        let baks = dir.join("baks");
        for n in ["20260101-000000Z", "20260102-000000Z", "20260103-000000Z"] {
            std::fs::create_dir_all(&baks).unwrap();
            std::fs::write(baks.join(format!("a.esp.{n}.bak")), n).unwrap();
        }
        std::fs::write(baks.join("other.esp.20250101-000000Z.bak"), "").unwrap();
        let made = Backup::Folder {
            dir: baks.clone(),
            keep: 2,
        }
        .make(&f)
        .unwrap()
        .unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&baks)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left.len(), 4, "{left:?}");
        // The original stays, then the newest two.
        assert!(left.contains(&"a.esp.20260101-000000Z.bak".to_owned()));
        assert!(!left.contains(&"a.esp.20260102-000000Z.bak".to_owned()));
        assert!(left.contains(&"a.esp.20260103-000000Z.bak".to_owned()));
        assert!(left.contains(&made.file_name().unwrap().to_string_lossy().into_owned()));
        assert!(left.contains(&"other.esp.20250101-000000Z.bak".to_owned()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
