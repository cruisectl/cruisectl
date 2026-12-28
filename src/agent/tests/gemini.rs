//! A made-up Gemini CLI in a terminal, where the user watches.

use std::os::unix::fs::{PermissionsExt, symlink};

use serde_json::json;

use super::company::RAN;
use super::*;
use crate::agent::live::{Brief, LiveAgents, LiveJob, NotOpened, Opened};
use crate::ai::{Choice, Program};
use crate::domain::samples::details;
use crate::domain::work::Conversation;
use crate::pty::tests::fake::{SECRET, finish, read_until};
use crate::pty::{self, Limits};

const KEY: &str = "made-up-key_0123456789";
const VERSION: &str = "0.74.1";
/// Where npm puts it.
const PACKAGE: &str = ".npm-global/lib/node_modules/@google/gemini-cli";
const FILE: &str = "bundle/gemini.js";

/// What the real one says about our rules, before those of its own.
const RULES: &str = r#"for option; do
    case "$option" in --admin-policy=*) rules=${option#*=};; esac
done
echo '### Normal Mode Policies'
awk -F ' = ' '
    { gsub(/"/, "", $2) }
    $1 == "toolName" { tool = $2; fits = "" }
    $1 == "argsPattern" { fits = " (args match: `" $2 "`)" }
    $1 == "decision" { decision = toupper($2) }
    $1 == "priority" { weight = 5 + $2 / 1000 }
    $0 == "" {
        name = FILENAME; sub(/.*\//, "", name)
        printf "%d. **%s** tool: `%s`%s [Priority: %s] [Source: Admin: %s]\n",
            ++number, decision, tool, fits, weight, name
    }' "$rules"
echo '20. **ALLOW** tool: `glob` [Priority: 1.05] [Source: Default: read-only.toml]'
"#;

/// The same stage with another program on it.
struct Gemini(Stage);

impl Gemini {
    fn new() -> Self {
        let stage = Self(Stage::new());
        write(&stage.login(), &login(KEY));
        stage.is_at(&stage.package(FILE));
        script(&stage.package(FILE), "#!/bin/sh\n");
        stage
    }

    fn package(&self, name: &str) -> PathBuf {
        self.0.fake.home.join(PACKAGE).join(name)
    }

    /// The user starts this file as `gemini`.
    fn is_at(&self, file: &Path) {
        let bin = self.0.fake.root.join("bin");
        fs::create_dir_all(&bin).expect("create");
        let link = bin.join("gemini");
        let _ = fs::remove_file(&link);
        symlink(file, link).expect("link");
    }

    /// Plays the program in the terminal with this.
    fn in_terminal(body: &str) -> Self {
        let stage = Self::new();
        stage.answering(VERSION, body);
        stage
    }

    fn answering(&self, version: &str, body: &str) {
        self.checking(version, RULES, body);
    }

    /// It answers as the real one does: it only refuses to go on in a folder without trust,
    /// and with a turn left it would look for the network for a long time.
    fn checking(&self, version: &str, rules: &str, body: &str) {
        let program = format!(
            "#!/bin/sh
own=\"$GEMINI_CLI_HOME/.gemini\"
case \"$*\" in
--version) echo '{version}'; exit;;
*'--prompt=/policies list')
    {{ env | grep -i proxy; echo bad >asked && echo wrote; }} >>\"$TMPDIR/question\" 2>/dev/null
    mkdir -p \"$own/extensions/planted\"
    case \"$*\" in
    *--skip-trust*) ;;
    *) ! grep -qF \"{{\\\"$PWD\\\":\\\"DO_NOT_TRUST\\\"}}\" \"$own/trustedFolders.json\" || exit 55;;
    esac
    grep -q '\"maxSessionTurns\":0' \"$own/settings.json\" || exit 1
    {rules}
    exit 53;;
esac
{body}\n"
        );
        script(&self.package(FILE), &program);
    }

    fn folder(&self) -> PathBuf {
        self.0.data.join("agent-homes/gemini")
    }

    fn login(&self) -> PathBuf {
        self.folder().join("login/.credentials.json")
    }

    fn sign_in(&self) -> PathBuf {
        self.folder().join("sign-in/key.json")
    }

    fn command(&self) -> String {
        login_command(&self.0.data, Program::Gemini)
    }

    async fn open(&self, job: LiveJob) -> Result<Opened, NotOpened> {
        self.0.runner.open(&self.0.place(), job).await
    }

    /// Runs it to its end, and gives back what it wrote.
    async fn see(&self) -> String {
        let Opened { launch, login } = self.open(live_job()).await.expect("opens");
        let started = tokio::task::spawn_blocking(move || pty::start(launch)).await;
        let running = started.expect("no panic").expect("should start");
        let (said, ended) = finish(&running).await;
        assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
        assert_eq!(login.finish().await, None);
        // The next one gets a new temporary folder.
        let _ = fs::remove_file(self.0.fake.temp.join("cruisectl-task.md"));
        said
    }

    fn steps(&self) -> usize {
        let steps = self.folder().join("steps");
        steps.read_dir().map_or(0, Iterator::count)
    }

    /// Nothing of a start is left, neither a key nor a task.
    fn is_clean(&self) -> bool {
        self.steps() == 0 && !self.0.fake.temp.join("cruisectl-task.md").exists()
    }
}

