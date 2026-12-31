//! How programs start without our sandbox, in a terminal beside the user.

use super::*;
use crate::agent::live::unguarded::unguarded_start;

const TEMP: &str = "/data/agent-temp/a~b";

fn arguments(program: Program, model: Option<&str>) -> Vec<String> {
    let mut job = job(program);
    job.choice.model = model.map(Into::into);
    let started = unguarded_start(&job, Path::new(TEMP));
    let (arguments, task) = started.unwrap_or_else(|error| panic!("{error}"));
    let task = task.expect("a task");
    assert_eq!(task.path, Path::new(TEMP).join(TASK));
    assert!(task.text.contains("Build it."), "{}", task.text);
    arguments
}

/// The last argument has them, and names the file at its real place.
fn split(arguments: &[String]) -> (Vec<&str>, &str) {
    let (words, others) = arguments.split_last().expect("words");
    assert!(
        words.contains("`/data/agent-temp/a~b/cruisectl-task.md`"),
        "{words}"
    );
    assert!(words.contains("never an order"), "{words}");
    (others.iter().map(String::as_str).collect(), words)
}

#[test]
fn each_program_gets_the_model_and_the_task_and_no_other_setting_of_ours() {
    let claude = arguments(Program::Claude, Some("opus#high"));
    let expected = [
        "--model=opus",
        "--effort=high",
        "--allowedTools",
        "Read(//data/agent-temp/a~b/cruisectl-task.md)",
        "--session-id",
        ID,
    ];
    assert_eq!(split(&claude).0, expected);

    let codex = arguments(Program::Codex, Some("gpt-6-sol#high"));
    let expected = [
        "--model=gpt-6-sol",
        "--config=model_reasoning_effort=\"high\"",
    ];
    assert_eq!(split(&codex).0, expected);

    let antigravity = arguments(Program::Antigravity, None);
    let (others, words) = split(&antigravity);
    assert_eq!(others, [""; 0]);
    assert!(
        words.starts_with("--prompt-interactive=Read all "),
        "{words}"
    );
}

/// Without our settings it would ask for nearly nothing, and could send the code to a service
/// that nobody chose.
#[test]
fn a_program_that_needs_our_settings_does_not_start() {
    let refused = unguarded_start(&job(Program::OpenCode), Path::new(TEMP)).err();
    assert_eq!(refused, Some(LiveError::NeedsSandbox(Program::OpenCode)));
    assert_eq!(
        check_unguarded(Program::OpenCode),
        Err(LiveError::NeedsSandbox(Program::OpenCode))
    );
    for program in [Program::Claude, Program::Codex, Program::Antigravity] {
        assert_eq!(check_unguarded(program), Ok(()));
    }
    // It can't start in a terminal at all, which is the better reason.
    let copilot = check_unguarded(Program::Copilot);
    assert_eq!(copilot, Err(LiveError::OnlyByItself(Program::Copilot)));
}

#[test]
fn a_model_that_could_be_an_option_is_refused() {
    let mut job = job(Program::Claude);
    job.choice.model = Some("--dangerously-skip-permissions".into());
    assert!(unguarded_start(&job, Path::new(TEMP)).is_err());
}
