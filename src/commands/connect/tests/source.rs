//! Where the stories are: the question, and the way to issues of GitHub.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::super::super::background::tests::engine_of;
use super::super::{Next, Offered, offer as offer_first, set_up as set_up_all};
use super::issues::{issues_of, project_of, with_issues};
use super::on_screen::{
    BACK, DOWN, ENTER, ESC, LEAVE, STOP_THERE, Shown, UP, on_screen as on_large_screen,
    on_screen_of,
};
use super::script::{Instead, Script};
use super::steps::make_repo;
use super::*;
use crate::commands::start::{Settings, ask_first};
use crate::protocol::{PROTOCOL, ToEngine};

const QUESTION: &str = "Where are your stories?";
const REPOS: &str = "Which repos have your stories as issues?";
const PROJECT: &str = "Do you use a Project? Type its address, or its owner and number.";
const NEXT: &str = "To see your issues, run: cruisectl\n";
const NO_ISSUES: &str = "Your settings don't say yet whose issues to show. To choose them, run: \
    cruisectl setup";
const PAY: &str = "[issues]\nrepos = [\"shop/pay\"]\n";
/// From the first question to that about the repos to add.
const GITHUB: [&str; 2] = [DOWN, ENTER];

/// Without settings, but with a login of gh and a folder for each of `api`, `pay` and `web`.
/// GitHub doesn't show `shop/api`, and the issues of `shop/web` are switched off.
fn new_on_github() -> World {
    let mut world = known();
    world.gh = Some("typed-token");
    world.programs = vec!["claude"];
    with_issues(&world);
    world.github.fake.edit(|data| {
        let known = std::mem::take(data);
        *data = known.page("/repos/shop/web", json!({"name": "web"}));
    });
    for name in ["api", "pay", "web"] {
        make_repo(&world, name);
    }
    world
}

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

fn issues_in(world: &World) -> String {
    let settings = world.settings();
    let start = settings.find("[issues]").unwrap_or(settings.len());
    settings[start..].into()
}

fn by_script(world: &World, script: &mut Script) -> Outcome {
    world.with_talk(Some(script), String::new(), "", set_up)
}

#[test]
fn whoever_has_a_source_is_not_asked_for_it() {
    let with_board = format!("{JIRA}board = 7\n");
    for settings in [JIRA, &with_board, PAY] {
        let world = with_settings(settings);
        world.save("typed-token");

        let outcome = world.run(&["setup"], "pay\n\n\n");

        assert_eq!(outcome.result, Ok(()), "{settings}");
        assert!(!outcome.output.contains(QUESTION), "{}", outcome.output);
    }
}

#[test]
fn leaving_the_question_goes_on_without_jira() {
    let world = new_on_github();

    let (shown, next) = on_screen(&world, &[ESC, ESC], set_up_all);

    assert_eq!((shown.outcome.result, next), (Ok(()), Some(Next::End)));
    let end = "Jira isn't connected yet. To connect it, run: cruisectl setup\n";
    assert!(shown.outcome.output.ends_with(end));
    assert_eq!(world.settings(), "");
}

#[test]
fn a_stop_at_the_question_writes_nothing() {
    let world = new_on_github();
    let (shown, _) = on_screen(&world, &[STOP_THERE], set_up_all);
    let frame = shown.frame(QUESTION);
    assert_eq!(frame.matches(QUESTION).count(), 1, "{frame}");
    assert!(frame.contains("❯ In Jira"), "{frame}");
    assert!(frame.contains("  In issues on GitHub"), "{frame}");
    let said = "Setup was cancelled. Nothing was written.";
    assert_eq!(failure(shown.outcome), said);
    assert!(!world.paths().config_file.exists());
}

/// All that lines of text say and ask on this way.
#[test]
fn lines_of_text_lead_to_the_issues() {
    let world = new_on_github();
    let input = "2\n~/work\n\nshop/8\nhttps://github.com/orgs/shop/projects/7/views/1\n";

    let outcome = world.run(&["setup"], input);

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert_eq!(outcome.hidden_reads, 0);
    let saved = format!("{PAY}project = \"shop/7\"\n");
    assert_eq!(issues_in(&world), saved);
    assert_eq!(world.settings().matches("[[repos]]").count(), 3);
    assert!(outcome.output.ends_with(NEXT), "{}", outcome.output);
    insta::assert_snapshot!(outcome.output);
}

