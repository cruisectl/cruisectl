//! A made-up `OpenCode` in a terminal, where the user watches.

use super::*;
use crate::agent::live::{Brief, LiveAgents, LiveJob, NotOpened, Opened};
use crate::agent::tests::company::RAN;
use crate::ai::Choice;
use crate::domain::pr_text::KnownLogins;
use crate::domain::samples::details;
use crate::domain::work::Conversation;
use crate::pty::tests::fake::finish;
use crate::pty::{self, Limits};

pub(super) fn live_job() -> LiveJob {
    let choice = Choice {
        program: Program::OpenCode,
        model: Some("anthropic/claude-sonnet-5".into()),
        allowed: vec![Program::OpenCode],
        services: Vec::new(),
        variables: Vec::new(),
    };
    LiveJob {
        choice,
        conversation: Conversation {
            id: CONVERSATION,
            is_started: false,
        },
        brief: Some(Brief::new("Build it.", &details(), &KnownLogins::none())),
        continues_after_limit: false,
    }
}

fn going_on() -> LiveJob {
    let mut job = live_job();
    job.conversation.is_started = true;
    job
}

fn failed(opened: Result<Opened, NotOpened>) -> String {
    match opened.err().expect("a refusal") {
        NotOpened::Failed(why) => why,
        other @ NotOpened::NeedsLogin { .. } => panic!("{other:?}"),
    }
}

impl Open {
    /// Plays the program in the terminal with this.
    fn in_terminal(body: &str) -> Self {
        let stage = Self::new();
        stage.answering("2.6.7", body);
        stage
    }

    /// From now on, it says this about its agents. `MORE` are our rules without brackets.
    pub(super) fn has_agents(&self, agents: &str) {
        self.saying(AGENTS, agents);
    }

    /// From now on, it lists its models with this command.
    fn has_models(&self, command: &str) {
        self.saying(MODELS, command);
    }

    fn saying(&self, usual: &str, other: &str) {
        self.answering("2.6.7", "true");
        let program = self.0.fake.root.join("bin/opencode");
        let text = fs::read_to_string(&program).expect("read");
        assert!(text.contains(usual));
        script(&program, &text.replacen(usual, other, 1));
    }

    pub(super) async fn open(&self, job: LiveJob) -> Result<Opened, NotOpened> {
        self.0.runner.open(&self.0.place(), job).await
    }

    /// Runs it to its end, and gives back what it had.
    pub(super) async fn see(&self, job: LiveJob) -> String {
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

    /// How many conversations left something.
    fn works(&self) -> usize {
        let works = self.folder().join("works");
        works.read_dir().map_or(0, Iterator::count)
    }

    /// Nothing of a start is left, neither a key nor a task nor a conversation.
    pub(super) fn is_clean(&self) -> bool {
        let steps = self.folder().join("steps");
        let steps = steps.read_dir().map_or(0, Iterator::count);
        let task = self.0.fake.temp.join("cruisectl-task.md");
        (steps, self.works(), task.exists()) == (0, 0, false)
    }
}

#[tokio::test]
async fn opencode_in_a_terminal_gets_its_task_its_key_and_no_secret() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Open::in_terminal(
        "env >\"$TMPDIR/env\"; echo \"$*\" >\"$TMPDIR/options\"; pwd >\"$TMPDIR/pwd\"
         cat \"$TMPDIR/cruisectl-task.md\" >\"$TMPDIR/read\"
         cat \"$XDG_CONFIG_HOME/key\" >\"$TMPDIR/key\"
         test -t 0 && echo made >made",
    );
    stage.0.network.hosts = vec!["packages.example".into()];
    let secrets = ["GH_TOKEN", "ANTHROPIC_API_KEY", "OPENCODE_CONFIG"];
    let secrets = secrets.map(|name| (name.to_string(), SECRET.to_string()));
    stage.0.runner.env.extend(secrets);

