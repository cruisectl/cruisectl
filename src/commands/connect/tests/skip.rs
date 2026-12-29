//! The setup with another way to talk than lines of text.

use super::script::{Instead, Script};
use super::steps::make_repo;
use super::*;

const NO_JIRA: &str = "Jira isn't connected yet. To connect it, run: cruisectl setup";
const NO_BOARD: &str = "There is no board yet. To choose your board, run: cruisectl setup";
const ALL: &str = "Jira is connected. To see your board, run: cruisectl";

/// Every step of a setup from the start, and what is missing without it.
const STEPS: [(&str, Missing); 17] = [
    ("your answer: In Jira, In issues on GitHub", Missing::Jira),
    ("Your Jira site", Missing::Jira),
    ("Your Jira email", Missing::Jira),
    ("Keyring", Missing::Jira),
    ("Jira API token", Missing::Jira),
    ("JiraLogin", Missing::Jira),
    ("Key of your Jira project", Missing::Board),
    ("JiraBoards", Missing::Board),
    ("your board: Payments, Web", Missing::Board),
    ("Folder to search for your repos", Missing::Repos),
    ("Folders", Missing::Repos),
    ("Repos to add: ~/work/api, ~/work/pay", Missing::Repos),
    ("Jira projects for ~/work/api", Missing::Repo),
    ("Jira projects for ~/work/pay", Missing::Repo),
    ("GitHubLogin", Missing::Nothing),
    // The one for each repo.
    ("GitHubRepo", Missing::Nothing),
    ("GitHubRepo", Missing::Nothing),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Missing {
    Jira,
    Board,
    Repos,
    Repo,
    Nothing,
}

/// With two boards and two repos to choose from.
fn new_user() -> World {
    let mut world = known();
    world.gh = Some("typed-token");
    offer_boards(&world, &["Payments", "Web"]);
    make_repo(&world, "api");
    make_repo(&world, "pay");
    world
}

fn set_up_by(world: &World, script: &mut Script) -> Outcome {
    world.with_talk(Some(script), String::new(), "", set_up)
}

fn count(steps: &[String], start: &str) -> usize {
    steps.iter().filter(|step| step.starts_with(start)).count()
}

#[test]
fn a_setup_can_talk_in_another_way() {
    let world = new_user();
    let mut script = Script::default();

    let outcome = set_up_by(&world, &mut script);

    assert_eq!(outcome.result, Ok(()));
    assert_eq!(outcome.output, "", "nothing goes past the other way");
    let mut asked = script.steps.iter();
    for (start, _) in STEPS {
        let step = asked.next().expect("one more step");
        assert!(step.starts_with(start), "{start}: {step}");
    }
    assert_eq!(script.said.last().map(String::as_str), Some(ALL));
    assert!(world.settings().contains("board = 41\n"));
    assert_eq!(world.settings().matches("[[repos]]").count(), 2);
}

#[test]
fn every_question_can_be_skipped() {
    for (at, (start, missing)) in STEPS.into_iter().enumerate() {
        let world = new_user();
        let mut script = Script::with(Some((at, Instead::Skip)));

        let outcome = set_up_by(&world, &mut script);

        let shown = script.shown();
        assert_eq!(outcome.result, Ok(()), "{start}: {shown}");
        assert!(script.steps[at].starts_with(start), "{start}: {shown}");
        if missing != Missing::Nothing {
            assert_eq!(count(&script.steps, start), 1, "asked again: {shown}");
        }

        let settings = world.settings();
        let has_jira = missing != Missing::Jira;
        assert_eq!(settings.contains("[jira]"), has_jira, "{start}: {settings}");
        let token = has_jira.then_some("typed-token");
        assert_eq!(world.token(Service::Jira).as_deref(), token, "{start}");
        let has_board = has_jira && missing != Missing::Board;
        assert_eq!(settings.contains("board ="), has_board, "{start}");
        let repos = match missing {
            Missing::Repos => 0,
            Missing::Repo => 1,
            _ => 2,
        };
        assert_eq!(settings.matches("[[repos]]").count(), repos, "{start}");
        // GitHub is asked about the repos that are there.
        let has_github = count(&script.steps, "GitHubLogin") == 1;
        assert_eq!(has_github, repos > 0, "{start}: {shown}");

        let said = |text: &str| script.said.iter().any(|said| said == text);
        assert_eq!(said("Saved your board."), has_board, "{start}: {shown}");
        let check = "To check it, run: cruisectl setup";
        let github = format!("GitHub isn't checked yet. {check}");
        assert_eq!(said(&github), start == "GitHubLogin", "{shown}");
        let repo = if at == 15 { "shop/api" } else { "shop/pay" };
        let repo = format!("{repo} isn't checked yet. {check}");
        assert_eq!(said(&repo), start == "GitHubRepo", "{shown}");

        let end = match missing {
            Missing::Jira => NO_JIRA,
            Missing::Board => NO_BOARD,
            _ => ALL,
        };
        assert_eq!(script.said.last().map(String::as_str), Some(end), "{start}");
    }
}

/// The settings know the account already, or the token is in a variable.
#[test]
fn the_token_can_be_skipped_too_if_something_is_there() {
    for (settings, variable, start) in [
        (JIRA, None, "Jira API token"),
        ("", Some((VARIABLE, "env-token")), "Use the token in "),
    ] {
        let mut world = new_user();
        world.write(settings);
        world.env = variable;
        let at = if settings.is_empty() { 4 } else { 1 };
        let mut script = Script::with(Some((at, Instead::Skip)));

        let outcome = set_up_by(&world, &mut script);

        let shown = script.shown();
        assert_eq!(outcome.result, Ok(()), "{shown}");
        assert!(script.steps[at].starts_with(start), "{shown}");
        assert_eq!(count(&script.steps, "JiraLogin"), 0, "{shown}");
        assert_eq!(world.settings().contains("[jira]"), !settings.is_empty());
        assert!(!world.settings().contains("board"), "{shown}");
        assert_eq!(world.token(Service::Jira), None);
        assert_eq!(world.settings().matches("[[repos]]").count(), 2);
        assert_eq!(script.said.last().map(String::as_str), Some(NO_JIRA));
    }
}

/// Then there is no file with settings at the end.
#[test]
fn a_setup_that_saves_nothing_comes_to_its_end() {
    let world = known();
    let work = world.temp.path().join("work");
    std::fs::create_dir_all(work).expect("create");
    let mut script = Script::with(Some((0, Instead::Skip)));

    let outcome = set_up_by(&world, &mut script);

    assert_eq!(outcome.result, Ok(()));
    assert!(!world.paths().config_file.exists());
    assert_eq!(script.said.last().map(String::as_str), Some(NO_JIRA));
}

/// Nobody can say then what is saved.
#[test]
fn settings_that_are_gone_at_the_end_do_not_look_fine() {
    let keys = "[keys]\nundo = [\"U\"]\n";
    let with_board = format!("{JIRA}board = 7\n");
    let (folder, last_repo) = ("Folder to search", "Jira projects for ~/work/pay");
    for (settings, skipped, deleted_at) in [
        // The account and the board were saved.
        ("", None, folder),
        // They were there before.
        (&*with_board, None, folder),
        // Jira is skipped, but there were other settings.
        (keys, Some((0, Instead::Skip)), folder),
        // Jira is skipped, but a repo was saved.
        ("", Some((0, Instead::Skip)), last_repo),
    ] {
        let world = new_user();
        if !settings.is_empty() {
            world.write(settings);
        }
        world.save("typed-token");
        let mut script = Script {
            then: Some((deleted_at, Instead::Skip)),
            delete: Some((deleted_at, world.paths().config_file)),
            ..Script::with(skipped)
        };

        let error = failure(set_up_by(&world, &mut script));

        let shown = script.shown();
        assert!(error.starts_with("Could not read "), "{error}: {shown}");
        assert!(!shown.contains("is connected. To see"), "{shown}");
    }
}

/// Whoever cancels a later step has to know that Jira is missing.
#[test]
fn a_cancelled_step_says_what_was_skipped_before() {
    let world = new_user();
    let cancel_after_skip = |skipped: usize, start: &'static str| {
        let mut script = Script {
            then: Some((start, Instead::Cancel)),
            ..Script::with(Some((skipped, Instead::Skip)))
        };
        failure(set_up_by(&world, &mut script))
    };

    let next = "To go on, run: cruisectl setup";
    assert_eq!(
        cancel_after_skip(4, "Folder"),
        format!("Setup was cancelled. Jira isn't connected yet. {next}")
    );
    assert_eq!(
        cancel_after_skip(4, "Jira projects for ~/work/pay"),
        format!("Setup was cancelled. Jira isn't connected yet, but 1 repo is saved. {next}")
    );
    let missing = "Your Jira account is saved, but not your board.";
    assert_eq!(
        cancel_after_skip(6, "Jira projects"),
        format!("Setup was cancelled. {missing} {next}")
    );

    // Also at the very end.
    for wait in ["GitHubLogin", "GitHubRepo"] {
        for (skipped, missing) in [
            (4, "Jira isn't connected yet, but 2 repos are saved."),
            (6, missing),
        ] {
            world.write("");
            offer_boards(&world, &["Payments", "Web"]);
            let error = cancel_after_skip(skipped, wait);
            let end = format!("{missing} GitHub isn't checked yet. {next}");
            assert_eq!(error, format!("Setup was cancelled. {end}"));
        }
    }

    // The account was there before, but its token wasn't given.
    world.write(JIRA);
    let error = cancel_after_skip(1, "Folder");
    assert_eq!(
        error,
        format!("Setup was cancelled. Jira isn't connected yet. {next}")
    );
}

