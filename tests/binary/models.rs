//! How to choose a model for agents that runs on this computer.

use super::home::Home;

#[test]
fn how_to_choose_a_local_model_is_told_without_any_other_program() {
    // This home has no `PATH`, so neither Ollama nor llmfit is there.
    let output = Home::new().run(&["models"]);

    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("text");
    let parts = [
        "Tools:",
        "64,000 tokens",
        "20 billion",
        "https://ollama.com/search?c=tools",
        "llmfit",
        "OLLAMA_CONTEXT_LENGTH=64000",
        "agents = [\"opencode: ollama/<model>\"]",
    ];
    for part in parts {
        assert!(text.contains(part), "{part:?} in\n{text}");
    }
}
