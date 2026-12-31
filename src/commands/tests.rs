use std::cell::{Cell, RefCell};
use std::io::Cursor;
use std::os::unix::fs::OpenOptionsExt;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::oneshot;

use super::*;
use crate::cli::Cli;
use crate::config::{JiraConfig, TokenFrom};
use crate::github::made_up::{no_gh, web as web_to};
use crate::github::{Gh, connect_as, fake as github};
use crate::jira::fake::data::Data;
use crate::jira::fake::{Fake, Reply, SITE, Seen};
use crate::paths::{Folders, Profile};
use crate::secrets::Secret;
use crate::secrets::fake::MemoryStore;
use crate::secrets::jira::entry;

pub(super) const MYSELF: &str = "/rest/api/3/myself";

pub(super) struct World {
    pub temp: TempDir,
    pub store: Arc<MemoryStore>,
    /// Used instead of `store`.
    pub keyring: Option<Arc<dyn SecretStore>>,
    pub keyring_limit: Duration,
    pub tell_limit: Duration,
    pub leave_limit: Duration,
    pub interactive: bool,
    /// What is typed without being shown, one after the other. The last one is
    /// typed again and again.
    pub typed: Vec<&'static str>,
    pub env: Option<(&'static str, &'static str)>,
    pub jira: Server<Fake>,
    pub github: Server<github::Fake>,
    /// The token that `gh` has. Without one, it isn't installed.
    pub gh: Option<&'static str>,
    /// The other programs that are installed.
    pub programs: Vec<&'static str>,
    /// Every login that was tried at GitHub.
    pub tried: RefCell<Vec<TokenFrom>>,
}

/// A service that runs beside the commands, which bring their own runtime.
pub(super) struct Server<F> {
    pub fake: Arc<F>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl<F: Send + Sync + 'static> Server<F> {
    fn start(start: fn() -> F) -> Self {
        let (started, fake) = std::sync::mpsc::channel();
        let (stop, stopped) = oneshot::channel::<()>();
        let thread = thread::spawn(move || {
            let runtime = background::runtime().expect("runtime");
            runtime.block_on(async {
                started.send(Arc::new(start())).expect("send");
                let _ = stopped.await;
            });
        });
        let fake = fake.recv().expect("a server");
        Self {
            fake,
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Server<Fake> {
    fn of_jira() -> Self {
        let server = Self::start(Fake::start);
        server.fake.hold(Data::scrum());
        server
    }

    /// The next login gets this answer.
    pub fn answer_login(&self, reply: Reply) {
        self.fake.on("GET", SITE, MYSELF, reply);
    }

    pub fn accept_login(&self) {
        let me = json!({"accountId": "alex-1", "displayName": "Alex"});
        self.answer_login(Reply::json(200, &me));
    }

    /// Every login that arrived, once.
    pub fn logins(&self) -> Vec<String> {
        let mut logins: Vec<_> = self.fake.seen().iter().map(Seen::login).collect();
        logins.dedup();
        logins
    }

    pub fn paths(&self) -> Vec<String> {
        let seen = self.fake.seen();
        seen.iter().map(|x| x.url.path().to_string()).collect()
    }
}

impl Server<github::Fake> {
    /// Alex has the token that is typed, and may see one repo.
    fn of_github() -> Self {
        let server = Self::start(github::Fake::start);
        let data = github::Data::default().person("typed-token", 101, "alex");
        server
            .fake
            .hold(data.page("/repos/shop/pay", json!({"name": "pay"})));
        server
    }
}

impl<F> Drop for Server<F> {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            thread.join().expect("should end");
        }
    }
}

pub(super) struct Outcome {
    pub result: Result<(), String>,
    pub output: String,
    pub hidden_reads: usize,
}

impl World {
    pub fn new() -> Self {
        Self {
            temp: TempDir::new().expect("temp dir"),
            store: Arc::default(),
            keyring: None,
            keyring_limit: Duration::from_secs(10),
            tell_limit: Duration::from_secs(5),
            leave_limit: Duration::from_secs(20),
            interactive: true,
            typed: vec!["typed-token"],
            env: None,
            jira: Server::of_jira(),
            github: Server::of_github(),
            gh: None,
            programs: Vec::new(),
            tried: RefCell::default(),
        }
    }

