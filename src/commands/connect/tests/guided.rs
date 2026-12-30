//! What only the whole screen asks: a demo to look around first, and logins, repos and
//! agents to choose from.

use std::os::unix::fs::symlink;
use std::time::Duration;

use super::super::super::background::tests::engine_of;
use super::super::agents::{allow, ready_programs, repos_of};
use super::super::{Next, Offered, offer as offer_first, set_up as set_up_all};
use super::on_screen::{
    DOWN, ENTER, ESC, LEAVE, LOGIN, STOP_THERE, Shown, hang, new_user,
    on_screen as on_large_screen, on_screen_of as on_screen_sized,
};
use super::steps::make_repo;
use super::*;
use crate::ai::Program;
use crate::commands::start::{Settings, ask_first};
use crate::config::TokenFrom;
use crate::protocol::{PROTOCOL, ToEngine};
use crate::secrets::SecretStore;

const HAS_GH: &str = "\n[github]\nlogin = \"gh\"\n";
const NO_AGENT: &str = "No agent was allowed. To choose again, run: cruisectl setup";

fn on_screen<T>(
    world: &World,
    keys: &[&str],
    work: impl FnOnce(&mut Context) -> Result<T, String>,
) -> (Shown, Option<T>) {
    let mut result = None;
    let shown = on_large_screen(world, keys, |context| {
        result = Some(work(context)?);
        Ok(())
    });
    (shown, result)
}

/// The setup when there is a board already. The last question is left with a no.
fn add_more(world: &World, keys: &[&str]) -> (Shown, Option<Next>) {
    on_screen(world, &[keys, &[ESC]].concat(), set_up_all)
}

/// With one board, all the programs and two repos, of which GitHub shows only `pay`.
fn with_everything() -> World {
    let mut world = known();
    world.gh = Some("typed-token");
    world.programs = vec!["claude", "codex"];
    offer_boards(&world, &["Payments"]);
    for name in ["api", "pay"] {
        make_repo(&world, name);
    }
    world
}

/// Everything but the repos is there, and nobody has said yet how to log in to GitHub.
fn with_repos(settings: &str) -> World {
    let world = with_everything();
    world.save("typed-token");
    let repo = |name| format!("[[repos]]\npath = \"~/work/{name}\"\nagents = []\n");
    let (api, pay) = (repo("api"), repo("pay"));
    world.write(&format!("{JIRA}board = 7\n{settings}{api}{pay}"));
    world
}

fn tried(world: &World) -> Vec<TokenFrom> {
    world.tried.borrow().clone()
}

fn agents(world: &World) -> Vec<String> {
    let lines = world.settings();
    let lines = lines.lines().filter(|line| line.starts_with("agents"));
    let lines = lines.map(|line| line.split('#').next().unwrap_or("").trim().to_string());
    lines.collect()
}

#[test]
fn the_demo_needs_no_answer_but_one() {
    let world = World::new();
    let (shown, offered) = on_screen(&world, &[ENTER], |context| {
        offer_first(context, &Config::default())
    });
    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(offered, Some(Offered::Demo));
    assert_eq!(shown.outcome.output, "");
    assert_eq!(world.settings(), "");
    let frame = shown.frame("What do you want to do first?");
    for part in [
        "First start",
        "Jira isn't connected yet.",
        "❯ See a demo with made-up stories",
        "Connect Jira",
        "Show issues of GitHub",
        "Neither, and don't ask again",
        "Not now",
        "The demo needs no account, and :connect leads on from there.",
        "○ Your work",
    ] {
        assert!(frame.contains(part), "{part}:\n{frame}");
    }
    assert!(!frame.contains("step 1"), "it isn't counted:\n{frame}");

    // It is asked again after a look at the demo.
    let (_, settings) = on_screen(&world, &[ENTER], |context| {
        ask_first(context, Settings::default())
    });
    assert!(settings.expect("no error").is_none(), "the demo opens");
}

#[test]
fn the_start_does_not_ask_twice() {
    let started = |world: &World, keys: &[&str]| {
        let (shown, settings) = on_screen(world, keys, |context| {
            let settings = ask_first(context, Settings::default())?;
            assert!(!context.follows_first_setup, "there are no stories");
            Ok(settings)
        });
        assert_eq!(shown.outcome.result, Ok(()));
        settings.flatten().expect("the UI opens");
        shown
    };
    let world = World::new();
    started(&world, &[DOWN, DOWN, DOWN, ENTER]);
    assert!(started(&world, &[]).frames.is_empty(), "once is enough");
    assert_eq!(world.settings(), "");

    // Whoever leaves the question has not answered it.
    let world = World::new();
    started(&world, &[ESC]);
    let again = started(&world, &[DOWN, ENTER, ESC, ESC]);
    let first = |frame: &&String| frame.contains("What do you want to do first?");
    let first = again.frames.iter().filter(first).count();
    assert_eq!(first, 2, "once for each of the two answers");
}

