//! Steps of a made-up Antigravity CLI, while nobody watches.

use std::os::unix::fs::symlink;

use super::super::results::{is_refused, knows, new_runner};
use super::*;
use crate::domain::work::LimitKind;
use crate::pty::{StartError, start_piped};

const BUILD: &str = include_str!("../../antigravity/tests/lines/build.jsonl");
/// It chooses the ID of a conversation itself.
const ID: &str = "6b28dc9a-d5d2-4639-b794-e248bebe61f4";

/// Does this, and then says that everything went well.
fn playing(body: &str) -> Antigravity {
    let stage = Antigravity::new();
    play(&stage, body);
    stage
}

fn play(stage: &Antigravity, body: &str) {
    stage.answering(VERSION, &format!("{}\n{body}\n{}", begins(), says(BUILD)));
}

/// It keeps its conversation in a file with such a name.
fn begins() -> String {
    format!("cat >\"$TMPDIR/task\"; echo said >>\"$own/conversations/{ID}.db\"")
}

/// These lines, from the folder in which it runs.
fn says(lines: &str) -> String {
    format!("sed \"s#/home/empty#$PWD#\" <<'LINES'\n{lines}\nLINES")
}

fn step() -> StepJob {
    let mut job = job();
    job.choice = live_job().choice;
    job
}

fn going_on() -> StepJob {
    let mut job = step();
    job.conversation.is_started = true;
    job
}

fn conversation(stage: &Antigravity) -> PathBuf {
    let works = stage.folder().join("works").join(WORK.0.to_string());
    works.join(CONVERSATION.to_string())
}

#[tokio::test]
async fn antigravity_does_a_step() {
    if !has_sandbox() {
        return;
    }
    let mut stage = playing(&format!(
        "echo \"$*\" >\"$TMPDIR/options\"; env >\"$TMPDIR/env\"
         cat \"$own/settings.json\" >\"$TMPDIR/settings\"
         cat \"$HOME/.gemini/config/agents/cruisectl.md\" >\"$TMPDIR/agent\"
         {}",
        of_agent("echo done >made")
    ));
    let secrets = ["GEMINI_API_KEY", "GOOGLE_API_KEY"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);

    let end = stage.0.run(step()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(end.words, "The total now has the discount.");
    assert_eq!((end.spent.turns, end.spent.tokens), (Some(4), Some(420)));
    assert_eq!(end.spent.micro_dollars, None);
    assert!(stage.0.note("task").contains("Build this story."));
    assert_eq!(
        stage.0.note("options"),
        "--agent=cruisectl --output-format=stream-json --disable-slash-commands \
         --model=gemini-4-neon-high\n"
    );
    let env = stage.0.note("env");
    assert!(!env.contains(SECRET), "{env}");
    // Without it, the real one goes on for a long time when its service refuses.
    assert!(env.contains("AGY_CLI_MODEL_API_MAX_RETRIES=3\n"), "{env}");
    // Without it, our proxy refuses all that the real one sends.
    assert!(env.contains("GODEBUG=tlsechgrease=0\n"), "{env}");
    for switch in [
        "AGY_CLI_DISABLE_AUTO_UPDATE",
        "ANTIGRAVITY_DISABLE_TELEMETRY",
    ] {
        assert!(env.contains(&format!("{switch}=true\n")), "{env}");
    }
    let settings: serde_json::Value =
        serde_json::from_str(&stage.0.note("settings")).expect("JSON");
    assert_eq!(settings["permissions"].get("ask"), None);
    let agent = stage.0.note("agent");
    let tools = "\ntools: [read_file, run_command, edit_file, write_file]\n";
    assert!(agent.contains(tools), "{agent}");
    assert!(stage.0.fake.folder.join("made").exists());
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    assert!(stage.0.holds(WORK, &format!("The key is {KEY}.")));
}

#[tokio::test]
async fn an_answer_of_antigravity_with_the_login_is_never_shown() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let lines = BUILD.replace("The total now has the discount.", KEY);
    assert_ne!(lines, BUILD);
    stage.answering(VERSION, &format!("{}\n{}", begins(), says(&lines)));

    is_refused(&stage.0.run(step()).await, KEY);
}

/// The user can give agents another key, and start the engine anew.
#[tokio::test]
async fn a_new_engine_still_knows_the_key_that_antigravity_had() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("");
    assert!(is_done(&stage.0.run(step()).await));
    write(&stage.login(), &login("another-key-0123456789"));

    let runner = new_runner(&stage.0);
    assert!(knows(&runner, KEY));

    let notes = stage.folder().join("works").join(WORK.0.to_string());
    fs::remove_file(notes.join("had-logins")).expect("remove");
    assert!(runner.logins_of(&WORK).is_err());
}