    pub fn paths(&self) -> Paths {
        let folders = Folders {
            config: self.temp.path().join("config"),
            data: self.temp.path().join("data"),
            runtime: None,
            temp: self.temp.path().to_path_buf(),
        };
        Paths::in_folders(&folders, 501, &Profile::default())
    }

    pub fn run(&self, args: &[&str], input: &str) -> Outcome {
        let args = std::iter::once("cruisectl").chain(args.iter().copied());
        let cli = Cli::try_parse_checked(args).expect("should parse");
        let flags = profile_of(&cli).expect("a valid name").flags();
        self.with(flags, input, |context| dispatch(&cli, context).map(drop))
    }

    /// Does something with everything that a command gets.
    pub fn with(
        &self,
        flags: String,
        input: &str,
        work: impl FnOnce(&mut Context) -> Result<(), String>,
    ) -> Outcome {
        self.with_talk(None, flags, input, work)
    }

    /// The same with something else than lines of text for the setup.
    pub fn with_talk(
        &self,
        talk: Option<&mut dyn Talk>,
        flags: String,
        input: &str,
        work: impl FnOnce(&mut Context) -> Result<(), String>,
    ) -> Outcome {
        let mut output = Vec::new();
        let mut input = Cursor::new(input);
        let reads = Cell::new(0);
        let hidden = || {
            let typed = self.typed.get(reads.get()).or(self.typed.last());
            reads.set(reads.get() + 1);
            Ok(typed.expect("something to type").to_string())
        };
        let env = |name: &str| {
            let (key, value) = self.env?;
            (key == name).then(|| value.to_string())
        };
        let web = || Ok(Web::to_fake(&self.jira.fake));
        let github = |wanted: Wanted| -> Connecting {
            self.tried.borrow_mut().push(wanted.from);
            let (fake, gh) = (self.github.fake.clone(), self.gh);
            Box::pin(async move {
                let gh = gh.map_or_else(no_gh, |token| {
                    Gh::of(
                        ["/bin/sh", "-c", &format!("echo {token}")]
                            .map(Into::into)
                            .into(),
                    )
                });
                connect_as(web_to(&fake), &gh, wanted).await
            })
        };
        let result = work(&mut Context {
            paths: &self.paths(),
            flags,
            home: Some(self.temp.path()),
            started_in: None,
            programs: self.installed(),
            interactive: self.interactive,
            // So that no test opens the UI.
            has_screen: false,
            input: &mut input,
            output: &mut output,
            hidden: &hidden,
            other_talk: talk.map(|talk| talk as &mut dyn Talk),
            store: self.keyring.clone().unwrap_or(self.store.clone()),
            keyring_limit: self.keyring_limit,
            tell_limit: self.tell_limit,
            leave_limit: self.leave_limit,
            env: &env,
            web: &web,
            github: &github,
            follows_first_setup: false,
        });
        Outcome {
            result,
            output: String::from_utf8(output).expect("utf-8"),
            hidden_reads: reads.get(),
        }
    }

    /// Only looks like these programs, so nobody can start them.
    fn installed(&self) -> Environment {
        let bin = self.temp.path().join("bin");
        std::fs::create_dir_all(&bin).expect("create");
        for program in self.programs.iter().chain(self.gh.map(|_| &"gh")) {
            let mut file = std::fs::File::options();
            let file = file.create(true).append(true).mode(0o755);
            file.open(bin.join(program)).expect("create");
        }
        let path = ("PATH".into(), bin.into_os_string());
        std::iter::once(path).collect()
    }

    pub fn save(&self, token: &str) {
        self.save_for("example.atlassian.net", token);
    }