/// The settings were read before the questions.
#[test]
fn the_ui_starts_with_what_was_just_saved() {
    let world = known();
    make_repo(&world, "pay");
    let keys = [
        &[DOWN][..],
        &LOGIN,
        &["pay", ENTER, " ", ENTER, "PAY", ENTER, ESC],
    ]
    .concat();

    let (shown, settings) = on_screen(&world, &keys, |context| {
        ask_first(context, Settings::default())
    });

    assert_eq!(shown.outcome.result, Ok(()));
    let settings = settings.flatten().expect("the UI opens");
    assert_eq!(settings.site.as_deref(), Some("example.atlassian.net"));
    assert_eq!(settings.config.repos.len(), 1);
    assert!(!shown.has("Open your work now?"), "it opens anyway");
    assert!(shown.has("GitHub API token"), "all steps are asked");
}

/// Each step, the keys that take it, and what is in the settings then.
fn steps() -> [(&'static str, Vec<&'static str>, Vec<&'static str>); 5] {
    [
        ("Where are your stories?", LOGIN.to_vec(), vec!["[jira]"]),
        (
            "Key of your Jira project",
            vec!["pay", ENTER],
            vec!["board = "],
        ),
        (
            "Which repos do you want to add?",
            vec![" ", DOWN, " ", ENTER, "PAY", ENTER, "PAY", ENTER],
            vec!["work/api", "work/pay"],
        ),
        (
            "How should cruisectl log in to GitHub?",
            vec![ENTER],
            vec!["login = \"gh\""],
        ),
        (
            "Which repos may Claude Code work on?",
            vec![" ", ENTER, ENTER],
            vec!["agents = [\"claude\"]"],
        ),
    ]
}

#[test]
fn each_step_can_be_skipped_alone() {
    for (skipped, (question, ..)) in steps().iter().enumerate() {
        let world = with_everything();
        let mut keys = Vec::new();
        for (at, (_, answers, _)) in steps().iter().enumerate() {
            let needs = match skipped {
                // No board without Jira.
                0 => at == 1,
                // Neither GitHub nor agents without a repo.
                2 => at > 2,
                _ => false,
            };
            match at {
                _ if needs => {}
                _ if at == skipped => keys.push(ESC),
                _ => keys.extend(answers),
            }
        }
        if skipped > 1 {
            keys.push(ESC);
        }

        let (shown, next) = on_screen(&world, &keys, set_up_all);

        assert_eq!(shown.outcome.result, Ok(()), "{question}");
        assert_eq!(next, Some(Next::End), "{question}");
        shown.frame(question);
        let settings = world.settings();
        for (at, (_, _, saved)) in steps().iter().enumerate() {
            let is_there = match skipped {
                0 => at > 1,
                2 => at < 2,
                _ => at != skipped,
            };
            for part in saved {
                let found = settings.contains(part);
                assert_eq!(found, is_there, "{question}, {part}:\n{settings}");
            }
        }
    }
}

#[test]
fn stopping_anywhere_keeps_what_worked() {
    for (stopped, (question, ..)) in steps().iter().enumerate() {
        let world = with_everything();
        let before = steps();
        let before = before.iter().take(stopped);
        let mut keys: Vec<_> = before.flat_map(|(_, answers, _)| answers.clone()).collect();
        keys.push(STOP_THERE);

        let (shown, next) = on_screen(&world, &keys, set_up_all);

        assert_eq!(next, None, "{question}");
        shown.frame(question);
        let error = failure(shown.outcome);
        assert!(error.starts_with("Setup was cancelled. "), "{error}");
        if stopped > 0 {
            assert!(error.contains("To go on, run: cruisectl setup"), "{error}");
        }
        if stopped > 2 {
            let saved = "Your Jira account, your board and 2 repos are saved.";
            assert!(error.contains(saved), "{error}");
        }
        let settings = world.settings();
        for (at, (_, _, saved)) in steps().iter().enumerate() {
            for part in saved {
                let found = settings.contains(part);
                assert_eq!(found, at < stopped, "{question}, {part}:\n{settings}");
            }
        }
    }
}

#[test]
fn repos_are_found_without_a_question_for_their_folder() {
    let world = with_everything();
    let (shown, _) = on_screen(&world, &[ENTER, ESC, ENTER], set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    let list = shown.frame("Which repos do you want to add?");
    let of_jira = "You need an API token from";
    assert!(shown.frame("Your Jira site").contains(of_jira));
    assert!(!list.contains(of_jira), "that step is over:\n{list}");
    for part in [
        "❯ [ ] ~/work/api",
        "[ ] ~/work/pay",
        "shop/pay",
        "Another folder",
        "Go on without any",
    ] {
        assert!(list.contains(part), "{part}:\n{list}");
    }
    assert!(!shown.has("Folder to search"));
    assert_eq!(world.settings(), "", "none is ticked at first");
    assert!(tried(&world).is_empty(), "there is nothing to ask GitHub");
}

/// Such as a disk of another computer that is off.
#[test]
fn a_search_for_repos_can_be_left() {
    let world = known();
    hang(&world, "work");

    let (shown, _) = on_screen(&world, &[ESC, LEAVE], set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(shown.has("You can add [[repos]] to the file later."));
    assert!(
        !shown.has("Folder to search"),
        "it is this step that was left"
    );
}

/// Nobody can read what is in the folder of the start.
#[test]
fn a_search_that_missed_something_says_so() {
    let gap = "Some folders can't be read, so there may be more repos. To find them, name \
               their folder.";
    for has_repo in [true, false] {
        let world = known();
        if has_repo {
            make_repo(&world, "pay");
        }
        let nowhere = world.temp.path().join("src");
        symlink(world.temp.path().join("gone"), nowhere).expect("link");

        let (shown, _) = on_screen(&world, &[ESC, ESC], set_up_all);

        assert_eq!(shown.outcome.result, Ok(()));
        let question = if has_repo {
            "Which repos do you want to add?"
        } else {
            "Folder to search for your repos"
        };
        let frame = shown.frame(question);
        assert!(frame.contains(gap), "{frame}");
    }
}

#[test]
fn gh_is_not_asked_before_a_yes() {
    let world = with_repos("");
    let before = world.settings();
    // No more repos, no answer about gh, and no agent.
    let (shown, _) = add_more(&world, &[ESC, ESC, ESC]);

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(tried(&world).is_empty());
    // The engine may use the login of gh already, and that has to go on.
    assert_eq!(world.settings(), before);
    assert!(!shown.has("GitHub isn't connected."));
    let frame = shown.frame("Which repos may Claude Code work on?");
    assert!(frame.contains("– GitHub      skipped"), "{frame}");

    let world = with_repos("");
    let (shown, _) = add_more(&world, &[ESC, ENTER, ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(tried(&world), [TokenFrom::Gh]);
    assert!(world.settings().ends_with(HAS_GH), "{}", world.settings());
    let frame = shown.frame("Which repos may Claude Code work on?");
    let reached = "! GitHub      connected as alex, but 1 repo can't be read";
    assert!(frame.contains(reached), "{frame}");

    // The settings say it by now.
    let (shown, _) = add_more(&world, &[ESC, ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    assert!(!shown.has("How should cruisectl log in"));
}

/// An engine that runs hears of the repos at once, and the next start asks nothing. Without
/// a login in the settings, both would use the one of gh.
#[test]
fn a_new_repo_never_comes_without_a_login() {
    let one = [ESC, " ", DOWN, " ", ENTER, "PAY", ENTER];
    let both = [&one[..], &["PAY", ENTER]].concat();
    for (keys, repos) in [
        ([&one[..], &[STOP_THERE]].concat(), 1),
        ([&both[..], &[STOP_THERE]].concat(), 2),
        ([&both[..], &[ESC, ESC]].concat(), 2),
    ] {
        let world = with_everything();
        let (_, _) = on_screen(&world, &keys, set_up_all);
        assert!(tried(&world).is_empty());
        let settings = world.settings();
        let first = "[github]\nlogin = \"own\"\n\n[[repos]]";
        assert!(settings.starts_with(first), "{settings}");
        assert_eq!(settings.matches("[[repos]]").count(), repos);

        // Nobody has answered it yet.
        let (shown, _) = on_screen(&world, &[ESC, ESC, ESC, ESC], set_up_all);
        assert_eq!(shown.outcome.result, Ok(()));
        shown.frame("How should cruisectl log in to GitHub?");
    }
}

#[test]
fn a_new_repo_changes_no_login_that_is_in_use() {
    let one = [ESC, " ", ENTER, "PAY", ENTER, STOP_THERE];
    let api = "[[repos]]\npath = \"~/work/api\"\nagents = []\n";
    for settings in ["[github]\nlogin = \"gh\"\n", api] {
        let world = with_everything();
        world.write(settings);
        let (_, _) = on_screen(&world, &one, set_up_all);
        let now = world.settings();
        assert!(now.starts_with(settings), "{now}");
        assert!(now.contains("jira_projects = [\"PAY\"]"), "{now}");
        assert!(!now.contains("own"), "{now}");
    }
}

#[test]
fn a_repo_is_left_out_if_the_login_can_not_be_saved() {
    let world = with_everything();
    world.write("# mine\n");
    let file = world.paths().config_file;
    let only_read = std::fs::Permissions::from_mode(0o400);
    std::fs::set_permissions(file, only_read).expect("chmod");

    let keys = [ESC, " ", ENTER, "PAY", ENTER];
    let (shown, _) = on_screen(&world, &keys, set_up_all);

    let error = failure(shown.outcome);
    let next = "Set login = \"own\" below [github].\n\nThen run: cruisectl setup";
    assert!(error.ends_with(next), "{error}");
    assert_eq!(world.settings(), "# mine\n");
}

/// It was only a look at the question for the token.
#[test]
fn a_token_that_nobody_typed_changes_nothing() {
    for gh in [Some("typed-token"), None] {
        let mut world = with_repos("");
        world.gh = gh;
        let before = world.settings();
        let choose = if gh.is_some() {
            &[DOWN, ENTER][..]
        } else {
            &[]
        };
        // First nothing at all, then away.
        let empty = [&[ESC], choose, &[ENTER]].concat();
        let again = if gh.is_some() { &[ENTER][..] } else { &[] };
        let keys = [&empty[..], again, &[ESC, ESC]].concat();

        let (shown, _) = add_more(&world, &keys);

        assert_eq!(shown.outcome.result, Ok(()));
        assert_eq!(world.settings(), before);
        assert!(shown.has("Please type or paste the token."));
        assert_eq!(shown.has("How should cruisectl log in"), gh.is_some());
        assert!(tried(&world).is_empty());
    }
}

#[test]
fn a_wait_for_github_can_be_left() {
    let mut world = with_repos("");
    world.gh = Some("typed-token; sleep 5");
    let (shown, _) = add_more(&world, &[ESC, ENTER, LEAVE, ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    let frame = shown.frame("Which repos may Claude Code work on?");
    assert!(frame.contains("– GitHub      not checked"), "{frame}");
}

#[test]
fn a_token_for_github_is_tested_and_saved() {
    let world = with_repos("");
    let keys = [
        &[ESC, DOWN, ENTER][..],
        &["made-up-one", ENTER],
        // The question comes back with the reason, and the arrow is where it was.
        &[ENTER, "typed-token", ENTER, ESC],
    ]
    .concat();

    let (shown, _) = add_more(&world, &keys);

    assert_eq!(shown.outcome.result, Ok(()));
    let settings = world.settings();
    assert!(settings.contains("login = \"own\""), "{settings}");
    assert_eq!(world.token(Service::Github).as_deref(), Some("typed-token"));
    let asked = shown.frame("GitHub API token");
    for part in [
        "https://github.com/settings/tokens",
        "GitHub didn't accept this login. The token may be wrong or expired. Create a new one \
         at https://github.com/settings/tokens. You can try again here.",
    ] {
        assert!(asked.contains(part), "{part}:\n{asked}");
    }
    assert!(!shown.has("cruisectl login github"));
    assert_eq!(tried(&world), [TokenFrom::Own; 2]);
    assert!(shown.has("GitHub is connected as alex, with your own token."));
    let all = shown.frames.concat() + &shown.outcome.output;
    for part in ["made-up-one", "typed-token"] {
        assert!(!all.contains(part), "{part}");
    }

    // It is there by now, so nobody has to type it again.
    let without = settings.replace(&HAS_GH.replace("gh", "own"), "");
    world.write(&without);
    let keys = [ESC, DOWN, ENTER, ESC];
    let (shown, _) = add_more(&world, &keys);
    assert_eq!(shown.outcome.result, Ok(()));
    assert!(!shown.has("GitHub API token"));
    assert!(shown.has("with your own token."));
}

/// The question is there again, so nobody needs the command.
#[test]
fn a_wrong_token_names_no_command_in_another_profile_either() {
    let world = with_repos("");
    let keys = [ESC, DOWN, ENTER, "made-up-one", ENTER, ESC, ESC, ESC];

    let (shown, _) = on_screen(&world, &keys, |context| {
        context.flags = " --profile work".into();
        set_up_all(context)
    });

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(shown.has("https://github.com/settings/tokens. You can try again here."));
    assert!(!shown.has("cruisectl login github"));
}

#[test]
fn wrong_tokens_for_github_do_not_go_on_forever() {
    let world = with_repos("");
    let before = world.settings();
    let wrong = ["made-up-one", ENTER];
    let again = [ENTER, "made-up-one", ENTER];
    let keys = [&[ESC, DOWN, ENTER][..], &wrong, &again, &again, &[ESC]].concat();

    let (shown, _) = add_more(&world, &keys);

    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(world.token(Service::Github), None);
    assert_eq!(tried(&world).len(), 3);
    assert_eq!(world.settings(), before, "what worked before still does");
    assert!(shown.has("then run: cruisectl login github"));
    let frame = shown.frame("Which repos may Claude Code work on?");
    assert!(frame.contains("– GitHub      not connected"), "{frame}");
}

/// Only wrong tokens can lock the user out, and gh may be logged in by now.
#[test]
fn gh_can_be_tried_again_and_again() {
    let mut world = with_repos("");
    world.gh = Some("made-up-one");
    let keys = [ESC, ENTER, ENTER, ENTER, ENTER, ESC, ESC];

    let (shown, _) = add_more(&world, &keys);

    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(tried(&world), [TokenFrom::Gh; 4]);
    assert!(world.settings().ends_with(HAS_GH), "it was a yes");
}

/// Without gh there is only one way.
#[test]
fn without_gh_the_token_is_asked_for_at_once() {
    let mut world = with_repos("");
    world.gh = None;
    let keys = [ESC, "typed-token", ENTER, ESC];

    let (shown, _) = add_more(&world, &keys);

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(!shown.has("How should cruisectl log in"));
    assert_eq!(tried(&world), [TokenFrom::Own]);
    assert_eq!(world.token(Service::Github).as_deref(), Some("typed-token"));
}

#[test]
fn a_login_in_the_settings_that_fails_can_be_changed() {
    // There is no token of the user, and gh is there.
    let world = with_repos("[github]\nlogin = \"own\" # mine\n");
    let (shown, _) = add_more(&world, &[ESC, ENTER, ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    let settings = world.settings();
    assert!(settings.contains("login = \"gh\" # mine\n"), "{settings}");
    assert_eq!(tried(&world), [TokenFrom::Gh]);

    // GitHub doesn't know this login of gh. Nobody has taken back the yes for it.
    let mut world = with_repos("[github]\nlogin = \"gh\"\n");
    world.gh = Some("made-up-one");
    let (shown, _) = add_more(&world, &[ESC, ESC, ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    let asked = shown.frame("How should cruisectl log in to GitHub?");
    assert!(asked.contains("GitHub is not connected yet."), "{asked}");
    assert!(world.settings().contains("login = \"gh\"\n"));
}

#[test]
fn a_token_for_github_that_is_not_saved_is_said() {
    let mut world = with_repos("");
    world.store = Arc::new(MemoryStore::broken());
    let keys = [ESC, DOWN, ENTER, "typed-token", ENTER, ESC];

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    let frame = shown.frame("Which repos may Claude Code work on?");
    let reached = "! GitHub   connected as alex, but the token isn't saved";
    assert!(frame.contains(reached), "{frame}");
    assert!(frame.contains("CRUISECTL_GITHUB_TOKEN"), "{frame}");
}

/// Such as one that was revoked. It is tried once, and then the user can type another one.
#[test]
fn a_saved_token_for_github_that_fails_can_be_replaced() {
    let world = with_repos("[github]\nlogin = \"own\"\n");
    let old = crate::secrets::github::entry("github.com", &Secret::new("made-up-one"));
    world.store.set(Service::Github, &old).expect("save");
    // The arrow is on the way that failed.
    let keys = [ESC, ENTER, "typed-token", ENTER, ESC];

    let (shown, _) = add_more(&world, &keys);

    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(tried(&world), [TokenFrom::Own, TokenFrom::Own]);
    assert_eq!(world.token(Service::Github).as_deref(), Some("typed-token"));
    let asked = shown.frame("How should cruisectl log in to GitHub?");
    assert!(
        asked.contains("GitHub didn't accept this login."),
        "{asked}"
    );
}

#[test]
fn a_token_for_another_host_is_not_sent() {
    let world = with_repos("[github]\nhost = \"example.ghe.com\"\nlogin = \"own\"\n");
    let on_host = "github = \"shop/pay\"\nagents = []";
    world.write(&world.settings().replace("agents = []", on_host));
    let other = crate::secrets::github::entry("github.com", &Secret::new("typed-token"));
    world.store.set(Service::Github, &other).expect("save");

    let (shown, _) = add_more(&world, &[ESC, DOWN, ENTER, ESC, ESC]);

    assert_eq!(shown.outcome.result, Ok(()));
    let asked = shown.frame("How should cruisectl log in to GitHub?");
    let why = "The token in your keyring is for another host.";
    assert!(asked.contains(why), "{asked}");
    assert!(tried(&world).is_empty());
    let asked = shown.frame("GitHub API token");
    assert!(
        asked.contains("https://example.ghe.com/settings/tokens"),
        "{asked}"
    );
    assert!(!shown.has("https://github.com/settings"));
    assert!(shown.has("GitHub isn't connected. To connect it, run: cruisectl setup"));
}

#[test]
fn a_running_engine_hears_of_the_answer_about_github() {
    let world = with_repos("");
    let engine = engine_of(&world, PROTOCOL, 0, Duration::ZERO);

    let (shown, _) = add_more(&world, &[ESC, ENTER, ESC]);

    assert_eq!(shown.outcome.result, Ok(()));
    let heard = engine.join().expect("engine");
    assert_eq!(heard, Some(ToEngine::LoginChanged(Service::Github)));
}

/// The rest works all the same.
#[test]
fn an_answer_that_can_not_be_saved_is_said() {
    let world = with_repos("");
    let file = world.paths().config_file;
    let only_read = std::fs::Permissions::from_mode(0o400);
    std::fs::set_permissions(file, only_read).expect("chmod");

    let (shown, _) = add_more(&world, &[ESC, ENTER, " ", ENTER, ENTER]);

    assert_eq!(shown.outcome.result, Ok(()));
    assert!(shown.has("Set login = \"gh\" below [github]."));
    assert!(shown.has("GitHub is connected as alex, with the login of gh."));
    assert!(shown.has("Add \"claude\" to \"agents\" of the repo in ~/work/api"));
    assert!(shown.has(NO_AGENT));
}

#[test]
fn no_agent_is_allowed_without_a_tick() {
    let world = with_repos("[github]\nlogin = \"gh\"\n");
    let (shown, _) = add_more(&world, &[ESC, ENTER, ENTER]);
    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(agents(&world), ["agents = []", "agents = []"]);
    assert!(shown.has(NO_AGENT));
    let asked = shown.frame("Which repos may Claude Code work on?");
    for part in [
        "[ ] shop/api",
        "[ ] shop/pay",
        "~/work/pay",
        "It sends their code to Anthropic, or the service you logged in to.",
        "Other AI programs then get no stories of that repo any more.",
        "Go on without any",
    ] {
        assert!(asked.contains(part), "{part}:\n{asked}");
    }
    assert!(!asked.contains("Another folder"), "{asked}");

    let keys = [ESC, DOWN, " ", ENTER, " ", ENTER];
    let (shown, _) = add_more(&world, &keys);
    assert_eq!(shown.outcome.result, Ok(()));
    let allowed = ["agents = [\"codex\"]", "agents = [\"claude\"]"];
    assert_eq!(agents(&world), allowed);
    assert!(shown.has("Claude Code may work on shop/pay."));
    assert!(shown.has("Codex may work on shop/api."));
    assert!(!shown.has(NO_AGENT));

    // Every repo has somebody by now.
    let (shown, _) = add_more(&world, &[ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    assert!(!shown.has("Which repos may"));
}

/// A tick is a yes to that, so it stays where everything else gives way.
#[test]
fn who_gets_the_code_is_there_in_every_window() {
    for size in [(40, 12), (40, 15), (60, 19), (80, 22), (80, 24)] {
        let world = with_everything();
        world.save("typed-token");
        let repo = |at| {
            make_repo(&world, &format!("r{at}"));
            format!("[[repos]]\npath = \"~/work/r{at}\"\nagents = []\n")
        };
        let repos: String = (0..9).map(repo).collect();
        world.write(&format!("{JIRA}board = 7\n{HAS_GH}{repos}"));

        let keys = [ESC, "\t\t\t\t", " ", ESC, ESC];
        let shown = on_screen_sized(size, &world, &keys, |context| set_up_all(context).map(drop));

        assert_eq!(shown.outcome.result, Ok(()));
        let asked = shown.frames.iter();
        let asked: Vec<_> = asked.filter(|it| it.contains("Which repos may")).collect();
        assert!(asked.len() > 5);
        for frame in asked {
            let words: Vec<_> = frame.split_whitespace().collect();
            let text = "It sends their code to Anthropic, or the service you logged in to.";
            assert!(words.join(" ").contains(text), "{size:?}:\n{frame}");
            assert!(frame.contains('❯'), "{frame}");
            // How many there are, unless the question fills its rows.
            assert!(frame.contains(" of 9") || size.0 < 80, "{frame}");
        }
        assert!(shown.has("❯ [x] shop/r4"), "{size:?}");
    }
}

/// Somebody edits the settings while the question waits. The yes was for something else.
#[test]
fn a_yes_for_an_agent_counts_only_for_what_was_shown() {
    let world = with_repos("");
    let before = world.settings();
    let outcome = world.with(String::new(), "", |context| {
        let mut repos = repos_of(&current(context)?, context.home);
        world.write(&before.replacen("[]", "[\"opencode: made/up\"]", 1));
        allow(context, Program::Claude, &mut repos[0])
    });

    assert_eq!(outcome.result, Ok(()));
    let said = "Your settings have changed meanwhile, so Claude Code may not work on shop/api yet. \
                To choose again, run: cruisectl setup\n";
    assert_eq!(outcome.output, said);
    assert!(!world.settings().contains("claude"));
}

/// Whoever has repos only wanted to connect Jira.
#[test]
fn a_start_with_repos_asks_only_for_jira() {
    let world = with_repos("");
    let settings = world.settings().replace(&format!("{JIRA}board = 7\n"), "");
    world.write(&settings);
    let keys = [&[DOWN], &LOGIN[..], &["pay", ENTER]].concat();

    let (shown, offered) = on_screen(&world, &keys, |context| {
        let config = current(context)?;
        let offered = offer_first(context, &config)?;
        assert!(context.follows_first_setup);
        Ok(offered)
    });

    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(offered, Some(Offered::Asked));
    assert!(shown.has("step 2 of 2"));
    assert!(tried(&world).is_empty());
}

/// Two agents for the same repo, whose code is in two folders.
#[test]
fn an_agent_is_allowed_in_every_folder_of_a_repo() {
    let world = with_repos("[github]\nlogin = \"gh\"\n");
    let copy = world.temp.path().join("copies/pay/.git");
    std::fs::create_dir_all(&copy).expect("create");
    let config = "[remote \"origin\"]\n\turl = git@github.com:Shop/Pay.git\n";
    std::fs::write(copy.join("config"), config).expect("write");
    let more = "[[repos]]\npath = \"~/copies/pay\"\nagents = []\n\
                [[repos]]\npath = \"~/gone\"\ngithub = \"shop/pay\"\nagents = []\n";
    world.write(&(world.settings() + more));

    let keys = [ESC, DOWN, " ", ENTER, DOWN, " ", ENTER];
    let (shown, _) = add_more(&world, &keys);

    assert_eq!(shown.outcome.result, Ok(()));
    let both = "agents = [\"claude\", \"codex\"]";
    assert_eq!(agents(&world), ["agents = []", both, both, both]);
    let asked = shown.frame("Which repos may Codex work on?");
    assert!(
        asked.contains("~/work/pay, ~/copies/pay, ~/gone"),
        "{asked}"
    );
}

#[test]
fn a_repo_with_an_agent_in_one_of_its_folders_is_not_offered() {
    let world = with_repos("[github]\nlogin = \"gh\"\n");
    let gone = "[[repos]]\npath = \"~/gone\"\ngithub = \"shop/pay\"\nagents = [\"claude\"]\n";
    world.write(&(world.settings() + gone));

    let (shown, _) = add_more(&world, &[ESC, ESC]);

    assert_eq!(shown.outcome.result, Ok(()));
    let asked = shown.frame("Which repos may Claude Code work on?");
    assert!(
        asked.contains("shop/api") && !asked.contains("shop/pay"),
        "{asked}"
    );
}

#[test]
fn only_agents_that_can_start_are_offered() {
    let mut world = with_repos("[github]\nlogin = \"gh\"\n");
    world.programs = vec!["opencode"];
    let (shown, _) = add_more(&world, &[ESC]);
    assert_eq!(shown.outcome.result, Ok(()));
    assert!(!shown.has("Which repos may"));
    let model = "OpenCode needs a model. To let it work on a repo, name one in the settings: \
                 agents = [\"opencode: service/model\"]";
    assert!(shown.has(model));
    assert!(shown.has(NO_AGENT));

    world.programs = vec!["opencode", "copilot"];
    let (shown, _) = add_more(&world, &[ESC, ESC]);
    assert!(shown.has("Which repos may GitHub Copilot CLI work on?"));

    world.programs = Vec::new();
    std::fs::remove_dir_all(world.temp.path().join("bin")).expect("remove");
    let (shown, _) = add_more(&world, &[ESC, ESC]);
    assert!(shown.has("No program was found that can work as an agent."));

    let outcome = world.with(String::new(), "", |context| {
        assert_eq!(ready_programs(context, None)?, []);
        Ok(())
    });
    let slow = "Your disk didn't say in time which agents are installed. To try again, run: \
                cruisectl setup\n";
    assert_eq!(outcome.output, slow);
}

#[test]
fn the_work_opens_after_a_yes() {
    for (key, wanted) in [
        (ENTER, Next::Work { is_first: true }),
        (ESC, Next::End),
        ("n\r", Next::End),
    ] {
        let world = new_user();
        let keys = [&LOGIN[..], &["pay", ENTER, ENTER, ESC, key]].concat();
        let (shown, next) = on_screen(&world, &keys, set_up_all);
        assert_eq!(shown.outcome.result, Ok(()));
        assert_eq!(next, Some(wanted));
        let asked = shown.frame("Open your work now?");
        for part in [
            "step 6 of 6",
            "– GitHub      needs a repo",
            "– Agents      needs a repo",
        ] {
            assert!(asked.contains(part), "{part}:\n{asked}");
        }
        let end = "To see your board, run: cruisectl";
        assert_eq!(shown.has(end), wanted == Next::End);
    }

    let world = new_user();
    let keys = [&LOGIN[..], &["pay", ENTER, ENTER, ESC, STOP_THERE]].concat();
    let (shown, _) = on_screen(&world, &keys, set_up_all);
    let saved = "Setup was cancelled. Your Jira account and your board are saved.";
    assert_eq!(failure(shown.outcome), saved);
}

/// Whoever comes from the open UI only wanted to add something.
#[test]
fn the_work_opens_after_more_was_added_too() {
    for (key, wanted) in [(ENTER, Next::Work { is_first: false }), (ESC, Next::End)] {
        let world = with_repos("[github]\nlogin = \"gh\"\n");
        let (shown, next) = on_screen(&world, &[ESC, ESC, key], set_up_all);
        assert_eq!(shown.outcome.result, Ok(()));
        assert_eq!(next, Some(wanted));
        let asked = shown.frame("Open your work now?");
        assert!(asked.contains("step 4 of 4"), "{asked}");
        let end = "To see your board, run: cruisectl";
        assert_eq!(shown.has(end), wanted == Next::End);
    }

    let world = with_repos("[github]\nlogin = \"gh\"\n");
    let (shown, _) = on_screen(&world, &[ESC, ESC, STOP_THERE], set_up_all);
    let saved = "Your Jira account, your board and 2 repos are saved.";
    assert_eq!(
        failure(shown.outcome),
        format!("Setup was cancelled. {saved}")
    );
}

/// These stories were there before, only the token is new.
#[test]
fn a_new_token_is_no_first_setup() {
    let world = with_settings(&format!("{JIRA}board = 7\n"));
    let keys = ["typed-token", ENTER, ESC, ENTER];
    let (shown, next) = on_screen(&world, &keys, set_up_all);
    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(next, Some(Next::Work { is_first: false }));
}

/// The UI would have nothing to show but this problem.
#[test]
fn no_work_is_offered_without_a_token_that_can_be_read() {
    let mut world = with_repos("[github]\nlogin = \"gh\"\n");
    world.store = Arc::new(MemoryStore::broken());
    let (shown, _) = on_screen(&world, &[ESC, ESC], set_up_all);
    assert!(failure(shown.outcome).starts_with("Your Jira token can't be read."));
    assert!(
        !shown
            .frames
            .iter()
            .any(|frame| frame.contains("Open your work"))
    );
}

#[test]
fn a_repo_that_has_an_agent_needs_no_other() {
    let world = with_repos("[github]\nlogin = \"gh\"\n");
    let settings = world.settings().replace("board = 7\n", "");
    world.write(&settings.replace("agents = []", "agents = [\"claude\"]"));

    let (shown, _) = on_screen(&world, &["pay", ENTER, ESC, ESC], set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    let asked = shown.frame("Open your work now?");
    let done = "✓ Agents      every repo has one already";
    assert!(asked.contains(done), "{asked}");
}

/// The UI opens right after it and asks GitHub by itself.
#[test]
fn lines_of_text_ask_at_the_start_only_what_they_always_did() {
    let world = with_everything();
    let input = "2\nexample.atlassian.net\nalex@example.com\npay\n~/work\nAPI\nPAY\n";
    let outcome = world.with(String::new(), input, |context| {
        assert_eq!(offer_first(context, &Config::default())?, Offered::Asked);
        Ok(())
    });

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert!(tried(&world).is_empty());
    let home = world.temp.path().display().to_string();
    insta::assert_snapshot!(outcome.output.replace(&home, "HOME"));
}

/// The engine says the same later, with a way on.
#[test]
fn lines_of_text_say_once_that_github_is_not_connected() {
    let mut world = with_repos("[github]\nlogin = \"gh\"\n");
    world.gh = None;
    let outcome = world.with(String::new(), "\n", |context| set_up_all(context).map(drop));
    assert_eq!(outcome.result, Ok(()));
    let said = outcome.output.matches("GitHub is").count();
    assert_eq!(said, 1, "{}", outcome.output);
    assert!(!outcome.output.contains("GitHub isn't connected."));
}
