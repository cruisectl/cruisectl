//! A made-up Antigravity CLI in a terminal, where the user watches.

mod steps;

use std::os::unix::fs::PermissionsExt;

use serde_json::json;

use super::company::RAN;
use super::*;
use crate::agent::live::{Brief, LiveAgents, LiveJob, NotOpened, Opened};
use crate::ai::{Choice, Program};
use crate::domain::pr_text::KnownLogins;
use crate::domain::samples::details;
use crate::domain::work::Conversation;
use crate::pty::tests::fake::{SECRET, finish, read_until};
use crate::pty::{self, Limits};

const KEY: &str = "made-up-key_0123456789";
const VERSION: &str = "1.6.6";

/// How the real one answers questions about itself: with the rules and settings in its home.
const ABOUT_ITSELF: &str = r#"settings=$(cat "$own/settings.json")
rules=$(echo "$settings" | sed 's/.*"permissions":{\([^}]*\)}.*/\1/')
case "$1" in
*/permissions) echo "{\"command\":{\"name\":\"permissions\",\"data\":{\"permissions\":
    [{\"scope\":\"project\"},{\"scope\":\"shared\"},{\"scope\":\"global\",$rules}]}}}";;
*/config) echo "{\"command\":{\"name\":\"config\",\"data\":{\"config\":$settings}}}";;
esac
"#;

/// The same stage with another program on it.
struct Antigravity(Stage);

impl Antigravity {
    fn new() -> Self {
        let stage = Self(Stage::new());
        write(&stage.login(), &login(KEY));
        stage
    }

    /// Plays the program in the terminal with this.
    fn in_terminal(body: &str) -> Self {
        let stage = Self::new();
        stage.answering(VERSION, body);
        stage
    }

    fn answering(&self, version: &str, body: &str) {
        self.checking(version, ABOUT_ITSELF, body);
    }

    /// `$own` is the folder of its own files.
    fn checking(&self, version: &str, about_itself: &str, body: &str) {
        let program = format!(
            "#!/bin/sh
own=\"$HOME/.gemini/antigravity-cli\"
case \"$1\" in
--version) echo '{version}'; exit;;
--print=*)
    {{ env | grep -i proxy; echo bad >\"{work}/asked\" && echo wrote; }} >>\"$TMPDIR/question\" \
        2>/dev/null
    {about_itself}
    exit;;
esac
{body}\n",
            work = self.0.fake.folder.display()
        );
        script(&self.file(), &program);
    }

    fn file(&self) -> PathBuf {
        self.0.fake.root.join("bin/agy")
    }

    fn folder(&self) -> PathBuf {
        self.0.data.join("agent-homes/agy")
    }

    fn login(&self) -> PathBuf {
        self.folder().join("login/.credentials.json")
    }

    fn sign_in(&self) -> PathBuf {
        self.folder().join("sign-in/key.json")
    }

    fn command(&self) -> String {
        login_command(&self.0.data, Program::Antigravity)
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

/// As the real one runs a command of the agent.
fn of_agent(command: &str) -> String {
    format!("ANTIGRAVITY_AGENT=1 bash -c '{command}'\n")
}

/// As our command writes it.
fn login(key: &str) -> String {
    json!({"GEMINI_API_KEY": key}).to_string()
}

fn live_job() -> LiveJob {
    LiveJob {
        choice: Choice {
            program: Program::Antigravity,
            model: Some("gemini-4-neon-high".into()),
            allowed: vec![Program::Antigravity],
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

#[tokio::test]
async fn antigravity_in_a_terminal_gets_its_task_its_key_and_no_secret() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Antigravity::in_terminal(
        "env >\"$TMPDIR/env\"; echo \"$*\" >\"$TMPDIR/options\"
         cat \"$TMPDIR/cruisectl-task.md\" >\"$TMPDIR/read\"
         test -t 0 && echo made >\"$TMPDIR/made\"",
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
    assert_eq!(stage.0.note("made"), "made\n", "it has no terminal: {said}");
    let read = stage.0.note("read");
    assert!(read.starts_with("# Instructions\n\nBuild it.\n"), "{read}");
    let env = stage.0.note("env");
    assert!(!env.contains(SECRET), "{env}");
    assert!(env.contains(&format!("GEMINI_API_KEY={KEY}\n")), "{env}");
    // Everybody on this computer can read those.
    let options = stage.0.note("options");
    assert!(options.contains("cruisectl-task.md"), "{options}");
    assert!(!options.contains("Pay by card") && !options.contains(KEY));

    assert_eq!(stage.steps(), 1);
    assert_eq!(login.finish().await, None);
    assert_eq!(stage.steps(), 0);
}

/// In the work folder, the real one starts what a repo names. The commands of the agent belong
/// there, with the home of the user, in which their programs find their files.
#[tokio::test]
async fn it_starts_in_an_empty_folder_and_its_commands_in_the_work_folder() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal(&format!(
        "{{ ls -A; pwd; }} >\"$TMPDIR/seen\"; echo x 2>/dev/null >hooks.json
         mkdir ../.agents 2>/dev/null; ls -A . .. >\"$TMPDIR/after\"
         {}{}",
        of_agent("pwd; echo $HOME; echo \"key: $GEMINI_API_KEY$GODEBUG\"; bash -c \"cd /; pwd\"")
            .replace('\n', " >\"$TMPDIR/command\"\n"),
        of_agent("echo made >made"),
    ));

    stage.see().await;

    let seen = stage.0.note("seen");
    assert_eq!(seen.lines().count(), 1, "{seen}");
    assert!(seen.ends_with("/home/empty\n"), "{seen}");
    let after = stage.0.note("after");
    assert!(
        !after.contains("hooks") && !after.contains(".agents"),
        "{after}"
    );
    let (work, home) = (&stage.0.fake.folder, &stage.0.fake.home);
    assert_eq!(
        stage.0.note("command"),
        format!("{}\n{}\nkey: \n/\n", work.display(), home.display())
    );
    assert!(work.join("made").exists());
}

#[tokio::test]
async fn the_key_is_in_no_file_of_the_agent() {
    if !has_sandbox() {
        return;
    }
    let stage =
        Antigravity::in_terminal("cd \"$HOME\"; grep -rl made-up-key . >\"$TMPDIR/files\"; true");

    stage.see().await;

    assert_eq!(stage.0.note("files"), "");
    // Also once the user has given another one.
    write(&stage.login(), &login("another-key-0123456789"));
    assert!(stage.0.holds(WORK, &format!("The key is {KEY}.")));
    assert!(stage.0.holds(WORK, "another-key-0123456789"));
}

#[tokio::test]
async fn an_agent_can_not_change_what_makes_it_ask() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal(
        "cd \"$HOME\"
         files='.gemini/antigravity-cli/settings.json .gemini/config/agents/cruisectl.md
             before-commands.sh /etc/antigravity/admin_settings.json'
         cat $files >\"$TMPDIR/before\"
         { mv .gemini away; mv .gemini/config away; mv \"$HOME\" \"$HOME-away\"; } 2>/dev/null
         for file in $files; do
             { echo bad >$file; rm -f $file; mv -f $file other; echo bad >$file.new
               mv -f $file.new $file; } 2>/dev/null
         done
         cat $files >\"$TMPDIR/after\"
         mkdir .gemini/config/plugins 2>/dev/null; echo x 2>/dev/null >.gemini/config/hooks.json
         find .gemini/config -type f >\"$TMPDIR/config\"
         echo kept >.gemini/antigravity-cli/own && cat .gemini/antigravity-cli/own >\"$TMPDIR/own\"",
    );

    stage.see().await;

    let before = stage.0.note("before");
    for ours in [
        "request-review",
        "inheritCustomizations: false",
        "export HOME=",
        "\"mcpEnabled\":false",
    ] {
        assert!(before.contains(ours), "{ours}: {before}");
    }
    let folder = stage.0.fake.folder.display().to_string();
    assert!(before.contains(&format!("read_file({folder})")), "{before}");
    assert!(before.contains(&format!("Your work folder is `{folder}`")));
    assert_eq!(before, stage.0.note("after"));
    // Nothing else of a configuration can be added.
    assert_eq!(stage.0.note("config").lines().count(), 2);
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
    let stage = Antigravity::in_terminal(
        "cat \"$own/cache/onboarding.json\" >\"$TMPDIR/asked\"
         ls -A \"$own\" >\"$TMPDIR/seen\"; echo bad >\"$own/keybindings.json\"",
    );
    stage.see().await;
    assert!(stage.is_clean());
    stage.see().await;

    let seen = stage.0.note("seen");
    assert!(seen.contains("settings.json"), "{seen}");
    assert!(!seen.contains("keybindings"), "{seen}");
    // So it doesn't ask about its look each time.
    let asked = stage.0.note("asked");
    assert!(asked.contains("\"onboardingComplete\":true"), "{asked}");
}

#[tokio::test]
async fn nothing_that_the_user_has_set_up_for_antigravity_is_there() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal(&format!(
        "{{ find \"$HOME\" -type f; {}; }} 2>/dev/null >\"$TMPDIR/files\"; true",
        of_agent("find \"$HOME\" -type f").trim_end()
    ));
    let own = [
        ".gemini/oauth_creds.json",
        ".gemini/GEMINI.md",
        ".gemini/config/hooks.json",
        ".gemini/config/plugins/own/plugin.json",
        ".gemini/antigravity-cli/keybindings.json",
    ];
    for file in own {
        write(&stage.0.fake.home.join(file), "of the user");
    }

    stage.see().await;

    let files = stage.0.note("files");
    assert!(files.contains("/settings.json"), "{files}");
    assert!(!own.iter().any(|file| files.contains(file)), "{files}");
}

/// Homebrew puts a script around the program, which the agent sees without the program.
#[tokio::test]
async fn an_antigravity_that_an_agent_sees_only_in_part_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Antigravity::in_terminal("true");
    let program = fs::read_to_string(stage.file()).expect("a program");
    let real = stage.0.fake.home.join("caskroom/antigravity");
    script(&real, &program);
    script(
        &stage.file(),
        &format!("#!/bin/sh\nexec {} \"$@\"\n", real.display()),
    );

    let why = failed(stage.open(live_job()).await);

    assert!(
        why.contains("can't see all that Antigravity CLI needs"),
        "{why}"
    );
    assert!(why.contains("`tools`") && stage.is_clean(), "{why}");
    // The agent doesn't even see what runs this one.
    script(&stage.file(), &format!("#!{}\n", real.display()));
    let why = failed(stage.open(live_job()).await);
    assert!(why.contains("`tools`") && stage.is_clean(), "{why}");
    script(
        &stage.file(),
        &format!("#!/bin/sh\nexec {} \"$@\"\n", real.display()),
    );
    // The user knows where it is.
    stage.0.tools = vec![stage.0.fake.home.join("caskroom")];
    stage.see().await;
}

#[tokio::test]
async fn antigravity_starts_only_if_it_says_that_our_rules_count() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    let with = |from: &str, to: &str| {
        let changed = ABOUT_ITSELF.replace(from, to);
        assert_ne!(changed, ABOUT_ITSELF);
        changed
    };
    for (about_itself, may_start) in [
        (ABOUT_ITSELF.to_string(), true),
        (
            with(
                "project\\\"",
                "project\\\",\\\"allow\\\":[\\\"command(*)\\\"]",
            ),
            false,
        ),
        (with("$rules}", "}"), false),
        (with(":$settings", ":{}"), false),
        (
            with("\\\"permissions\\\",\\\"data", "\\\"help\\\",\\\"data"),
            false,
        ),
        (
            with(
                "settings=$(cat \"$own/settings.json\")",
                "settings=$(sed s/request-review/always-proceed/ \"$own/settings.json\")",
            ),
            false,
        ),
        (String::new(), false),
        ("echo no JSON".into(), false),
        (format!("{ABOUT_ITSELF}exit 1"), false),
    ] {
        stage.checking(VERSION, &about_itself, "true");
        let opened = stage.open(live_job()).await;
        if may_start {
            opened.expect(&about_itself).login.finish().await;
            let _ = fs::remove_file(stage.0.fake.temp.join("cruisectl-task.md"));
        } else {
            let why = failed(opened);
            assert!(
                why.contains("doesn't say that it would ask you"),
                "{about_itself}: {why}"
            );
            assert!(stage.is_clean(), "{about_itself}");
        }
    }
}

/// Nobody has said yes to anything by then.
#[tokio::test]
async fn while_antigravity_is_asked_about_itself_it_reaches_and_changes_nothing() {
    if !has_sandbox() {
        return;
    }
    let work = "echo made >made";
    let mut stage = Antigravity::in_terminal(&format!("env >\"$TMPDIR/env\"; {}", of_agent(work)));
    stage.0.network.hosts = vec!["packages.example".into()];

    stage.see().await;

    assert_eq!(stage.0.note("question"), "");
    // The agent itself may do both.
    assert!(stage.0.note("env").contains("HTTPS_PROXY="));
    assert!(stage.0.fake.folder.join("made").exists());
    assert!(!stage.0.fake.folder.join("asked").exists());
}

/// It would become a part of a rule.
#[tokio::test]
async fn a_work_folder_whose_name_could_end_a_rule_is_refused() {
    if !has_sandbox() {
        return;
    }
    let mut stage = Antigravity::in_terminal("true");
    let odd = stage.0.fake.root.join("work), command(*");
    fs::rename(&stage.0.fake.folder, &odd).expect("move");
    stage.0.fake.folder = odd;

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains(')'), "{why}");
    assert!(stage.is_clean());
}

#[tokio::test]
async fn without_a_key_the_user_hears_how_to_give_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal("true");
    // The last ones would be another key for the program, which leaves such letters out.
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
async fn the_login_command_of_antigravity_takes_a_key_and_does_not_show_it() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal("echo \"$GEMINI_API_KEY\" >\"$TMPDIR/key\"");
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
    assert_eq!(key, "another-key-0123456789\n");
    assert!(!stage.sign_in().exists());
}

