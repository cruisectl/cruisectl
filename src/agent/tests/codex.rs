//! A made-up Codex, first in a terminal, where the user watches.

mod steps;

use serde_json::{Value, json};

use std::os::unix::fs::symlink;

use toml::Table;

use super::company::RAN;
use super::*;
use crate::agent::live::{Brief, LiveAgents, LiveJob, NotOpened, Opened};
use crate::ai::{Choice, Program};
use crate::domain::pr_text::KnownLogins;
use crate::domain::samples::details;
use crate::domain::work::Conversation;
use crate::pty::tests::fake::{SECRET, finish, read_until};
use crate::pty::{self, Limits};

const KEY: &str = "made-up-key-0123456789";
const HELPER: &str = "bin/codex-code-mode-host";
/// All that it has switched on, before it looks at its settings.
const PARTS: &str = "apps goals guardian_approval hooks memories multi_agent plugins shell_tool \
    statsig_gates";

/// Where the installer of `OpenAI` puts it, beside the login of the user.
const RELEASE: &str = ".codex/packages/standalone/0.180.0";
const OF_NPM: &str = ".npm-global/lib/node_modules/@openai";

/// The same stage with another program on it.
struct Codex(Stage);

impl Codex {
    fn new() -> Self {
        let stage = Self(Stage::new());
        write(&stage.login(), &login(KEY));
        write(&stage.release("codex-package.json"), "{}");
        script(&stage.release(HELPER), "#!/bin/sh\necho helped\n");
        script(&stage.release("bin/codex"), "#!/bin/sh\n");
        stage.is_at(&stage.release("bin/codex"));
        stage
    }

    fn release(&self, name: &str) -> PathBuf {
        self.0.fake.home.join(RELEASE).join(name)
    }

    /// The user starts this file as `codex`.
    fn is_at(&self, file: &Path) {
        let bin = self.0.fake.root.join("bin");
        fs::create_dir_all(&bin).expect("create");
        let link = bin.join("codex");
        let _ = fs::remove_file(&link);
        symlink(file, link).expect("link");
    }

    /// Plays the program in the terminal with this.
    fn in_terminal(body: &str) -> Self {
        let stage = Self::new();
        stage.answering("codex-cli 0.180.0", body);
        stage
    }

