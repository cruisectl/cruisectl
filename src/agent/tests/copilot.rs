//! Steps of a made-up GitHub Copilot CLI, while nobody watches.

use std::os::unix::fs::{PermissionsExt, symlink};

use serde_json::{Value, json};

use super::super::disks::Space;
use super::company::RAN;
use super::results::{is_refused, knows, new_runner};
use super::*;
use crate::ai::{Choice, Program};
use crate::domain::work::LimitKind;
use crate::pty::tests::fake::{SECRET, finish, read_until};
use crate::pty::{self, Limits, start_piped};

const TOKEN: &str = "github_pat_made0up0token0123456789";
const OTHER_TOKEN: &str = "github_pat_another0token0123456789";
const VERSION: &str = "GitHub Copilot CLI 1.0.129.";
const BUILD: &str = include_str!("../copilot/tests/lines/build.jsonl");
const EVENTS: &str = include_str!("../copilot/tests/lines/events.jsonl");
/// Copilot keeps its conversation in such a file.
const KEEPS: &str = "id=$(echo \"$*\" | grep -oE '(session-id|resume)=[0-9a-f-]{36}' | cut -d= -f2)
     kept=\"$COPILOT_HOME/session-state/$id\"; mkdir -p \"$kept\"; echo '{}' >>\"$kept/events.jsonl\"";

/// The same stage with another program on it.
struct Copilot(Stage);

impl Copilot {
    fn new() -> Self {
        let stage = Self(Stage::new());
        write(&stage.login(), &login(TOKEN));
        stage
    }

    /// Does this, and then says that everything went well.
    fn playing(body: &str) -> Self {
        let stage = Self::new();
        stage.play(body);
        stage
    }

    fn play(&self, body: &str) {
        self.play_only(&format!("{KEEPS}\n{body}\n{}", says(BUILD)));
    }

    /// It says that it goes on, as the real one does.
    fn play_only(&self, body: &str) {
        let resumes = "case \"$*\" in *--resume=*) echo '{\"type\":\"session.resume\"}';; esac";
        let body = format!("cat >\"$TMPDIR/task\"\n{resumes}\n{body}");
        self.answering(VERSION, &body);
    }

    fn answering(&self, version: &str, body: &str) {
        let file = self.0.fake.root.join("bin/copilot");
        let version = format!("[ \"$1\" != --version ] || {{ echo '{version}'; exit; }}");
        script(&file, &format!("#!/bin/sh\n{version}\n{body}\n"));
    }

    fn folder(&self) -> PathBuf {
        self.0.data.join("agent-homes/copilot")
    }

    fn login(&self) -> PathBuf {
        self.folder().join("login/.credentials.json")
    }

    fn sign_in(&self) -> PathBuf {
        self.folder().join("sign-in/key.json")
    }

    fn command(&self) -> String {
        login_command(&self.0.data, Program::Copilot)
    }

    /// Where the conversation is written down.
    fn events(&self) -> PathBuf {
        let works = self.folder().join("works").join(WORK.0.to_string());
        let kept = works.join(CONVERSATION.to_string()).join("session-state");
        kept.join(CONVERSATION.to_string()).join("events.jsonl")
    }

    fn steps(&self) -> usize {
        let steps = self.folder().join("steps");
        steps.read_dir().map_or(0, Iterator::count)
    }
}

fn says(lines: &str) -> String {
    format!("cat <<'LINES'\n{lines}\nLINES")
}

/// As our command writes it.
fn login(token: &str) -> String {
    json!({"COPILOT_GITHUB_TOKEN": token}).to_string()
}

fn step() -> StepJob {
    let mut job = job();
    job.choice = Choice {
        program: Program::Copilot,
        model: None,
        allowed: vec![Program::Copilot],
        services: Vec::new(),
        variables: Vec::new(),
    };
    job
}

fn going_on() -> StepJob {
    let mut job = step();
    job.conversation.is_started = true;
    job
}

fn done(end: &AgentEnd) {
    assert!(is_done(end), "{:?}: {}", end.end, end.words);
}

