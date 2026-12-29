//! Shows models of Ollama that suit this computer, and offers to get one of them.

mod offer;

use tokio::runtime::Runtime;

use super::background::runtime;
use super::{Context, say};
use crate::ai::local::ENOUGH_TOKENS;
use crate::ai::{
    CardMemory, LlmfitError, LocalOllama, ModelList, ModelPlace, SeenCard, SeenComputer,
    SuitedModel, SuitedModels, suited_models,
};
use crate::columns::width;
use crate::domain::grouped;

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
        return say(context, &by_hand(&first.model.name));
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
    let install = match error {
        LlmfitError::NotInstalled => {
            " cruisectl asks it which models suit this computer. \
             How to install it: https://github.com/AlexsJones/llmfit"
        }
        _ => "",
    };
    format!(
        "{error}{install}\nYou can also name any model of Ollama in your settings: \
         agents = [\"opencode: ollama/<model>\"]"
    )
}

/// With an empty line at its end, as something follows.
fn list(found: &SuitedModels) -> String {
    let mut parts = vec![computer(&found.computer)];
    if found.models.is_empty() {
        parts.push(
            "None of the models that cruisectl knows for agents suits this computer.\n\
             You can still name any model of Ollama in your settings: \
             agents = [\"opencode: ollama/<model>\"]"
                .into(),
        );
    } else {
        let context = grouped(ENOUGH_TOKENS);
        parts.push(format!(
            "These models can use tools, keep {context} tokens in mind and suit this computer:"
        ));
        parts.push(table(&found.models));
        parts.push(notes(&found.models));
    }
    parts.extend(unknown(&found.unknown));
    parts.extend(missing(found.list));
    let end = if found.models.is_empty() { "" } else { "\n" };
    parts.join("\n\n") + end
}

/// Whether new models can be missing.
fn missing(list: ModelList) -> Option<String> {
    let text = match list {
        ModelList::Newest => return None,
        ModelList::NotLoaded => {
            "cruisectl couldn't load the newest list of models from GitHub, so this is the one \
             that came with it. New models can be missing."
        }
        ModelList::NotUnderstood => {
            "cruisectl doesn't understand the newest list of models on GitHub, so this is the \
             one that came with it. Update cruisectl to see new models."
        }
    };
    Some(text.into())
}

/// What the list is based on, so that the user notices a card that llmfit has missed.
fn computer(seen: &SeenComputer) -> String {
    let memory = gigabytes(seen.memory);
    let card = seen
        .card
        .as_ref()
        .map_or_else(|| " and no graphics card".into(), card);
    format!("llmfit sees {memory} of memory{card}")
}

fn card(card: &SeenCard) -> String {
    let SeenCard { name, count, .. } = card;
    match card.memory {
        CardMemory::Own(size) => {
            let size = gigabytes(size);
            if *count == 1 {
                format!(" and a graphics card with {size}: {name}")
            } else {
                format!(" and {count} graphics cards with {size} each: {name}")
            }
        }
        CardMemory::Shared => format!(", which the graphics card shares: {name}"),
        CardMemory::Unused => format!(
            " and integrated graphics: {name}\n\
             Ollama doesn't use them by default, so only the memory counts here."
        ),
        CardMemory::Unknown => format!(
            " and a graphics card: {name}\n\
             llmfit can't tell how much memory this card has, so only the computer's memory \
             counts here."
        ),
    }
}

/// A small size with one digit behind the point, unless that is a zero.
fn gigabytes(size: f64) -> String {
    let digits = usize::from(size < 9.95 && (size - size.round()).abs() >= 0.05);
    format!("{size:.digits$} GB")
}

fn table(models: &[SuitedModel]) -> String {
    let head = ["Model", "Download", "Runs in", "Tokens a second", "Note"];
    let mut rows = vec![head.map(String::from)];
    rows.extend(models.iter().enumerate().map(|(at, found)| row(at, found)));
    if models.iter().all(|found| note(found).is_empty()) {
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
    let place = match found.place {
        ModelPlace::Card => "graphics card",
        ModelPlace::Both => "graphics card and memory",
        ModelPlace::Memory => "memory",
    };
    [
        format!("{}. {}", at + 1, found.model.name),
        format!("{:.1} GB", found.model.gigabytes()),
        place.into(),
        format!("about {:.0}", found.speed.round()),
        note(found),
    ]
}

fn note(found: &SuitedModel) -> String {
    let small = found.model.is_small().then_some("small");
    let slow = found.is_slow().then_some("slow");
    let notes: Vec<_> = small.into_iter().chain(slow).collect();
    notes.join(", ")
}

/// What the notes in the table mean, and what the numbers are worth.
fn notes(models: &[SuitedModel]) -> String {
    let small = "Small: agents with these models often need your help, even in a small story.\n";
    let slow = "Slow: even a small story can take hours.\n";
    let has_small = models.iter().any(|found| found.model.is_small());
    let has_slow = models.iter().any(SuitedModel::is_slow);
    format!(
        "{}{}The speeds are estimates, based on llmfit, and can be much lower.",
        if has_small { small } else { "" },
        if has_slow { slow } else { "" }
    )
}

fn unknown(names: &[String]) -> Option<String> {
    let (last, others) = names.split_last()?;
    let (names, they) = if others.is_empty() {
        (last.clone(), "it isn't in the list. Update llmfit.")
    } else {
        let names = format!("{} and {last}", others.join(", "));
        (names, "they aren't in the list. Update llmfit.")
    };
    Some(format!("Your llmfit can't judge {names}, so {they}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::AgentModel;

    const SMALL: (&str, u64, u64) = ("small:9b", 6_550_825_373, 9);
    const BIG: (&str, u64, u64) = ("quite-big:20b", 13_793_441_427, 20);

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

    fn suited(model: (&str, u64, u64), place: ModelPlace, speed: f64) -> SuitedModel {
        let (name, download, parameters) = model;
        SuitedModel {
            model: AgentModel::made_up(name, download, parameters),
            place,
            speed,
        }
    }

    #[test]
    fn the_list_says_what_each_model_costs_and_how_to_get_the_first() {
        let models = vec![
            suited(BIG, ModelPlace::Both, 35.8),
            suited(SMALL, ModelPlace::Card, 26.2),
            suited(SMALL, ModelPlace::Memory, 2.5),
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