    let Opened { launch, login } = stage.open(live_job()).await.expect("opens");
    let Limits::Agent { network, .. } = &launch.limits else {
        panic!("it has to be in the sandbox");
    };
    assert_eq!(network.hosts, ["api.anthropic.com", "packages.example"]);
    let started = tokio::task::spawn_blocking(move || pty::start(launch)).await;
    let running = started.expect("no panic").expect("should start");
    let (said, ended) = finish(&running).await;

    assert!(matches!(ended, pty::Ended::Code(0)), "{said}");
    let folder = stage.0.fake.folder.clone();
    assert!(folder.join("made").exists(), "it has no terminal: {said}");
    assert_eq!(stage.0.note("pwd").trim(), folder.to_str().expect("a name"));
    let read = stage.0.note("read");
    assert!(read.starts_with("# Instructions\n\nBuild it.\n"), "{read}");
    assert_eq!(stage.0.note("key"), KEY);
    let env = stage.0.note("env");
    assert!(!env.contains(SECRET) && !env.contains(KEY), "{env}");
    let options = stage.0.note("options");
    let session = format!("--session=ses_{}", CONVERSATION.simple());
    for part in ["--standalone", &session, "cruisectl-task.md"] {
        assert!(options.contains(part), "{options}");
    }
    // Everybody on this computer can read those.
    assert!(!options.contains("Pay by card") && !options.contains(KEY));
    assert!(stage.holds(&format!("The key is {KEY}.")));

    assert_eq!(stage.steps(), 1);
    assert_eq!(login.finish().await, None);
    assert_eq!(stage.steps(), 0);
}

/// It looks for new settings all the time, so an agent could give itself other ones.
#[tokio::test]
async fn its_settings_and_its_key_can_not_be_changed_from_the_terminal() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal(
        "cd \"$XDG_CONFIG_HOME\"
         echo bad >opencode/opencode.json; echo bad >opencode/cli.json; mv opencode away
         rm -rf opencode; mkdir opencode; echo bad >opencode/bad
         echo bad >key; rm -f key; mv key other
         { ls -A opencode; echo end; cat key; } >\"$TMPDIR/left\"",
    );
    stage.see(live_job()).await;
    assert_eq!(stage.0.note("left"), format!("end\n{KEY}"));
}

/// What they have set up can start programs without a question.
#[tokio::test]
async fn nothing_that_the_user_has_set_up_is_there() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal(
        "find \"$HOME\" \"$XDG_CONFIG_HOME\" -type f 2>/dev/null >\"$TMPDIR/files\"
         cat \"$HOME/.config/opencode/opencode.json\" \"$HOME/.agents/skills/own/SKILL.md\" \\
             \"$HOME/.local/share/opencode/auth.json\" >\"$TMPDIR/seen\" 2>/dev/null
         true",
    );
    for file in [
        ".config/opencode/opencode.json",
        ".config/opencode/plugins/own.js",
        ".agents/skills/own/SKILL.md",
        ".local/share/opencode/auth.json",
    ] {
        write(&stage.0.fake.home.join(file), "of the user");
    }

    stage.see(live_job()).await;

    assert_eq!(stage.0.note("seen"), "");
    let files = stage.0.note("files");
    assert!(files.contains("/key") && !files.contains("own"), "{files}");
}

#[tokio::test]
async fn without_a_key_for_its_service_the_user_hears_what_to_run() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let command = login_command(&stage.0.data, Program::OpenCode);
    let mut other = live_job();
    other.choice.model = Some("openai/gpt-5".into());

    let refused = stage.open(other).await.err().expect("a refusal");
    let NotOpened::NeedsLogin { why, command: said } = refused else {
        panic!("{refused:?}");
    };
    assert!(why.contains("no API key for openai"), "{why}");
    assert_eq!(said, command);
    assert!(stage.is_clean());

    fs::remove_file(stage.login()).expect("remove");
    let refused = stage.open(live_job()).await.err().expect("a refusal");
    let why = "There is no login for agents yet.".into();
    assert_eq!(refused, NotOpened::NeedsLogin { why, command });
    assert!(stage.is_clean());
}

