//! Steps of a made-up Codex, while nobody watches.

use std::os::unix::fs::symlink;

use super::super::results::{is_refused, knows, new_runner};
use super::*;
use crate::domain::work::{Act, AgentNow, Deed, LimitKind, Yield};

const BUILD: &str = include_str!("../../codex/tests/lines/build.jsonl");
const THREAD: &str = "01a2b7a9-a1b1-7242-b9ff-e957cff4fb96";
/// Codex keeps its conversation in a file with such a name.
const KEEPS: &str = "day=\"$CODEX_HOME/sessions/2026/12/27\"; mkdir -p \"$day\"
     echo said >>\"$day/rollout-2026-12-27T13-19-03-01a2b7a9-a1b1-7242-b9ff-e957cff4fb96.jsonl\"";

/// Does this, and then says that everything went well.
fn playing(body: &str) -> Codex {
    let stage = Codex::new();
    play(&stage, body);
    stage
}

fn play(stage: &Codex, body: &str) {
    let body = format!("cat >\"$TMPDIR/task\"\n{KEEPS}\n{body}\ncat <<'LINES'\n{BUILD}\nLINES");
    stage.answering("codex-cli 0.180.0", &body);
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

fn conversation(stage: &Codex) -> PathBuf {
    let works = stage.folder().join("works").join(WORK.0.to_string());
    works.join(CONVERSATION.to_string())
}

#[tokio::test]
async fn codex_does_a_step() {
    if !has_sandbox() {
        return;
    }
    let mut stage = playing(
        "echo \"$*\" >\"$TMPDIR/options\"; echo done >made; env >\"$TMPDIR/env\"
         cat \"$CODEX_HOME/auth.json\" >\"$TMPDIR/key\"
         cat \"$CODEX_HOME/config.toml\" >\"$TMPDIR/settings\"
         \"$(dirname \"$0\")/codex-code-mode-host\" >\"$TMPDIR/helper\"",
    );
    let secrets = ["OPENAI_API_KEY", "CODEX_API_KEY"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);

    let end = stage.0.run(step()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(end.words, "The total now has the discount.");
    assert_eq!((end.spent.turns, end.spent.tokens), (Some(2), Some(45)));
    assert_eq!(end.spent.micro_dollars, None);
    assert!(stage.0.note("task").contains("Build this story."));
    let options = "exec --strict-config --json --model=gpt-6-sol -\n";
    assert_eq!(stage.0.note("options"), options);
    assert_eq!(stage.0.note("helper"), "helped\n");
    assert!(stage.0.note("key").contains(KEY));
    let env = stage.0.note("env");
    assert!(!env.contains(SECRET) && !env.contains(KEY), "{env}");
    // Otherwise its own notes would hide why a step failed.
    assert!(env.contains("RUST_LOG=off\n"), "{env}");
    let settings: toml::Table = stage.0.note("settings").parse().expect("TOML");
    assert_eq!(settings["approval_policy"].as_str(), Some("never"));
    assert_eq!(settings["agents"]["enabled"].as_bool(), Some(false));
    // Otherwise it would wait for a connection until its time is over.
    let retries = &settings["features"]["unbounded_connection_retries"];
    assert_eq!(retries.as_bool(), Some(false));
    let folder = stage.0.fake.folder.to_str().expect("a name");
    let trust = &settings["projects"][folder]["trust_level"];
    assert_eq!(trust.as_str(), Some("untrusted"));
    assert!(stage.0.fake.folder.join("made").exists());
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    assert!(stage.0.holds(WORK, &format!("The key is {KEY}.")));
}

#[tokio::test]
async fn an_answer_of_codex_with_the_login_is_never_shown() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::new();
    let lines = BUILD.replace("The total now has the discount.", KEY);
    let body = format!("cat >/dev/null\n{KEEPS}\ncat <<'LINES'\n{lines}\nLINES");
    stage.answering("codex-cli 0.180.0", &body);

    is_refused(&stage.0.run(step()).await, KEY);
}

/// The user can give agents another key, and start the engine anew.
#[tokio::test]
async fn a_new_engine_still_knows_the_key_that_codex_had() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("");
    assert!(is_done(&stage.0.run(step()).await));
    write(&stage.login(), &login("another-made-up-98765432"));

    let runner = new_runner(&stage.0);
    assert!(knows(&runner, KEY));

    let notes = stage.folder().join("works").join(WORK.0.to_string());
    fs::remove_file(notes.join("had-logins")).expect("remove");
    assert!(runner.logins_of(&WORK).is_err());
}

