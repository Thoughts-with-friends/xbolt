//! Looking into a file of an archive: its text, its picture, or its first
//! bytes; and opening it with another program, extracted to a temporary
//! folder.

use std::path::{Path, PathBuf};

use crate::{app::App, i18n::K};

/// Files larger than this (as stored) are not read for a preview.
const MAX_PREVIEW: u64 = 32 * 1024 * 1024;
/// Text shown at most, in bytes.
const MAX_TEXT: usize = 512 * 1024;
/// Bytes shown as hex for other files.
const HEX_BYTES: usize = 4096;

/// Extensions of text files.
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "psc", "ini", "json", "xml", "csv", "yaml", "yml", "toml", "log", "md", "cfg", "lst", "html", "htm", "lua",
    "js", "hkx.xml", "lip.txt",
];
/// Extensions of pictures the preview decodes.
const IMAGE_EXTENSIONS: &[&str] = &["dds", "png", "jpg", "jpeg", "tga", "bmp", "webp"];

/// What the preview shows of a file.
pub(crate) enum Preview {
    Text {
        text: String,
        cut: bool,
        encoding: String,
    },
    Image(egui::TextureHandle),
    /// The first bytes, as a hex dump.
    Hex(String),
    /// Not read: larger than [`MAX_PREVIEW`].
    TooLarge,
    Error(String),
}

/// `xx xx … |ascii|` lines of the first [`HEX_BYTES`] of `bytes`.
fn hex_dump(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for (i, chunk) in bytes[..bytes.len().min(HEX_BYTES)].chunks(16).enumerate() {
        let _ = write!(out, "{:08x}  ", i * 16);
        for j in 0..16 {
            match chunk.get(j) {
                Some(b) => {
                    let _ = write!(out, "{b:02x} ");
                }
                None => out.push_str("   "),
            }
        }
        out.push(' ');
        out.extend(chunk.iter().map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            }
        }));
        out.push('\n');
    }
    out
}

/// Whether the bytes look like text: no NUL in the start (UTF-16 has a BOM).
fn looks_like_text(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) || !bytes[..bytes.len().min(8192)].contains(&0)
}

fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    // Two-part extensions first (`.hkx.xml`).
    TEXT_EXTENSIONS
        .iter()
        .find(|e| e.contains('.') && name.ends_with(&format!(".{e}")))
        .map_or_else(
            || name.rsplit_once('.').map(|(_, e)| e.to_owned()).unwrap_or_default(),
            |e| (*e).to_owned(),
        )
}

/// The preview of `bytes`, the file `path` of an archive.
fn preview_of(ctx: &egui::Context, path: &str, bytes: &[u8]) -> Preview {
    let ext = extension(path);
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        let format = image::ImageFormat::from_extension(&ext);
        let decoded = match format {
            Some(f) => image::load_from_memory_with_format(bytes, f),
            None => image::load_from_memory(bytes),
        };
        return match decoded {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                Preview::Image(ctx.load_texture(format!("archive_preview:{path}"), color, egui::TextureOptions::LINEAR))
            }
            // BC7 and other DDS formats the decoder lacks: show the header.
            Err(e) => Preview::Error(format!("{e}\n\n{}", hex_dump(&bytes[..bytes.len().min(256)]))),
        };
    }
    if TEXT_EXTENSIONS.contains(&ext.as_str()) || looks_like_text(bytes) {
        let (mut text, encoding) = xbolt_core::text::decode(bytes);
        let cut = text.len() > MAX_TEXT;
        if cut {
            let mut end = MAX_TEXT;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        return Preview::Text {
            text,
            cut,
            encoding: encoding.label().to_owned(),
        };
    }
    Preview::Hex(hex_dump(bytes))
}

/// A new folder in the temporary folder, for files opened with another program.
fn temp_dir(kind: &str) -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_nanos());
    let dir = std::env::temp_dir().join(kind).join(nanos.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// The text editor of the system.
fn open_in_text_editor(path: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        open::with_detached(path, "notepad")
    } else if cfg!(target_os = "macos") {
        open::with_detached(path, "TextEdit")
    } else {
        open::that_detached(path)
    }
}

impl App {
    /// Reads the preview of row `id`, unless it is shown already.
    pub(crate) fn ensure_preview(&mut self, id: usize) {
        let a = &mut self.archives;
        if a.preview.as_ref().is_some_and(|(r, _)| *r == id) {
            return;
        }
        let Some(row) = a.rows.get(id) else { return };
        let p = if row.size > MAX_PREVIEW {
            Preview::TooLarge
        } else {
            match a.open[row.archive].read(&row.path) {
                Ok(Some(bytes)) => preview_of(&self.ctx, &row.path, &bytes),
                Ok(None) => Preview::Error(format!("{}: not found", row.path)),
                Err(e) => Preview::Error(e.to_string()),
            }
        };
        a.preview = Some((id, p));
    }

    /// Extracts row `id` into a temporary folder and opens it with the
    /// program of its kind (`text`: with the text editor).
    pub(crate) fn open_row_with(&mut self, id: usize, text: bool) {
        let Some(row) = self.archives.rows.get(id) else { return };
        let r = (|| {
            let bytes = self.archives.open[row.archive]
                .read(&row.path)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("{}: not found", row.path))?;
            let name = row.path.rsplit('/').next().unwrap_or(&row.path);
            let out = temp_dir("xbolt_open")?.join(name);
            std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
            let opened = if text {
                open_in_text_editor(&out)
            } else {
                open::that_detached(&out)
            };
            opened.map_err(|e| format!("{}: {e}", out.display()))
        })();
        match r {
            Ok(()) => self.log(format!("{}: {}", self.t(K::OpenedWith), row.path)),
            Err(e) => self.notify(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_extensions() {
        assert_eq!(extension("meshes/a.HKX.xml"), "hkx.xml");
        assert_eq!(extension("textures/a.dds"), "dds");
        assert_eq!(extension("noext"), "");
        let d = hex_dump(b"AB\0");
        assert!(d.starts_with("00000000  41 42 00 "), "{d}");
        assert!(d.trim_end().ends_with("AB."), "{d}");
        assert!(looks_like_text(b"hello"));
        assert!(!looks_like_text(b"he\0llo"));
    }
}
