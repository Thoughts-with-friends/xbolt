//! What the app does, by subject.

mod archive_preview;
mod archives;
mod dictionary;
mod display;
mod files;
mod games;
#[cfg(feature = "plamo")]
mod local_model;
mod poll;
mod translate;

#[cfg(feature = "plamo")]
pub(crate) use self::local_model::{LocalModel, human_size, is_downloaded, local_models, plamo_desktop_dir};
pub(crate) use self::{
    archive_preview::Preview,
    archives::{ArchiveSort, Archives, DragOut, FolderNode, is_archive},
    dictionary::{DictApplyJob, HeuristicJob, Suggestion},
    games::Imported,
};
