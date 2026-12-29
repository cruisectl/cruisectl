//! The list of models that suit this computer, without llmfit on it.

use super::home::Home;

#[test]
fn without_llmfit_it_says_how_to_go_on() {
    // This home has no `PATH`, so an llmfit of the user is out of reach.
    let output = Home::new().run(&["models"]);

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let text = String::from_utf8(output.stderr).expect("text");
    assert!(text.starts_with("llmfit isn't installed."), "{text}");
    assert!(text.contains("agents = ["), "{text}");
}
