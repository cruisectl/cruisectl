//! The only owner of the state: it syncs, applies actions and undoes them.

pub(crate) mod account;
mod action_log;
mod answer;
mod at_work;
mod board;
mod call;
#[cfg(test)]
mod captured;
mod change;
mod core;
mod create;
mod deeds;
mod details;
mod disk;
mod edit;
mod ending;
mod failure;
pub mod fixes;
pub(crate) mod github_account;
mod hosting;
pub(crate) mod hub;
mod last_looks;
pub mod lifecycle;
mod linking;
pub(crate) mod lock;
pub(crate) mod log;
mod login;
mod look;
mod made_up;
mod marks;
mod muting;
mod noticed;
mod notify;
mod numbers;
mod open_file;
mod order;
mod own_thread;
mod pace;
mod parts;
mod post;
mod questions;
mod recent;
mod report;
mod review_story;
mod rules;
mod said;
#[cfg(test)]
mod sandbox_tests;
mod save_queue;
mod saving;
mod server;
pub(crate) mod sessions;
pub(crate) mod settings_file;
pub(crate) mod socket;
mod sprints;
mod state;
mod stop;
mod sync;
mod text;
mod trouble;
mod turns;
mod undo;
mod undoing;
mod wish;
#[cfg(test)]
mod with_github;
#[cfg(test)]
mod with_jira;
pub mod works;

pub use self::core::Engine;
pub use self::create::Desk;
pub(crate) use self::open_file::remove_all_copies;
pub(crate) use self::server::LONGEST_STOP;