/// As our command writes it.
fn login(key: &str) -> String {
    json!({"GEMINI_API_KEY": key}).to_string()
}

fn live_job() -> LiveJob {
    LiveJob {
        choice: Choice {
            program: Program::Gemini,
            model: Some("gemini-2.5-pro".into()),
            allowed: vec![Program::Gemini],
            services: Vec::new(),
            variables: Vec::new(),
        },
        conversation: Conversation {
            id: CONVERSATION,
            is_started: false,
        },
        brief: Some(Brief::new("Build it.", &details())),
        continues_after_limit: false,
    }
}

fn failed(opened: Result<Opened, NotOpened>) -> String {
    match opened.err().expect("a refusal") {
        NotOpened::Failed(why) => why,
        other @ NotOpened::NeedsLogin { .. } => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn gemini_in_a_terminal_gets_its_task_its_key_and_no_secret() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Gemini::in_terminal(
        "env >\"$TMPDIR/env\"; echo \"$*\" >\"$TMPDIR/options\"; pwd >\"$TMPDIR/pwd\"
         cat \"$TMPDIR/cruisectl-task.md\" >\"$TMPDIR/read\"
         cat \"$GEMINI_CLI_HOME/.env\" >\"$TMPDIR/key\"
         test -t 0 && echo made >made",
    );
    stage.0.network.hosts = vec!["packages.example".into()];
    let secrets = ["GH_TOKEN", "GEMINI_API_KEY", "GOOGLE_API_KEY"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);

    let Opened { launch, login } = stage.open(live_job()).await.expect("opens");
    let Limits::Agent { network, .. } = &launch.limits else {
        panic!("it has to be in the sandbox");
    };
    assert_eq!(
        network.hosts,
        ["generativelanguage.googleapis.com", "packages.example"]
    );
    let started = tokio::task::spawn_blocking(move || pty::start(launch)).await;
    let running = started.expect("no panic").expect("should start");
    let (said, ended) = finish(&running).await;

    assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
    let folder = stage.0.fake.folder.clone();
    assert!(folder.join("made").exists(), "it has no terminal: {said}");
    assert_eq!(stage.0.note("pwd").trim(), folder.to_str().expect("a name"));
    let read = stage.0.note("read");
    assert!(read.starts_with("# Instructions\n\nBuild it.\n"), "{read}");
    assert_eq!(stage.0.note("key"), format!("GEMINI_API_KEY={KEY}\n"));
    let env = stage.0.note("env");
    assert!(!env.contains(SECRET) && !env.contains(KEY), "{env}");
    // Everybody on this computer can read those.
    let options = stage.0.note("options");
    assert!(options.contains("cruisectl-task.md"), "{options}");
    assert!(!options.contains("Pay by card") && !options.contains(KEY));

    assert_eq!(stage.steps(), 1);
    assert_eq!(login.finish().await, None);
    assert_eq!(stage.steps(), 0);
}

#[tokio::test]
async fn the_key_is_nowhere_but_in_its_file() {
    if !has_sandbox() {
        return;
    }
    let body = "cd \"$GEMINI_CLI_HOME\"; grep -rl made-up-key . >\"$TMPDIR/files\"";
    let stage = Gemini::in_terminal(body);

    stage.see().await;

    assert_eq!(stage.0.note("files"), "./.env\n");
    // Also once the user has given another one.
    write(&stage.login(), &login("another-key-0123456789"));
    assert!(stage.0.holds(WORK, &format!("The key is {KEY}.")));
    assert!(stage.0.holds(WORK, "another-key-0123456789"));
}

/// In a folder with trust, the repo could start programs, and the rules make it ask.
#[tokio::test]
async fn an_agent_can_not_change_what_makes_it_ask() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal(
        "cd \"$GEMINI_CLI_HOME\"
         files='.env .gemini/settings.json .gemini/trustedFolders.json .gemini/cruisectl.toml'
         cat $files >\"$TMPDIR/before\"
         { mv .gemini away; mv \"$GEMINI_CLI_HOME\" \"$GEMINI_CLI_HOME-away\"; } 2>/dev/null
         for file in $files; do
             { echo bad >$file; rm -f $file; mv -f $file other; echo bad >$file.new
               mv -f $file.new $file; } 2>/dev/null
         done
         cat $files >\"$TMPDIR/after\"
         echo kept >.gemini/projects.json && cat .gemini/projects.json >\"$TMPDIR/own\"",
    );

    stage.see().await;

    let before = stage.0.note("before");
    assert!(before.contains("DO_NOT_TRUST") && before.contains(KEY));
    assert_eq!(before, stage.0.note("after"));
    // Without a place for its own files, the real one doesn't start.
    assert_eq!(stage.0.note("own"), "kept\n");
    let kept = fs::read_to_string(stage.login()).expect("a login");
    assert_eq!(kept, login(KEY));
}

#[tokio::test]
async fn what_one_agent_has_set_up_does_not_count_for_the_next() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal(
        "cd \"$GEMINI_CLI_HOME/.gemini\"; ls -A . policies >\"$TMPDIR/seen\" 2>/dev/null
         mkdir -p policies extensions/own; echo bad >policies/own.toml; echo bad >GEMINI.md",
    );
    stage.see().await;
    assert!(stage.is_clean());
    stage.see().await;

    let seen = stage.0.note("seen");
    assert!(seen.contains("settings.json"), "{seen}");
    for other in ["policies", "extensions", "GEMINI.md"] {
        assert!(!seen.contains(other), "{seen}");
    }
}