    /// It looks at its settings as the real one does: only a folder without trust makes it
    /// ask. Without a network, the real one ends the check with an error.
    fn answering(&self, version: &str, body: &str) {
        self.checking(
            version,
            "policy=OnRequest; parts=
             settings=\"$CODEX_HOME/config.toml\"
             grep -A1 -F \"[projects.\\\"$PWD\\\"]\" \"$settings\" |
                 grep -q 'trust_level = \"untrusted\"' && policy=UnlessTrusted
             ! grep -qx 'approval_policy = \"never\"' \"$settings\" || policy=Never
             for part in PARTS; do
                 grep -q \"^$part = false\" \"$settings\" || parts=\"$parts$part, \"
             done
             cat <<END
{\"overallStatus\": \"fail\", \"checks\": {
 \"sandbox.helpers\": {\"status\": \"ok\", \"details\": {\"approval policy\": \"$policy\"}},
 \"config.load\": {\"status\": \"ok\", \"details\": {
  \"mcp servers\": \"0\", \"enabled feature flags\": \"${parts%, }\"}}
}}
END
             exit 1",
            body,
        );
    }

    /// From now on, it says this about itself.
    fn saying(&self, answer: &str) {
        let check = format!("cat <<'END'\n{answer}\nEND\nexit 1");
        self.checking("codex-cli 0.180.0", &check, "true");
    }

    fn checking(&self, version: &str, check: &str, body: &str) {
        let check = check.replace("PARTS", PARTS);
        let program = format!(
            "#!/bin/sh
             case \"$*\" in
             --version) echo '{version}'; exit;;
             'doctor --json')
                 {{ env | grep -i proxy; echo bad >asked && echo wrote; }} \
                     >\"$TMPDIR/question\" 2>/dev/null
                 {check};;
             esac
             {body}\n"
        );
        script(&self.0.fake.root.join("bin/codex"), &program);
    }

    fn folder(&self) -> PathBuf {
        self.0.data.join("agent-homes/codex")
    }

    fn login(&self) -> PathBuf {
        self.folder().join("login/.credentials.json")
    }

    fn sign_in(&self) -> PathBuf {
        self.folder().join("sign-in/auth.json")
    }

    fn command(&self) -> String {
        login_command(&self.0.data, Program::Codex)
    }

    async fn open(&self, job: LiveJob) -> Result<Opened, NotOpened> {
        self.0.runner.open(&self.0.place(), job).await
    }

    /// Runs it to its end, and gives back what it wrote.
    async fn see(&self, job: LiveJob) -> String {
        let Opened { launch, login } = self.open(job).await.expect("opens");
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

/// As Codex writes it.
fn login(key: &str) -> String {
    json!({"auth_mode": "apikey", "OPENAI_API_KEY": key}).to_string()
}

fn live_job() -> LiveJob {
    LiveJob {
        choice: Choice {
            program: Program::Codex,
            model: Some("gpt-6-sol".into()),
            allowed: vec![Program::Codex],
            services: Vec::new(),
            variables: Vec::new(),
        },
        conversation: Conversation {
            id: CONVERSATION,
            is_started: false,
        },
        brief: Some(Brief::new("Build it.", &details(), &KnownLogins::none())),
        continues_after_limit: false,
    }
}

fn failed(opened: Result<Opened, NotOpened>) -> String {
    match opened.err().expect("a refusal") {
        NotOpened::Failed(why) => why,
        other @ NotOpened::NeedsLogin { .. } => panic!("{other:?}"),
    }
}

/// What the real one says if it asks, as far as it matters here.
fn good() -> Value {
    json!({"checks": {
        "sandbox.helpers": {"details": {"approval policy": "UnlessTrusted"}},
        "config.load": {"details": {
            "mcp servers": "0",
            "enabled feature flags": "daemon_updates, multi_agent, shell_tool",
        }},
    }})
}

#[tokio::test]
async fn codex_in_a_terminal_gets_its_task_its_key_and_no_secret() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Codex::in_terminal(
        "env >\"$TMPDIR/env\"; echo \"$*\" >\"$TMPDIR/options\"; pwd >\"$TMPDIR/pwd\"
         cat \"$TMPDIR/cruisectl-task.md\" >\"$TMPDIR/read\"
         cat \"$CODEX_HOME/auth.json\" >\"$TMPDIR/key\"
         test -t 0 && echo made >made",
    );
    stage.0.network.hosts = vec!["packages.example".into()];
    let secrets = ["GH_TOKEN", "OPENAI_API_KEY", "CODEX_API_KEY"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);

    let Opened { launch, login } = stage.open(live_job()).await.expect("opens");
    let Limits::Agent { network, .. } = &launch.limits else {
        panic!("it has to be in the sandbox");
    };
    assert_eq!(network.hosts, ["api.openai.com", "packages.example"]);
    let started = tokio::task::spawn_blocking(move || pty::start(launch)).await;
    let running = started.expect("no panic").expect("should start");
    let (said, ended) = finish(&running).await;

    assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
    let folder = stage.0.fake.folder.clone();
    assert!(folder.join("made").exists(), "it has no terminal: {said}");
    assert_eq!(stage.0.note("pwd").trim(), folder.to_str().expect("a name"));
    let read = stage.0.note("read");
    assert!(read.starts_with("# Instructions\n\nBuild it.\n"), "{read}");
    let key: Value = serde_json::from_str(&stage.0.note("key")).expect("JSON");
    assert_eq!(key, json!({"auth_mode": "apikey", "OPENAI_API_KEY": KEY}));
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

/// In a terminal it has no option for that.
#[tokio::test]
async fn how_hard_codex_thinks_in_a_terminal_is_in_its_settings() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal("cat \"$CODEX_HOME/config.toml\" >\"$TMPDIR/settings\"");
    for (model, level) in [("gpt-6-sol#high", Some("high")), ("gpt-6-sol", None)] {
        let mut job = live_job();
        job.choice.model = Some(model.into());

        stage.see(job).await;

        let settings: toml::Table = stage.0.note("settings").parse().expect("settings");
        let found = settings.get("model_reasoning_effort");
        assert_eq!(found.and_then(toml::Value::as_str), level);
    }
}

