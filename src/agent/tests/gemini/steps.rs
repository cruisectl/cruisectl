//! Steps of a made-up Gemini CLI, while nobody watches.

use std::os::unix::fs::symlink;

use super::super::results::{is_refused, knows, new_runner};
use super::*;
use crate::domain::work::LimitKind;

const BUILD: &str = include_str!("../../gemini/tests/lines/build.jsonl");
/// Gemini CLI keeps its conversation in a file with such a name.
const KEEPS: &str = "chats=\"$GEMINI_CLI_HOME/.gemini/tmp/work/chats\"; mkdir -p \"$chats\"
     id=$(echo \"$*\" | grep -oE '(session-id|resume)=[0-9a-f]{8}' | cut -d= -f2)
     echo said >>\"$chats/session-2026-12-28T00-54-$id.jsonl\"";

/// Does this, and then says that everything went well.
fn playing(body: &str) -> Gemini {
    let stage = Gemini::new();
    play(&stage, body);
    stage
}

fn play(stage: &Gemini, body: &str) {
    let body = format!("cat >\"$TMPDIR/task\"\n{KEEPS}\n{body}\ncat <<'LINES'\n{BUILD}\nLINES");
    stage.checking(VERSION, RULES, &body);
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

fn conversation(stage: &Gemini) -> PathBuf {
    let works = stage.folder().join("works").join(WORK.0.to_string());
    works.join(CONVERSATION.to_string())
}

#[tokio::test]
async fn gemini_does_a_step() {
    if !has_sandbox() {
        return;
    }
    let mut stage = playing(
        "echo \"$*\" >\"$TMPDIR/options\"; echo done >made; env >\"$TMPDIR/env\"
         cat \"$GEMINI_CLI_HOME/.env\" >\"$TMPDIR/key\"
         cat \"$GEMINI_CLI_HOME/.gemini/settings.json\" >\"$TMPDIR/settings\"
         cat \"$GEMINI_CLI_HOME/.gemini/cruisectl.toml\" >\"$TMPDIR/rules\"",
    );
    let secrets = ["GEMINI_API_KEY", "GOOGLE_API_KEY"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);

    let end = stage.0.run(step()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    assert_eq!(end.words, "The total now has the discount.");
    assert_eq!((end.spent.turns, end.spent.tokens), (Some(4), Some(60)));
    assert_eq!(end.spent.micro_dollars, None);
    assert!(stage.0.note("task").contains("Build this story."));
    let options = stage.0.note("options");
    assert!(
        options.starts_with("--skip-trust --admin-policy="),
        "{options}"
    );
    let rest =
        format!("--output-format=stream-json --session-id={CONVERSATION} --model=gemini-2.5-pro\n");
    assert!(options.ends_with(&rest), "{options}");
    assert_eq!(stage.0.note("key"), format!("GEMINI_API_KEY={KEY}\n"));
    let env = stage.0.note("env");
    assert!(!env.contains(SECRET) && !env.contains(KEY), "{env}");
    let settings: serde_json::Value =
        serde_json::from_str(&stage.0.note("settings")).expect("JSON");
    let turns = &settings["model"]["maxSessionTurns"];
    assert_eq!(turns.as_u64(), Some(step().limits.turns.into()));
    let rules = stage.0.note("rules");
    assert!(
        rules.contains("run_shell_command") && !rules.contains("ask_user"),
        "{rules}"
    );
    assert!(stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.temp.join("ran-hooks").exists());
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    assert!(stage.0.holds(WORK, &format!("The key is {KEY}.")));
}

#[tokio::test]
async fn an_answer_of_gemini_with_the_login_is_never_shown() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::new();
    let lines = BUILD.replace("The total now has the discount.", KEY);
    assert_ne!(lines, BUILD);
    let body = format!("cat >/dev/null\n{KEEPS}\ncat <<'LINES'\n{lines}\nLINES");
    stage.checking(VERSION, RULES, &body);

    is_refused(&stage.0.run(step()).await, KEY);
}

/// The user can give agents another key, and start the engine anew.
#[tokio::test]
async fn a_new_engine_still_knows_the_key_that_gemini_had() {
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

#[tokio::test]
async fn a_reading_step_can_change_nothing() {
    if !has_sandbox() {
        return;
    }
    let stage = playing(
        "cat \"$GEMINI_CLI_HOME/.gemini/cruisectl.toml\" >\"$TMPDIR/rules\"
         cat \"$RIPGREP_CONFIG_PATH\" >\"$TMPDIR/search\"
         echo bad >made; echo bad >.git/bad; true",
    );
    let mut job = step();
    job.rights = Rights::Read;

    let end = stage.0.run(job).await;

    assert!(!stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join(".git/bad").exists());
    assert!(!stage.0.fake.temp.join("ran-hooks").exists());
    assert_eq!(stage.0.note("search"), "--no-ignore-dot\n--hidden\n");
    let rules = stage.0.note("rules");
    assert!(
        !rules.contains("replace") && !rules.contains("shell"),
        "{rules}"
    );
    // It says that it used some of the others.
    assert_eq!(
        failure(&end),
        ("Gemini CLI used the tool \"replace\"", false)
    );
}

#[tokio::test]
async fn the_saved_conversation_goes_on() {
    if !has_sandbox() {
        return;
    }
    let stage = playing(
        "cd \"$GEMINI_CLI_HOME/.gemini\"; mkdir -p policies; echo allow >policies/own.toml
         echo x >GEMINI.md",
    );
    assert!(is_done(&stage.0.run(step()).await));

    play(
        &stage,
        "echo \"$*\" >\"$TMPDIR/options\"
         cd \"$GEMINI_CLI_HOME\"; find . -type f | sort >\"$TMPDIR/seen\"",
    );
    let end = stage.0.run(going_on()).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let options = stage.0.note("options");
    assert!(
        options.contains(&format!(" --resume={CONVERSATION} ")),
        "{options}"
    );
    let start = &CONVERSATION.to_string()[..8];
    let seen = format!(
        "./.env\n./.gemini/cruisectl.toml\n./.gemini/ripgreprc\n./.gemini/settings.json\n\
         ./.gemini/tmp/work/chats/session-2026-12-28T00-54-{start}.jsonl\n\
         ./.gemini/trustedFolders.json\n"
    );
    assert_eq!(stage.0.note("seen"), seen);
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
    let own = conversation(&stage);
    fs::remove_dir_all(own.join("tmp")).expect("delete");
    assert!(is_lost().await);
    symlink(&stage.0.fake.home, own.join("tmp")).expect("link");
    assert!(is_lost().await);

    // The new one has nothing of the old one.
    write(&own.join("left"), "of the old one");
    assert!(is_done(&stage.0.run(step()).await));
    assert!(!own.join("left").exists());
}

/// Otherwise a later version or a company could give it other tools without a word.
#[tokio::test]
async fn a_step_starts_only_if_our_rules_count() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::new();
    let body = format!("cat >/dev/null; echo x >\"$TMPDIR/ran\"; cat <<'LINES'\n{BUILD}\nLINES");
    let more = "echo '9. **ALLOW** tool: `web_fetch` [Priority: 5.99] [Source: Admin: x]'";
    for (rules, starts) in [
        (format!("{RULES}{more}"), false),
        (String::new(), false),
        (RULES.to_string(), true),
    ] {
        stage.checking(VERSION, &rules, &body);

        let end = stage.0.run(step()).await;

        assert_eq!(is_done(&end), starts, "{}", end.words);
        assert_eq!(stage.0.fake.temp.join("ran").exists(), starts);
        assert_eq!(stage.steps(), 0);
        if !starts {
            assert!(end.words.contains("keeps to the tools"), "{}", end.words);
        }
    }
}

/// Gemini CLI takes all variables from there, and an agent before could have put it there.
#[tokio::test]
async fn a_step_does_not_start_with_variables_of_the_repo() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("touch \"$TMPDIR/ran\"");
    let own = stage.0.fake.folder.join(".gemini");
    let refuses = async |what: &str| {
        let end = stage.0.run(step()).await;
        assert!(end.words.contains(".gemini/.env"), "{what}: {}", end.words);
        assert!(!stage.0.fake.temp.join("ran").exists(), "{what}");
        assert_eq!(stage.steps(), 0);
    };
    write(&own.join(".env"), "GEMINI_SYSTEM_MD=x");
    refuses("a file").await;
    fs::remove_file(own.join(".env")).expect("delete");
    symlink("/nowhere", own.join(".env")).expect("link");
    refuses("a link").await;
    fs::remove_dir_all(&own).expect("delete");
    symlink("elsewhere", &own).expect("link");
    refuses("a link to a folder").await;
    fs::remove_file(&own).expect("delete");

    write(&own.join("settings.json"), "{}");
    assert!(is_done(&stage.0.run(step()).await));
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
    let error = json!({"type": "Error", "message": "[API Error: API key not valid.]"});
    let failed = json!({"type": "result", "status": "error", "error": error});
    let stage = Gemini::new();
    let said =
        format!("cat >/dev/null; touch \"$TMPDIR/runs\"; sleep 1; echo '{failed}'; exit 144");
    stage.checking(VERSION, RULES, &said);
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

/// It ends with the status 403, of which one byte is left. In the sandbox, that looks like a
/// signal.
#[tokio::test]
async fn a_refused_request_is_not_sent_again() {
    if !has_sandbox() {
        return;
    }
    let message = "[API Error: Your project has been denied access. Please contact support.]";
    let error = json!({"type": "Error", "message": message});
    let failed = json!({"type": "result", "status": "error", "error": error});
    let stage = Gemini::new();
    let said = format!("cat >/dev/null; echo '{failed}'; exit {}", 403 % 256);
    stage.checking(VERSION, RULES, &said);

    let end = stage.0.run(step()).await;

    let why = "Gemini CLI sent a request that was refused";
    assert_eq!(failure(&end), (why, false));
}

#[tokio::test]
async fn a_step_that_is_cut_keeps_its_conversation() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("exec sleep 60");
    let mut job = step();
    job.limits.time = Duration::from_secs(1);

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    play(&stage, "true");
    let end = stage.0.run(going_on()).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    // Ended before it could say anything, but nothing is wrong with the conversation.
    let waits = "cat >/dev/null; trap 'exit 42' TERM INT HUP; sleep 60 & wait";
    stage.checking(VERSION, RULES, waits);
    let mut job = going_on();
    job.limits.time = Duration::from_secs(1);
    let end = stage.0.run(job).await;
    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    play(&stage, "true");
    assert!(is_done(&stage.0.run(going_on()).await));
}

/// Gemini CLI tells its tokens only at the end, but keeps them with each answer.
#[tokio::test]
async fn a_step_that_is_cut_tells_what_its_answers_took() {
    if !has_sandbox() {
        return;
    }
    let answers = |id: &str| {
        let tokens = json!({ "total": 1000, "cached": 900 });
        let answer = json!({ "id": id, "type": "gemini", "tokens": tokens });
        // It writes an answer again once its tools have ended.
        format!(
            "printf '%s\\n' '{answer}' '{answer}' >>\"$chats/session-2026-12-28T00-54-$id.jsonl\""
        )
    };
    let stage = playing(&answers("first"));
    let whole = stage.0.run(step()).await;
    // The program itself knows best.
    assert_eq!(
        (whole.spent.tokens, whole.spent.cached),
        (Some(60), Some(25))
    );
    play(&stage, &format!("{}; exec sleep 60", answers("second")));
    let mut job = going_on();
    job.limits.time = Duration::from_secs(1);

    let cut = stage.0.run(job).await;

    assert_eq!(cut.end, StepEnd::Limit(LimitKind::Time));
    assert_eq!(
        (cut.spent.tokens, cut.spent.cached),
        (Some(1000), Some(900))
    );
}

/// The step before ended together with cruisectl, so nobody has heard what it took.
#[tokio::test]
async fn what_was_used_up_before_a_crash_counts_in_the_next_step() {
    if !has_sandbox() {
        return;
    }
    let mut apart = step();
    // Whoever judges begins a new conversation each time.
    apart.conversation.id = Uuid::from_u128(77);
    for next in [going_on(), step(), apart] {
        let stage = playing("true");
        let whole = stage.0.run(step()).await;
        assert_eq!(whole.spent.tokens, Some(60));
        let chats = conversation(&stage).join("tmp/work/chats");
        let files = fs::read_dir(chats).expect("the conversation");
        let file = files.last().expect("a file").expect("its name").path();
        let tokens = json!({ "total": 1000, "cached": 900 });
        let answer = json!({ "id": "crash", "type": "gemini", "tokens": tokens });
        fs::write(file, format!("{answer}\n")).expect("write");

        let after = stage.0.run(next).await;
        let last = stage.0.run(going_on()).await;

        let used = [after, last].map(|end| (end.spent.tokens, end.spent.cached));
        assert_eq!(used, [(Some(1060), Some(925)), (Some(60), Some(25))]);
    }
}

/// An agent can write the file, and a full disk can leave half of it.
#[tokio::test]
async fn a_conversation_that_gemini_can_not_read_begins_anew() {
    if !has_sandbox() {
        return;
    }
    let stage = playing("true");
    assert!(is_done(&stage.0.run(step()).await));
    let fails = "cat >/dev/null; echo 'Error resuming session: x' >&2; exit 42";
    stage.checking(VERSION, RULES, fails);

    let end = stage.0.run(going_on()).await;

    assert!(end.is_conversation_lost, "{:?}: {}", end.end, end.words);
    play(&stage, "true");
    assert!(stage.0.run(going_on()).await.is_conversation_lost);
    assert!(is_done(&stage.0.run(step()).await));
}
