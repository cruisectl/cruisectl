//! Steps of a made-up Codex, while nobody watches.

use std::os::unix::fs::symlink;

use super::*;
use crate::domain::work::LimitKind;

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
    let folder = stage.0.fake.folder.to_str().expect("a name");
    let trust = &settings["projects"][folder]["trust_level"];
    assert_eq!(trust.as_str(), Some("untrusted"));
    assert!(stage.0.fake.folder.join("made").exists());
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    let held = |text: &str| {
        let runner = &stage.0.runner;
        runner.holds_login(Program::Codex, false, &WORK, &[text], &[])
    };
    assert!(held(&format!("The key is {KEY}.")).expect("can be read"));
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
    // The recorded lines say that it has changed a file.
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