#[test]
fn nothing_is_asked_for_jira_on_the_way_to_the_issues() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        // The repos to add, the login of gh, the issues, no Project, and no agent.
        &[
            " ", DOWN, " ", DOWN, " ", ENTER, ENTER, ENTER, ENTER, ESC, ESC,
        ],
    ]
    .concat();

    let (shown, next) = on_screen(&world, &keys, set_up_all);

    assert_eq!((&shown.outcome.result, next), (&Ok(()), Some(Next::End)));
    assert_eq!(issues_in(&world), PAY);
    let first = shown.frames.iter().position(|x| x.contains("● Repos"));
    let later = shown.frames[first.expect("asked")..].concat() + &shown.outcome.output;
    assert!(!later.contains("Jira"), "{later}");
    let frame = shown.frame("Open your work now?");
    for part in [
        "First start",
        "✓ Repos       3 repos added",
        "! GitHub      connected as alex, but 1 repo can't be read",
        "✓ Issues      of 1 repo",
        "Your work   you choose now",
        "step 5 of 5",
    ] {
        assert!(frame.contains(part), "{part}:\n{frame}");
    }
    assert!(shown.outcome.output.ends_with(NEXT));
}

#[test]
fn the_readable_ones_of_the_added_repos_are_ticked() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[" ", DOWN, " ", DOWN, " ", ENTER, ENTER, STOP_THERE],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    let frame = shown.frame(REPOS);
    for part in [
        "❯ [ ] shop/api   can't be read",
        "[x] shop/pay",
        "[ ] shop/web   can't be read",
        "Another repo",
        "The issues of shop/web can't be read: Issues are switched off.",
    ] {
        assert!(frame.contains(part), "{part}:\n{frame}");
    }
    let said = shown.outcome.output.clone() + &shown.frames.concat();
    assert!(!said.contains("The issues of shop/api"), "that was said");
    let saved = "3 repos are saved, but not yet whose issues to show.";
    let next = "To go on, run: cruisectl setup";
    assert_eq!(
        failure(shown.outcome),
        format!("Setup was cancelled. {saved} {next}")
    );
}

/// Whoever has no folder of a repo here can still see issues.
#[test]
fn a_repo_without_a_folder_can_be_named() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, "shop/pya", ENTER],
        // What was typed is still there.
        &[BACK, BACK, "ay", ENTER, ENTER, ENTER],
    ]
    .concat();

    let (shown, next) = on_screen(&world, &keys, set_up_all);

    assert_eq!(
        (&shown.outcome.result, next),
        (&Ok(()), Some(Next::Work { is_first: true }))
    );
    let wrong = shown
        .frame("The issues of shop/pya can't be read: Not found, or your login may not see it.");
    assert!(wrong.contains(REPOS), "{wrong}");
    assert!(
        wrong.contains("Correct it, or enter it again to take it as it is."),
        "{wrong}"
    );
    assert_eq!(issues_in(&world), PAY);
}

#[test]
fn a_name_that_is_entered_twice_is_taken() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, "shop/web, shop/pay", ENTER, ENTER],
        &["shop/8", ENTER, ENTER, ESC],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    let saved = "[issues]\nrepos = [\"shop/web\", \"shop/pay\"]\nproject = \"shop/8\"\n";
    assert_eq!(issues_in(&world), saved);
    let frame = shown.frame("Open your work now?");
    let end = "! Issues      of 2 repos and a Project, but not all can be read";
    assert!(frame.contains(end), "{frame}");
}

#[test]
fn a_project_that_can_not_be_read_is_not_called_fine() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, "shop/pay", ENTER, "shop/8", ENTER, ENTER, ESC],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    let end = "! Issues      of 1 repo and a Project, but not all can be read";
    assert!(shown.frame("Open your work now?").contains(end));
}

