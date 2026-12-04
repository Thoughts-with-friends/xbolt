//! Lists the strings xbolt finds in files, and checks that plugins round-trip.
//!
//! `cargo run -p xbolt_core --example inspect -- <file>... [--lang english]`

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let lang = match args.iter().position(|a| a == "--lang") {
        Some(i) if i + 1 < args.len() => {
            let l = args.remove(i + 1);
            args.remove(i);
            l
        }
        _ => "english".to_owned(),
    };
    for path in args {
        let path = std::path::Path::new(&path);
        match xbolt_core::Document::open(path, xbolt_core::Game::SkyrimSE, &lang) {
            Ok(doc) => {
                println!(
                    "== {} ({}, {} strings)",
                    path.display(),
                    doc.kind.label(),
                    doc.entries.len()
                );
                for e in doc.entries.iter().take(40) {
                    let mark = if e.translatable { ' ' } else { '-' };
                    println!("{mark} {:<28} {:?}", e.context, e.source);
                }
            }
            Err(e) => println!("== {}: {e}", path.display()),
        }
        let is_plugin = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| ["esp", "esm", "esl"].contains(&e.to_ascii_lowercase().as_str()));
        if is_plugin {
            let bytes = std::fs::read(path).unwrap_or_default();
            let written = if xbolt_core::esp::tes3::is_tes3(&bytes) {
                xbolt_core::esp::tes3::Tes3Plugin::parse(&bytes).and_then(|p| p.to_bytes())
            } else {
                xbolt_core::esp::Plugin::parse(&bytes).and_then(|p| p.to_bytes())
            };
            match written {
                Ok(b) => println!("round trip: {}", if b == bytes { "identical" } else { "DIFFERENT" }),
                Err(e) => println!("round trip: {e}"),
            }
        }
    }
}