#[tokio::test]
async fn copilot_does_a_step() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Copilot::playing(
        "echo \"$*\" >\"$TMPDIR/options\"; echo done >made; env >\"$TMPDIR/env\"
         cat \"$COPILOT_HOME/settings.json\" >\"$TMPDIR/settings\"
         grep -rl github_pat_ \"$COPILOT_HOME\" >\"$TMPDIR/files\"; true",
    );
    // The login of the user for GitHub may do far more.
    let secrets = ["GH_TOKEN", "GITHUB_TOKEN", "COPILOT_GITHUB_TOKEN"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);
    let own = [".config/gh/hosts.yml", ".copilot/config.json"];
    for file in own {
        write(&stage.0.fake.home.join(file), SECRET);
    }

    let end = stage.0.run(step()).await;

    done(&end);
    assert_eq!(end.words, "The total now has the discount.");
    assert_eq!(end.spent.turns, Some(4));
    assert_eq!(end.spent.micro_dollars, Some(80_000));
    assert!(stage.0.note("task").contains("Build this story."));
    assert!(stage.0.fake.folder.join("made").exists());
    // Everybody on this computer can read those.
    let options = stage.0.note("options");
    assert!(options.contains("--available-tools=view,"), "{options}");
    assert!(!options.contains(TOKEN) && !options.contains("Build this"));
    let env = stage.0.note("env");
    let tokens = env.lines().filter(|line| line.contains("TOKEN="));
    let only = format!("COPILOT_GITHUB_TOKEN={TOKEN}");
    assert_eq!(tokens.collect::<Vec<_>>(), [&only]);
    assert!(!env.contains(SECRET), "{env}");
    assert_eq!(stage.0.note("files"), "");
    // Each keeps something away that a repo or an agent could start, or that Copilot would do.
    let settings: Value = serde_json::from_str(&stage.0.note("settings")).expect("JSON");
    let expected = json!({
        "disableAllHooks": true,
        "extensions": {"enabled": false},
        "autoUpdate": false,
        "experimental": false,
        "includeCoAuthoredBy": false,
        "memory": false,
        "ide": {"autoConnect": false},
        "remoteExport": false,
    });
    assert_eq!(settings, expected);
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    assert!(stage.0.holds(WORK, &format!("The token is {TOKEN}.")));
}

#[tokio::test]
async fn copilot_sees_no_login_of_the_user() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing(
        "cat \"$HOME/.config/gh/hosts.yml\" \"$HOME/.copilot/config.json\" >\"$TMPDIR/own\" 2>&1
         true",
    );
    for file in [".config/gh/hosts.yml", ".copilot/config.json"] {
        write(&stage.0.fake.home.join(file), SECRET);
    }

    done(&stage.0.run(step()).await);

    let own = stage.0.note("own");
    assert!(!own.contains(SECRET), "{own}");
}

#[tokio::test]
async fn an_answer_of_copilot_with_the_token_is_never_shown() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    let lines = BUILD.replace("The total now has the discount.", TOKEN);
    assert_ne!(lines, BUILD);
    stage.play_only(&format!("{KEEPS}\n{}", says(&lines)));

    is_refused(&stage.0.run(step()).await, TOKEN);
}

#[tokio::test]
async fn a_new_engine_still_knows_the_token_that_copilot_had() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    done(&stage.0.run(step()).await);
    write(&stage.login(), &login(OTHER_TOKEN));

    assert!(knows(&new_runner(&stage.0), TOKEN));
}

#[tokio::test]
async fn a_copilot_that_only_reads_can_change_nothing() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing(
        "cat \"$RIPGREP_CONFIG_PATH\" >\"$TMPDIR/search\"
         echo bad >made; echo bad >.git/bad; true",
    );
    let mut job = step();
    job.rights = Rights::Read;

    let end = stage.0.run(job).await;

    assert!(!stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join(".git/bad").exists());
    assert_eq!(stage.0.note("search"), "--no-ignore-dot\n--hidden\n");
    // It says that it used one of the others.
    let why = "Copilot CLI used the tool \"apply_patch\"";
    assert_eq!(failure(&end), (why, false));
}

/// It counts from the start, also if something else deletes the note of it.
#[tokio::test]
async fn an_engine_remembers_the_token_that_copilot_had() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    done(&stage.0.run(step()).await);
    write(&stage.login(), &login(OTHER_TOKEN));
    fs::remove_dir_all(stage.folder().join("works")).expect("delete");

    assert!(stage.0.holds(WORK, &format!("The token is {TOKEN}.")));
}