#[tokio::test]
async fn a_reading_step_can_change_nothing() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("echo bad >made; echo bad >.git/bad; true");
    let mut job = step();
    job.rights = Rights::Read;

    let end = stage.0.run(job).await;

    assert!(!stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join(".git/bad").exists());
    assert_eq!(end.end, StepEnd::Done(Yield::Nothing));

    let file = stage.0.fake.folder.join("total.rs");
    let body = BUILD.replace("/work/total.rs", file.to_str().expect("a name"));
    let said = format!("cat >/dev/null; cat <<'LINES'\n{body}\nLINES");
    stage.answering("codex-cli 0.180.0", &said);
    let mut job = step();
    job.rights = Rights::Read;
    let end = stage.0.run(job).await;
    assert_eq!(failure(&end), ("Codex used the tool \"edit\"", false));
}

#[tokio::test]
async fn the_saved_conversation_goes_on() {
    if !has_sandbox() {
        return;
    }
    let stage = playing(
        "cd \"$CODEX_HOME\"; mkdir -p rules; echo allow >rules/default.rules; echo x >state_5.sqlite",
    );
    assert!(is_done(&stage.0.run(step()).await));

    let after = BUILD.replace("\"input_tokens\":30", "\"input_tokens\":75");
    stage.answering(
        "codex-cli 0.180.0",
        &format!(
            "cat >/dev/null; echo \"$*\" >\"$TMPDIR/options\"
             cd \"$CODEX_HOME\"; find . -type f | sort >\"$TMPDIR/seen\"
             cat <<'LINES'\n{after}\nLINES"
        ),
    );
    let end = stage.0.run(going_on()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let options = stage.0.note("options");
    assert!(
        options.ends_with(&format!(" resume {THREAD} -\n")),
        "{options}"
    );
    let day = "./sessions/2026/12/27/rollout-2026-12-27T13-19-03";
    let seen = format!("./auth.json\n./config.toml\n{day}-{THREAD}.jsonl\n");
    assert_eq!(stage.0.note("seen"), seen);
    // Codex tells what the whole conversation has used up.
    assert_eq!(end.spent.tokens, Some(45));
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
    let own = conversation(&stage);
    // An agent could name another file, but not where cruisectl keeps the name.
    fs::rename(own.join("thread.json"), own.join("away")).expect("move");
    assert!(is_lost().await);
    fs::rename(own.join("away"), own.join("thread.json")).expect("move");
    assert!(is_done(&stage.0.run(going_on()).await));

    let sessions = own.join("sessions");
    fs::remove_dir_all(&sessions).expect("delete");
    assert!(is_lost().await);
    symlink(&stage.0.fake.home, &sessions).expect("link");
    assert!(is_lost().await);

    // The new one has nothing of the old one.
    write(&own.join("left"), "of the old one");
    assert!(is_done(&stage.0.run(step()).await));
    assert!(!own.join("left").exists());
}

#[tokio::test]
async fn an_agent_can_not_change_which_conversation_goes_on() {
    if !has_sandbox() {
        return;
    }
    let own = "\"$CODEX_HOME/../../../works\"";
    let stage = playing(&format!(
        "ls {own} >\"$TMPDIR/seen\" 2>&1; echo '{{}}' >\"$CODEX_HOME/sessions/thread.json\"; true"
    ));
    assert!(is_done(&stage.0.run(step()).await));

    assert!(!stage.0.note("seen").contains(&WORK.0.to_string()));
    let kept = fs::read_to_string(conversation(&stage).join("thread.json")).expect("a file");
    assert!(kept.contains(THREAD), "{kept}");
}

/// Otherwise it would do nothing and say that everything went well.
#[tokio::test]
async fn a_step_starts_only_if_nothing_is_asked() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::new();
    let mut answer = good();
    let policy = "/checks/sandbox.helpers/details/approval policy";
    for (policy_now, starts) in [
        ("UnlessTrusted", false),
        ("OnRequest", false),
        ("Never", true),
    ] {
        *answer.pointer_mut(policy).expect("a value") = json!(policy_now);
        let check = format!("cat <<'END'\n{answer}\nEND\nexit 1");
        let body =
            format!("cat >/dev/null; echo x >\"$TMPDIR/ran\"; cat <<'LINES'\n{BUILD}\nLINES");
        stage.checking("codex-cli 0.180.0", &check, &body);

        let end = stage.0.run(step()).await;

        assert_eq!(is_done(&end), starts, "{policy_now}: {}", end.words);
        assert_eq!(stage.0.fake.temp.join("ran").exists(), starts);
        assert_eq!(stage.steps(), 0);
        if !starts {
            assert!(
                end.words.contains("would work without asking"),
                "{}",
                end.words
            );
        }
    }

    // Without a connection, it would then try again until its time is over.
    let parts = "/checks/config.load/details/enabled feature flags";
    *answer.pointer_mut(parts).expect("a value") =
        json!("shell_tool, unbounded_connection_retries");
    let check = format!("cat <<'END'\n{answer}\nEND\nexit 1");
    stage.checking("codex-cli 0.180.0", &check, "touch \"$TMPDIR/again\"");
    assert!(!is_done(&stage.0.run(step()).await));
    assert!(!stage.0.fake.temp.join("again").exists());
}

