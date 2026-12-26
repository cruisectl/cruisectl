//! Each step of the setup is saved at once, so a stop loses only the open one.

use std::os::unix::fs::symlink;

use super::*;

const NEW_LOGIN: &str = "example.atlassian.net\nalex@example.com\n";
const AFTER_LOGIN: &str = "Your Jira account is saved, but not your board.";

fn make_repo(world: &World, name: &str) {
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
         To add more repos, run: cruisectl setup"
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
                To add repos, run: cruisectl setup";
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

    let outcome = world.with(String::new(), "\n", |context| {
        offer(context, &Config::default())
    });

    assert_eq!(outcome.result, Ok(()));
    assert_eq!(world.settings(), settings);
    assert!(world.jira.paths().is_empty());
}