/// Such as after a crash, or if the task is too large. The settings and the conversation would
/// stay there.
#[tokio::test]
async fn homes_of_copilot_that_nobody_needs_are_deleted() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    write(&stage.folder().join("steps/left/env"), "x");
    done(&stage.0.run(step()).await);
    assert_eq!(stage.steps(), 0);

    let mut job = step();
    job.data = "a".repeat(10_000_000).into();
    let end = stage.0.run(job).await;
    assert!(failure(&end).0.contains("10 MB"), "{:?}", end.end);
    assert_eq!(stage.steps(), 0);
}

/// What an agent sets up there could start programs in the next step.
#[tokio::test]
async fn only_the_conversation_of_copilot_stays() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing(
        "cd \"$COPILOT_HOME\"; mkdir hooks; echo bad >hooks/own.json; echo bad >mcp-config.json
         { echo bad >settings.json; rm -f settings.json; mv settings.json other; } 2>/dev/null
         true",
    );
    done(&stage.0.run(step()).await);

    stage.play(
        "echo \"$*\" >\"$TMPDIR/options\"
         cd \"$COPILOT_HOME\"; find . -type f | sort >\"$TMPDIR/seen\"
         cat settings.json >\"$TMPDIR/settings\"",
    );
    done(&stage.0.run(going_on()).await);

    let options = stage.0.note("options");
    let resume = format!("--resume={CONVERSATION}");
    assert!(options.contains(&resume), "{options}");
    let seen = format!("./session-state/{CONVERSATION}/events.jsonl\n./settings.json\n");
    assert_eq!(stage.0.note("seen"), seen);
    assert!(!stage.0.note("settings").contains("bad"));
}

/// Then it is begun anew, under the same ID.
#[tokio::test]
async fn a_conversation_of_copilot_that_is_gone_is_lost() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    let is_lost = async || {
        let end = stage.0.run(going_on()).await;
        assert!(!is_done(&end));
        assert_eq!(stage.steps(), 0);
        end.is_conversation_lost
    };
    assert!(is_lost().await, "there never was one");

    done(&stage.0.run(step()).await);
    done(&stage.0.run(going_on()).await);
    let kept = stage.events().parent().expect("a folder").to_path_buf();
    fs::remove_dir_all(&kept).expect("delete");
    assert!(is_lost().await);
    symlink(&stage.0.fake.home, &kept).expect("link");
    write(&stage.0.fake.home.join("events.jsonl"), "{}");
    assert!(is_lost().await, "a link leads elsewhere");
}

#[tokio::test]
async fn a_step_of_copilot_without_a_token_says_how_to_get_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("touch \"$TMPDIR/ran\"");
    // This one is a login of the GitHub CLI, which may do far more.
    let gh = login("gho_made0up0token0123456789");
    for text in [&*gh, &login("github_pat_"), "{}", "oops"] {
        write(&stage.login(), text);
        let end = stage.0.run(step()).await;
        assert_eq!(end.end, StepEnd::Login(stage.command()), "{text}");
    }
    fs::remove_file(stage.login()).expect("delete");

    let end = stage.0.run(step()).await;

    assert_eq!(end.end, StepEnd::Login(stage.command()));
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert_eq!(stage.steps(), 0);
}

/// What a step took that ended together with cruisectl, and nothing else of it.
#[tokio::test]
async fn a_conversation_of_copilot_that_begins_again_only_keeps_what_it_cost() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    done(&stage.0.run(step()).await);
    write(&stage.events(), EVENTS);
    write(&stage.events().with_file_name("other"), "of the old one");
    stage.play("ls \"$kept\" >\"$TMPDIR/kept\"");

    let end = stage.0.run(step()).await;

    done(&end);
    assert_eq!(stage.0.note("kept"), "events.jsonl\n");
    let old = fs::read_to_string(stage.events()).expect("events");
    assert_eq!(old, "{}\n");
    assert_eq!(end.spent.micro_dollars, Some(160_000));
}

/// Each next step in it would fail in the same way.
#[tokio::test]
async fn a_conversation_of_copilot_that_got_too_long_is_left() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    let error = json!({"type": "session.error", "data": {
        "errorType": "query", "providerErrorCode": "model_max_prompt_tokens_exceeded",
    }});
    stage.play_only(&format!("{KEEPS}\n{}\nexit 1", says(&error.to_string())));

    let end = stage.0.run(step()).await;

    assert!(failure(&end).0.contains("got too long"), "{:?}", end.end);
    assert!(!stage.events().exists());
}