#[tokio::test]
async fn a_step_without_a_key_says_how_to_get_one() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("");
    let account = json!({"auth_mode": "chatgpt", "tokens": {"access_token": "x"}});
    write(&stage.login(), &account.to_string());

    let end = stage.0.run(step()).await;

    assert_eq!(end.end, StepEnd::Login(stage.command()));
}

/// A new key of the user, while the step had the old one.
#[tokio::test]
async fn an_old_key_is_no_reason_to_ask_for_another() {
    if !has_sandbox() {
        return;
    }
    let failed = "{\"type\":\"turn.failed\",\"error\":{\"message\":\"unexpected status 401 Unauthorized: x\"}}";
    let stage = Codex::new();
    let said = format!("cat >/dev/null; touch \"$TMPDIR/runs\"; sleep 1; echo '{failed}'; exit 1");
    stage.answering("codex-cli 0.180.0", &said);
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
async fn a_step_that_is_cut_keeps_its_conversation() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("true");
    let first = BUILD.lines().next().expect("a line");
    let waits = format!("cat >/dev/null; {KEEPS}\necho '{first}'; sleep 60");
    stage.answering("codex-cli 0.180.0", &waits);
    let mut job = step();
    job.limits.time = Duration::from_secs(1);

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    play(&stage, "true");
    let end = stage.0.run(going_on()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    // Nobody knows what the first one used up, so this isn't told as if it was all new.
    assert_eq!(end.spent.tokens, None);
}

/// Codex writes this into the file of the conversation after each answer of the model.
fn answered(tokens: u64) -> String {
    let total = json!({"input_tokens": tokens, "cached_input_tokens": 0, "output_tokens": 5});
    let about = json!({"type": "token_count", "info": {"total_token_usage": total}});
    json!({"timestamp": "2026-12-27T13:19:03Z", "type": "event_msg", "payload": about}).to_string()
}

/// Writes these into the file of the conversation.
fn keeping(lines: &[String]) -> String {
    let lines = lines.join("\n");
    format!(
        "cat >>\"$CODEX_HOME/sessions/2026/12/27/rollout-2026-12-27T13-19-03-{THREAD}.jsonl\" \
         <<'KEPT'\n{lines}\nKEPT"
    )
}

/// Such as while it waits for a command, which it doesn't tell.
#[tokio::test]
async fn a_step_that_only_asks_the_model_ends_at_its_limit() {
    if !has_sandbox() {
        return;
    }
    let asks: Vec<_> = (1..=4).map(|n| answered(n * 10)).collect();
    let first = BUILD.lines().next().expect("a line");
    let stage = playing(&format!("echo '{first}'\n{}\nsleep 60", keeping(&asks)));
    let mut job = step();
    job.limits.turns = 3;
    job.limits.time = Duration::from_secs(40);

    let end = stage.0.run(job.clone()).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns), "{}", end.words);
    assert_eq!((end.spent.turns, end.spent.tokens), (Some(4), Some(45)));
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));

    // What it asked before doesn't count for the next step.
    play(&stage, &format!("{}\nsleep 3", keeping(&asks[..1])));
    job.conversation.is_started = true;
    let end = stage.0.run(job).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(end.spent.turns, Some(2));
}