#[tokio::test]
async fn the_key_is_nowhere_but_in_its_file() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal("cd \"$CODEX_HOME\"; grep -rl made-up-key . >\"$TMPDIR/files\"");
    // Such as from an account that was used before.
    let mut more: Value = serde_json::from_str(&login(KEY)).expect("JSON");
    more["tokens"] = json!({"refresh_token": "made-up-key-of-an-account"});
    write(&stage.login(), &more.to_string());

    stage.see(live_job()).await;

    assert_eq!(stage.0.note("files"), "./auth.json\n");
    // Also once the user has given another one.
    write(&stage.login(), &login("another-key-0123456789"));
    assert!(stage.0.holds(WORK, &format!("The key is {KEY}.")));
}

/// Its settings are what makes it ask.
#[tokio::test]
async fn a_step_can_not_change_the_login() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal(
        "cd \"$CODEX_HOME\"; cp config.toml \"$TMPDIR/before\"
         for file in auth.json config.toml; do
             echo bad >$file; rm -f $file; mv -f $file other; echo bad >$file.new; mv -f $file.new $file
         done
         cat auth.json >\"$TMPDIR/left\"; cat config.toml >\"$TMPDIR/after\"",
    );
    stage.see(live_job()).await;

    assert!(stage.0.note("left").contains(KEY));
    let (before, after) = (stage.0.note("before"), stage.0.note("after"));
    assert!(before.contains("untrusted") && before == after, "{after}");
    let kept = fs::read_to_string(stage.login()).expect("a login");
    assert_eq!(kept, login(KEY));
}

/// Such as an answer "don't ask again", which Codex keeps in its home, or what an agent has
/// put there.
#[tokio::test]
async fn what_one_agent_was_allowed_does_not_count_for_the_next() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal(
        "cd \"$CODEX_HOME\"; ls -A . rules skills 2>/dev/null >\"$TMPDIR/seen\"
         mkdir -p rules skills/own; echo allow >rules/default.rules; echo bad >AGENTS.md
         echo bad >skills/own/SKILL.md",
    );
    stage.see(live_job()).await;
    assert!(stage.is_clean());
    stage.see(live_job()).await;

    let seen = stage.0.note("seen");
    assert!(seen.contains("config.toml"), "{seen}");
    for other in ["rules", "AGENTS.md", "own"] {
        assert!(!seen.contains(other), "{seen}");
    }
}

#[tokio::test]
async fn nothing_that_the_user_has_set_up_for_codex_is_there() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal(
        "find \"$HOME\" \"$CODEX_HOME\" -type f 2>/dev/null >\"$TMPDIR/files\"; true",
    );
    let own = [
        ".codex/config.toml",
        ".codex/auth.json",
        ".codex/rules/own.rules",
        ".agents/skills/own/SKILL.md",
    ];
    for file in own {
        write(&stage.0.fake.home.join(file), "of the user");
    }

    stage.see(live_job()).await;

    let files = stage.0.note("files");
    assert!(files.contains("/auth.json"), "{files}");
    assert!(!own.iter().any(|file| files.contains(file)), "{files}");
}