#[test]
fn another_repo_joins_the_list_and_counts_once() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        // Only pay is added.
        &[DOWN, " ", ENTER, ENTER],
        &[DOWN, ENTER, "https://github.com/Shop/Pay", ENTER],
        &[DOWN, ENTER, "shop/web", ENTER, ENTER],
        &[ENTER, ENTER, ESC, ESC],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    let frame = shown.frame(REPOS);
    assert!(frame.contains("[x] shop/web   can't be read"), "{frame}");
    assert_eq!(frame.matches("[x]").count(), 2, "{frame}");
    let saved = "[issues]\nrepos = [\"shop/pay\", \"shop/web\"]\n";
    assert_eq!(issues_in(&world), saved);
    let end = "! Issues      of 2 repos, but not all can be read";
    assert!(shown.frame("Open your work now?").contains(end));
}

/// The user may have switched the issues on meanwhile.
#[test]
fn a_repo_of_the_list_is_asked_for_again_if_it_is_named() {
    for is_on_by_then in [true, false] {
        let world = new_on_github();
        let asked = AtomicUsize::new(0);
        world.github.fake.edit(|data| {
            let known = std::mem::take(data);
            *data = known.answers("Issues", move |_| {
                let is_on = is_on_by_then && asked.fetch_add(1, Ordering::Relaxed) > 0;
                issues_of("web", is_on)
            });
        });
        let keys = [
            &GITHUB[..],
            // Only web is added.
            &[DOWN, DOWN, " ", ENTER, ENTER],
            &[DOWN, ENTER, "shop/web", ENTER, STOP_THERE],
        ]
        .concat();

        let (shown, _) = on_screen(&world, &keys, set_up_all);

        let frame = shown.frame(REPOS);
        assert_eq!(frame.contains("[x] shop/web"), is_on_by_then, "{frame}");
        let is_unread = frame.contains("shop/web   can't be read");
        assert_eq!(is_unread, !is_on_by_then, "{frame}");
        let again = "Correct it, or enter it again to take it as it is.";
        assert_eq!(frame.contains(again), !is_on_by_then, "{frame}");
    }
}

#[test]
fn lines_of_text_keep_their_suggestion_after_a_mistake() {
    let world = new_on_github();
    for (mistake, is_read) in [("pay", false), ("shop/pya", true)] {
        world.write("");

        let outcome = world.run(&["setup"], &format!("2\n~/work\n{mistake}\n\n\n"));

        assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
        assert_eq!(issues_in(&world), PAY, "{mistake}: {}", outcome.output);
        let is_said = outcome
            .output
            .contains("The issues of shop/pya can't be read");
        assert_eq!(is_said, is_read);
    }
}

/// Such as issues that were switched on, or a right that was added.
#[test]
fn a_name_that_is_entered_again_is_checked_again() {
    let world = new_on_github();
    let asked = AtomicUsize::new(0);
    let looked = AtomicUsize::new(0);
    world.github.fake.edit(|data| {
        let known = std::mem::take(data);
        *data = known
            .answers("Issues", move |_| {
                issues_of("web", asked.fetch_add(1, Ordering::Relaxed) > 0)
            })
            .answers("ProjectFields", move |_| {
                project_of(looked.fetch_add(1, Ordering::Relaxed) > 0)
            });
    });
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, "shop/web", ENTER, ENTER],
        &["shop/7", ENTER, ENTER, ESC],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    let frame = shown.frame("Open your work now?");
    assert!(
        frame.contains("✓ Issues      of 1 repo and a Project\n"),
        "{frame}"
    );
}

