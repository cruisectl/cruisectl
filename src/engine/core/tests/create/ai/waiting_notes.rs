//! A note can wait for minutes until the ones before it are written. If its text may not go to
//! the program any more by then, it stays a draft that says why.

use super::consent::consent;
use super::*;
use crate::ai::Service;
use crate::domain::AiResult;
use crate::domain::samples::account_on_github;

const LATER: &str = "Refunds go back to the card.";
const OTHER_LOGIN: &str = "The login changed meanwhile, so no AI got this note. Ask again.";
const OTHER_SETTINGS: &str = "Your settings changed meanwhile, so no AI got this note. Ask again.";

/// The first note is with the AI, and the second one waits.
async fn one_waits(a: &Author) -> JoinHandle<StoryAnswer> {
    a.ai.take(60);
    a.start(write_all(&[NOTE, LATER])).await
}

fn someone_else_logs_in(a: &Author) {
    a.w.t.engine.lock().whose.account = Some(account_on_github());
}

fn set(a: &Author, settings: &str) {
    std::fs::write(a.w.t.dir.path().join("settings.toml"), settings).expect("write");
}

/// The draft of this note as it is on disk.
fn assert_kept(a: &Author, note: &str, why: &str) {
    let drafts = a.w.on_disk();
    let mut drafts = drafts.iter().filter(|draft| draft.note() == Some(note));
    let draft = drafts.next().expect("a draft of the note");
    assert_eq!(draft.ai_reason(), Some(why));
}

/// The second note stayed here, and the user hears why.
async fn second_stays(a: &Author, task: JoinHandle<StoryAnswer>, why: &str) -> AiResult {
    let result = ended(task.await.expect("no panic"));

    let sent: Vec<_> =
        a.ai.runs()
            .into_iter()
            .map(|run| run.1["note"].clone())
            .collect();
    assert_eq!(sent, [NOTE]);
    assert!(
        result.text.contains(why) && !result.is_ok,
        "{}",
        result.text
    );
    assert_kept(a, LATER, why);
    result
}

#[tokio::test(start_paused = true)]
async fn no_note_is_sent_if_another_login_comes_while_the_program_is_checked() {
    // The first check takes five seconds, and the one right before the note is sent five more.
    for moment in [2_000, 7_000] {
        let a = author().await;
        a.ai.check_for(5);
        let task = a.begin(write(NOTE));
        wait_ms(moment).await;
        assert!(!task.is_finished());
        someone_else_logs_in(&a);

        let result = ended(task.await.expect("no panic"));

        assert!(a.ai.runs().is_empty(), "sent after {moment} ms");
        let text = format!("Not created. {OTHER_LOGIN} It's a draft in :backlog.");
        assert_eq!((result.text, result.is_ok), (text, false));
        assert_kept(&a, NOTE, OTHER_LOGIN);
    }
}

#[tokio::test(start_paused = true)]
async fn a_waiting_note_is_not_sent_after_another_login() {
    let a = author().await;
    let task = one_waits(&a).await;

    someone_else_logs_in(&a);

    let result = second_stays(&a, task, OTHER_LOGIN).await;
    assert!(result.made.is_empty());
    assert_eq!(a.w.count("create"), 0);
}

#[tokio::test(start_paused = true)]
async fn a_waiting_note_is_not_sent_if_the_settings_turn_its_program_off() {
    let nobody = "Your settings allow no AI program for PAY. Look at \"programs\" under [ai], and \
                  at \"agents\" of its repos.";
    for (programs, why) in [("[]", nobody), ("[\"codex\"]", OTHER_SETTINGS)] {
        let a = author().await;
        let task = one_waits(&a).await;

        set(&a, &format!("[ai]\nprograms = {programs}\n"));

        let result = second_stays(&a, task, why).await;
        // What the AI has written before still counts.
        assert_eq!(keys(&result.made), ["PAY-201"]);
    }
}

fn at(address: &str) -> crate::ai::Status {
    let service = Service {
        setting: "ANTHROPIC_BASE_URL".into(),
        address: Some(address.into()),
    };
    crate::ai::Status {
        problem: Some(AiError::OtherService {
            program: Program::Claude,
            services: vec![service],
        }),
        ..ready(Program::Claude)
    }
}

fn goes_to(a: &Author, address: &str) {
    a.ai.statuses.lock().expect("lock").clear();
    a.ai.is(at(address));
}

#[tokio::test(start_paused = true)]
async fn a_waiting_note_is_not_sent_to_another_address() {
    let a = author().await;
    let task = one_waits(&a).await;

    goes_to(&a, "https://two.example");

    second_stays(&a, task, OTHER_SETTINGS).await;
}

/// The user knows both addresses, but has said yes to the secret for the first one only.
#[tokio::test(start_paused = true)]
async fn a_waiting_note_with_a_secret_is_not_sent_to_another_known_address() {
    let a = author().await;
    goes_to(&a, "https://two.example");
    let known = write("Something else");
    let (_, asked) = consent(a.ask(known.clone()).await);
    a.ai.say(Ok(story("Something else entirely", AI_TEXT)));
    ended(a.ask(agreeing(known, asked)).await);
    goes_to(&a, "https://one.example");
    let secret = format!("Log in with ghp_{}", "a1B2".repeat(10));
    let request = write_all(&[NOTE, &secret]);
    let (_, asked) = consent(a.ask(request.clone()).await);
    a.ai.take(60);
    let task = a.start(agreeing(request, asked)).await;

    goes_to(&a, "https://two.example");

    let result = ended(task.await.expect("no panic"));
    assert_eq!(a.ai.runs().len(), 2, "{}", result.text);
    assert_kept(&a, &secret, OTHER_SETTINGS);
}

#[tokio::test(start_paused = true)]
async fn a_note_can_be_stopped_while_its_program_is_checked_again() {
    let a = author().await;
    a.ai.check_for(5);
    let task = a.begin(write(NOTE));
    wait_ms(7_000).await;

    assert_eq!(a.ask(AiRequest::Stop { id: a.ids()[0] }).await, done(""));
    wait_ms(100).await;

    assert!(task.is_finished(), "it waits for the check");
    ended(task.await.expect("no panic"));
    assert!(a.ai.runs().is_empty());
    assert_kept(&a, NOTE, "You stopped the AI.");
}