/// What GitHub says about a token that it refuses, as Copilot tells it.
const REFUSED: &str = "echo 'Error: Authentication token found but could not be validated.' >&2
    echo '  Failed to fetch PAT user login (401): GitHub returned: x' >&2";

/// An agent that still runs, or did until we ended it, could have written that.
#[tokio::test]
async fn only_a_copilot_that_ended_by_itself_can_ask_for_a_token() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Copilot::new();
    stage.0.runner.room = |place| {
        let is_full = place.join("full").exists();
        let free = if is_full { 1000 } else { 1_000_000 };
        Some(Space {
            free,
            all: 1_000_000,
            free_files: free,
            files: 1_000_000,
        })
    };
    stage.play_only(&format!("{REFUSED}\ntouch full; exec sleep 60"));
    let end = stage.0.run(step()).await;
    assert!(failure(&end).0.contains("nearly full"), "{:?}", end.end);

    fs::remove_file(stage.0.fake.folder.join("full")).expect("remove");
    stage.play_only(&format!("{REFUSED}\nexit 1"));
    stage.0.runner.start = Arc::new(|launch, input| Ok(start_piped(launch, input)?.pretend_left()));
    let end = stage.0.run(step()).await;
    let why = failure(&end).0;
    assert!(why.contains("could not be ended"), "{why}");
}

/// Another try would end the same way.
#[tokio::test]
async fn a_level_that_the_model_does_not_have_is_named() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    stage.play_only(
        "echo 'Error: Reasoning effort \"max\" is not supported for model \"some-model\".' >&2
         echo '{\"type\":\"result\",\"exitCode\":1}'; exit 1",
    );

    let end = stage.0.run(step()).await;

    let why = "GitHub Copilot CLI can't use this model with the thinking level in your settings";
    let expected = StepEnd::Failed {
        why: why.into(),
        again: false,
    };
    assert_eq!(end.end, expected);
}

/// An answer of the service says more than what stands beside it.
#[tokio::test]
async fn only_a_failure_is_explained_by_the_standard_error() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    let level = "echo 'Error: Reasoning effort \"max\" is not supported for model \"x\".' >&2";
    for errors in [REFUSED, level] {
        stage.play_only(&format!(
            "{errors}
             echo '{{\"type\":\"session.error\",\"data\":{{\"errorType\":\"quota\"}}}}'
             echo '{{\"type\":\"result\",\"exitCode\":1}}'; exit 1"
        ));

        let end = stage.0.run(step()).await;

        assert_eq!(end.end, StepEnd::UsageLimit { until: None });
    }
}

/// Copilot says that only to its standard error, before it begins.
#[tokio::test]
async fn a_token_that_github_refuses_is_asked_for_again() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    done(&stage.0.run(step()).await);
    // It may have lost the conversation too, but only the token can be helped.
    let body = format!(
        "cat >/dev/null; touch \"$TMPDIR/runs\"; rm -rf \"$COPILOT_HOME/session-state/\"*
         sleep 1; {REFUSED}
         echo '{{\"type\":\"result\",\"exitCode\":1}}'; exit 1"
    );
    stage.answering(VERSION, &body);
    for job in [going_on(), step()] {
        let end = stage.0.run(job).await;
        assert_eq!(end.end, StepEnd::Login(stage.command()));
        assert!(!end.is_conversation_lost, "it can go on with another token");
        fs::remove_file(stage.0.fake.temp.join("runs")).expect("it ran");
    }

    // The user has given a new one, while the step had the old one.
    let renewing = async {
        while !stage.0.fake.temp.join("runs").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        write(&stage.login(), &login(OTHER_TOKEN));
    };
    let (end, ()) = tokio::join!(stage.0.run(step()), renewing);

    assert!(failure(&end).1, "{:?}", end.end);
}