/// The user doesn't have to wait, but then nobody knows it.
#[test]
fn what_nobody_waited_for_is_not_called_fine() {
    let pay: &[&str] = &["shop/pay", ENTER, LEAVE, "shop/7", ENTER, ESC];
    let project: &[&str] = &["shop/pay", ENTER, "shop/7", ENTER, LEAVE, ESC];
    for (slow, keys) in [("Issues", pay), ("ProjectFields", project)] {
        let world = new_on_github();
        world.github.fake.edit(|data| {
            let known = std::mem::take(data);
            *data = known.answers(slow, move |_| {
                std::thread::sleep(Duration::from_secs(2));
                match slow {
                    "Issues" => issues_of("pay", true),
                    _ => project_of(true),
                }
            });
        });
        let keys = [&GITHUB[..], &[ESC, ENTER], keys].concat();

        let (shown, _) = on_screen(&world, &keys, set_up_all);

        assert_eq!(shown.outcome.result, Ok(()));
        let frame = shown.frame("Open your work now?");
        let end = "! Issues      of 1 repo and a Project, but not all are checked";
        assert!(frame.contains(end), "{frame}");
    }
}

#[test]
fn the_list_says_what_nobody_has_checked() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        // Only pay is added, and nobody waits for the look at its issues.
        &[DOWN, " ", ENTER, ENTER, DOWN, ENTER, "shop/web", ENTER],
        &[ENTER, STOP_THERE],
    ]
    .concat();
    let (shown, _) = on_screen(&world, &keys, set_up_all);
    assert!(!shown.frame(REPOS).contains("not checked"));

    let mut world = new_on_github();
    world.gh = None;
    let keys = [&GITHUB[..], &[DOWN, " ", ENTER, ESC, STOP_THERE]].concat();
    let (shown, _) = on_screen(&world, &keys, set_up_all);
    let frame = shown.frame(REPOS);
    assert!(frame.contains("[x] shop/pay   not checked"), "{frame}");
}

/// A Project needs one more right than all the rest.
#[test]
fn the_token_for_issues_can_read_a_project() {
    let mut world = new_on_github();
    world.gh = None;
    let keys = [&GITHUB[..], &[ESC, STOP_THERE]].concat();
    let (shown, _) = on_screen(&world, &keys, set_up_all);
    let frame = shown.frame("GitHub API token").replace("\n ", "");
    let scopes = "with the scopes repo and read:org, and project if you use a Project, at";
    assert!(frame.contains(scopes), "{frame}");

    // Nothing else needs it.
    let mut world = with_settings(&format!(
        "{JIRA}board = 7\n[[repos]]\npath = \"~/work/pay\"\n"
    ));
    make_repo(&world, "pay");
    world.save("typed-token");
    world.gh = None;
    let (shown, _) = on_screen(&world, &[ESC, STOP_THERE], set_up_all);
    let frame = shown.frame("GitHub API token").replace("\n ", "");
    assert!(
        frame.contains("with the scopes repo and read:org at"),
        "{frame}"
    );
}

/// The way of the issues asks for none.
#[test]
fn whoever_goes_back_to_jira_hears_of_repos_without_projects() {
    let missing = |folders: &str| {
        format!(
            "Your settings name no Jira project for {folders}, so cruisectl doesn't know \
             which stories belong there. To change that, name the projects in \
             jira_projects below its path, like this: jira_projects = [\"PAY\"]"
        )
    };
    let repo =
        |name: &str, projects: &str| format!("[[repos]]\npath = \"~/work/{name}\"\n{projects}\n");
    let bare = [repo("api", ""), repo("pay", "jira_projects = []")].concat();
    let named = repo("web", "jira_projects = [\"WEB\"]");

    let world = new_on_github();
    let input = "1\nexample.atlassian.net\nalex@example.com\npay\n\n";
    world.write(&(bare.clone() + &named));
    let first = world.run(&["setup"], input);
    assert_eq!(first.result, Ok(()), "{}", first.output);
    let said = missing("~/work/api and ~/work/pay");
    assert_eq!(first.output.matches(&said).count(), 1, "{}", first.output);

    let more = bare.clone() + &named.replace("web", "gone") + &repo("web", "") + &repo("shop", "");
    for (settings, said) in [
        (repo("pay", ""), Some("~/work/pay")),
        (more, Some("~/work/api, ~/work/pay, ~/work/web and 1 more")),
        (named, None),
    ] {
        for name in ["gone", "shop"] {
            make_repo(&world, name);
        }
        world.write(&settings);
        let outcome = world.run(&["setup"], input);
        let is_said = outcome.output.contains("no Jira project for");
        assert_eq!(is_said, said.is_some(), "{}", outcome.output);
        if let Some(folders) = said {
            let said = missing(folders);
            assert!(outcome.output.contains(&said), "{}", outcome.output);
        }
    }

    // The first start doesn't ask for more repos, but the stories need them too.
    world.write(&bare);
    let config = Config::load_at(&world.paths().config_file, Some(world.temp.path()));
    let config = config.expect("valid");
    let outcome = world.with(String::new(), &input.replacen('1', "2", 1), |context| {
        offer_first(context, &config).map(drop)
    });
    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    let said = missing("~/work/api and ~/work/pay");
    assert!(outcome.output.contains(&said), "{}", outcome.output);
}