/// The login command wouldn't work with it either, so this has to come first.
#[tokio::test]
async fn a_version_that_nobody_looked_at_does_not_start_in_a_terminal() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::new();
    fs::remove_file(stage.login()).expect("remove");
    for version in ["1.19.6", "2.2.5", "3.0.0", "local"] {
        stage.answering(version, "true");
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("OpenCode 2, from 2.2.6 on"), "{why}");
    }
    assert!(stage.is_clean());
}

#[tokio::test]
async fn a_service_without_a_key_of_its_own_is_refused() {
    let stage = Open::new();
    for model in ["lmstudio/qwen3:8b", "github-copilot/gpt-5"] {
        let mut job = live_job();
        job.choice.model = Some(model.into());
        let why = failed(stage.open(job).await);
        assert!(why.starts_with("OpenCode can't use "), "{why}");
    }
    assert!(stage.is_clean());
}

/// `OpenCode` drops rules that it doesn't understand without a word, keeps the key, and
/// then asks for nothing.
#[tokio::test]
async fn an_opencode_that_would_not_ask_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let all = r#"{"action":"*","resource":"*","effect":"allow"}"#;
    let without = format!(r#"[{{"id":"build","permissions":[{all}]}}]"#);
    let one_without = format!(r#"[{{"id":"plan","permissions":RULES}},{}"#, &without[1..]);
    let loosened = format!(r#"[{{"id":"build","permissions":[MORE,{all}]}}]"#);
    let new_effect = loosened.replace("allow", "later");
    let forbidden = loosened.replace("allow", "ask");
    for (answer, words) in [
        (&*without, "doesn't say that it would ask you"),
        (&one_without, "doesn't say that it would ask you"),
        (&loosened, "doesn't say that it would ask you"),
        (&new_effect, "doesn't say that it would ask you"),
        (&forbidden, "doesn't say that it would ask you"),
        (r#"[{"id":"build"}]"#, "doesn't say that it would ask you"),
        ("[]", "didn't answer a question"),
        ("{}", "didn't answer a question"),
        ("oops", "didn't answer a question"),
        ("", "didn't answer a question"),
    ] {
        stage.has_agents(answer);
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains(words), "{answer}: {why}");
        assert!(stage.is_clean(), "{answer}");
    }
    // Its own rules come before ours, and what it forbids by itself does no harm. Its
    // answer has the prompts of all agents.
    let deny = all.replace("allow", "deny");
    let prompt = "x".repeat(200 * 1024);
    stage.has_agents(&format!(
        r#"[{{"id":"build","system":"{prompt}","permissions":[{all},MORE,{deny}]}}]"#
    ));
    assert!(stage.open(live_job()).await.is_ok());
}

/// Its window takes the first model of its list if it doesn't find ours in there, and then
/// the code goes to that one.
#[tokio::test]
async fn an_opencode_that_knows_another_model_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let ours = "cruisectl/claude-sonnet-5";
    for (command, words) in [
        (
            &*format!("echo {ours}; echo opencode/big-pickle"),
            "another model",
        ),
        (
            &format!("echo opencode/big-pickle; echo {ours}"),
            "another model",
        ),
        ("echo opencode/big-pickle", "another model"),
        ("echo cruisectl/claude-sonnet-5-6", "another model"),
        ("true", "didn't answer a question"),
        (&format!("echo {ours}; exit 1"), "didn't answer a question"),
    ] {
        stage.has_models(command);
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains(words), "{command}: {why}");
        assert!(stage.is_clean(), "{command}");
    }
    stage.has_models(&format!("echo; echo {ours}"));
    assert!(stage.open(live_job()).await.is_ok());
}

