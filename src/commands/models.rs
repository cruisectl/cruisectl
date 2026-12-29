//! Says how to choose a model for agents that runs on this computer. It names no model, since
//! new ones appear all the time.

use std::io::{self, Write};

use super::cannot_write;
use crate::ai::local::{ENOUGH_TOKENS, SMALL};
use crate::domain::grouped;

pub(super) fn run() -> Result<(), String> {
    let written = write!(io::stdout(), "{}", guidance());
    written.map_err(|error| cannot_write(&error))
}

fn guidance() -> String {
    let tokens = grouped(ENOUGH_TOKENS);
    format!(
        "\
Agents can work with a model on this computer, through Ollama and OpenCode.

What to look for in a model:
- Tools: without them, it can't work as an agent.
- Context: it has to keep about {tokens} tokens in mind.
- Size: with fewer than {SMALL} billion parameters, it often needs your help, even in
  a small story.
- Memory: it needs far more than its download, because an agent keeps a lot in
  mind. Plan for some GB more on the graphics card, and 10 GB of normal memory.
- Speed: what doesn't fit on the graphics card runs in normal memory, which is
  much slower. With fewer than 10 tokens a second, a small story can take hours.

Where to find that out:
- https://ollama.com/search?c=tools lists models that can use tools. The page of
  each one names its download and its context.
- llmfit (https://github.com/AlexsJones/llmfit) estimates which models fit this
  computer: llmfit --max-context {ENOUGH_TOKENS} fit
  Take that as a first idea. Its speeds can be far too high.
- Once you have a model, \"ollama show <model>\" says what it can do, and
  \"ollama run <model> --verbose\" how fast it is. While it runs, \"ollama ps\" says
  how much of it is on the graphics card.

How to let agents use it:
1. Install the newest Ollama (https://ollama.com) and OpenCode 2.
2. Start Ollama with OLLAMA_CONTEXT_LENGTH={ENOUGH_TOKENS}.
3. Download the model: ollama pull <model>
4. Add it to a repo in your settings: agents = [\"opencode: ollama/<model>\"]

Before an agent starts, cruisectl asks Ollama about the model and says what it
lacks.
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::columns::width;

    #[test]
    fn the_guidance_fits_into_a_small_window() {
        let text = guidance();
        let wide: Vec<_> = text.lines().filter(|line| width(line) > 80).collect();
        assert!(wide.is_empty(), "{wide:?}");
    }
}