#[test]
fn every_question_can_be_cancelled() {
    for (at, (start, missing)) in STEPS.into_iter().enumerate() {
        let world = new_user();
        let mut script = Script::with(Some((at, Instead::Cancel)));

        let error = failure(set_up_by(&world, &mut script));

        assert_eq!(script.steps.len(), at + 1, "{start}: {}", script.shown());
        assert!(error.starts_with("Setup was cancelled. "), "{error}");
        if missing == Missing::Nothing {
            let all = "Your Jira account, your board and 2 repos are saved. \
                       GitHub isn't checked yet.";
            assert!(error.contains(all), "{error}");
        }
        if missing == Missing::Jira {
            assert!(error.ends_with("Nothing was written."), "{error}");
            assert_eq!(world.settings(), "");
        } else {
            assert!(error.ends_with("run: cruisectl setup"), "{error}");
        }
    }
}

#[test]
fn only_ticked_repos_are_added() {
    let world = new_user();
    let mut script = Script {
        unticked: Some("~/work/api"),
        ..Script::default()
    };

    let outcome = set_up_by(&world, &mut script);

    assert_eq!(outcome.result, Ok(()));
    assert_eq!(count(&script.steps, "Jira projects for ~/work/api"), 0);
    assert_eq!(world.settings().matches("[[repos]]").count(), 1);
    assert!(world.settings().contains("work/pay\""));
}

