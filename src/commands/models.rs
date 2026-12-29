//! Shows models of Ollama that suit this computer, and offers to get one of them.

mod offer;

use tokio::runtime::Runtime;

use super::background::runtime;
use super::{Context, say};
use crate::ai::{LlmfitError, LocalOllama, suited_models};
use crate::columns::width;
use crate::domain::grouped;
use crate::domain::local_models::{
    ANY_MODEL, ENOUGH_TOKENS, ESTIMATES, NONE_SUITS, SLOW, SMALL, SuitedModel, SuitedModels,
};

pub(super) fn run(context: &mut Context, is_demo: bool) -> Result<(), String> {
    let runtime = runtime()?;
    let found = runtime.block_on(suited_models(&context.programs));
    let found = found.map_err(|error| without_list(&error))?;
    say(context, &list(&found))?;
    let ollama = LocalOllama::new().map_err(|error| error.to_string())?;
    go_on(context, &runtime, &ollama, &found.models, is_demo)
}

/// What comes after the list.
fn go_on(
    context: &mut Context,
    runtime: &Runtime,
    ollama: &LocalOllama,
    models: &[SuitedModel],
    is_demo: bool,
) -> Result<(), String> {
    let Some(first) = models.first() else {
        return Ok(());
    };
    // The demo has no settings.
    if is_demo || !context.interactive || !context.has_screen {
        return say(context, &by_hand(&first.name));
    }
    offer::offer(context, runtime, ollama, models)
}

/// What the user does who gets a model without us.
fn by_hand(name: &str) -> String {
    format!(
        "Nothing was downloaded. To let agents use {name}:\n\
         1. Download it with the newest Ollama (https://ollama.com): ollama pull {name}\n\
         2. Start Ollama with OLLAMA_CONTEXT_LENGTH={ENOUGH_TOKENS}\n\
         3. Add it to a repo in your settings: agents = [\"opencode: ollama/{name}\"]"
    )
}

fn without_list(error: &LlmfitError) -> String {
    format!("{}\n{ANY_MODEL}", error.in_full())
}

/// With an empty line at its end, as something follows.
fn list(found: &SuitedModels) -> String {
    let mut parts = vec![found.computer.words()];
    if found.models.is_empty() {
        parts.push(format!("{NONE_SUITS}\n{ANY_MODEL}"));
    } else {
        let context = grouped(ENOUGH_TOKENS);
        parts.push(format!(
            "These models can use tools, keep {context} tokens in mind and suit this computer:"
        ));
        parts.push(table(&found.models));
        parts.push(notes(&found.models));
    }
    parts.extend(found.not_judged());
    parts.extend(found.list.problem().map(String::from));
    let end = if found.models.is_empty() { "" } else { "\n" };
    parts.join("\n\n") + end
}