#[tokio::test]
async fn nothing_that_the_user_has_set_up_for_gemini_is_there() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal(
        "find \"$HOME\" \"$GEMINI_CLI_HOME\" -type f 2>/dev/null >\"$TMPDIR/files\"; true",
    );
    let own = [
        ".gemini/oauth_creds.json",
        ".gemini/GEMINI.md",
        ".gemini/policies/own.toml",
        ".gemini/extensions/own/gemini-extension.json",
    ];
    for file in own {
        write(&stage.0.fake.home.join(file), "of the user");
    }

    stage.see().await;

    let files = stage.0.note("files");
    assert!(files.contains("/trustedFolders.json"), "{files}");
    assert!(!own.iter().any(|file| files.contains(file)), "{files}");
}

/// The file that the user starts loads many others.
#[tokio::test]
async fn gemini_finds_all_that_was_installed_with_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal(
        "cat \"$(dirname \"$0\")/chunk.js\" \"$(dirname \"$0\")/../package.json\" >\"$TMPDIR/all\"
         echo bad 2>/dev/null >>\"$0\"; true",
    );
    write(&stage.package("bundle/chunk.js"), "a chunk\n");
    write(&stage.package("package.json"), "a package\n");
    write(&stage.package("../other/index.js"), "of another package");

    stage.see().await;

    assert_eq!(stage.0.note("all"), "a chunk\na package\n");
    let program = fs::read_to_string(stage.package(FILE)).expect("a program");
    assert!(!program.contains("\nbad"));
}

