//! Each step of the setup is saved at once, so a stop loses only the open one.

use std::os::unix::fs::symlink;

use std::io::{BufReader, Cursor, Read};
use std::path::PathBuf;
use std::time::Duration;

use super::super::super::background::tests::engine_of;
use super::*;
use crate::protocol::{PROTOCOL, ToEngine};
use crate::secrets::{SecretError, SecretStore};

const NEW_LOGIN: &str = "1\nexample.atlassian.net\nalex@example.com\n";
const AFTER_LOGIN: &str = "Your Jira account is saved, but not your board.";

pub(super) fn make_repo(world: &World, name: &str) {
    let git = world.temp.path().join("work").join(name).join(".git");
    std::fs::create_dir_all(&git).expect("create");
    let config = format!("[remote \"origin\"]\n\turl = git@github.com:shop/{name}.git\n");
    std::fs::write(git.join("config"), config).expect("write");
}

fn repos_in(settings: &str) -> usize {
    settings.matches("[[repos]]").count()
}

#[test]
fn a_login_survives_a_cancelled_board() {
    let world = known();

    let outcome = world.run(&["setup", "--profile", "work"], NEW_LOGIN);

    let saved = outcome
        .output
        .find("Saved your Jira token in the keyring.")
        .expect("said before the next question");
    let question = outcome.output.find("Key of your Jira project");
    assert!(question.expect("asked") > saved, "{}", outcome.output);
    assert_eq!(world.settings(), JIRA);
    assert_eq!(world.token(Service::Jira).as_deref(), Some("typed-token"));
    let next = "To go on, run: cruisectl setup --profile work";
    assert_eq!(
        failure(outcome),
        format!("Setup was cancelled. {AFTER_LOGIN} {next}")
    );
}

#[test]
fn setup_goes_on_where_it_stopped() {
    let world = known();
    for name in ["api", "pay", "web"] {
        make_repo(&world, name);
    }

    let first = world.run(&["setup"], NEW_LOGIN);
    assert_eq!(first.hidden_reads, 1);

    // Only the board is missing now, then the repos, one of which gets saved.
    let second = world.run(&["setup"], "pay\n~/work\nPAY\n");
    assert_eq!(second.hidden_reads, 0);
    assert!(!second.output.contains("Your Jira site"));
    assert!(world.settings().contains("board = 7\n"));
    assert_eq!(repos_in(&world.settings()), 1);
    assert_eq!(
        failure(second),
        "Setup was cancelled. Your Jira account, your board and 1 repo are saved. \
         To go on, run: cruisectl setup"
    );

    let third = world.run(&["setup"], "~/work\n\n\n");
    assert_eq!(third.result, Ok(()), "{}", third.output);
    assert!(!third.output.contains("Key of your"), "{}", third.output);
    assert!(!third.output.contains("work/api"), "{}", third.output);
    let settings = world.settings();
    assert_eq!(repos_in(&settings), 3, "{settings}");
    assert_eq!(settings.matches("work/api\"").count(), 1, "{settings}");

    let before = world.settings();
    let fourth = world.run(&["setup"], "~/work\n");
    assert_eq!(fourth.result, Ok(()));
    let text = "All repos there are in your settings already.";
    assert!(fourth.output.contains(text), "{}", fourth.output);
    assert_eq!(world.settings(), before);
}

#[test]
fn a_failed_login_saves_nothing() {
    for settings in ["", "# mine\n[keys]\nundo = [\"U\"]\n", JIRA] {
        let world = World::new();
        world.jira.answer_login(rejected());
        world.write(settings);

        let outcome = world.run(&["setup"], &format!("{NEW_LOGIN}\n\n\n\n"));

        assert_eq!(outcome.hidden_reads, 3);
        assert!(failure(outcome).starts_with("Nothing was saved. "));
        assert_eq!(world.settings(), settings);
        assert_eq!(world.token(Service::Jira), None);
    }
}

/// Such as when the connection breaks there.
#[test]
fn a_failure_at_the_board_does_not_deny_the_saved_login() {
    let world = known();
    let broken = Reply::text(500, "");
    let permissions = "/rest/api/3/mypermissions";
    world.jira.fake.on("GET", SITE, permissions, broken);

    let outcome = world.run(&["setup"], ANSWERS);

    let error = failure(outcome);
    let next = "To go on, run cruisectl setup again. ";
    assert!(
        error.starts_with(&format!("{AFTER_LOGIN} {next}")),
        "{error}"
    );
    assert!(!error.contains("Nothing was"), "{error}");
    assert_eq!(world.settings(), JIRA);
    assert_eq!(world.token(Service::Jira).as_deref(), Some("typed-token"));
}

