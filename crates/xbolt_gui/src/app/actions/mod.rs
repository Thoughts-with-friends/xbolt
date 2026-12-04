//! What the app does, by subject.

mod dictionary;
mod display;
mod files;
mod games;
mod local_model;
mod poll;
mod translate;

pub(crate) use self::{
    dictionary::{HeuristicJob, Suggestion},
    files::ImportDialog,
    games::Imported,
    local_model::{LocalModel, find_llama_server, human_size, install_command, is_downloaded, local_models},
};
