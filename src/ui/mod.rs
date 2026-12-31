//! The terminal user interface.

mod actions;
pub mod app;
pub mod below;
mod blocks;
pub(crate) mod browser;
pub mod client;
pub mod command;
pub mod editor;
mod entries;
pub mod find;
pub mod forms;
pub mod guide;
pub mod hits;
pub mod inbox;
pub mod keeper;
pub mod key;
pub mod keymap;
pub mod layout;
pub mod link;
mod notices;
pub mod pane;
pub mod saving;
pub mod screens;
pub mod signs;
#[cfg(test)]
mod sources;
mod suggest;
pub mod terminal;
pub mod text;
pub mod theme;
mod unsaved;

pub use command::{Cmd, PaneCmd, ScreenId, SprintCmd};