/// It has all tools, since a later step in the same conversation can need them.
#[tokio::test]
async fn a_reading_step_can_change_nothing() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let body = format!(
        "{{ echo bad >\"{}/edited\"; {}{}}} 2>/dev/null; true",
        stage.0.fake.folder.display(),
        of_agent("echo bad >made; echo bad >.git/bad"),
        of_agent("pwd >\"$TMPDIR/pwd\"")
    );
    play(&stage, &body);
    let mut job = step();
    job.rights = Rights::Read;

    let end = stage.0.run(job).await;

    let work = &stage.0.fake.folder;
    assert_eq!(stage.0.note("pwd").trim(), work.to_str().expect("a name"));
    for file in ["edited", "made", ".git/bad"] {
        assert!(!work.join(file).exists(), "{file}");
    }
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
}

/// The real one would leave out the middle of it without a word.
#[tokio::test]
async fn a_long_task_is_in_files() {
    if !has_sandbox() {
        return;
    }
    let stage = playing(
        "sed -n 's/^- `\\(.*\\)`$/\\1/p' \"$TMPDIR/task\" | while IFS= read -r file; do
             echo bad 2>/dev/null >>\"$file\"; cat \"$file\"; done >\"$TMPDIR/whole\"",
    );
    let mut job = step();
    job.data = json!({"log": format!("{}the end", "a line\n".repeat(30_000))});

    let end = stage.0.run(job).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let task = stage.0.note("task");
    assert!(
        task.contains("is in 7 files") && task.len() < 3_000,
        "{task}"
    );
    let whole = stage.0.note("whole");
    assert!(whole.starts_with("Do this task in the current folder."));
    assert!(whole.ends_with("the end\"}}"), "{}", whole.len());
    assert_eq!(whole.matches("a line").count(), 30_000);
    assert_eq!(stage.steps(), 0);
}

#[tokio::test]
async fn the_saved_conversation_goes_on() {
    if !has_sandbox() {
        return;
    }
    let stage = playing(
        "echo x >\"$own/keybindings.json\"; echo note >\"$own/brain/note\"
         pwd >\"$TMPDIR/began\"",
    );
    assert!(is_done(&stage.0.run(step()).await));
    let around = conversation(&stage).join("home");
    assert!(!around.exists());
    // As after a crash.
    let left = around.join(".gemini/antigravity-cli/keybindings.json");
    write(&left, "of the last step");

    play(
        &stage,
        "echo \"$*\" >\"$TMPDIR/options\"; pwd >\"$TMPDIR/goes-on\"; (cd \"$own\"; find . -type f | sort) >\"$TMPDIR/seen\"",
    );
    let end = stage.0.run(going_on()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let options = stage.0.note("options");
    assert!(
        options.contains(&format!(" --conversation={ID} ")),
        "{options}"
    );
    let seen = format!("./brain/note\n./conversations/{ID}.db\n./settings.json\n");
    assert_eq!(stage.0.note("seen"), seen);
    // The real one runs its commands in the folder that the conversation began in.
    assert_eq!(stage.0.note("goes-on"), stage.0.note("began"));
    assert!(!around.exists());
}

/// Then it is begun anew, under the same ID.
#[tokio::test]
async fn a_conversation_that_is_gone_is_lost() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("");
    let is_lost = async || {
        let end = stage.0.run(going_on()).await;
        assert!(!is_done(&end));
        assert!(stage.is_clean());
        end.is_conversation_lost
    };
    assert!(is_lost().await, "there never was one");

    assert!(is_done(&stage.0.run(step()).await));
    assert!(is_done(&stage.0.run(going_on()).await));
    let all = conversation(&stage).join("conversations");
    let file = all.join(format!("{ID}.db"));
    let other = all.join(format!("{}.db", Uuid::from_u128(5)));
    write(&other, "of the agent");
    assert!(is_lost().await, "nobody knows which one");
    fs::remove_file(&other).expect("delete");
    fs::remove_file(&file).expect("delete");
    symlink(stage.login(), &file).expect("link");
    assert!(is_lost().await);

    // The new one has nothing of the old one.
    let left = conversation(&stage).join("left");
    write(&left, "of the old one");
    assert!(is_done(&stage.0.run(step()).await));
    assert!(!left.exists());
}

#[tokio::test]
async fn a_step_without_a_key_says_how_to_get_one() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("");
    fs::remove_file(stage.login()).expect("delete");

    let end = stage.0.run(step()).await;

    assert_eq!(end.end, StepEnd::Login(stage.command()));
}

