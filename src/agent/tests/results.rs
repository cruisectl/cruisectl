//! An agent that puts its login into what it makes.

use super::open_code::{BUILD, KEY, Open, open_job};
use super::*;
use crate::ai::Program;

const SAID: &str = "The total now has the discount.";

/// What nobody may see is nowhere in it.
fn is_refused(end: &AgentEnd, value: &str) {
    let (why, again) = failure(end);
    assert!(why.contains("your login for agents") && !again, "{why}");
    assert_eq!(end.words, "");
    assert!(!why.contains(value));
}

#[tokio::test]
async fn an_answer_with_the_login_is_never_shown() {
    if !has_sandbox() {
        return;
    }
    let value = a_token("the first login");
    let claude = Stage::new();
    claude.play_only(&format!(
        "cat >/dev/null\ncat <<'LINES'\n{}\nLINES",
        GOOD.replace(SAID, &value)
    ));
    is_refused(&claude.run(job()).await, &value);
    // It can also seem to be an error of the program.
    claude.play_only(&format!("cat >/dev/null; echo 'bad: {value}' >&2; exit 1"));
    is_refused(&claude.run(job()).await, &value);

    let open = Open::new();
    let lines = BUILD.replace(SAID, KEY);
    open.play_only(&format!("cat <<'LINES'\n{lines}\nLINES"));
    is_refused(&open.run(open_job()).await, KEY);
}

#[tokio::test]
async fn a_login_that_was_renewed_meanwhile_is_not_shown_either() {
    if !has_sandbox() {
        return;
    }
    for name in ["the first login", "renewed"] {
        let stage = Stage::new();
        stage.people.belongs("renewed", "sam");
        stage.play_only(&format!(
            "cat >/dev/null\n{}\ncat <<'LINES'\n{}\nLINES",
            renew(&a_login("renewed")),
            GOOD.replace(SAID, &a_token(name))
        ));
        is_refused(&stage.run(job()).await, &a_token(name));
        assert!(stage.has_taken("renewed"));
    }
}

/// As after a new start of the engine, which has forgotten all of them.
fn new_runner(stage: &Stage) -> Runner {
    Runner::new(&stage.data, stage.runner.env.clone())
}

/// Nobody knows any more what may not be in there.
#[tokio::test]
async fn a_work_whose_login_is_gone_can_not_be_searched() {
    if !has_sandbox() {
        return;
    }
    let claude = Stage::playing("");
    assert!(is_done(&claude.run(job()).await));
    let open = Open::playing("");
    assert!(is_done(&open.run(open_job()).await));
    for (stage, login, program) in [
        (&claude, claude.login(), Program::Claude),
        (&open.0, open.login(), Program::OpenCode),
    ] {
        let runner = new_runner(stage);
        assert!(runner.logins_of(&WORK).is_ok());
        for broken in [Some("not JSON"), Some("{}"), Some(""), None] {
            match broken {
                Some(text) => write(&login, text),
                None => fs::remove_file(&login).expect("remove"),
            }
            let why = runner.logins_of(&WORK).expect_err("nobody knows it");
            let command = login_command(&stage.data, program);
            assert!(why.contains(&command), "{why}");
            // No agent of this one had it.
            assert!(runner.logins_of(&OTHER).is_ok());
        }
    }
}

/// A work can have gone from one program to another.
#[test]
fn the_logins_of_all_programs_count() {
    let stage = Stage::new();
    let homes = stage.data.join("agent-homes");
    let key = |name: &str| format!(r#"{{"key":"{}"}}"#, a_token(name));
    write(&homes.join("opencode/login/.credentials.json"), &key("a"));
    write(&homes.join("codex/login/.credentials.json"), &key("b"));
    for name in ["the first login", "a", "b"] {
        assert!(stage.holds(WORK, &a_token(name)), "{name}");
    }
    assert!(!stage.holds(WORK, &a_token("c")));
}