    /// A token of another site.
    pub fn save_for(&self, site: &str, token: &str) {
        let jira = JiraConfig {
            site: site.into(),
            email: "alex@example.com".into(),
            board: None,
        };
        let entry = entry(&jira, &Secret::new(token));
        self.store.set(Service::Jira, &entry).expect("should save");
    }

    /// Settings with this account.
    pub fn write(&self, settings: &str) {
        let file = self.paths().config_file;
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("create");
        std::fs::write(file, settings).expect("write");
    }

    pub fn settings(&self) -> String {
        std::fs::read_to_string(self.paths().config_file).unwrap_or_default()
    }

    pub fn token(&self, service: Service) -> Option<String> {
        let found = self.store.get(service).expect("should read")?;
        let text = found.expose();
        let entry: Option<Value> = serde_json::from_str(text).ok();
        let token = entry.and_then(|entry| Some(entry["token"].as_str()?.to_string()));
        token.or(Some(text.to_string()))
    }
}

#[test]
fn logout_removes_the_token() {
    let world = World::new();
    world.save("old-token");

    let first = world.run(&["logout", "jira"], "");
    let second = world.run(&["logout", "jira"], "");

    assert_eq!(first.output, "Logged out of Jira.\n");
    assert_eq!(second.output, "You were not logged in to Jira.\n");
    assert_eq!(world.token(Service::Jira), None);
}

#[test]
fn logout_mentions_a_token_that_stays_in_the_environment() {
    let mut world = World::new();
    world.env = Some(("CRUISECTL_JIRA_TOKEN", "env-token"));

    let output = world.run(&["logout", "jira"], "").output;

    assert!(
        output.contains("CRUISECTL_JIRA_TOKEN is still set"),
        "{output}"
    );
    assert!(!output.contains("env-token"), "{output}");
}

#[test]
fn logout_without_a_keyring_says_so() {
    let mut world = World::new();
    world.store = Arc::new(MemoryStore::broken());

    let error = world
        .run(&["logout", "jira"], "")
        .result
        .expect_err("fails");

    assert_eq!(
        error,
        "Could not reach your keyring. Start or unlock your keyring and try again. \
         Your token may still be in the keyring."
    );
}

#[test]
fn logout_without_a_keyring_still_mentions_the_variable() {
    let mut world = World::new();
    world.store = Arc::new(MemoryStore::broken());
    world.env = Some(("CRUISECTL_JIRA_TOKEN", "env-token"));

    let outcome = world.run(&["logout", "jira"], "");

    assert!(outcome.result.is_err());
    assert!(
        outcome.output.contains("CRUISECTL_JIRA_TOKEN is still set"),
        "{}",
        outcome.output
    );
    assert!(!outcome.output.contains("env-token"), "{}", outcome.output);
}

#[test]
fn a_failed_logout_does_not_claim_that_unsetting_logs_out() {
    let mut world = World::new();
    world.env = Some(("CRUISECTL_JIRA_TOKEN", "env-token"));
    let worked = world.run(&["logout", "jira"], "").output;
    world.store = Arc::new(MemoryStore::broken());

    let failed = world.run(&["logout", "jira"], "").output;

    assert!(worked.contains("Unset it to log out."), "{worked}");
    assert_eq!(
        failed,
        "CRUISECTL_JIRA_TOKEN is still set and will be used.\n"
    );
}

#[test]
fn logout_ignores_a_blank_variable() {
    let mut world = World::new();
    world.env = Some(("CRUISECTL_JIRA_TOKEN", "  "));

    let output = world.run(&["logout", "jira"], "").output;

    assert_eq!(output, "You were not logged in to Jira.\n");
}

#[test]
fn a_first_start_without_a_terminal_says_what_to_run() {
    let mut world = World::new();
    world.interactive = false;

    let outcome = world.run(&[], "a.atlassian.net\n");

    let error = outcome.result.expect_err("fails");
    assert_eq!(
        error,
        "No settings yet. In a terminal, run: cruisectl setup"
    );
    assert!(outcome.output.is_empty(), "{}", outcome.output);
    assert!(!world.paths().config_file.exists());
}

#[test]
fn demo_mode_asks_for_nothing() {
    let world = World::new();
    let cases: [&[&str]; 3] = [
        &["--demo", "setup"],
        &["--demo", "login", "jira"],
        &["--demo", "logout", "jira"],
    ];

    for args in cases {
        let outcome = world.run(args, "");

        let error = outcome.result.expect_err("fails");
        assert_eq!(
            error,
            "Demo mode needs no setup or login. Run: cruisectl --demo"
        );
        assert_eq!(outcome.hidden_reads, 0);
    }
    assert!(!world.paths().config_file.exists());
}

#[test]
fn the_work_opens_in_the_same_profile_and_the_demo_in_none() {
    let args = ["cruisectl", "--profile", "work", "setup"];
    let start = || Start::of(Cli::try_parse_checked(args).expect("should parse"));

    for is_first in [true, false] {
        let next = start().then(Next::Work { is_first }).expect("the UI");
        assert_eq!(next.follows_first_setup, is_first);
    }
    let work = start().then(Next::Work { is_first: true });
    let work = work.expect("the UI").cli;
    assert_eq!(work.profile.as_deref(), Some("work"));
    assert!(!work.demo && work.command.is_none());

    let demo = start().then(Next::Demo).expect("the demo").cli;
    assert!(demo.demo && demo.profile.is_none() && demo.command.is_none());

    assert!(start().then(Next::End).is_none());
}

#[test]
fn the_setup_is_for_the_profile_that_the_demo_was_opened_from() {
    let setup = |args: &[&str], next: &[Next]| {
        let cli = Cli::try_parse_checked(args).expect("should parse");
        let mut start = Start::of(cli);
        for next in next {
            start = start.then(*next).expect("goes on");
        }
        let command = start.setup("/bin/cruisectl".into());
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned());
        args.collect::<Vec<_>>().join(" ")
    };
    let work = ["cruisectl", "--profile", "work"];