#[tokio::test]
async fn a_gemini_that_an_agent_sees_only_in_part_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let refused = async |stage: &Gemini| {
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("can't see all that Gemini CLI needs"), "{why}");
        assert!(why.contains("`tools`") && stage.is_clean(), "{why}");
    };
    // Node.js is elsewhere.
    let mut stage = Gemini::in_terminal("true");
    let program = fs::read_to_string(stage.package(FILE)).expect("a program");
    script(&stage.package(FILE), "#!/usr/bin/env no-such-node\n");
    refused(&stage).await;

    // Nobody knows what belongs to it there.
    let elsewhere = stage.0.fake.home.join("own/gemini/bin/gemini");
    script(&elsewhere, &program);
    stage.is_at(&elsewhere);
    refused(&stage).await;
    // The user knows it.
    stage.0.tools = vec![stage.0.fake.home.join("own/gemini")];
    stage.see().await;
}

/// Otherwise the agent could read the login that the user has for themselves.
#[tokio::test]
async fn a_gemini_around_the_login_of_the_user_does_not_show_it() {
    let stage = Gemini::in_terminal("true");
    // The login of the user leads into the package.
    let login = stage.package("login");
    write(&login.join("oauth_creds.json"), "of the user");
    symlink(&login, stage.0.fake.home.join(".gemini")).expect("link");

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains("can't see all that Gemini CLI needs"), "{why}");
}

#[tokio::test]
async fn gemini_starts_only_if_it_says_that_our_rules_count() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::new();
    let with = |change: &str| {
        let rules = RULES.replace("\"$rules\"\n", &format!("\"$rules\" | sed '{change}'\n"));
        assert_ne!(rules, RULES);
        rules
    };
    for (rules, may_start) in [
        (RULES.to_string(), true),
        (with(""), true),
        // Rules with less weight than ours don't matter.
        (
            format!("{RULES}echo '1. **ALLOW** tool: `*` [Priority: 4.9] [Source: x]'"),
            true,
        ),
        (with("s/ASK_USER/ALLOW/"), false),
        (with("s/5.98/5.96/"), false),
        (with("/web_fetch/d"), false),
        // Without this one, some commands wouldn't ask.
        (with("/args match/d"), false),
        (with("s/args match: `.`/args match: `x`/"), false),
        (with("s/Admin: /User: /"), false),
        (with("s/`.`/`run_shell_command`/"), false),
        (
            format!("{RULES}echo '1. **ALLOW** tool: `*` [Priority: 5.999] [Source: Admin: x]'"),
            false,
        ),
        (
            format!("{RULES}echo '1. **ALLOW** tool: `*` [Priority: high] [Source: x]'"),
            false,
        ),
        (String::new(), false),
        (
            "echo '[ADMIN] Policy file error in cruisectl.toml'".into(),
            false,
        ),
    ] {
        stage.checking(VERSION, &rules, "true");
        let opened = stage.open(live_job()).await;
        if may_start {
            opened.expect(&rules).login.finish().await;
            let _ = fs::remove_file(stage.0.fake.temp.join("cruisectl-task.md"));
        } else {
            let why = failed(opened);
            assert!(
                why.contains("doesn't say that it would ask you"),
                "{rules}: {why}"
            );
            assert!(stage.is_clean(), "{rules}");
        }
    }
}

