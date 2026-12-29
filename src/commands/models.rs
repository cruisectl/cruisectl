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
- Place: it has to run on this computer, so take nothing marked as \"cloud\".
- Tools: without them, it can't work as an agent.
- Context: it has to keep about {tokens} tokens in mind.
- Size: with fewer than {SMALL} billion parameters, it often needs your help, even in
  a small story. All of them count, not only the \"active\" ones.
- Memory: it needs far more than its download, because an agent keeps a lot in
  mind. Plan for some GB more on the graphics card, and 10 GB of normal memory.
- Speed: what doesn't fit on the graphics card runs in normal memory, which is
  much slower. With fewer than 10 tokens a second, a small story can take hours.

Where to find that out:
- https://ollama.com/search?c=tools lists models that can use tools. The page of
  each one names its download and its context. \"{SMALL}b\" is {SMALL} billion parameters.
- llmfit (https://github.com/AlexsJones/llmfit) estimates how one of them runs
  on this computer:
    llmfit search <model>
    llmfit --max-context {ENOUGH_TOKENS} info \"<maker>/<model>\"
  Search without the part behind the colon, such as \":{SMALL}b\". For the second
  command, take the full name of the one from its maker with the right size.
  The result is a first idea. Its speeds can be far too high.
- Once you have a model, \"ollama show <model>\" names its tools, context and
  parameters. \"ollama run <model> --verbose\" tells the speed in its last line,
  \"eval rate\". While a model runs, \"ollama ps\" shows the context that it really
  has, and how much of it is on the graphics card.

How to let agents use it:
1. Install the newest Ollama (https://ollama.com) and OpenCode 2.
2. Let Ollama give models {tokens} tokens. Its app has a slider in the settings.
   If it runs as a service, run \"sudo systemctl edit ollama\", add these lines,
   and then run \"sudo systemctl restart ollama\":
     [Service]
     Environment=\"OLLAMA_CONTEXT_LENGTH={ENOUGH_TOKENS}\"
3. Download the model: ollama pull <model>
4. Name it in the \"agents\" of a repo in your settings, as the only model of
   OpenCode there: \"opencode: ollama/<model>\"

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
