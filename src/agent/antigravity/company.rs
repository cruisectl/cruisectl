//! What a company may say about Antigravity CLI on this computer.
//!
//! Our sandbox shows our own file in the place of this one. So nothing in it can allow an agent
//! more, but what it forbids doesn't count either. An agent only starts if there is nothing in
//! it.

use crate::agent::company::{Company, Stop};

/// Where Antigravity CLI reads it.
pub(super) const PLACE: &str = "/etc/antigravity/admin_settings.json";

pub(super) const COMPANY: Company = Company {
    folder: "antigravity",
    on_macos: None,
    files: &["admin_settings.json"],
    more_files: None,
    harmless_files: &[],
    unfit_files: &[],
    placeholders: &[],
    stop: |key, _| Some(Stop::More(key.into())),
};