/// The setup has written the line already, and a second one would break the settings.
#[test]
fn what_the_setup_says_about_projects_can_be_done() {
    let world = new_on_github();
    // It stops at the question for a Project, so that no issues are saved yet.
    let first = world.run(&["setup"], "2\n~/work\n\n");
    assert!(first.result.is_err(), "{}", first.output);
    assert_eq!(issues_in(&world), "");
    let input = "1\nexample.atlassian.net\nalex@example.com\npay\n\n";
    let second = world.run(&["setup"], input);
    assert!(
        second.output.contains("name the projects in jira_projects"),
        "{}",
        second.output
    );

    let settings = world.settings();
    let config = Config::parse(&settings, Some(world.temp.path())).expect("valid");
    assert!(!config.repos.is_empty());
    let lines = settings.matches("\njira_projects = []\n").count();
    assert_eq!(lines, config.repos.len(), "{settings}");
    let changed = settings.replace("jira_projects = []", "jira_projects = [\"PAY\"]");
    let config = Config::parse(&changed, Some(world.temp.path())).expect("valid");
    assert!(
        config
            .repos
            .iter()
            .all(|repo| repo.jira_projects == ["PAY"])
    );
}

#[test]
fn an_empty_answer_skips_the_repos_with_issues() {
    let world = new_on_github();
    let keys = [&GITHUB[..], &[ESC, ENTER, ENTER]].concat();
    let (shown, next) = on_screen(&world, &keys, set_up_all);
    assert_eq!((&shown.outcome.result, next), (&Ok(()), Some(Next::End)));
    assert!(shown.frames.concat().contains(REPOS));

    let lines = world.run(&["setup"], "2\n\n\n");
    assert_eq!(lines.result, Ok(()), "{}", lines.output);
    assert!(lines.output.contains("(Enter to skip)"), "{}", lines.output);

    for said in [shown.frames.concat(), lines.output] {
        assert!(!said.contains("Type the owner and the name"), "{said}");
    }
    assert_eq!(issues_in(&world), "");
}

/// Otherwise it would count as fine.
#[test]
fn a_repo_that_nobody_waited_for_is_checked_once_it_is_named() {
    let world = new_on_github();
    let asked = AtomicUsize::new(0);
    world.github.fake.edit(|data| {
        let known = std::mem::take(data);
        *data = known.answers("Issues", move |about| {
            let is_web = about["name"] == "web";
            if is_web && asked.fetch_add(1, Ordering::Relaxed) == 0 {
                std::thread::sleep(Duration::from_secs(2));
            }
            issues_of("web", !is_web)
        });
    });
    let keys = [
        &GITHUB[..],
        // Only pay is added.
        &[DOWN, " ", ENTER, ENTER],
        &[DOWN, ENTER, "shop/web", ENTER, LEAVE],
        &[DOWN, DOWN, ENTER, "shop/web", ENTER, STOP_THERE],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    assert!(shown.has("[x] shop/web   not checked"));
    let said = "The issues of shop/web can't be read: Issues are switched off.";
    let frame = shown.frame(REPOS);
    assert!(frame.contains(said), "{frame}");
}

#[test]
fn a_project_does_not_hide_a_repo_that_can_not_be_read() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, "shop/web", ENTER, ENTER, "shop/7", ENTER, ESC],
    ]
    .concat();
    let (shown, _) = on_screen(&world, &keys, set_up_all);
    let end = "! Issues      of 1 repo and a Project, but not all can be read";
    assert!(shown.frame("Open your work now?").contains(end));
}

