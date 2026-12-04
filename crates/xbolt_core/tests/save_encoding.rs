//! Saving in an encoding chosen by the user.

use xbolt_core::{Document, FixedEncoding, Game, Status, text::TextEncoding};

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("xbolt_enc_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn text_saved_in_the_chosen_encoding() {
    let src = temp("notes.txt");
    std::fs::write(&src, "Hello\r\n").unwrap();
    let mut doc = Document::open(&src, Game::SkyrimSE, "english").unwrap();
    assert!(
        doc.save_encodings()
            .unwrap()
            .contains(&TextEncoding::CodePage(xbolt_core::encoding_rs::SHIFT_JIS))
    );
    assert_eq!(doc.auto_save_encoding("japanese"), "UTF-8");
    doc.entries[0].set_translation("こんにちは".to_owned(), Status::Translated);
    doc.save_encoding = Some(TextEncoding::CodePage(xbolt_core::encoding_rs::SHIFT_JIS));
    let out = temp("notes_ja.txt");
    doc.save(&out, "japanese").unwrap();
    let (expected, _, _) = xbolt_core::encoding_rs::SHIFT_JIS.encode("こんにちは\r\n");
    assert_eq!(std::fs::read(&out).unwrap(), expected.as_ref());
}

#[test]
fn mcm_is_fixed() {
    let src = temp("mymod_english.txt");
    std::fs::write(&src, "$KEY\tValue\r\n").unwrap();
    let doc = Document::open(&src, Game::SkyrimSE, "english").unwrap();
    assert_eq!(doc.save_encodings(), Err(FixedEncoding::Mcm));
}

#[test]
fn labels_round_trip() {
    for e in [
        TextEncoding::Utf8,
        TextEncoding::Utf8Bom,
        TextEncoding::Utf16Le,
        TextEncoding::CodePage(xbolt_core::encoding_rs::SHIFT_JIS),
    ] {
        assert_eq!(TextEncoding::from_label(e.label()), Some(e));
    }
}