/// The login command wouldn't help with it, so this has to come first.
#[tokio::test]
async fn a_copilot_that_nobody_looked_at_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    fs::remove_file(stage.login()).expect("remove");
    for version in ["GitHub Copilot CLI 1.0.128.", "2.0.0", "local"] {
        stage.answering(version, "touch \"$TMPDIR/ran\"");
        let end = stage.0.run(step()).await;
        let needs = "GitHub Copilot CLI 1.0.129 or newer";
        assert!(end.words.contains(needs), "{version}: {}", end.words);
    }
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert_eq!(stage.steps(), 0);
}

/// Installs the program that stands in for Copilot as npm does it in this folder.
fn by_npm(stage: &Copilot, folder: &str) -> PathBuf {
    let packages = stage.0.fake.home.join(folder);
    let started = stage.0.fake.root.join("bin/copilot");
    let program = fs::read_to_string(&started).expect("a program");
    // The real one finds its folder without the link.
    let program = program.replace("$0", "$(readlink -f \"$0\")");
    let file = packages.join("@github/copilot/npm-loader.js");
    script(&file, &program);
    fs::remove_file(&started).expect("remove");
    symlink(&file, &started).expect("link");
    packages
}

/// The file that the user starts loads other packages. Installed for all of the user's work, one
/// is inside of its own. In a folder of a project, it is beside those of GitHub.
#[tokio::test]
async fn copilot_finds_all_that_npm_installed_with_it() {
    if !has_sandbox() {
        return;
    }
    for (folder, libc) in [
        (
            ".npm-global/lib/node_modules",
            "@github/copilot/node_modules/detect-libc",
        ),
        ("tools/node_modules", "detect-libc"),
    ] {
        let stage = Copilot::playing(&format!(
            "all=\"$(dirname \"$0\")/../..\"
             cat \"$all/@github/copilot-linux-x64/index.js\" \"$all/{libc}/index.js\" >\"$TMPDIR/all\"
             cat \"$all/another/index.js\" 2>/dev/null >>\"$TMPDIR/all\"
             echo bad 2>/dev/null >>\"$0\"; true"
        ));
        let packages = by_npm(&stage, folder);
        for package in ["@github/copilot-linux-x64", libc, "another"] {
            write(
                &packages.join(package).join("index.js"),
                &format!("{package}\n"),
            );
        }

        done(&stage.0.run(step()).await);

        let expected = format!("@github/copilot-linux-x64\n{libc}\n");
        assert_eq!(stage.0.note("all"), expected);
        let program = packages.join("@github/copilot/npm-loader.js");
        let program = fs::read_to_string(program).expect("a program");
        assert!(!program.contains("\nbad"));
    }
}

/// The reason is all that the user sees at first, so it has to say what to do.
#[tokio::test]
async fn a_copilot_that_can_not_be_shown_says_what_helps() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("");
    let packages = by_npm(&stage, ".npm-global/lib/node_modules");
    // The login that the user has for themselves is beside them.
    let own = packages.join("@github/own");
    write(&own.join("config.json"), "of the user");
    symlink(&own, stage.0.fake.home.join(".copilot")).expect("link");

    let end = stage.0.run(step()).await;

    let (why, again) = failure(&end);
    assert!(why.contains("can't see all that Copilot needs"), "{why}");
    assert!(why.ends_with("in `tools` in your settings"), "{why}");
    assert!(!again);
}

/// The one beside `@github` alone doesn't have to stop it.
#[tokio::test]
async fn copilot_does_not_see_a_package_with_a_login_of_the_user() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing(
        "cat \"$(dirname \"$0\")/../../detect-libc/config.json\" >\"$TMPDIR/own\" 2>&1; true",
    );
    let packages = by_npm(&stage, "tools/node_modules");
    let libc = packages.join("detect-libc");
    write(&libc.join("config.json"), SECRET);
    symlink(&libc, stage.0.fake.home.join(".copilot")).expect("link");

    done(&stage.0.run(step()).await);

    let own = stage.0.note("own");
    assert!(!own.contains(SECRET) && !own.is_empty(), "{own}");
}

/// Node.js can be in a folder that an agent doesn't see.
#[tokio::test]
async fn a_copilot_without_its_node_says_what_helps() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    let program = stage.0.fake.root.join("bin/copilot");
    for text in ["#!/usr/bin/env no-such-node\n", "#!/bin/sh\nexit 1\n"] {
        script(&program, text);
        let end = stage.0.run(step()).await;
        let (why, again) = failure(&end);
        assert!(why.contains("can't see all that Copilot needs"), "{why}");
        assert!(!again);
    }
}

