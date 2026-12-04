//! Builds a dictionary from a plugin and its translation:
//! `cargo run -p xbolt_core --example pair -- Morrowind.esm tes3jp_Morrowind.esp out.cache [english japanese]`.

use std::path::PathBuf;

use xbolt_core::{Document, Game, dict};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [src, dst, out, rest @ ..] = args.as_slice() else {
        eprintln!("usage: pair <source plugin> <translated plugin> <out.cache> [source_lang dest_lang]");
        std::process::exit(2);
    };
    let (sl, dl) = match rest {
        [s, d] => (s.as_str(), d.as_str()),
        _ => ("english", "japanese"),
    };
    let open =
        |p: &str, lang| Document::open(&PathBuf::from(p), Game::SkyrimSE, lang).unwrap_or_else(|e| panic!("{p}: {e}"));
    let (s, d) = (open(src, sl), open(dst, dl));
    println!(
        "{}: {} texts ({}), {}: {} texts ({})",
        s.name(),
        s.entries.len(),
        s.encoding,
        d.name(),
        d.entries.len(),
        d.encoding
    );
    let pairs = dict::pair::pair(&s, &d);
    for p in pairs.iter().step_by((pairs.len() / 8).max(1)).take(8) {
        let cut = |t: &str| t.chars().take(60).collect::<String>().replace('\n', " ");
        println!("  {} → {}", cut(&p.source), cut(&p.dest));
    }
    std::fs::write(out, dict::vocabulary::cache_to_bytes(&pairs)).unwrap();
    println!("{} pairs → {out}", pairs.len());
}