/// It could be a token.
#[test]
fn what_is_no_name_does_not_stay_on_the_screen() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, "made-up-one", ENTER, "shop/pay", ENTER],
        &["made-up-two", ENTER, "shop/7", ENTER, ESC],
    ]
    .concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    for help in [
        "Type the owner and the name of each repo, like shop/pay, or its address.",
        "Type the owner and the number of the Project, like shop/7, or its address.",
    ] {
        let mut frames = shown.frames.iter();
        let frame = frames.find(|frame| frame.contains(help)).expect(help);
        assert!(!frame.contains("made-up"), "{frame}");
    }
    assert!(!shown.outcome.output.contains("made-up"));
}

#[test]
fn whoever_chooses_no_issues_can_do_it_later() {
    let world = new_on_github();
    for left in [&[ESC][..], &[DOWN, " ", ENTER]] {
        world.write("");
        let keys = [&GITHUB[..], &[" ", DOWN, " ", ENTER, ENTER], left, &[ESC]].concat();

        let (shown, next) = on_screen(&world, &keys, set_up_all);

        assert_eq!((&shown.outcome.result, next), (&Ok(()), Some(Next::End)));
        assert_eq!(issues_in(&world), "");
        let frame = shown.frame("Which repos may").to_string();
        assert!(!frame.contains("✓ Issues"), "{frame}");
        let output = shown.outcome.output;
        assert!(output.ends_with(&format!("{NO_ISSUES}\n")), "{output}");
        assert!(!shown.frames.concat().contains(PROJECT));
    }
}

/// Then the names can only be saved as they are.
#[test]
fn without_github_the_names_are_saved_unchecked() {
    let mut world = new_on_github();
    world.gh = None;
    let keys = [
        &GITHUB[..],
        &[ESC, ENTER, ESC, "shop/pya", ENTER, "shop/7", ENTER],
    ]
    .concat();

    let (shown, next) = on_screen(&world, &keys, set_up_all);

    assert_eq!((&shown.outcome.result, next), (&Ok(()), Some(Next::End)));
    let saved = "[issues]\nrepos = [\"shop/pya\"]\nproject = \"shop/7\"\n";
    assert_eq!(issues_in(&world), saved);
    let output = &shown.outcome.output;
    let unchecked = "Nobody has checked on GitHub yet whether these names are right. To check \
        them, run: cruisectl setup\n";
    assert!(output.contains(unchecked), "{output}");
    assert!(!output.contains(NEXT), "{output}");
    assert!(!shown.has("Open your work now?"));
}

/// The engine takes the login of gh as soon as there are issues, unless the settings say
/// something else.
#[test]
fn issues_do_not_open_the_login_of_gh_without_a_yes() {
    let world = new_on_github();
    let keys = [&GITHUB[..], &[ESC, ESC, "shop/pay", ENTER, ENTER]].concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    assert_eq!(shown.outcome.result, Ok(()));
    let settings = world.settings();
    assert_eq!(settings, format!("[github]\nlogin = \"own\"\n\n{PAY}"));
    assert!(world.tried.borrow().is_empty());
}

/// Whoever has a repo there already has used some login so far.
#[test]
fn a_login_that_is_in_use_stays_open() {
    let world = new_on_github();
    let settings = "[[repos]]\npath = \"~/work/pay\"\n";
    world.write(settings);
    let config = Config::load_at(&world.paths().config_file, Some(world.temp.path()));
    let config = config.expect("valid");
    let keys = [DOWN, DOWN, ENTER, ESC, ENTER, ENTER];

    let (shown, _) = on_screen(&world, &keys, |context| offer_first(context, &config));

    assert_eq!(shown.outcome.result, Ok(()));
    assert_eq!(world.settings(), format!("{settings}\n{PAY}"));
}