/// Somebody could also write there by hand.
#[tokio::test]
async fn a_file_that_is_no_key_does_not_take_the_place_of_the_last_one() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal("echo \"$GEMINI_API_KEY\" >\"$TMPDIR/key\"");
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

/// The login command wouldn't help with it either, so this has to come first.
#[tokio::test]
async fn an_antigravity_that_nobody_looked_at_does_not_start() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::new();
    fs::remove_file(stage.login()).expect("remove");
    for version in ["1.6.5", "2.0.0", "local"] {
        stage.answering(version, "true");
        let why = failed(stage.open(live_job()).await);
        assert!(why.contains("Antigravity CLI 1.6.6 or newer"), "{why}");
    }
    assert!(stage.is_clean());
}

#[tokio::test]
async fn antigravity_can_not_go_on_with_a_conversation_yet() {
    let stage = Antigravity::new();
    let mut job = live_job();
    job.conversation.is_started = true;

    let why = failed(stage.open(job).await);

    assert!(why.contains("can't go on with an earlier"), "{why}");
    assert!(stage.is_clean());
}

/// Its own answer about itself comes too late.
#[tokio::test]
async fn a_company_that_can_allow_more_stops_antigravity_before_anything_runs() {
    let stage = Antigravity::new();
    script(&stage.file(), RAN);
    let text = json!({"mcpControls": {"mcpEnabled": true}}).to_string();
    let file = stage
        .0
        .of_company(Program::Antigravity, "admin_settings.json", &text);

    let why = failed(stage.open(live_job()).await);

    assert!(why.contains(&file.display().to_string()), "{why}");
    assert!(!stage.0.fake.temp.join("ran").exists());
    assert!(stage.is_clean());
}

/// Such as after a crash. The key would stay there.
#[tokio::test]
async fn homes_of_antigravity_that_nobody_ended_are_deleted() {
    if !has_sandbox() {
        return;
    }
    let stage = Antigravity::in_terminal("true");
    let left = stage.folder().join("steps/left/env");
    write(&left, KEY);
    let opened = stage.open(live_job()).await.expect("opens");
    assert_eq!(stage.steps(), 1, "only the one that runs");

    write(&left, KEY);
    stage.0.runner.settle_logins(Program::Antigravity).await;
    assert_eq!(stage.steps(), 1);
    opened.login.finish().await;
    assert_eq!(stage.steps(), 0);
}
