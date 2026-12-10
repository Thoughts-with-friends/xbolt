//! Translating a compiled script keeps identifiers that share a translated text.
//!
//! `fixtures/XboltTest.pex` is `fixtures/XboltTest.psc` compiled by papyrus_analyzer's compiler.

use std::path::Path;

use xbolt_core::{DocKind, Document, Status};

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

#[test]
fn pex_translation_keeps_identifiers() {
    let mut doc = Document::open(&fixture("XboltTest.pex"), xbolt_core::Game::SkyrimSE, "english").unwrap();
    assert_eq!(doc.kind, DocKind::Pex);
    let sources: Vec<_> = doc.entries.iter().map(|e| e.source.as_str()).collect();
    assert_eq!(sources, ["Hello there", "Plain text\nwith a line", "IdleStop", "Run"]);
    assert!(!doc.entries[2].translatable, "passed to SendAnimationEvent");

    for e in &mut doc.entries {
        let t = format!("[{}]", e.source);
        e.set_translation(t, Status::Translated);
    }
    let out = std::env::temp_dir()
        .join(format!("xbolt_pex_{}", std::process::id()))
        .join("XboltTest.pex");
    doc.save(&out, "japanese").unwrap();

    let again = Document::open(&out, xbolt_core::Game::SkyrimSE, "english").unwrap();
    let texts: Vec<_> = again.entries.iter().map(|e| e.source.as_str()).collect();
    assert_eq!(
        texts,
        ["[Hello there]", "[Plain text\nwith a line]", "[IdleStop]", "[Run]"]
    );

    // The function `Run` keeps its name.
    let bytes = std::fs::read(&out).unwrap();
    let pex = papyrus_pex::PexFile::from_bytes(&bytes).unwrap();
    let names: Vec<_> = pex.objects[0].states[0]
        .functions
        .iter()
        .map(|f| pex.string_table[f.name.0 as usize].decode().into_owned())
        .collect();
    assert!(names.iter().any(|n| n == "Run"), "{names:?}");
    std::fs::remove_dir_all(out.parent().unwrap()).unwrap();
}

#[test]
fn psc_translation_round_trip() {
    let mut doc = Document::open(&fixture("XboltTest.psc"), xbolt_core::Game::SkyrimSE, "english").unwrap();
    assert_eq!(doc.entries.len(), 4);
    doc.entries[1].set_translation("平文\n改行", Status::Translated);
    let out = std::env::temp_dir()
        .join(format!("xbolt_psc_{}", std::process::id()))
        .join("XboltTest.psc");
    doc.save(&out, "japanese").unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains(r#"Show("平文\n改行")"#), "{text}");
    assert!(text.contains(r#"SendAnimationEvent("IdleStop")"#));
    std::fs::remove_dir_all(out.parent().unwrap()).unwrap();
}

#[test]
fn pex_saved_in_the_chosen_encoding() {
    use xbolt_core::{encoding_rs::SHIFT_JIS, text::TextEncoding};
    let mut doc = Document::open(&fixture("XboltTest.pex"), xbolt_core::Game::SkyrimSE, "english").unwrap();
    assert!(
        doc.save_encodings()
            .unwrap()
            .contains(&TextEncoding::CodePage(SHIFT_JIS))
    );
    doc.entries[0].set_translation("こんにちは", Status::Translated);
    doc.save_encoding = Some(TextEncoding::CodePage(SHIFT_JIS));
    let dir = std::env::temp_dir().join(format!("xbolt_pex_sjis_{}", std::process::id()));
    let out = dir.join("XboltTest.pex");
    doc.save(&out, "japanese").unwrap();

    // The bytes are Shift_JIS; read back in it, the text is the same.
    let bytes = std::fs::read(&out).unwrap();
    let sjis = SHIFT_JIS.encode("こんにちは").0;
    assert!(bytes.windows(sjis.len()).any(|w| w == sjis.as_ref()));
    let again = Document::open_with(&out, xbolt_core::Game::SkyrimSE, "english", Some(SHIFT_JIS)).unwrap();
    // Translations are appended to the string table: found anywhere.
    assert!(again.entries.iter().any(|e| e.source == "こんにちは"));

    // A character Windows-1252 has not: an error, nothing written in its place.
    doc.save_encoding = Some(TextEncoding::CodePage(xbolt_core::encoding_rs::WINDOWS_1252));
    assert!(doc.save(&dir.join("bad.pex"), "japanese").is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