    assert_eq!(setup(&["cruisectl"], &[]), "setup");
    assert_eq!(setup(&["cruisectl", "--demo"], &[]), "setup");
    assert_eq!(setup(&work, &[]), "setup --profile work");
    assert_eq!(setup(&work, &[Next::Demo]), "setup --profile work");
    assert_eq!(setup(&["cruisectl"], &[Next::Demo]), "setup");
}

/// Such as after an update of cruisectl.
#[test]
fn a_setup_that_does_not_open_names_its_command() {
    let refused = || LinkError::Start(io::ErrorKind::PermissionDenied.into());
    for (args, command) in [
        (&["cruisectl", "--demo"][..], "cruisectl setup"),
        (
            &["cruisectl", "--profile", "work"],
            "cruisectl setup --profile work",
        ),
    ] {
        let start = Start::of(Cli::try_parse_checked(args).expect("should parse"));
        let expected = format!("Could not open the setup: permission denied. Run: {command}");
        assert_eq!(start.without_setup(&refused()), expected);
        let expected = format!("cruisectl was updated or removed. Run: {command}");
        assert_eq!(start.without_setup(&LinkError::Replaced), expected);
    }
}

#[test]
fn hints_keep_the_profile() {
    let work = Profile::parse("work").expect("a valid name");
    assert_eq!(work.flags(), " --profile work");
    // The engine always gets its profile as an option.
    assert_eq!(Profile::default().flags(), "");
}

/// The one of the user is found however a program was started.
#[cfg(target_os = "macos")]
#[test]
fn tests_never_reach_a_real_keychain() {
    use crate::secrets::{Keyring, SecretError, SecretStore};
    use crate::service::Service;

    let found = Keyring::new("tests").get(Service::Jira);

    assert!(matches!(found, Err(SecretError::Unreachable)));
}