#[test]
fn issues_that_are_there_already_can_be_opened_at_once() {
    let mut world = with_settings(&format!("{PAY}\n[github]\nlogin = \"gh\"\n"));
    world.gh = Some("typed-token");
    with_issues(&world);
    for (key, next, is_named) in [
        (ENTER, Next::Work { is_first: false }, false),
        (ESC, Next::End, true),
    ] {
        let (shown, after) = on_screen(&world, &[ESC, key], set_up_all);

        assert_eq!((&shown.outcome.result, after), (&Ok(()), Some(next)));
        assert!(!shown.has(REPOS), "the settings say it");
        assert_eq!(shown.outcome.output.ends_with(NEXT), is_named);
    }
}

#[test]
fn a_first_start_without_a_choice_brings_no_stories() {
    let world = new_on_github();
    let keys = [DOWN, DOWN, ENTER, ESC, ENTER, ESC];
    let (shown, _) = on_screen(&world, &keys, |context| {
        ask_first(context, Settings::default())?;
        assert!(!context.follows_first_setup);
        Ok(())
    });
    assert_eq!(shown.outcome.result, Ok(()));
    assert!(shown.has(REPOS));
    assert_eq!(issues_in(&world), "");
}

/// The UI opens anyway afterwards, so nothing asks for that.
#[test]
fn the_first_start_leads_to_the_issues_too() {
    let world = new_on_github();
    let keys = [
        &[DOWN, DOWN, ENTER][..],
        &[DOWN, " ", ENTER, ENTER, ENTER, ENTER, ESC],
    ]
    .concat();

    let (shown, settings) = on_screen(&world, &keys, |context| {
        let settings = ask_first(context, Settings::default())?;
        assert!(context.follows_first_setup);
        Ok(settings)
    });

    assert_eq!(shown.outcome.result, Ok(()));
    let settings = settings.flatten().expect("the UI opens");
    let issues = settings.config.issues.expect("the issues");
    assert_eq!(issues.repos, ["shop/pay"]);
    assert!(!shown.has(QUESTION), "that was the first one already");
    assert!(!shown.has("Open your work now?"));
}

/// Whoever has repos only wanted to say where the stories are.
#[test]
fn a_first_start_with_repos_asks_only_for_the_issues() {
    let world = new_on_github();
    let settings = "[[repos]]\npath = \"~/work/pay\"\n\n[github]\nlogin = \"gh\"\n";
    world.write(settings);
    let config = Config::load_at(&world.paths().config_file, Some(world.temp.path()));
    let config = config.expect("valid");

    let (shown, offered) = on_screen(&world, &[DOWN, DOWN, ENTER, ENTER, ENTER], |context| {
        offer_first(context, &config)
    });

    assert_eq!(
        (&shown.outcome.result, offered),
        (&Ok(()), Some(Offered::Asked))
    );
    assert_eq!(world.settings(), format!("{settings}\n{PAY}"));
    let frame = shown.frame(PROJECT);
    assert!(frame.contains("step 2 of 2"), "{frame}");
}

/// Another window or an editor can write an account between the question and the answer.
#[test]
fn an_account_that_appears_meanwhile_stops_the_way_to_the_issues() {
    let world = new_on_github();
    world.write(JIRA);
    let (shown, offered) = on_screen(&world, &[DOWN, DOWN, ENTER], |context| {
        offer_first(context, &Config::default())
    });
    assert_eq!(
        (shown.outcome.result, offered),
        (Ok(()), Some(Offered::Asked))
    );
    assert_eq!(world.settings(), JIRA);
}

/// It reads the settings only when it hears of a change.
#[test]
fn a_running_engine_hears_of_the_issues() {
    let world = new_on_github();
    let engine = engine_of(&world, PROTOCOL, 0, Duration::ZERO);

    let outcome = world.run(&["setup"], "2\n\nshop/pay\n\n");

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert_eq!(world.settings(), PAY, "the login stays as it is");
    let heard = engine.join().expect("engine");
    assert_eq!(heard, Some(ToEngine::LoginChanged(Service::Github)));
}