/// Such as those of a step that ends before anybody looks again.
#[tokio::test]
async fn the_last_answers_of_the_model_count_too() {
    if !has_sandbox() {
        return;
    }
    let asks: Vec<_> = (1..=4).map(|n| answered(n * 10)).collect();
    let stage = playing(&keeping(&asks));

    let end = stage.0.run(step()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(end.spent.turns, Some(4));
}

/// It ends with an error then too, but nothing is wrong with the conversation.
#[tokio::test]
async fn a_step_that_is_ended_early_keeps_a_good_conversation() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("true");
    assert!(is_done(&stage.0.run(step()).await));
    let waits = "cat >/dev/null; trap 'exit 1' TERM INT HUP; sleep 60 & wait";
    stage.answering("codex-cli 0.180.0", waits);
    let mut job = going_on();
    job.limits.time = Duration::from_secs(1);

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    play(&stage, "true");
    let end = stage.0.run(going_on()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
}

/// An agent can write the file, and a full disk can leave half of it.
#[tokio::test]
async fn a_conversation_that_codex_can_not_read_begins_anew() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("true");
    assert!(is_done(&stage.0.run(step()).await));
    let fails = "cat >/dev/null; echo 'failed to read session metadata' >&2; exit 1";
    stage.answering("codex-cli 0.180.0", fails);

    let end = stage.0.run(going_on()).await;

    assert!(end.is_conversation_lost, "{:?}: {}", end.end, end.words);
    assert!(stage.0.run(going_on()).await.is_conversation_lost);
    play(&stage, "true");
    assert!(is_done(&stage.0.run(step()).await));
}

/// Going on with it would only fail again.
#[tokio::test]
async fn a_conversation_that_got_too_long_is_not_gone_on_with() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::new();
    let first = BUILD.lines().next().expect("a line");
    let error = json!({"message": "Codex ran out of room in the model's context window."});
    let failed = json!({"type": "turn.failed", "error": error});
    let said = format!("cat >/dev/null; {KEEPS}\necho '{first}'; cat <<'E'\n{failed}\nE\nexit 1");
    stage.answering("codex-cli 0.180.0", &said);

    let end = stage.0.run(step()).await;

    assert!(!failure(&end).1 && !end.is_conversation_lost);
    play(&stage, "true");
    assert!(stage.0.run(going_on()).await.is_conversation_lost);
}

/// Its lines say nothing of that, and none comes for as long as the command runs.
#[tokio::test]
async fn what_codex_has_used_up_is_told_during_a_long_command() {
    if !has_sandbox() {
        return;
    }
    let asks: Vec<_> = (1..=3).map(|n| answered(n * 10)).collect();
    let is_command = |line: &&str| line.contains("item.started") && line.contains("command");
    let command = BUILD.lines().find(is_command).expect("a command");
    let runs = format!("echo '{command}'\nsleep 1\n{}\nsleep 60", keeping(&asks));
    let stage = playing(&runs);
    let told = Mutex::new(Vec::new());
    let stop = CancellationToken::new();
    let tell = |now: AgentNow, news| {
        told.lock().expect("no panic").push((now, news));
        if now.turns.is_some() {
            stop.cancel();
        }
    };
    let place = stage.0.place();
    let mut job = step();
    job.limits.time = Duration::from_secs(30);

    let running = stage.0.runner.run(&WORK, &place, job, stop.clone(), &tell);
    let end = running.await;

    let told = told.lock().expect("no panic").clone();
    assert_eq!(end.end, StepEnd::Stopped, "{told:?}");
    let runs = AgentNow {
        act: Some(Act::Does(Deed::Run)),
        ..AgentNow::default()
    };
    let counted = AgentNow {
        turns: Some(3),
        tokens: Some(35),
        cached: Some(0),
        ..runs
    };
    // The program itself was silent, so it is no sign of life.
    let expected = [(runs, News::Line), (counted, News::Count)];
    assert_eq!(told[..2], expected);
}
