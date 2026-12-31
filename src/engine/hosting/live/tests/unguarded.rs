//! Agents where our sandbox doesn't work: they start beside the user after a yes to a warning.

use super::stage::*;
use crate::domain::{AgentAnswer, AgentRequest, AgentStart, SessionState};
use crate::engine::hosting::folders::NotOpen;

const OPENED: &str = "open shop/billing-api feat/PAY-155-cache-customer-lookup without a sandbox";

/// The warning, after a start without a yes.
async fn asked(stage: &Stage) -> String {
    match stage.begin_with(stage.seen().await).await {
        AgentAnswer::AsksFirst { warning } => warning,
        other => panic!("{other:?}"),
    }
}

async fn agreed(stage: &Stage) -> AgentStart {
    AgentStart {
        without_sandbox: Some(asked(stage).await),
        ..stage.seen().await
    }
}

fn failed(answer: AgentAnswer) -> String {
    match answer {
        AgentAnswer::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn nothing_happens_before_the_user_has_agreed_to_the_warning() {
    let stage = Stage::unguarded().await;

    let warning = asked(&stage).await;

    assert!(warning.contains("without a sandbox"), "{warning}");
    assert!(warning.contains("settings of Claude Code"), "{warning}");
    assert_eq!(stage.fake.did(), [""; 0]);
    let other = AgentStart {
        without_sandbox: Some("Something else.".into()),
        ..stage.seen().await
    };
    let answer = stage.begin_with(other).await;
    assert_eq!(answer, AgentAnswer::AsksFirst { warning });
    assert!(stage.snapshot().sessions.is_empty());
}

#[tokio::test]
async fn after_a_yes_the_agent_works_in_its_folder_and_leaves_only_that() {
    let stage = Stage::unguarded().await;
    stage.fake.now().notes = vec!["The branch was there already.".into()];
    let start = agreed(&stage).await;

    let AgentAnswer::Started(session) = stage.begin_with(start).await else {
        panic!("it doesn't start");
    };
    let running = stage.until_session(session, |x| !x.notes.is_empty()).await;
    assert_eq!(running.notes, ["The branch was there already."]);
    // Nobody else gets the story meanwhile.
    let why = failed(stage.begin_with(stage.seen().await).await);
    assert!(why.starts_with("Another agent still works on"), "{why}");
    stage.stop().await;

    let ended = stage.until_put_away(session).await;
    assert!(ended.state.is_over());
    assert!(!ended.can_resume, "cruisectl has nothing to go on with");
    let expected = ["The branch was there already.", &stage.files_are_there()];
    assert_eq!(ended.notes[..1], expected[..1]);
    assert_eq!(ended.notes.last().map(String::as_str), Some(expected[1]));
    // There is no login to give back, and no Git folder with commits to take over.
    assert_eq!(stage.fake.did(), [OPENED, "start Claude Code", "leave"]);
}

#[tokio::test]
async fn one_yes_counts_for_this_computer_until_the_words_change() {
    let mut stage = Stage::unguarded().await;
    stage.fake.now().script = "true".into();
    let AgentAnswer::Started(first) = stage.begin_with(agreed(&stage).await).await else {
        panic!("it doesn't start");
    };
    stage.until_put_away(first).await;
    stage.stop().await;

    stage.next_without_agents().await;
    stage.begin_unguarded();
    let mut answer = stage.begin_with(stage.seen().await).await;
    assert!(matches!(answer, AgentAnswer::Started(_)), "{answer:?}");
    stage.stop().await;

    let file = stage.dir.path().join("agents-without-sandbox");
    std::fs::write(file, "Other words.").expect("write");
    stage.next_without_agents().await;
    stage.begin_unguarded();
    answer = stage.begin_with(stage.seen().await).await;
    assert!(
        matches!(answer, AgentAnswer::AsksFirst { .. }),
        "{answer:?}"
    );
}

#[tokio::test]
async fn the_form_offers_only_what_works_without_a_sandbox() {
    let stage = Stage::unguarded().await;
    let setup = "agents = [\"opencode: openai/gpt-5\", \"claude\"]\nsetup = \"npm ci\"\n";
    let text = of_repo("").replace("agents = [\"claude\"]\n", setup);
    *stage.settings.lock().expect("no panic") = text;
    stage.fake.now().lacks_login = Some(crate::ai::Program::Claude);

    let offer = stage.look().await;

    let repo = &offer.repos[0];
    let ids: Vec<_> = repo.agents.iter().map(|agent| &*agent.id).collect();
    assert_eq!(ids, ["claude", "opencode"]);
    let why = repo.agents[1].why_not.as_deref().expect("it can't");
    assert!(
        why.starts_with("OpenCode only works in the sandbox"),
        "{why}"
    );
    for agent in &repo.agents {
        let why = agent.by_itself.as_ref().expect_err("none works alone");
        assert!(why.contains("only on Linux"), "{why}");
    }
    assert_eq!(repo.prepare.setup, None);
    // The program says itself whether the user is logged in.
    let note = offer.note("claude", None).expect("a note");
    assert_eq!((&note.needs, note.goes_on), (&None, false));
}

#[tokio::test]
async fn the_user_hears_that_no_setup_ran() {
    let stage = Stage::unguarded().await;
    *stage.settings.lock().expect("no panic") = of_repo("setup = \"npm ci\"\n");

    let AgentAnswer::Started(session) = stage.begin_with(agreed(&stage).await).await else {
        panic!("it doesn't start");
    };

    let running = stage.until_session(session, |x| !x.notes.is_empty()).await;
    assert!(
        running.notes[0].contains("didn't run the setup"),
        "{running:?}"
    );
    stage.stop().await;
}

#[tokio::test]
async fn an_agent_that_is_not_allowed_any_more_does_not_start() {
    let stage = Stage::unguarded().await;
    let start = agreed(&stage).await;
    stage.take_out_meanwhile("\"claude\"");

    let why = failed(stage.begin_with(start).await);

    assert!(why.starts_with("Your settings changed"), "{why}");
    assert_eq!(stage.fake.did(), [OPENED, "start Claude Code", "leave"]);
    assert!(stage.snapshot().sessions.is_empty());
}

#[tokio::test]
async fn a_folder_that_can_not_be_used_is_an_error_for_the_user() {
    let stage = Stage::unguarded().await;
    let start = agreed(&stage).await;
    stage.fake.now().opens = Err(NotOpen::Failed(failure("The disk is full")));

    let why = failed(stage.begin_with(start).await);

    assert_eq!(why, "The disk is full.");
}

#[tokio::test]
async fn a_session_without_a_conversation_says_what_to_do_instead() {
    let stage = Stage::unguarded().await;
    stage.fake.now().script = "true".into();
    let AgentAnswer::Started(session) = stage.begin_with(agreed(&stage).await).await else {
        panic!("it doesn't start");
    };
    let ended = stage.until_put_away(session).await;
    assert_eq!(ended.state, SessionState::Finished);

    let why = failed(stage.ask(AgentRequest::Resume(session)).await);

    assert!(why.contains("Start an agent for its story"), "{why}");
}