#[tokio::test]
async fn a_step_of_copilot_that_is_cut_keeps_its_conversation_and_price() {
    if !has_sandbox() {
        return;
    }
    let events = EVENTS.trim_end();
    let writes = format!("cat >>\"$kept/events.jsonl\" <<'EVENTS'\n{events}\nEVENTS");
    // An agent can write that there, as if Copilot had told a sum and ended.
    let forged = says(BUILD);
    let stage = Copilot::playing(&format!("{writes}\n{forged}\nexec sleep 60"));
    let mut job = step();
    job.limits.time = Duration::from_secs(1);

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Time));
    assert_eq!(end.spent.micro_dollars, Some(80_000));
    // The agent could have changed the file that tells it.
    assert!(!end.spent.is_price_complete);
    assert_eq!((stage.steps(), stage.0.running()), (0, 0));
    // The limit for the money counts from the begin of the conversation.
    stage.play("echo \"$*\" >\"$TMPDIR/options\"");
    let mut job = going_on();
    job.limits.dollars = Some(1.0);
    done(&stage.0.run(job).await);
    let options = stage.0.note("options");
    assert!(options.contains("--max-ai-credits=108"), "{options}");
}

/// Copilot has no limit for them, so we stop it.
#[tokio::test]
async fn copilot_is_stopped_after_its_last_turn() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::new();
    stage.play_only(&format!("{KEEPS}\n{}\nexec sleep 60", says(BUILD)));
    let mut job = step();
    job.limits.turns = 2;

    let end = stage.0.run(job).await;

    assert_eq!(end.end, StepEnd::Limit(LimitKind::Turns));
    assert_eq!(end.spent.turns, Some(2));
    assert_eq!(stage.0.running(), 0);
}

/// The user runs it outside of the sandbox, in a terminal that others may see.
#[tokio::test]
async fn the_login_command_of_copilot_only_takes_a_token_with_chosen_rights() {
    if !has_sandbox() {
        return;
    }
    let stage = Copilot::playing("echo \"$COPILOT_GITHUB_TOKEN\" >\"$TMPDIR/token\"");
    let shell = |typed: &'static [u8]| {
        let launch = stage.0.fake.launch(
            &stage.command(),
            Limits::CleanUpOnly {
                in_work_folder: false,
            },
        );
        async move {
            let running = pty::start(launch).expect("should start");
            read_until(&running, "GitHub token: ").await;
            running.write(typed).expect("should write");
            finish(&running).await
        }
    };
    // It makes the folders.
    fs::remove_file(stage.login()).expect("remove");
    assert!(!is_done(&stage.0.run(step()).await));

    for typed in [
        &b"\x03"[..],
        b"\r",
        b"github_pat_\r",
        b"gho_made0up0token0123456789\r",
        b"ghp_made0up0token0123456789\r",
        b"github_pat_0123456789$HOME0123456789\r",
    ] {
        let (said, ended) = shell(typed).await;
        assert!(!matches!(ended, pty::Ended::Code(0)), "{said}");
        assert!(!stage.sign_in().exists());
    }

    let (said, ended) = shell(b"github_pat_another0token0123456789\r").await;
    assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
    assert!(!said.contains("another0token"), "{said}");
    let mode = stage.sign_in().metadata().expect("a token").permissions();
    assert_eq!(mode.mode() & 0o077, 0, "only for the user");

    done(&stage.0.run(step()).await);
    assert_eq!(stage.0.note("token").trim(), OTHER_TOKEN);
    assert!(!stage.sign_in().exists());
}

/// Our sandbox hides what a company forbids, so it wouldn't count.
#[tokio::test]
async fn a_company_with_settings_for_copilot_stops_it_before_anything_runs() {
    let stage = Copilot::new();
    script(&stage.0.fake.root.join("bin/copilot"), RAN);
    let text = json!({"permissions": {}}).to_string();
    let file = stage
        .0
        .of_company(Program::Copilot, "managed-settings.json", &text);

    let end = stage.0.run(step()).await;

    let name = file.display().to_string();
    assert!(end.words.contains(&name), "{}", end.words);
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert_eq!(stage.steps(), 0);
}