/// After a few seconds it answers with what it knows by then, or fails.
#[tokio::test]
async fn a_busy_opencode_is_asked_again() {
    if !has_sandbox() {
        return;
    }
    let ours = r#"[ "$1" = models ] && echo cruisectl/claude-sonnet-5; exit"#;
    // Whether the question is one of the first ones.
    let early = |first: usize, says: &str| {
        format!(
            r#"echo >>"$TMPDIR/asked"; [ "$(wc -l <"$TMPDIR/asked")" -gt {first} ] || {{ {says}; }}"#
        )
    };
    let asked = |stage: &Open| stage.0.note("asked").lines().count();
    for says in [
        "exit",
        "echo 'Something did not finish' >&2; exit 1",
        r#"echo '[{"id":"build","permissions":[]}]'; exit"#,
    ] {
        for (first, opens) in [(2, true), (3, false)] {
            let stage = Open::in_terminal("true");
            stage.saying(EARLY, &early(first, says));
            let opened = stage.open(live_job()).await;
            assert_eq!(opened.is_ok(), opens, "{says}: {:?}", opened.err());
            assert_eq!(asked(&stage), 3, "{says}");
        }
    }
    for says in ["exit", "echo 'Something did not finish' >&2; exit 1"] {
        for (first, opens) in [(2, true), (3, false)] {
            let stage = Open::in_terminal("true");
            stage.has_models(&format!("{}; {ours}", early(first, says)));
            let opened = stage.open(live_job()).await;
            assert_eq!(opened.is_ok(), opens, "{says}: {:?}", opened.err());
            assert_eq!(asked(&stage), 3, "{says}");
        }
    }
    // It has other models, however busy it is.
    let stage = Open::in_terminal("true");
    stage.has_models(&format!(
        "{}; {ours}",
        early(1, "echo opencode/big-pickle; exit")
    ));
    let why = failed(stage.open(live_job()).await);
    assert!(why.contains("another model"), "{why}");
    assert_eq!(asked(&stage), 1);
}

/// How much the model should think is no part of its name.
#[tokio::test]
async fn a_model_that_should_think_more_starts() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    stage.has_models("echo cruisectl/claude-sonnet-5");
    let mut job = live_job();
    job.choice.model = Some("anthropic/claude-sonnet-5#high".into());
    assert!(stage.open(job).await.is_ok());
}

/// Such as when the user closes it before it has said anything.
#[tokio::test]
async fn only_a_conversation_that_has_begun_stays() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let opened = stage.open(live_job()).await.expect("opens");
    assert_eq!(stage.works(), 1);
    opened.login.finish().await;
    assert_eq!((stage.steps(), stage.works()), (0, 0));

    fs::remove_file(stage.0.fake.temp.join("cruisectl-task.md")).expect("a file");
    stage.answering("2.6.7", "echo said >\"$OPENCODE_DB\"");
    stage.see(live_job()).await;
    assert_eq!((stage.steps(), stage.works()), (0, 1));
}

#[tokio::test]
async fn a_task_that_can_not_be_saved_leaves_no_key_behind() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let task = stage.0.fake.temp.join("cruisectl-task.md");
    write(&task, "from somebody else");

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains("can't be saved"), "{why}");
    assert_eq!((stage.steps(), stage.works()), (0, 0));
    assert_eq!(
        fs::read_to_string(task).expect("a file"),
        "from somebody else"
    );
}

/// The key is never renewed, so there is nothing to look at.
#[tokio::test]
async fn the_watch_over_a_key_ends_only_with_the_agent() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let Opened { mut login, .. } = stage.open(live_job()).await.expect("opens");
    let over = CancellationToken::new();
    let short = tokio::time::timeout(Duration::from_millis(50), login.watch(&over));
    assert!(short.await.is_err());
    over.cancel();
    assert_eq!(login.watch(&over).await, None);
    login.finish().await;
}