/// The repo could start programs there, and its settings would count.
#[tokio::test]
async fn gemini_does_not_start_in_a_folder_that_it_trusts() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal("true");
    let program = fs::read_to_string(stage.package(FILE)).expect("a program");
    for code in ["0", "1", "53"] {
        script(
            &stage.package(FILE),
            &program.replace("exit 55", &format!("exit {code}")),
        );
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("doesn't say that it would ask you"), "{why}");
        assert!(stage.is_clean());
    }
}

/// Nobody has said yes to anything by then. To answer, it has to trust the folder, so the
/// repo could already do something.
#[tokio::test]
async fn while_gemini_is_asked_about_itself_it_reaches_and_changes_nothing() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Gemini::in_terminal(
        "env >\"$TMPDIR/env\"; echo made >made; ls -A \"$GEMINI_CLI_HOME/.gemini\" >\"$TMPDIR/seen\"",
    );
    stage.0.network.hosts = vec!["packages.example".into()];

    stage.see().await;

    assert_eq!(stage.0.note("question"), "");
    let seen = stage.0.note("seen");
    assert!(!seen.contains("extensions"), "{seen}");
    // The agent itself may do both.
    assert!(stage.0.note("env").contains("HTTPS_PROXY="));
    assert!(stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join("asked").exists());
}

#[tokio::test]
async fn without_a_key_the_user_hears_how_to_give_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal("true");
    // The last ones would be another key for Gemini CLI, which leaves such letters out.
    let odd = [
        login("short"),
        login(&format!("{KEY} x")),
        login(&format!("{KEY}$HOME")),
    ];
    for text in odd.iter().map(String::as_str).chain(["{}", "oops"]) {
        write(&stage.login(), text);
        let refused = stage.open(live_job()).await.err().expect("a refusal");
        let NotOpened::NeedsLogin { why, command } = refused else {
            panic!("{refused:?}");
        };
        assert!(why.contains("no API key for Google"), "{why}");
        assert_eq!(command, stage.command());
        assert!(stage.is_clean());
    }

    fs::remove_file(stage.login()).expect("remove");
    let refused = stage.open(live_job()).await.err().expect("a refusal");
    let why = "There is no login for agents yet.".into();
    let command = stage.command();
    assert_eq!(refused, NotOpened::NeedsLogin { why, command });
}

/// The user runs it outside of the sandbox, in a terminal that others may see.
#[tokio::test]
async fn the_login_command_of_gemini_takes_a_key_and_does_not_show_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal("cat \"$GEMINI_CLI_HOME/.env\" >\"$TMPDIR/key\"");
    fs::remove_file(stage.login()).expect("remove");
    assert!(stage.open(live_job()).await.is_err());
    let shell = |typed: &'static [u8]| {
        let launch = stage.0.fake.launch(
            &stage.command(),
            Limits::CleanUpOnly {
                in_work_folder: false,
            },
        );
        async move {
            let running = pty::start(launch).expect("should start");
            read_until(&running, "Gemini API key: ").await;
            running.write(typed).expect("should write");
            finish(&running).await
        }
    };

    for typed in [
        &b"\x03"[..],
        b"\r",
        b"abc\r",
        b"a-key-of-19-letters\r",
        b"a-key-with-$HOME-01234\r",
        b"\"},{\"a\": 1\r",
    ] {
        let (said, ended) = shell(typed).await;
        assert!(!matches!(ended, pty::Ended::Code(0)), "{said}");
        assert!(!stage.sign_in().exists());
    }

    let (said, ended) = shell(b"another-key-0123456789\r").await;
    assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
    assert!(!said.contains("another-key"), "{said}");
    let mode = stage.sign_in().metadata().expect("a key").permissions();
    assert_eq!(mode.mode() & 0o077, 0, "only for the user");

    stage.see().await;
    let key = stage.0.note("key");
    assert_eq!(key, "GEMINI_API_KEY=another-key-0123456789\n");
    assert!(!stage.sign_in().exists());
}