/// A no is remembered, but this isn't one.
#[test]
fn a_skipped_offer_comes_again() {
    let world = new_user();
    for _ in 0..2 {
        let mut script = Script::with(Some((0, Instead::Skip)));

        let outcome = world.with_talk(Some(&mut script), String::new(), "", |context| {
            offer(context, &Config::default())
        });

        assert_eq!(outcome.result, Ok(()));
        assert_eq!(script.steps.len(), 1);
        assert!(script.steps[0].starts_with("your first step: "));
        assert_eq!(world.settings(), "");
    }
}

/// Also after a login that failed.
#[test]
fn a_secret_is_never_echoed() {
    for is_known in [true, false] {
        let make = || {
            let world = if is_known { new_user() } else { World::new() };
            if !is_known {
                world.jira.answer_login(rejected());
            }
            world
        };

        let mut script = Script::default();
        let outcome = set_up_by(&make(), &mut script);
        assert_eq!(outcome.result.is_ok(), is_known);
        assert!(count(&script.steps, "Jira API token") >= 1);
        let all = format!("{}{:?}{}", script.shown(), outcome.result, outcome.output);
        assert!(!all.contains("typed-token"), "{all}");

        let world = make();
        let outcome = world.run(&["setup"], &format!("{ANSWERS}\n\n\n\n\n"));
        assert!(outcome.hidden_reads >= 1);
        let all = format!("{}{:?}", outcome.output, outcome.result);
        assert!(all.contains("Jira API token (it is not shown): "), "{all}");
        assert!(!all.contains("typed-token"), "{all}");
    }
}

/// Whoever has repos only wanted to connect Jira.
#[test]
fn a_skipped_account_leads_to_repos_only_if_there_are_none() {
    let repos = "[[repos]]\npath = \"~/work/pay\"\njira_projects = []\nagents = []\n";
    for (settings, is_asked) in [("", true), (repos, false)] {
        let world = new_user();
        world.write(settings);
        let mut script = Script::with(Some((1, Instead::Skip)));

        let outcome = world.with_talk(Some(&mut script), String::new(), "", |context| {
            offer(context, &Config::default())
        });

        assert_eq!(outcome.result, Ok(()));
        assert!(script.steps[1].starts_with("Your Jira site"));
        let has_asked = count(&script.steps, "Folder to search") == 1;
        assert_eq!(has_asked, is_asked, "{}", script.shown());
    }
}

#[test]
fn a_skipped_token_replaces_none() {
    let world = with_settings(JIRA);
    world.save("old-token");
    let mut script = Script::with(Some((0, Instead::Skip)));

    let outcome = world.with_talk(Some(&mut script), String::new(), "", |context| {
        login(context, Service::Jira, false)
    });

    assert_eq!(failure(outcome), super::super::token::NONE);
    assert_eq!(world.token(Service::Jira).as_deref(), Some("old-token"));
}

#[test]
fn a_login_that_is_left_while_jira_is_asked_saves_nothing() {
    for (instead, why) in [
        (Instead::Skip, "This step was left out."),
        (Instead::Cancel, "Setup was cancelled."),
    ] {
        let world = with_settings(JIRA);
        world.save("old-token");
        let mut script = Script::with(Some((1, instead)));

        let outcome = world.with_talk(Some(&mut script), String::new(), "", |context| {
            login(context, Service::Jira, false)
        });

        assert_eq!(script.steps, ["Jira API token", "JiraLogin"]);
        assert_eq!(failure(outcome), format!("{why} Nothing was saved."));
        assert_eq!(world.token(Service::Jira).as_deref(), Some("old-token"));
    }
}