/// Such as a token that was revoked a moment ago.
#[test]
fn a_refusal_at_the_board_names_the_command_with_the_profile() {
    let world = known();
    let permissions = "/rest/api/3/mypermissions";
    world.jira.fake.on("GET", SITE, permissions, rejected());

    let error = failure(world.run(&["setup", "--profile", "work"], ANSWERS));

    let start = format!("{AFTER_LOGIN} To go on, run cruisectl setup --profile work again. ");
    assert!(error.starts_with(&start), "{error}");
    let end = "run: cruisectl login jira --profile work";
    assert!(error.ends_with(end), "{error}");
}

#[test]
fn a_token_that_could_not_be_saved_is_said_at_once_and_at_every_end() {
    let mut world = known();
    world.store = Arc::new(MemoryStore::broken());

    let outcome = world.run(&["setup"], NEW_LOGIN);

    let said = outcome.output.find("Could not reach your keyring.");
    let question = outcome.output.find("Key of your Jira project");
    assert!(said.expect("said") < question.expect("asked"));
    assert_eq!(
        failure(outcome),
        "Setup was cancelled. Your Jira site and email are saved, but not the token and your \
         board. To go on, run: cruisectl setup"
    );

    let store = world.store.clone();
    let world = World { store, ..known() };
    let error = failure(world.run(&["setup"], &format!("{NEW_LOGIN}pay\n")));
    let ends = "Your Jira account and your board are saved. The token isn't. \
                To go on, run: cruisectl setup";
    assert!(error.ends_with(ends), "{error}");

    let world = World {
        store: world.store.clone(),
        ..known()
    };
    let error = failure(world.run(&["setup"], ANSWERS));
    assert!(
        error.starts_with("Your Jira token is not saved."),
        "{error}"
    );
    assert!(error.ends_with("run: cruisectl login jira"), "{error}");
}

/// The folder of the settings is a link that leads nowhere.
#[test]
fn settings_that_can_not_be_saved_are_named_and_the_token_stays_out() {
    let mut world = known();
    let file = world.paths().config_file;
    let folder = file.parent().expect("a folder");
    std::fs::create_dir_all(folder.parent().expect("a folder")).expect("create");
    symlink(world.temp.path().join("no/where"), folder).expect("link");

    let error = failure(world.run(&["setup"], ANSWERS));

    assert!(
        error.starts_with("Your Jira token is not saved. Could not change "),
        "{error}"
    );
    let end = format!("{JIRA}\nThen run: cruisectl setup");
    assert!(error.ends_with(&end), "{error}");
    assert_eq!(world.token(Service::Jira), None);

    // Nobody expects that one to be saved.
    world.env = Some((VARIABLE, "env-token"));
    let error = failure(world.run(&["setup"], &format!("{NEW_LOGIN}y\n")));
    assert!(error.starts_with("Could not change "), "{error}");
}

#[test]
fn repos_can_be_added_to_settings_that_are_complete() {
    let settings = format!("# mine\n{JIRA}board = 7\n\n[keys]\nundo = [\"U\"] # vim\n");
    let world = with_settings(&settings);
    make_repo(&world, "pay");
    world.save("old-token");

    let outcome = world.run(&["setup"], "~/work\nPAY, OPS\n");

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert_eq!(outcome.hidden_reads, 0);
    assert!(world.settings().starts_with(&settings));
    let config = Config::parse(&world.settings(), Some(world.temp.path())).expect("valid");
    assert_eq!(config.repos[0].jira_projects, ["PAY", "OPS"]);
    assert!(config.repos[0].agents.is_empty());
    let asked = outcome.output.contains("Asking GitHub...");
    assert!(asked, "the new repo is tried: {}", outcome.output);
}

/// Without a terminal nobody can answer, and nothing is missing.
#[test]
fn a_complete_setup_without_a_terminal_asks_nothing() {
    let settings = format!("{JIRA}board = 7\n");
    let mut world = with_settings(&settings);
    world.interactive = false;
    world.save("old-token");

    let outcome = world.run(&["setup"], "~/work\n");

    assert_eq!(outcome.result, Ok(()));
    assert!(!outcome.output.contains("Folder"), "{}", outcome.output);
    assert_eq!(world.settings(), settings);
}

/// Whoever has repos only wanted to choose the board.
#[test]
fn a_start_asks_for_repos_only_if_there_are_none() {
    let world = with_settings(JIRA);
    world.save("old-token");
    make_repo(&world, "pay");

    let outcome = offered(&world, "\npay\n~/work\nPAY\n");
    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert_eq!(repos_in(&world.settings()), 1);

    world.write(&world.settings().replace("board = 7\n", ""));
    let outcome = offered(&world, "\npay\n");
    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert!(!outcome.output.contains("Folder"), "{}", outcome.output);
}