/// With most models, it runs each command through a second program beside it.
#[tokio::test]
async fn codex_finds_all_that_was_installed_with_it() {
    if !has_sandbox() {
        return;
    }
    let body = "\"$(dirname \"$0\")/codex-code-mode-host\" >\"$TMPDIR/helper\"; \
        echo bad 2>/dev/null >>\"$0\"; true";
    let stage = Codex::in_terminal(body);
    stage.see(live_job()).await;
    assert_eq!(stage.0.note("helper"), "helped\n");
    let program = fs::read_to_string(stage.release("bin/codex")).expect("a program");
    assert!(!program.contains("\nbad"));

    // npm has a script that starts the release in another package.
    let packages = stage.0.fake.home.join(OF_NPM);
    fs::create_dir_all(packages.join("codex/bin")).expect("create");
    let script = packages.join("codex/bin/codex.js");
    fs::rename(stage.release("bin/codex"), &script).expect("move");
    fs::rename(stage.release(HELPER), packages.join("codex-linux")).expect("move");
    stage.is_at(&script);
    let body = "\"$(dirname \"$0\")/../../codex-linux\" >\"$TMPDIR/npm\"";
    stage.answering("codex-cli 0.180.0", body);
    stage.see(live_job()).await;
    assert_eq!(stage.0.note("npm"), "helped\n");
}

#[tokio::test]
async fn a_codex_that_an_agent_sees_only_in_part_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let refused = async |stage: &Codex| {
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("can't see all that Codex needs"), "{why}");
        assert!(why.contains("`tools`") && stage.is_clean(), "{why}");
    };
    let mut stage = Codex::in_terminal("true");
    let mark = stage.release("codex-package.json");
    fs::remove_file(&mark).expect("remove");
    refused(&stage).await;
    // The user knows better where all of it is.
    stage.0.tools = vec![stage.0.fake.home.join(RELEASE)];
    stage.see(live_job()).await;
    stage.0.tools.clear();
    write(&mark, "{}");
    fs::remove_file(stage.release(HELPER)).expect("remove");
    refused(&stage).await;

    let file = stage.0.fake.home.join(OF_NPM).join("codex/bin/codex.js");
    for text in ["#!/usr/bin/env no-such-node\n", "#!/bin/sh\nexit 1\n"] {
        script(&file, text);
        stage.is_at(&file);
        refused(&stage).await;
    }
}

/// Otherwise the agent could read the key that the user has for themselves.
#[tokio::test]
async fn a_codex_right_beside_the_login_of_the_user_does_not_show_it() {
    let stage = Codex::new();
    let folder = stage.0.fake.home.join(".codex");
    for name in ["codex-package.json", "bin/codex", HELPER, "auth.json"] {
        script(&folder.join(name), "#!/bin/sh\n");
    }
    stage.is_at(&folder.join("bin/codex"));
    stage.answering("codex-cli 0.180.0", "true");

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains("can't see all that Codex needs"), "{why}");
}

/// Our settings say so only for the work folder, and the user can go to another one.
#[tokio::test]
async fn codex_asks_in_every_folder_and_keeps_to_what_a_company_demands() {
    if !has_sandbox() {
        return;
    }
    let read = |stage: &Codex, name: &str| -> Table {
        let text = stage.0.note(name);
        text.parse().expect(&text)
    };
    let stage = Codex::new();
    let company = stage.0.runner.company_folder(Program::Codex);
    let body = format!(
        "cd '{}'; cat requirements.toml >\"$TMPDIR/demands\"; cat config.toml >\"$TMPDIR/set\"
         echo bad 2>/dev/null >requirements.toml; rm -f requirements.toml 2>/dev/null
         cat requirements.toml >\"$TMPDIR/after\"",
        company.display()
    );
    stage.answering("codex-cli 0.180.0", &body);
    stage.see(live_job()).await;
    let ours = read(&stage, "demands");
    let asks: Table = "allowed_approval_policies = [\"untrusted\"]"
        .parse()
        .expect("TOML");
    assert_eq!(ours, asks);
    assert_eq!(read(&stage, "after"), ours);

    let rules =
        "[rules]\nprefix_rules = [{pattern = [{token = \"rm\"}], decision = \"forbidden\"}]\n";
    let policies = "allowed_approval_policies = [\"untrusted\", \"never\"]\n";
    let company = |file: &str, text: &str| stage.0.of_company(Program::Codex, file, text);
    let demands = company("requirements.toml", &format!("{policies}{rules}"));
    company("config.toml", "web_search = \"disabled\"\n");
    stage.see(live_job()).await;

    let mut expected: Table = rules.parse().expect("TOML");
    expected.extend(asks);
    assert_eq!(read(&stage, "demands"), expected);
    assert!(stage.0.note("set").contains("web_search"));
    let kept = fs::read_to_string(demands).expect("the file of the company");
    assert!(kept.contains("\"never\""));
}