/// What the user answered with "always" is kept with it and wins over our questions, and
/// an agent can write that there too. Look at that before this may work.
#[tokio::test]
async fn a_conversation_can_not_go_on_yet() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("echo said >\"$OPENCODE_DB\"");
    stage.see(live_job()).await;

    let why = failed(stage.open(going_on()).await);

    assert!(why.contains("can't go on with an earlier"), "{why}");
    // Nobody deletes what was said.
    assert_eq!((stage.steps(), stage.works()), (0, 1));
}

/// Nobody has said yes to anything by then.
#[tokio::test]
async fn while_it_is_asked_about_its_rules_it_reaches_and_changes_nothing() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Open::in_terminal("env >\"$TMPDIR/env\"; echo made >made");
    stage.0.network.hosts = vec!["packages.example".into()];
    stage.see(live_job()).await;

    assert_eq!(stage.0.note("question"), "");
    // The agent itself may do both.
    assert!(stage.0.note("env").contains("HTTPS_PROXY="));
    assert!(stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join("asked").exists());
}

/// `OpenCode` starts the servers and plugins of a company when it is only asked about
/// its rules, so it may not run at all.
#[tokio::test]
async fn a_company_that_can_allow_more_stops_the_start_before_anything_runs() {
    let stage = Open::new();
    script(&stage.0.fake.root.join("bin/opencode"), RAN);
    let file = stage
        .0
        .of_company(Program::OpenCode, "opencode.json", r#"{"mcp": {}}"#);

    let why = failed(stage.open(live_job()).await);

    assert!(
        why.contains(&format!("\"mcp\" in {}", file.display())),
        "{why}"
    );
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert!(stage.is_clean());
}

#[tokio::test]
async fn a_company_that_only_forbids_more_counts_for_the_agent() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::new();
    let settings = json!({
        "permissions": [{"action": "shell", "resource": "git push*", "effect": "deny"}],
    });
    let file = stage
        .0
        .of_company(Program::OpenCode, "opencode.json", &settings.to_string());
    let look = format!("cat '{}' >\"$TMPDIR/company\"", file.display());
    stage.answering("2.6.7", &look);

    stage.see(live_job()).await;

    assert_eq!(stage.0.note("company"), settings.to_string());
}

/// We give the service another name there, so `OpenCode` wouldn't notice it.
#[tokio::test]
async fn a_service_that_a_company_forbids_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Open::in_terminal("true");
    let deny = |action: &str, resource: &str| json!({"policies": [{"action": action, "resource": resource, "effect": "deny"}]});
    for (settings, is_forbidden) in [
        (deny("provider.use", "anthropic"), true),
        (deny("provider.use", "*"), true),
        (deny("provider.use", "**nt?ropic*"), true),
        // Here the end counts as optional.
        (deny("provider.use", "anthropic *"), true),
        (deny("integration.use", "anthropic"), true),
        (json!({"disabled_providers": ["openai", "anthropic"]}), true),
        (deny("provider.use", "openai"), false),
        (deny("provider.use", "anthropic?"), false),
        (deny("provider.use", "ant"), false),
        (deny("provider.use", "ant *"), false),
        (deny("mcp.use", "*"), false),
        (json!({"disabled_providers": ["openai"]}), false),
    ] {
        for name in ["opencode.json", "opencode.jsonc"] {
            let text = settings.to_string();
            let file = stage.0.of_company(Program::OpenCode, name, &text);
            let opened = stage.open(live_job()).await;
            if is_forbidden {
                let why = failed(opened);
                assert!(why.contains("don't allow anthropic"), "{text}: {why}");
                assert!(stage.is_clean(), "{text}");
            } else {
                opened.expect("opens").login.finish().await;
                let _ = fs::remove_file(stage.0.fake.temp.join("cruisectl-task.md"));
            }
            fs::remove_file(file).expect("remove");
        }
    }
}