fn table(models: &[SuitedModel]) -> String {
    let head = ["Model", "Download", "Runs in", "Tokens a second", "Note"];
    let mut rows = vec![head.map(String::from)];
    rows.extend(models.iter().enumerate().map(|(at, found)| row(at, found)));
    if models.iter().all(|found| found.note().is_empty()) {
        rows[0][4].clear();
    }
    let widest = |column: usize| rows.iter().map(|row| width(&row[column])).max();
    let widths = [0, 1, 2, 3].map(|column| widest(column).unwrap_or(0));
    let line = |[name, size, place, speed, note]: &[String; 5]| {
        let [first, second, third, fourth] = widths;
        let line =
            format!("{name:first$}  {size:second$}  {place:third$}  {speed:fourth$}  {note}");
        line.trim_end().to_string()
    };
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Its number is what the user types to get the model.
fn row(at: usize, found: &SuitedModel) -> [String; 5] {
    [
        format!("{}. {}", at + 1, found.name),
        found.size(),
        found.place.words().into(),
        format!("about {:.0}", found.speed.round()),
        found.note(),
    ]
}

/// What the notes in the table mean, and what the numbers are worth.
fn notes(models: &[SuitedModel]) -> String {
    let small = models.iter().any(|found| found.is_small).then_some(SMALL);
    let slow = models.iter().any(SuitedModel::is_slow).then_some(SLOW);
    let notes: Vec<_> = [small, slow, Some(ESTIMATES)]
        .into_iter()
        .flatten()
        .collect();
    notes.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::local_models::{CardMemory, ModelList, ModelPlace, SeenCard, SeenComputer};

    const NINE: (&str, u64, bool) = ("small:9b", 6_550_825_373, true);
    const BIG: (&str, u64, bool) = ("quite-big:20b", 13_793_441_427, false);

    fn found(card: Option<SeenCard>, models: Vec<SuitedModel>) -> SuitedModels {
        SuitedModels {
            computer: SeenComputer { memory: 31.2, card },
            models,
            unknown: Vec::new(),
            list: ModelList::Newest,
        }
    }

    fn card() -> SeenCard {
        with_memory(CardMemory::Own(10.0))
    }

    fn with_memory(memory: CardMemory) -> SeenCard {
        SeenCard {
            name: "A card".into(),
            count: 1,
            memory,
        }
    }

    fn suited(model: (&str, u64, bool), place: ModelPlace, speed: f64) -> SuitedModel {
        let (name, download, is_small) = model;
        SuitedModel {
            name: name.into(),
            download,
            is_small,
            place,
            speed,
        }
    }

    #[test]
    fn the_list_says_what_each_model_costs_and_how_to_get_the_first() {
        let models = vec![
            suited(BIG, ModelPlace::Both, 35.8),
            suited(NINE, ModelPlace::Card, 26.2),
            suited(NINE, ModelPlace::Memory, 2.5),
        ];

        let text = list(&found(Some(card()), models));

        assert_eq!(
            text,
            "llmfit sees 31 GB of memory and a graphics card with 10 GB: A card

These models can use tools, keep 64,000 tokens in mind and suit this computer:

Model             Download  Runs in                   Tokens a second  Note
1. quite-big:20b  13.8 GB   graphics card and memory  about 36
2. small:9b       6.6 GB    graphics card             about 26         small
3. small:9b       6.6 GB    memory                    about 3          small, slow

Small: agents with these models often need your help, even in a small story.
Slow: even a small story can take hours.
The speeds are estimates, based on llmfit, and can be much lower.
"
        );
        assert_eq!(
            by_hand("quite-big:20b"),
            "Nothing was downloaded. To let agents use quite-big:20b:
1. Download it with the newest Ollama (https://ollama.com): ollama pull quite-big:20b
2. Start Ollama with OLLAMA_CONTEXT_LENGTH=64000
3. Add it to a repo in your settings: agents = [\"opencode: ollama/quite-big:20b\"]"
        );
    }

    #[test]
    fn a_note_that_no_model_has_is_not_explained() {
        let models = vec![suited(BIG, ModelPlace::Card, 71.7)];

        let text = list(&found(Some(card()), models));

        for word in ["Note", "Small", "Slow"] {
            assert!(!text.contains(word), "{text}");
        }
    }

    #[test]
    fn several_cards_and_none_are_named() {
        let two = SeenCard { count: 2, ..card() };

        let several = list(&found(Some(two), Vec::new()));
        let none = list(&found(None, Vec::new()));

        let first = |text: &str| text.lines().next().map(String::from);
        assert_eq!(
            first(&several).as_deref(),
            Some("llmfit sees 31 GB of memory and 2 graphics cards with 10 GB each: A card")
        );
        assert_eq!(
            first(&none).as_deref(),
            Some("llmfit sees 31 GB of memory and no graphics card")
        );
    }

    #[test]
    fn a_card_that_counts_differently_says_why() {
        for (memory, expected) in [
            (
                CardMemory::Shared,
                "llmfit sees 31 GB of memory, which the graphics card shares: A card\n\n",
            ),
            (
                CardMemory::Unused,
                "llmfit sees 31 GB of memory and integrated graphics: A card\n\
                 Ollama doesn't use them by default, so only the memory counts here.\n\n",
            ),
            (
                CardMemory::Unknown,
                "llmfit sees 31 GB of memory and a graphics card: A card\n\
                 llmfit can't tell how much memory this card has, so only the computer's \
                 memory counts here.\n\n",
            ),
        ] {
            let text = list(&found(Some(with_memory(memory)), Vec::new()));

            assert!(text.starts_with(expected), "{text}");
        }
    }

    #[test]
    fn if_nothing_suits_it_says_so_without_a_table() {
        let text = list(&found(None, Vec::new()));

        assert!(
            text.contains(
                "None of the models that cruisectl knows for agents suits this computer."
            ),
            "{text}"
        );
        assert!(!text.contains("Download"), "{text}");
    }

    #[test]
    fn models_that_llmfit_does_not_know_are_not_left_out_silently() {
        let mut found = found(None, Vec::new());
        found.unknown = vec!["new:1b".into(), "newer:2b".into()];

        let text = list(&found);

        assert!(
            text.contains(
                "Your llmfit can't judge new:1b and newer:2b, so they aren't in the list. \
                 Update llmfit."
            ),
            "{text}"
        );
    }

    #[test]
    fn a_list_that_may_lack_new_models_says_so() {
        for (which, expected) in [
            (
                ModelList::NotLoaded,
                "cruisectl couldn't load the newest list of models from GitHub, so this is \
                 the one that came with it. New models can be missing.",
            ),
            (
                ModelList::NotUnderstood,
                "cruisectl doesn't understand the newest list of models on GitHub, so this is \
                 the one that came with it. Update cruisectl to see new models.",
            ),
        ] {
            for models in [vec![suited(BIG, ModelPlace::Card, 71.7)], Vec::new()] {
                let mut found = found(None, models);
                assert!(!list(&found).contains("GitHub"));
                found.list = which;

                let text = list(&found);

                assert!(text.contains(expected), "{text}");
            }
        }
    }

    #[test]
    fn without_a_list_it_says_how_to_get_it_and_how_to_go_on() {
        let missing = without_list(&LlmfitError::NotInstalled);
        let slow = without_list(&LlmfitError::TooSlow);

        assert_eq!(
            missing,
            "llmfit isn't installed. cruisectl asks it which models suit this computer. \
             How to install it: https://github.com/AlexsJones/llmfit\n\
             You can also name any model of Ollama in your settings: \
             agents = [\"opencode: ollama/<model>\"]"
        );
        assert!(slow.starts_with("llmfit took too long"), "{slow}");
        assert!(slow.contains("You can also name any model"), "{slow}");
        assert!(!slow.contains("github.com"), "{slow}");
    }
}