#[test]
fn a_board_that_another_window_has_chosen_meanwhile_is_taken() {
    let settings = format!("{JIRA}board = 7\n");
    let world = with_settings(&settings);

    let outcome = world.with(String::new(), "2\n", |context| {
        offer(context, &Config::default())
    });

    assert_eq!(outcome.result, Ok(()));
    assert_eq!(world.settings(), settings);
    assert!(world.jira.paths().is_empty());
}

/// Another window logs in with another account while this one asks for the token.
struct OtherAccount {
    store: Arc<MemoryStore>,
    settings: PathBuf,
}

impl SecretStore for OtherAccount {
    fn get(&self, service: Service) -> Result<Option<Secret>, SecretError> {
        std::fs::write(&self.settings, JIRA.replace("alex", "sam")).expect("write");
        self.store.get(service)
    }

    fn set(&self, service: Service, secret: &Secret) -> Result<(), SecretError> {
        self.store.set(service, secret)
    }

    fn delete(&self, service: Service) -> Result<bool, SecretError> {
        self.store.delete(service)
    }
}

#[test]
fn the_token_of_an_account_that_came_meanwhile_stays() {
    let mut world = with_settings(JIRA);
    world.save_for("other.atlassian.net", "token-of-sam");
    world.keyring = Some(Arc::new(OtherAccount {
        store: world.store.clone(),
        settings: world.paths().config_file,
    }));

    let error = failure(world.run(&["setup"], "pay\n\n"));

    assert!(
        error.starts_with("Your Jira token is not saved. Could not change "),
        "{error}"
    );
    assert_eq!(world.token(Service::Jira).as_deref(), Some("token-of-sam"));
    assert_eq!(world.settings(), JIRA.replace("alex", "sam"));
}

/// The first run has saved the account already.
#[test]
fn without_a_keyring_the_next_setup_goes_on_too() {
    let mut world = with_settings(JIRA);
    world.store = Arc::new(MemoryStore::broken());

    let outcome = world.run(&["setup"], "pay\n\n");

    assert_eq!(outcome.hidden_reads, 1);
    assert!(world.settings().contains("board = 7\n"));
    let said = outcome.output.find("Could not reach your keyring.");
    let question = outcome.output.find("Jira API token");
    assert!(said.expect("said") < question.expect("asked"));
    assert!(failure(outcome).starts_with("Your Jira token is not saved."));
}

#[test]
fn a_missing_token_is_asked_for_although_there_is_a_board() {
    for foreign in [false, true] {
        let world = with_settings(&format!("{JIRA}board = 7\n"));
        if foreign {
            world.save_for("other.atlassian.net", "other-token");
        }

        let outcome = world.run(&["setup"], "\n");

        assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
        assert_eq!(outcome.hidden_reads, 1);
        assert_eq!(world.token(Service::Jira).as_deref(), Some("typed-token"));
        assert_eq!(world.settings(), format!("{JIRA}board = 7\n"));
        assert!(
            !outcome.output.contains("Key of your"),
            "{}",
            outcome.output
        );
        assert!(!outcome.output.contains("Saved your board"));
        let text = "There is no token for your Jira account yet.";
        assert_eq!(
            outcome.output.contains(text),
            !foreign,
            "{}",
            outcome.output
        );
    }
}

/// Typing a token would not help, but the repos can be added.
#[test]
fn a_keyring_that_can_not_be_read_does_not_look_fine() {
    let mut world = with_settings(&format!("{JIRA}board = 7\n"));
    world.store = Arc::new(MemoryStore::broken());
    make_repo(&world, "pay");

    let outcome = world.run(&["setup"], "~/work\n\n");

    assert_eq!(outcome.hidden_reads, 0);
    let text = "Could not reach your keyring.";
    assert!(outcome.output.contains(text), "{}", outcome.output);
    assert_eq!(repos_in(&world.settings()), 1);
    assert_eq!(
        failure(outcome),
        "Your Jira token can't be read. Without a keyring, set CRUISECTL_JIRA_TOKEN. \
         With one, unlock it and run: cruisectl setup"
    );

    let error = failure(world.run(&["setup"], ""));
    let text = "Your Jira account, your board and 1 repo are saved. The token can't be read.";
    assert!(error.contains(text), "{error}");
}

#[test]
fn without_a_terminal_a_missing_token_is_named() {
    let mut world = with_settings(&format!("{JIRA}board = 7\n"));
    world.interactive = false;

    let outcome = world.run(&["setup"], "");

    assert_eq!(outcome.hidden_reads, 0);
    assert_eq!(
        failure(outcome),
        "There is no token for your Jira account yet. Run: cruisectl login jira"
    );
}