/// How each step of this way starts, and how many repos are saved before it.
const STEPS: [(&str, usize); 13] = [
    ("your answer: ", 0),
    ("Folder to search", 0),
    ("Folders", 0),
    ("Repos to add", 0),
    ("GitHubLogin", 3),
    // The code of each repo, and then the issues of those whose code can be read.
    ("GitHubRepo", 3),
    ("GitHubRepo", 3),
    ("GitHubRepo", 3),
    ("GitHubRepo", 3),
    ("GitHubRepo", 3),
    ("Repos whose issues", 3),
    ("Your Project on GitHub", 3),
    ("GitHubRepo", 3),
];

#[test]
fn every_question_on_the_way_to_the_issues_can_be_cancelled() {
    for (at, (start, repos)) in STEPS.into_iter().enumerate() {
        let world = new_on_github();
        let mut script = Script {
            wants_issues: true,
            ..Script::with(Some((at, Instead::Cancel)))
        };

        let error = failure(by_script(&world, &mut script));

        assert_eq!(script.steps.len(), at + 1, "{start}: {}", script.shown());
        assert!(script.steps[at].starts_with(start), "{}", script.shown());
        let saved = match (at, repos) {
            (0, _) => "Nothing was written.",
            (_, 0) => "Your settings don't say yet whose issues to show.",
            _ => "3 repos are saved, but not yet whose issues to show.",
        };
        let is_said = error.starts_with(&format!("Setup was cancelled. {saved}"));
        assert!(is_said, "{start}: {error}");
        let settings = world.settings();
        assert_eq!(settings.matches("[[repos]]").count(), repos, "{start}");
        assert!(!settings.contains("[issues]"), "{start}");
    }
}

#[test]
fn every_question_on_the_way_to_the_issues_can_be_skipped() {
    for (at, (start, ..)) in STEPS.into_iter().enumerate().skip(1) {
        let world = new_on_github();
        let mut script = Script {
            wants_issues: true,
            ..Script::with(Some((at, Instead::Skip)))
        };

        let outcome = by_script(&world, &mut script);

        let shown = script.shown();
        assert_eq!(outcome.result, Ok(()), "{start}: {shown}");
        assert!(!shown.contains("Jira projects"), "{start}: {shown}");
        let is_left_out = start == "Repos whose issues";
        let has_issues = issues_in(&world).starts_with(PAY);
        assert_eq!(has_issues, !is_left_out, "{start}: {shown}");
        let has_project = issues_in(&world).contains("shop/7");
        let is_named = !is_left_out && start != "Your Project on GitHub";
        assert_eq!(has_project, is_named, "{start}: {shown}");
        let end = match start {
            _ if is_left_out => NO_ISSUES,
            "GitHubLogin" => {
                "Nobody has checked on GitHub yet whether these names are right. To check \
                 them, run: cruisectl setup"
            }
            _ => NEXT.trim(),
        };
        assert_eq!(script.said.last().map(String::as_str), Some(end), "{start}");
    }
}

/// In the usual size of a terminal.
#[test]
fn a_usual_window_has_room_for_the_issues() {
    let world = new_on_github();
    let keys = [
        &GITHUB[..],
        &[" ", DOWN, " ", DOWN, " ", ENTER, ENTER, UP, STOP_THERE],
    ]
    .concat();

    let shown = on_screen_of((80, 24), &world, &keys, set_up);

    insta::assert_snapshot!("where_the_stories_are", shown.frame(QUESTION));
    insta::assert_snapshot!("whose_issues", shown.frame(REPOS));
}

#[test]
fn the_token_is_nowhere_on_the_way_to_the_issues() {
    let world = new_on_github();
    let keys = [&GITHUB[..], &[ESC, ENTER, "shop/pay", ENTER, ENTER, ESC]].concat();

    let (shown, _) = on_screen(&world, &keys, set_up_all);

    let all = format!("{:?}{}", shown.outcome.result, shown.outcome.output);
    let all = all + &shown.frames.concat() + &world.settings();
    assert!(all.contains("connected as alex"));
    assert!(!all.contains("typed-token"), "{all}");
}
