//! Antigravity CLI, which only works as an agent so far. It writes no stories.

use super::Launch;
use super::about::{About, UPDATE};

pub(super) const ABOUT: About = About {
    name: "Antigravity CLI",
    command: "agy",
    login_command: "agy",
    login_for_us: None,
    is_usual: false,
    receiver: "Google",
    has_providers: false,
    own: &[],
    // It is only asked for its version with the variables of the user.
    risky: &[],
    never: &[
        "AGY_",
        "ANTIGRAVITY_",
        "GEMINI_",
        "GOOGLE_GEMINI_",
        "GOOGLE_GENAI_",
    ],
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
        // Otherwise it could put a newer one in its place.
        variables: vec![("AGY_CLI_DISABLE_AUTO_UPDATE", "true".into())],
        ..Launch::question(["--version"])
    }
}
