//! PLaMo Translate for xbolt: Preferred Networks' translation models, run
//! locally.
//!
//! - [`prompt`]: the prompt of PLaMo 3 Translate (PFML3).
//! - [`catalog`]: PFN's GGUF files on Hugging Face, and their published quality.
//! - [`hf`]: listing repositories and resumable downloads.
//! - [`server`]: translating through llama.cpp's `llama-server`.
//! - [`engine`] (feature `llama`): llama.cpp in this process.
//!
//! # References
//!
//! Much of the PLaMo 3 support follows
//! [plamo-translate-desktop](https://github.com/tanakh/plamo-translate-desktop)
//! by Hideyuki Tanaka (commit 3d69a11, MIT OR Apache-2.0); each adapted module
//! says what it took, and `NOTICE.md` carries its license. The prompt format
//! and quality figures come from PFN's model cards
//! (`pfnet/plamo-3-translate-{0.8b,2b,8b,31b}` and their `-GGUF` repositories).

pub mod catalog;
#[cfg(feature = "llama")]
pub mod engine;
mod error;
pub mod hf;
pub mod prompt;
pub mod server;

pub use self::{
    error::{Error, Result},
    prompt::Request,
};

/// Whether this build runs models in process (feature `llama`).
pub const IN_PROCESS: bool = cfg!(feature = "llama");
