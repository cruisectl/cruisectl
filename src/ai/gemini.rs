//! Gemini CLI, which only works as an agent so far. It writes no stories.

use super::Launch;
use super::about::{About, UPDATE};

pub(super) const ABOUT: About = About {
    name: "Gemini CLI",
    command: "gemini",
    login_command: "gemini",
    login_for_us: None,
    is_usual: false,
    receiver: "Google",
    has_providers: false,
    own: &["GEMINI_CLI_HOME"],
    // It is only asked for its version with the variables of the user.
    risky: &[],
    never: &["GEMINI_", "GOOGLE_GEMINI_", "GOOGLE_GENAI_"],
    // OpenCode can use it too.
    logins: &["GEMINI_API_KEY"],
    elsewhere: |_, _| Vec::new(),
    usual_place: None,
    if_outdated: UPDATE,
    version,
    writer: None,
};

fn version() -> Launch {
    Launch {
        // Otherwise it starts itself a second time.
        variables: vec![("GEMINI_CLI_NO_RELAUNCH", "true".into())],
        ..Launch::question(["--version"])
    }
}