/// A new key of the user, while the step had the old one.
#[tokio::test]
async fn an_old_key_is_no_reason_to_ask_for_another() {
    if !has_sandbox() {
        return;
    }
    let failed = json!({"status": "ERROR", "error": "Error 400, Message: API key not valid."});
    let failed = json!({"event": "result", "result": failed});
    let stage = Antigravity::new();
    let said = format!("cat >/dev/null; touch \"$TMPDIR/runs\"; sleep 1; echo '{failed}'; exit 3");
    stage.answering(VERSION, &said);
    let end = stage.0.run(step()).await;
    assert_eq!(end.end, StepEnd::Login(stage.command()));
    fs::remove_file(stage.0.fake.temp.join("runs")).expect("it ran");

    let renewing = async {
        while !stage.0.fake.temp.join("runs").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        write(&stage.login(), &login("another-key-0123456789"));
    };
    let (end, ()) = tokio::join!(stage.0.run(step()), renewing);

    assert!(failure(&end).1, "{:?}", end.end);
}

#[tokio::test]
async fn a_step_that_is_cut_keeps_its_conversation_and_tells_what_it_took() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let half: Vec<_> = BUILD.lines().take(6).collect();
    let half = format!("{}\n{}\nexec sleep 60", begins(), says(&half.join("\n")));
    stage.answering(VERSION, &half);
    let mut job = step();
    job.limits.time = Duration::from_secs(1);

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    assert_eq!((end.spent.tokens, end.spent.cached), (Some(210), Some(80)));
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    play(&stage, "true");
    let end = stage.0.run(going_on()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
}

/// Neither Antigravity CLI nor its service would end that.
#[tokio::test]
async fn a_step_ends_after_its_last_turn() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let lines = says(BUILD.trim_end());
    stage.answering(VERSION, &format!("{}\n{lines}\nexec sleep 60", begins()));
    let mut job = step();
    job.limits.turns = 2;

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert_eq!(end.spent.turns, Some(2));
    assert_eq!(stage.0.running(), 0);
}

/// Writes answers with these numbers into the file of the conversation, one each second.
fn noting(numbers: &str) -> String {
    format!(
        "logs=\"$own/brain/{ID}/.system_generated/logs\"; mkdir -p \"$logs\"
         for number in {numbers}; do
             echo '{{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":60,\"cache_read_tokens\":40,'\
                 '\"output_tokens\":5,\"step_index\":'$number'}}' >>\"$logs/transcript.jsonl\"
             sleep 1
         done"
    )
}

/// While a command runs in the background, the real one tells nothing of what comes after it.
#[tokio::test]
async fn a_step_that_tells_nothing_ends_after_its_last_turn_too() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let first: Vec<_> = BUILD.lines().take(4).collect();
    let first = says(&first.join("\n"));
    let numbers = noting("1 3 5 7 9 11 13 15 17 19");
    stage.answering(
        VERSION,
        &format!("{}\n{first}\n{numbers}\nexec sleep 60", begins()),
    );
    let mut job = step();
    job.limits.turns = 3;

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert!(end.spent.tokens >= Some(420), "{:?}", end.spent);
    assert_eq!(end.spent.turns, Some(3));
    assert_eq!(stage.0.running(), 0);
}

#[tokio::test]
async fn a_step_that_tells_nothing_is_not_quiet_while_the_model_answers() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let (first, others) = BUILD.split_once('\n').expect("lines");
    let body = [
        begins(),
        says(first),
        noting("1 3 5 7 9 11 13"),
        says(others),
    ];
    stage.answering(VERSION, &body.join("\n"));
    let mut job = step();
    job.limits.quiet = Duration::from_secs(5);

    let end = stage.0.run(job).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(
        (end.spent.turns, end.spent.tokens),
        (Some(7), Some(7 * 105))
    );
}

/// The home has the key.
#[tokio::test]
async fn nothing_is_left_of_a_step_that_did_not_start() {
    let mut stage = playing("");
    stage.0.runner.start = Arc::new(|launch, input| {
        if launch.args.iter().any(|argument| argument == "--version") {
            return start_piped(launch, input);
        }
        Err(StartError::NoFolder("gone".into()))
    });
    if !has_sandbox() {
        return;
    }

    let end = stage.0.run(step()).await;

    assert!(failure(&end).0.contains("can't be opened"), "{:?}", end.end);
    assert_eq!(stage.steps(), 0);
    let around = conversation(&stage).join("home");
    assert!(conversation(&stage).exists() && !around.exists());
}

/// An agent can write the file, and a full disk can leave half of it.
#[tokio::test]
async fn a_conversation_that_antigravity_can_not_read_begins_anew() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("true");
    assert!(is_done(&stage.0.run(step()).await));
    let unknown = format!("conversation \"{ID}\" not found");
    let unknown = json!({"status": "ERROR", "error": unknown});
    let unknown = json!({"event": "result", "result": unknown});
    stage.answering(
        VERSION,
        &format!("cat >/dev/null; echo '{unknown}'; exit 1"),
    );

    let end = stage.0.run(going_on()).await;

    assert!(end.is_conversation_lost, "{:?}: {}", end.end, end.words);
    play(&stage, "true");
    assert!(stage.0.run(going_on()).await.is_conversation_lost);
    assert!(is_done(&stage.0.run(step()).await));
}