/// Someone else changes the settings before the setup reads the rest of its answers.
struct Meddler {
    settings: PathBuf,
    text: Option<&'static str>,
    rest: Cursor<&'static str>,
}

impl Read for Meddler {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(text) = self.text.take() {
            std::fs::write(&self.settings, text)?;
        }
        self.rest.read(buffer)
    }
}

fn set_up_with_a_change(
    world: &World,
    before: &'static str,
    text: &'static str,
    rest: &'static str,
) -> String {
    let meddler = Meddler {
        settings: world.paths().config_file,
        text: Some(text),
        rest: Cursor::new(rest),
    };
    let input = BufReader::new(Cursor::new(before).chain(meddler));
    let outcome = world.with(String::new(), "", |context| {
        context.input = Box::leak(Box::new(input));
        set_up(context)
    });
    failure(outcome)
}

const BROKEN: &str = "[jira\n";
/// Settings with another account.
const SAM: &str =
    "[jira]\nsite = \"example.atlassian.net\"\nemail = \"sam@example.com\"\nboard = 9\n";

#[test]
fn a_board_that_can_not_be_saved_does_not_hide_what_is_missing() {
    let other =
        "[jira]\nsite = \"example.atlassian.net\"\nemail = \"alex@example.com\"\nboard = 9\n";
    for (is_broken, saved) in [
        (false, "Your Jira account and your board are saved."),
        (
            true,
            "Your Jira account and your board are saved. The token isn't.",
        ),
    ] {
        let mut world = known();
        if is_broken {
            world.store = Arc::new(MemoryStore::broken());
        }

        let error = set_up_with_a_change(&world, NEW_LOGIN, other, "pay\n");

        let start = format!("{saved} Could not change ");
        assert!(error.starts_with(&start), "{error}");
        assert!(error.ends_with("Then run: cruisectl setup"), "{error}");
        assert_eq!(world.settings(), other);
    }

    let error = set_up_with_a_change(&known(), NEW_LOGIN, BROKEN, "pay\n");
    let start = "It isn't clear what is saved, as your settings can't be read. \
                 There is a mistake in ";
    assert!(error.starts_with(start), "{error}");
    assert!(error.contains("board = 7"), "{error}");
}

#[test]
fn a_repo_that_can_not_be_saved_does_not_hide_what_is_missing() {
    let world = known();
    make_repo(&world, "pay");
    let before = "1\nexample.atlassian.net\nalex@example.com\npay\n~/work\n";

    let error = set_up_with_a_change(&world, before, BROKEN, "PAY\n");

    let start = "It isn't clear what is saved, as your settings can't be read. ";
    assert!(error.starts_with(start), "{error}");
    assert!(
        error.contains("[[repos]]\npath = \"~/work/pay\""),
        "{error}"
    );
}

/// A cancelled step must not call them saved either.
#[test]
fn settings_that_can_not_be_read_are_not_called_saved() {
    let gone = "Your settings have changed meanwhile, so look at what they say.";
    let unreadable = "It isn't clear what is saved, as your settings can't be read. ";
    for (text, said) in [(BROKEN, unreadable), ("mouse = false\n", gone), (SAM, gone)] {
        for before in [
            NEW_LOGIN,
            "1\nexample.atlassian.net\nalex@example.com\npay\n~/work\n",
        ] {
            let world = known();
            make_repo(&world, "pay");

            let error = set_up_with_a_change(&world, before, text, "");

            let start = format!("Setup was cancelled. {said}");
            assert!(error.starts_with(&start), "{error}");
            assert!(!error.contains("Your Jira account"), "{error}");
        }
    }
}

#[test]
fn a_running_engine_hears_of_new_repos() {
    for (answers, is_done) in [("~/work\n\n\n", true), ("~/work\n\n", false)] {
        let world = with_settings(&format!("{JIRA}board = 7\n"));
        world.save("old-token");
        make_repo(&world, "pay");
        make_repo(&world, "web");
        let engine = engine_of(&world, PROTOCOL, 0, Duration::ZERO);

        let outcome = world.run(&["setup"], answers);

        assert_eq!(outcome.result.is_ok(), is_done);
        let heard = engine.join().expect("engine");
        assert_eq!(heard, Some(ToEngine::LoginChanged(Service::Github)));
        let next = "If cruisectl is open, start it again to open shells in the new repos.";
        assert!(outcome.output.contains(next), "{}", outcome.output);
    }

    let world = with_settings(&format!("{JIRA}board = 7\n"));
    world.save("old-token");
    make_repo(&world, "pay");
    let output = world.run(&["setup"], "~/work\n\n").output;
    assert!(!output.contains("start it again"), "none runs: {output}");
}
