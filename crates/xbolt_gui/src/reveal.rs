//! Opening folders and showing a file in the file manager.
//!
//! Adapted from d-merge's `gui_shared::fs` (by the same author, who allowed
//! its use here). Windows selects with `explorer /select,` rather than
//! `SHOpenFolderAndSelectItems`, which needs `unsafe` (forbidden here).

use std::path::{Path, PathBuf};

/// `dir`, or its closest ancestor that exists (a path stored before a drive
/// letter changed, a file not written yet).
fn existing_dir_or_ancestor(dir: &Path) -> Result<PathBuf, String> {
    dir.ancestors()
        .find(|p| p.exists())
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("no folder of {} exists", dir.display()))
}

/// Opens `dir` (or what exists of it) in the file manager.
///
/// # Errors
/// When nothing of it exists or the file manager does not start.
pub(crate) fn open_dir(dir: &Path) -> Result<(), String> {
    let dir = existing_dir_or_ancestor(dir)?;
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(&dir)
        .spawn()
        .map(drop)
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// Shows `file` selected in the file manager, as VS Code's "Reveal in File
/// Explorer". A file that does not exist opens what exists of its folder, as
/// does a file manager that cannot select. Runs on a thread of its own: the
/// shell may take a moment.
///
/// # Errors
/// When the folder cannot be opened or the thread not started.
pub(crate) fn reveal_file(file: &Path) -> Result<(), String> {
    if !file.is_file() {
        return open_dir(file.parent().unwrap_or(file));
    }
    // Not `canonicalize`: on Windows it gives `\\?\D:\...`, which the shell does not take.
    let file = std::path::absolute(file).map_err(|e| format!("{}: {e}", file.display()))?;
    std::thread::Builder::new()
        .name("reveal_file".to_owned())
        .spawn(move || {
            if reveal_selected(&file).is_err() {
                let _ = open_dir(file.parent().unwrap_or(&file));
            }
        })
        .map(drop)
        .map_err(|e| format!("reveal_file: {e}"))
}

#[cfg(windows)]
fn reveal_selected(file: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt as _;
    // Explorer reads `/select,"<path>"` itself, not as quoted arguments; it
    // wants `\`. Its exit code says nothing (1 on success).
    let path = file.display().to_string().replace('/', "\\");
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(drop)
}

#[cfg(target_os = "macos")]
fn reveal_selected(file: &Path) -> std::io::Result<()> {
    let status = std::process::Command::new("open").arg("-R").arg(file).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("Finder did not take it"))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn reveal_selected(file: &Path) -> std::io::Result<()> {
    let uri = format!("array:string:{}", file_uri(file));
    let status = std::process::Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
        ])
        .args([
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
        ])
        .arg(uri)
        .arg("string:")
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("no file manager took it"))
    }
}

/// `file://` and the path, its bytes other than the safe ones percent-encoded.
///
/// e.g. `/home/a/My Mod/#0106.txt` -> `file:///home/a/My%20Mod/%230106.txt`
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn file_uri(file: &Path) -> String {
    use std::fmt::Write as _;
    let path = file.to_string_lossy();
    let mut uri = String::with_capacity(path.len() + 16);
    uri.push_str("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_uri_is_percent_encoded() {
        assert_eq!(
            file_uri(Path::new("/home/a/My Mod/#0106.txt")),
            "file:///home/a/My%20Mod/%230106.txt"
        );
    }

    #[test]
    fn a_missing_folder_opens_what_exists() {
        let tmp = std::env::temp_dir();
        assert_eq!(existing_dir_or_ancestor(&tmp.join("no/such/dir")).unwrap(), tmp);
    }
}
