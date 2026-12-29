//! With a made-up Ollama, and settings in a temp folder.

use serde_json::{Value, json};

use super::super::super::background::runtime;
use super::super::super::tests::{Outcome, World};
use super::*;
use crate::domain::local_models::ModelPlace;
use crate::http::fake::{Fake, Reply, Seen, Service};
use crate::http::web::Web;

const HOST: &str = "127.0.0.1";
const REPO: &str = "[[repos]]\npath = \"~/web\"\ngithub = \"shop/web\"\n";
const OTHER_REPO: &str = "[[repos]]\npath = \"~/pay\"\ngithub = \"shop/pay\"\n";

/// It has a model once it was asked to download it.
#[derive(Default)]
struct Ollama {
    has_it: bool,
}

impl Service for Ollama {
    fn answer(&mut self, seen: &Seen) -> Option<Reply> {
        match seen.url.path() {
            "/api/version" => Some(Reply::json(200, &json!({"version": "0.40.26"}))),
            "/api/pull" => {
                self.has_it = true;
                Some(Reply::text(
                    200,
                    "{\"digest\":\"a\",\"total\":13800000000,\"completed\":4200000000}\n\
                     {\"digest\":\"a\",\"total\":13800000000,\"completed\":13800000000}\n\
                     {\"status\":\"verifying sha256 digest\"}\n{\"status\":\"success\"}\n",
                ))
            }
            "/api/show" if self.has_it => Some(Reply::json(200, &shown())),
            "/api/show" => Some(Reply::json(404, &json!({"error": "model not found"}))),
            _ => None,
        }
    }

    fn missing(_: &str) -> Reply {
        Reply::text(404, "404 page not found")
    }
}

fn shown() -> Value {
    json!({
        "details": {"format": "gguf"},
        "model_info": {"general.architecture": "a", "a.context_length": 262_144},
        "capabilities": ["completion", "tools"],
        "serving_context_length": 64_000,
    })
}

struct Try {
    outcome: Outcome,
    /// The paths that Ollama was asked for.
    asked: Vec<String>,
    settings: String,
}

impl Try {
    fn was_downloaded(&self) -> bool {
        self.asked.iter().any(|path| path == "/api/pull")
    }
}

/// `change` can give the made-up Ollama other answers.
fn try_with(world: &World, typed: &str, change: impl FnOnce(&Fake<Ollama>)) -> Try {
    let runtime = runtime().expect("a runtime");
    let fake = runtime.block_on(async { Fake::<Ollama>::start() });
    fake.hold(Ollama::default());
    change(&fake);
    let ollama = LocalOllama::of(Web::to_fake(&fake));
    let models = [
        suited("quite-big:20b", 13_793_441_427),
        suited("small:9b", 6_550_825_373),
    ];
    let outcome = world.with(String::new(), typed, |context| {
        offer(context, &runtime, &ollama, &models)
    });
    let seen = fake.seen();
    Try {
        outcome,
        asked: seen.iter().map(|seen| seen.url.path().into()).collect(),
        settings: world.settings(),
    }
}

fn try_it(settings: &str, typed: &str) -> Try {
    try_with(&world(settings), typed, |_| {})
}

fn world(settings: &str) -> World {
    let mut world = World::new();
    world.programs = vec!["opencode"];
    for folder in ["web", "pay"] {
        std::fs::create_dir(world.temp.path().join(folder)).expect("a folder");
    }
    world.write(settings);
    world
}

fn suited(name: &str, size: u64) -> SuitedModel {
    SuitedModel {
        name: name.into(),
        download: size,
        is_small: false,
        place: ModelPlace::Card,
        speed: 30.0,
    }
}

#[test]
fn a_model_is_downloaded_and_allowed_after_a_yes_to_both() {
    let done = try_it(&format!("{REPO}\n{OTHER_REPO}"), "1\ny\n2\n");

    assert_eq!(done.outcome.result, Ok(()));
    let line = |text: &str| format!("\r{text:<PROGRESS_WIDTH$}");
    let expected = [
        "Number of the model to download, or Enter for none: ".into(),
        "Ollama gets quite-big:20b from ollama.com, which is 13.8 GB. Download it now? [Y/n] ".into(),
        "Ctrl+C stops the download. If you try again soon, it goes on where it stopped.\n".into(),
        line("Downloaded 4.2 of 13.8 GB (30%)"),
        line("Downloaded 13.8 of 13.8 GB (100%)"),
        line("Checking the download..."),
        "\nquite-big:20b is ready.\n".into(),
        "\nAgents get the code of a repo only if you allow it. If a repo has no agent yet, other AI \
         programs then get no stories of it any more.\n"
            .into(),
        "1. shop/web, ~/web\n2. shop/pay, ~/pay\n".into(),
        "Numbers of the repos for agents with quite-big:20b, such as \"1 2\", or Enter for none: "
            .into(),
        "OpenCode with quite-big:20b may work on shop/pay.\n".into(),
    ]
    .concat();
    assert_eq!(done.outcome.output, expected);
    assert!(done.was_downloaded());
    let agents = "agents = [\"opencode: ollama/quite-big:20b\"]";
    let (web, pay) = done.settings.split_once("shop/web").expect("both repos");
    assert!(
        pay.contains(agents) && !web.contains(agents),
        "{}",
        done.settings
    );
    assert_eq!(done.settings.matches(agents).count(), 1);
}