#[tokio::test]
async fn codex_starts_only_if_it_would_ask() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::new();
    stage.saying(&good().to_string());
    let opened = stage.open(live_job()).await.expect("opens");
    opened.login.finish().await;
    let _ = fs::remove_file(stage.0.fake.temp.join("cruisectl-task.md"));

    let policy = "/checks/sandbox.helpers/details/approval policy";
    let servers = "/checks/config.load/details/mcp servers";
    let parts = "/checks/config.load/details/enabled feature flags";
    for (place, value) in [
        (policy, json!("OnRequest")),
        (policy, json!("Never")),
        (policy, json!("unlesstrusted")),
        (policy, Value::Null),
        (servers, json!("1")),
        (servers, Value::Null),
        (parts, json!("hooks, multi_agent, shell_tool")),
        (parts, json!("shell_tool, guardian_approval")),
        (parts, json!("multi_agent")),
        (parts, json!("shell_tool\nhooks")),
        (parts, json!("")),
        (parts, Value::Null),
    ] {
        let mut answer = good();
        *answer.pointer_mut(place).expect("a value") = value.clone();
        stage.saying(&answer.to_string());
        let why = failed(stage.open(live_job()).await);
        assert!(
            why.contains("doesn't say that it would ask you"),
            "{value}: {why}"
        );
        assert!(stage.is_clean(), "{value}");
    }
}

#[tokio::test]
async fn a_check_that_fails_or_stays_silent_stops_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::new();
    let half = good().to_string();
    for answer in ["", "oops", "[]", "{}", &half[..half.len() - 1]] {
        stage.saying(answer);
        let why = failed(stage.open(live_job()).await);
        let is_unread = why.contains("didn't answer a question");
        assert!(
            is_unread || why.contains("doesn't say that it would ask you"),
            "{answer}: {why}"
        );
        assert!(stage.is_clean(), "{answer}");
    }
}

/// Nobody has said yes to anything by then.
#[tokio::test]
async fn while_codex_is_asked_about_itself_it_reaches_and_changes_nothing() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Codex::in_terminal("env >\"$TMPDIR/env\"; echo made >made");
    stage.0.network.hosts = vec!["packages.example".into()];
    stage.see(live_job()).await;

    assert_eq!(stage.0.note("question"), "");
    // The agent itself may do both.
    assert!(stage.0.note("env").contains("HTTPS_PROXY="));
    assert!(stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join("asked").exists());
}

