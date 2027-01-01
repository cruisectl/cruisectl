//! What a company may say about Copilot on this computer.
//!
//! Our sandbox doesn't show these files. So nothing in them can allow an agent more, but what
//! they forbid doesn't count either. An agent only starts if there is nothing in them.

use crate::agent::company::{Company, Stop};

/// The folder can also have one with rules, which is not named here, so it stops an agent.
pub(super) const COMPANY: Company = Company {
    folder: "github-copilot",
    on_macos: None,
    files: &["managed-settings.json"],
    more_files: None,
    harmless_files: &[],
    unfit_files: &[],
    placeholders: &[],
    stop: |key, _| Some(Stop::More(key.into())),
};
