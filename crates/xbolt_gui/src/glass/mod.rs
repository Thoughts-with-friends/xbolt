//! The glass look: macOS-like translucent surfaces and widgets drawn on them.
//!
//! - [`Palette`]: the color tokens of a theme, installed into egui's style.
//! - [`chrome`]: the window's glass, the OS backdrop and a macOS title bar.
//! - [`widgets`]: buttons, segmented controls, switches, list rows, cards.

pub(crate) mod chrome;
pub(crate) mod paint;
mod palette;
pub(crate) mod widgets;

pub(crate) use self::{
    chrome::{Backdrop, WindowControls},
    palette::{PRESETS, Palette, THEMES_DIR},
    widgets::{Button, Switch},
};
