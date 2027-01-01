//! What has to be known about an AI program before it can be asked. Each one says it in a
//! constant beside the code that talks to it, and [`Program::about`] names that.

use std::path::Path;
use std::sync::Arc;

use super::{AiError, Choice, Host, Launch, Writer};

/// Whether a variable of the user is there and not switched off.
pub(super) type IsSet<'a> = &'a dyn Fn(&str) -> bool;

pub(super) type NewWriter = Result<Arc<dyn Writer>, AiError>;

/// Everything about one program. A list with nothing in it says that this was looked at.
pub(super) struct About {
    pub name: &'static str,
    /// What it is called in a terminal.
    pub command: &'static str,
    pub login_command: &'static str,
    /// If the login for cruisectl is another one than the user's own, how to make it.
    pub login_for_us: Option<fn(&Host) -> String>,
    /// Whether it writes stories if the settings name no program. A newer one has to be
    /// named, since it may be there for something else.
    pub is_usual: bool,
    /// Who gets a text if nobody has set another service, in words for the user.
    pub receiver: &'static str,
    /// Whether the name of a model begins with the provider that gets the text.
    pub has_providers: bool,
    /// Variables that say where it keeps its settings and its login. It gets them.
    pub own: &'static [&'static str],
    /// Variables with another login, another service or fewer safeguards. It doesn't get
    /// them, but the user may wonder why they have no effect.
    pub risky: &'static [&'static str],
    /// The start of the names that change how it runs. No program gets one of those, also
    /// if the user says so.
    pub never: &'static [&'static str],
    /// Those of them that only have a login, so the user may pass them on.
    pub logins: &'static [&'static str],
    /// The variables that send it to another service.
    pub elsewhere: fn(IsSet<'_>, &Choice) -> Vec<String>,
    /// What is in such a variable if it leads to the usual service.
    pub usual_place: Option<&'static str>,
    /// What helps if it doesn't know one of our options.
    pub if_outdated: &'static str,
    /// Asks for the version, without any folder of ours.
    pub version: fn() -> Launch,
    /// `None` if it writes no stories.
    pub writer: Option<fn(&Host, &Choice) -> NewWriter>,
}

pub(crate) const UPDATE: &str = "Update it and try again.";

/// Nobody can tell then whether it would give a text to one of them.
pub(super) const UNKNOWN_SERVERS: &str = "It doesn't say which MCP servers it would start, so it \
                                          got nothing. Update it and try again.";
/// What the user can't switch off, so they have to know it.
pub(super) const HOOKS_RUN: &str =
    "Hooks that your organization demands still run, and can see your text.";

pub(super) fn without_settings(file: &Path) -> String {
    format!("cruisectl doesn't use your settings in {}.", file.display())
}