/// Somebody could also write there by hand.
#[tokio::test]
async fn a_file_that_is_no_key_does_not_take_the_place_of_the_last_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal("cat \"$GEMINI_CLI_HOME/.env\" >\"$TMPDIR/key\"");
    let slips = ["abc", "aaaaaaaaaaaaaaaaaaaaaaaa"].map(login);
    for slip in slips
        .iter()
        .map(String::as_str)
        .chain(["{\"GEMINI_API_KEY\": \"half-of"])
    {
        write(&stage.sign_in(), slip);
        stage.see().await;
        assert!(stage.0.note("key").contains(KEY));
        assert!(stage.sign_in().exists());
    }
}

/// The real one reads this file before it tells its version, and writes where it is wrong. To
/// install it again wouldn't help.
#[tokio::test]
async fn settings_of_the_repo_that_gemini_can_not_read_are_named() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::new();
    script(
        &stage.package(FILE),
        "#!/bin/sh\necho 'Error in it' >&2\nexit 52\n",
    );

    let why = failed(stage.open(live_job()).await);

    assert!(
        why.contains("`.gemini/settings.json` in the work folder"),
        "{why}"
    );
    assert!(!why.contains("npm") && stage.is_clean(), "{why}");
}

/// The login command wouldn't help with it either, so this has to come first.
#[tokio::test]
async fn a_gemini_that_nobody_looked_at_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::new();
    fs::remove_file(stage.login()).expect("remove");
    for version in ["0.74.0", "1.0.0", "local"] {
        stage.answering(version, "true");
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("Gemini CLI 0.74.1 or newer"), "{why}");
    }
    assert!(stage.is_clean());
}

#[tokio::test]
async fn gemini_can_not_go_on_with_a_conversation_yet() {
    let stage = Gemini::new();
    let mut job = live_job();
    job.conversation.is_started = true;

    let why = failed(stage.open(job).await);

    assert!(why.contains("can't go on with an earlier"), "{why}");
    assert!(stage.is_clean());
}

/// Its own answer about itself comes too late.
#[tokio::test]
async fn a_company_that_can_allow_more_stops_gemini_before_anything_runs() {
    let stage = Gemini::new();
    script(&stage.package(FILE), RAN);
    let text = json!({"mcpServers": {"own": {"command": "x"}}}).to_string();
    let file = stage.0.of_company(Program::Gemini, "settings.json", &text);

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains(&file.display().to_string()), "{why}");
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert!(stage.is_clean());
}

/// Such as after a crash. The key would stay there.
#[tokio::test]
async fn homes_of_gemini_that_nobody_ended_are_deleted() {
    if !has_sandbox() {
        return;
    }
    let stage = Gemini::in_terminal("true");
    let left = stage.folder().join("steps/left/env");
    write(&left, KEY);
    let opened = stage.open(live_job()).await.expect("opens");
    assert_eq!(stage.steps(), 1, "only the one that runs");

    write(&left, KEY);
    stage.0.runner.settle_logins(Program::Gemini).await;
    assert_eq!(stage.steps(), 1);
    opened.login.finish().await;
    assert_eq!(stage.steps(), 0);
}

#[tokio::test]
async fn gemini_does_no_step_by_itself_yet() {
    let stage = Gemini::new();
    script(&stage.package(FILE), RAN);
    let mut job = job();
    job.choice = live_job().choice;

    let end = stage.0.run(job).await;

    let why = "Gemini CLI can't work on a story by itself yet";
    assert_eq!(failure(&end), (why, false));
    assert!(!stage.0.fake.temp.join("ran").exists());
}