#[tokio::test]
async fn an_account_login_is_refused_with_the_way_to_a_key() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal("true");
    let account = json!({
        "auth_mode": "chatgpt", "OPENAI_API_KEY": null,
        "tokens": {"access_token": "a", "refresh_token": "r"},
    });
    let mut both = account.clone();
    both["OPENAI_API_KEY"] = KEY.into();
    for login in [account.to_string(), both.to_string(), login("short")] {
        write(&stage.login(), &login);
        let refused = stage.open(live_job()).await.err().expect("a refusal");
        let NotOpened::NeedsLogin { why, command } = refused else {
            panic!("{refused:?}");
        };
        assert!(why.contains("no API key for openai"), "{why}");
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
async fn the_login_command_of_codex_takes_a_key_and_does_not_show_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal("true");
    fs::remove_file(stage.login()).expect("remove");
    assert!(stage.open(live_job()).await.is_err());
    // The real one takes a key only from another program.
    script(
        &stage.0.fake.root.join("bin/codex"),
        "#!/bin/sh
         [ \"$*\" = 'login --with-api-key' ] && [ \"$CODEX_HOME\" = \"$PWD\" ] || exit 1
         [ ! -t 0 ] && read -r key || [ -n \"$key\" ] || exit 1
         printf '{\"auth_mode\": \"apikey\", \"OPENAI_API_KEY\": \"%s\"}' \"$key\" >auth.json
         echo saved",
    );
    let shell = |typed: &'static [u8]| {
        let mut launch = stage.0.fake.launch(
            &stage.command(),
            Limits::CleanUpOnly {
                in_work_folder: false,
            },
        );
        let path = stage.0.runner.env[1].1.clone();
        launch.env.retain(|(name, _)| name != "PATH");
        launch.env.push(("PATH".into(), path));
        async move {
            let running = pty::start(launch).expect("should start");
            read_until(&running, "OpenAI API key: ").await;
            running.write(typed).expect("should write");
            finish(&running).await
        }
    };

    let (said, ended) = shell(b"\x03").await;
    assert!(!matches!(ended, pty::Ended::Code(0)), "{said}");
    assert!(!stage.sign_in().exists());

    let (said, ended) = shell(b"another-key-0123456789\r").await;
    assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
    assert!(
        said.contains("saved") && !said.contains("another-key"),
        "{said}"
    );

    stage.answering(
        "codex-cli 0.180.0",
        "cat \"$CODEX_HOME/auth.json\" >\"$TMPDIR/key\"",
    );
    stage.see(live_job()).await;
    assert!(stage.0.note("key").contains("another-key-0123456789"));
    assert!(!stage.sign_in().exists());
}

/// Codex may still be writing it.
#[tokio::test]
async fn half_a_login_does_not_take_the_place_of_the_last_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal("cat \"$CODEX_HOME/auth.json\" >\"$TMPDIR/key\"");
    write(&stage.sign_in(), "{\"auth_mode\": \"apikey\", \"OPENAI");

    stage.see(live_job()).await;

    assert!(stage.0.note("key").contains(KEY));
    assert!(stage.sign_in().exists());
}

/// The login command wouldn't work with it either, so this has to come first.
#[tokio::test]
async fn a_codex_that_nobody_looked_at_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::new();
    fs::remove_file(stage.login()).expect("remove");
    for version in ["codex-cli 0.179.9", "codex-cli 1.0.0", "local"] {
        stage.answering(version, "true");
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("Codex 0.180.0 or newer"), "{why}");
    }
    assert!(stage.is_clean());
}

#[tokio::test]
async fn codex_can_not_go_on_with_a_conversation_yet() {
    let stage = Codex::new();
    let mut job = live_job();
    job.conversation.is_started = true;

    let why = failed(stage.open(job).await);

    assert!(why.contains("can't go on with an earlier"), "{why}");
    assert!(stage.is_clean());
}

/// Its own answer about itself comes too late: hooks of a company could have run by then.
#[tokio::test]
async fn a_company_that_can_allow_more_stops_codex_before_anything_runs() {
    let stage = Codex::new();
    script(&stage.0.fake.root.join("bin/codex"), RAN);
    let text = "allowed_approval_policies = [\"on-request\"]";
    let file = stage
        .0
        .of_company(Program::Codex, "requirements.toml", text);

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains(&file.display().to_string()), "{why}");
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert!(stage.is_clean());
}

/// Such as after a crash. The key would stay there.
#[tokio::test]
async fn homes_of_codex_that_nobody_ended_are_deleted() {
    if !has_sandbox() {
        return;
    }
    let stage = Codex::in_terminal("true");
    let left = stage.folder().join("steps/left/auth.json");
    write(&left, KEY);
    let opened = stage.open(live_job()).await.expect("opens");
    assert_eq!(stage.steps(), 1, "only the one that runs");

    write(&left, KEY);
    stage.0.runner.settle_logins(Program::Codex).await;
    assert_eq!(stage.steps(), 1);
    opened.login.finish().await;
    assert_eq!(stage.steps(), 0);
}
