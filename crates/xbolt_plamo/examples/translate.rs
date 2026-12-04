//! Translates one text with a local GGUF model:
//! `cargo run -p xbolt_plamo --features llama --example translate -- model.gguf "Iron Sword"`.

use std::path::PathBuf;

use tokio_util::sync::CancellationToken;
use xbolt_plamo::engine::{Engine, EngineOptions};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(model), Some(text)) = (args.next(), args.next()) else {
        eprintln!("usage: translate <model.gguf> <text>");
        std::process::exit(2);
    };
    let options = EngineOptions {
        n_ctx: 4096,
        gpu_layers: 0,
    };
    let engine = Engine::load(&PathBuf::from(model), options, || {});
    let req = xbolt_plamo::Request {
        text: &text,
        source_lang: "english",
        dest_lang: "japanese",
        glossary: &[],
    };
    match engine.translate(&req, 512, CancellationToken::new()).await {
        Ok(t) => println!("{t}"),
        Err(e) => {
            eprintln!("error: {e} ({:?})", engine.state());
            std::process::exit(1);
        }
    }
}