#[test]
fn nothing_is_downloaded_without_a_yes() {
    for typed in ["\n", "", "1\nn\n", "1\n", "0\n3\nx\n1 2\n\n"] {
        let done = try_it(REPO, typed);

        assert_eq!(done.outcome.result, Ok(()), "{typed:?}");
        assert!(!done.was_downloaded(), "{typed:?}");
        assert!(
            done.outcome.output.ends_with("Nothing was downloaded.\n"),
            "{}",
            done.outcome.output
        );
        assert_eq!(done.settings, REPO);
    }
}

#[test]
fn a_number_that_is_not_in_the_list_is_asked_for_again() {
    let output = try_it(REPO, "3\n\n").outcome.output;

    assert!(output.contains("Type a number from 1 to 2.\n"), "{output}");
}

#[test]
fn a_model_that_is_there_already_is_not_downloaded_again() {
    let done = try_with(&world(REPO), "1\n1\n", |fake| {
        fake.on("POST", HOST, "/api/show", Reply::json(200, &shown()));
    });

    assert_eq!(done.outcome.result, Ok(()));
    assert!(!done.was_downloaded());
    let output = &done.outcome.output;
    assert!(
        output.contains("Ollama has quite-big:20b already.\n"),
        "{output}"
    );
    assert!(done.settings.contains("ollama/quite-big:20b"));
}

#[test]
fn without_an_ollama_for_agents_it_says_how_to_do_it() {
    let old = Reply::json(200, &json!({"version": "0.17.0"}));
    let done = try_with(&world(REPO), "1\ny\n1\n", |fake| {
        fake.on("GET", HOST, "/api/version", old);
    });

    assert_eq!(done.outcome.result, Ok(()));
    assert_eq!(done.asked, ["/api/version"]);
    let output = &done.outcome.output;
    assert!(output.starts_with(&by_hand("quite-big:20b")), "{output}");
    assert!(
        output.contains("Update Ollama to 0.18 or newer"),
        "{output}"
    );
    assert!(output.contains("cruisectl models"), "{output}");
}

#[test]
fn a_download_that_fails_allows_nothing() {
    let done = try_with(&world(REPO), "1\ny\n1\n", |fake| {
        let full = Reply::text(
            200,
            "{\"digest\":\"a\",\"total\":900,\"completed\":1}\n{\"error\":\"disk is full\"}\n",
        );
        fake.on("POST", HOST, "/api/pull", full);
    });

    let expected = "Ollama couldn't download quite-big:20b: disk is full";
    assert_eq!(done.outcome.result, Err(expected.into()));
    // So that the reason gets a line of its own.
    assert!(done.outcome.output.ends_with('\n'));
    assert_eq!(done.settings, REPO);
}

#[test]
fn a_model_that_turns_out_not_to_suit_agents_is_not_allowed() {
    let mut only_talks = shown();
    only_talks["capabilities"] = json!(["completion"]);
    let done = try_with(&world(REPO), "1\n1\n", |fake| {
        fake.on("POST", HOST, "/api/show", Reply::json(200, &only_talks));
    });

    let error = done.outcome.result.expect_err("it can't work as an agent");
    assert!(error.contains("can't use tools"), "{error}");
    assert_eq!(done.settings, REPO);
}

#[test]
fn a_model_that_forgets_says_what_helps_and_can_be_allowed() {
    let mut forgets = shown();
    forgets["serving_context_length"] = json!(4_096);
    let done = try_with(&world(REPO), "1\n1\n", |fake| {
        fake.on("POST", HOST, "/api/show", Reply::json(200, &forgets));
    });

    let output = &done.outcome.output;
    assert!(
        output.contains(
            "quite-big:20b keeps only 4,096 tokens in mind. Agents need about 64,000 tokens: \
             start Ollama with OLLAMA_CONTEXT_LENGTH=64000.\n"
        ),
        "{output}"
    );
    assert!(done.settings.contains("ollama/quite-big:20b"));
}

#[test]
fn only_repos_that_do_not_allow_the_model_yet_are_asked_about() {
    let allows = format!("{REPO}agents = [\"opencode: ollama/*\"]\n");
    let one_left = try_it(&format!("{allows}\n{OTHER_REPO}"), "1\ny\n1\n");
    let none_left = try_it(&allows, "1\ny\n");

    let output = &one_left.outcome.output;
    assert!(output.contains("1. shop/pay, ~/pay\n"), "{output}");
    assert!(!output.contains("shop/web"), "{output}");
    let output = &none_left.outcome.output;
    assert!(
        output.ends_with("Agents may work with quite-big:20b on all your repos already.\n"),
        "{output}"
    );
    assert_eq!(none_left.settings, allows);
}

#[test]
fn the_word_about_stories_comes_only_if_it_is_true() {
    let has_one = format!("{REPO}agents = [\"claude\"]\n");
    let output = try_it(&has_one, "1\ny\n1\n").outcome.output;

    assert!(output.contains("only if you allow it.\n"), "{output}");
}

#[test]
fn without_repos_it_says_what_to_add_later() {
    let settings = "mouse = false\n";
    let done = try_it(settings, "1\ny\n");

    let output = &done.outcome.output;
    let expected = "Your settings have no repo on GitHub yet. Once they do, let agents use it with \
                    agents = [\"opencode: ollama/quite-big:20b\"] there.\n";
    assert!(output.ends_with(expected), "{output}");
    assert_eq!(done.settings, settings);
}

#[test]
fn a_missing_opencode_is_named() {
    let mut world = world(REPO);
    world.programs = Vec::new();
    let output = try_with(&world, "1\ny\n1\n", |_| {}).outcome.output;

    let expected = "OpenCode isn't installed. Agents need it for models of Ollama: version 2.\n";
    assert!(output.ends_with(expected), "{output}");
}
