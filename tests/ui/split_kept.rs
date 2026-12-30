//! The arrangement of the last time.

use cruisectl::domain::{How, ItemRef, PrId, SessionState, Snapshot};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;

use super::detail_support::{REPO, body, pr, session_in, story};
use super::split_support::*;
use super::support::*;

fn start(kept: Option<&str>) -> Split {
    Split::of(before(kept))
}

/// The first screen.
fn before(kept: Option<&str>) -> Ui {
    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(kept));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(with_shells(6))));
    ui
}

/// The last arrangement that was to be kept.
fn kept(split: &mut Split) -> Option<String> {
    let others = std::mem::take(&mut split.others).into_iter();
    let mut kept = others.filter_map(|effect| match effect {
        Effect::KeepPanes(text) => Some(text),
        _ => None,
    });
    kept.next_back()
}

/// Two shells and a story, and a second tab.
fn arranged() -> (Split, String) {
    let mut split = start(None);
    split.open("alpha");
    split.beside('v', "bravo");
    split.list_beside('s');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.beside('t', "coral");
    split.go_to_tab('T');
    split.window("h");
    let text = kept(&mut split).expect("something to keep");
    (split, text)
}

#[test]
fn an_arrangement_survives_a_restart() {
    let (mut before, text) = arranged();
    // The search of the list isn't a part of it.
    let mut after = start(Some(&text));
    assert_eq!(after.ui.text(), before.ui.text());
    assert_eq!(after.titles(), ["alpha", "bravo"]);
    assert!(after.ui.shows("1 Overview"));
    for split in [&mut before, &mut after] {
        split.go_to_tab('t');
        assert_eq!(split.titles(), ["coral"]);
    }
}

/// Only what is there already is shown.
#[test]
fn a_restart_starts_and_types_nothing() {
    let (_, text) = arranged();
    let mut after = start(Some(&text));
    let told = after.told();
    let is_view = |x: &ToEngine| {
        matches!(
            x,
            ToEngine::Open { .. } | ToEngine::Details { .. } | ToEngine::Look { .. }
        )
    };
    assert!(told.iter().all(is_view), "{told:?}");
    assert!(!after.ui.shows("TYPING"));
}

#[test]
fn nothing_is_kept_twice() {
    let (mut split, _) = arranged();
    split.tick();
    split.keys("i");
    assert_eq!(kept(&mut split), None);
}

#[test]
fn the_last_change_is_kept_before_the_end() {
    for (command, end) in [(":qa", Effect::Quit), (":connect", Effect::SetUp)] {
        let mut split = start(None);
        split.tick();
        split.others.clear();
        split.ui.ctrl('w');
        split.ui.keys("v");
        let effects = split.ui.command(command);
        assert!(
            matches!(&effects[..], [Effect::KeepPanes(_), last] if *last == end),
            "{command}: {effects:?}"
        );
    }
}

#[test]
fn a_damaged_arrangement_is_left_out() {
    for text in ["", "{", "[]", "{\"version\":1}", "\u{0}"] {
        let ui = before(Some(text));
        assert!(ui.shows("are damaged"), "{}", ui.text());
        let mut split = Split::of(ui);
        split.open("alpha");
        assert_eq!(split.titles(), ["alpha"]);
        assert!(kept(&mut split).is_some(), "{text:?}");
    }
}

/// Else the newer version would find nothing of its own any more.
#[test]
fn the_arrangement_of_a_newer_version_stays() {
    let ui = before(Some("{\"version\":99,\"what\":\"ever\"}"));
    assert!(ui.shows("Please update."), "{}", ui.text());
    let mut split = Split::of(ui);
    split.open("alpha");
    split.beside('v', "bravo");
    assert_eq!(kept(&mut split), None);
    assert!(split.ui.app.on_end().is_empty());
}

#[test]
fn sessions_and_stories_that_are_gone_leave_the_list() {
    let (_, text) = arranged();
    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&text)));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    let mut data = with_shells(1);
    data.stories.retain(|story| story.key.0 != "PAY-151");
    data.prs.clear();
    data.sessions.clear();
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    ui.command(":agents");
    ui.buffer();
    for effect in ui.app.on_tick(now()) {
        if let Effect::Send(ToEngine::Open { session, .. }) = effect
            && session != id("alpha")
        {
            let why = "This session is not there any more.".into();
            ui.app.on_message(ToUi::Refused { session, why });
        }
    }
    ui.command(":board");
    let mut split = Split::of(ui);
    assert_eq!(split.titles(), ["alpha"], "{}", split.ui.text());
    assert_eq!(split.lists(), 0, "{}", split.ui.text());
    split.keys("ix");
    assert_eq!(split.typed(), text_of(&[("alpha", "x")]));
}

/// Without a place to keep it, nobody is asked to.
#[test]
fn an_app_without_a_place_for_it_keeps_nothing() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    assert_eq!(kept(&mut split), None);
}

/// The key does nothing in the pane until its story is there.
#[test]
fn a_pane_that_waits_for_its_story_offers_no_undo() {
    let mut split = start(None);
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    let text = kept(&mut split).expect("a story to keep");
    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&text)));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    let mut early = with_shells(6);
    early.synced_at = None;
    early.stories.retain(|story| story.key.0 != "PAY-151");
    ui.app.on_message(ToUi::Snapshot(Box::new(early)));
    ui.command(":board");
    assert_eq!(ui.keys("L").len(), 1);

    ui.command(":agents");
    ui.app.on_message(can_undo(1, "PAY-155 to In Progress"));
    let moved = ActionOutcome::Done("Moved PAY-155 to In Progress.".into());
    ui.app.on_message(outcome(1, moved));

    assert!(ui.shows("Loading..."), "{}", ui.text());
    assert_eq!(ui.bottom(), " Moved PAY-155 to In Progress.");
    assert_eq!(ui.keys("u"), []);
}

/// The program after a restart, where a pane showed this item.
pub fn with_pane_of(item: &ItemRef) -> Ui {
    let mut split = start(None);
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    let text = kept(&mut split).expect("a story to keep");
    let json = |item: &ItemRef| serde_json::to_string(item).expect("JSON");
    let closed = text.replace(&json(&story(151)), &json(item));
    assert_ne!(closed, text);

    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&closed)));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    ui
}

/// One that was closed since the last time is in no list. Whether that is so can be
/// told as soon as its own repo was read, whatever the others lack.
#[test]
fn a_pull_request_that_is_gone_leaves_its_pane_once_its_repo_was_read() {
    let mut ui = with_pane_of(&pr(9999));
    let mut data = with_shells(6);
    for repo in &mut data.repos {
        repo.synced_at = None;
        repo.knows_prs = false;
    }
    ui.app.on_message(ToUi::Snapshot(Box::new(data.clone())));
    ui.command(":agents");
    assert!(ui.shows("Loading..."), "{}", ui.text());

    // Its runs may stay unread, for example without the right to them.
    let read = data.repos.iter_mut().find(|repo| repo.id == REPO);
    read.expect("its repo").knows_prs = true;
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));

    assert!(!ui.shows("Loading..."), "{}", ui.text());
}

/// Such as after a new login, when nothing is saved: until GitHub answers, there isn't
/// even a repo.
#[test]
fn a_pane_keeps_its_item_until_the_repos_are_known() {
    for item in [pr(9999), ItemRef::Run(9999)] {
        let mut ui = with_pane_of(&item);
        let answered = with_shells(6);
        let silent = Snapshot {
            repos: Vec::new(),
            github_me: None,
            ..answered.clone()
        };
        ui.app.on_message(ToUi::Snapshot(Box::new(silent)));
        ui.command(":agents");
        assert!(ui.shows("Loading..."), "{}", ui.text());

        ui.app.on_message(ToUi::Snapshot(Box::new(answered)));
        assert!(!ui.shows("Loading..."), "{}", ui.text());
    }
}

/// Either is enough: the login may be unknown, and there may be no repo.
#[test]
fn a_repo_or_the_login_tells_that_github_has_answered() {
    let without_login = Snapshot {
        github_me: None,
        ..with_shells(6)
    };
    let without_repos = Snapshot {
        repos: Vec::new(),
        ..with_shells(6)
    };
    for data in [without_login, without_repos] {
        let mut ui = with_pane_of(&ItemRef::Run(9999));
        ui.app.on_message(ToUi::Snapshot(Box::new(data)));
        ui.command(":agents");
        assert!(!ui.shows("Loading..."), "{}", ui.text());
    }
}

/// It can take long until the item comes, if it ever does.
#[test]
fn a_waiting_pane_says_what_is_wrong() {
    const NO_JIRA: &str = "No connection to Jira yet. Run: cruisectl setup";
    const NO_GITHUB: &str = "No connection to GitHub yet. Run: cruisectl setup";
    const REFUSED: &str = "GitHub doesn't accept your login.";
    let silent = || Snapshot {
        synced_at: None,
        stories: Vec::new(),
        repos: Vec::new(),
        github_me: None,
        ..with_shells(6)
    };
    let unread = || {
        let mut data = with_shells(6);
        for repo in &mut data.repos {
            repo.synced_at = None;
            repo.knows_prs = false;
        }
        data
    };
    let cases = [
        (story(9999), silent(), NO_JIRA, NO_JIRA),
        (
            story(9999),
            silent(),
            "Jira didn't answer in time.",
            "No data from Jira yet.",
        ),
        (pr(9999), silent(), NO_GITHUB, NO_GITHUB),
        (pr(9999), silent(), REFUSED, "No data from GitHub yet."),
        (
            ItemRef::Run(9999),
            unread(),
            REFUSED,
            "GitHub hasn't told about this yet.",
        ),
    ];
    for (item, data, problem, text) in cases {
        let mut ui = with_pane_of(&item);
        let problems = vec![problem.into()];
        let data = Snapshot { problems, ..data };
        ui.app.on_message(ToUi::Snapshot(Box::new(data)));
        ui.command(":agents");

        let area = body(&ui).join("\n");
        assert!(area.contains(text), "{item:?}\n{}", ui.text());
        assert!(!area.contains("Loading..."), "{item:?}\n{}", ui.text());
        // The pane is still the user's to close.
        ui.key(ESC);
        assert!(ui.shows("Running"), "{item:?}\n{}", ui.text());
    }
}

/// The engine tells only the ages if nothing else is new.
#[test]
fn a_run_that_is_gone_leaves_its_pane_also_if_only_the_ages_are_new() {
    let mut ui = with_pane_of(&ItemRef::Run(9999));
    let mut data = with_shells(6);
    data.repos.iter_mut().for_each(|repo| repo.synced_at = None);
    ui.app.on_message(ToUi::Snapshot(Box::new(data.clone())));
    ui.command(":agents");
    assert!(ui.shows("Loading..."), "{}", ui.text());

    let read = data.repos.iter_mut();
    read.for_each(|repo| repo.synced_at = Some(now()));
    ui.app.on_message(ToUi::Synced(data.ages()));

    assert!(!ui.shows("Loading..."), "{}", ui.text());
}

/// The next pane has the focus then, with its story.
#[test]
fn a_run_that_is_gone_leaves_the_story_beside_it_usable() {
    let mut split = start(None);
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.beside('v', "alpha");
    let text = kept(&mut split).expect("something to keep");
    let shell = format!(r#"{{"shell":"{}"}}"#, id("alpha"));
    let gone = text.replace(&shell, r#"{"item":{"Run":9999}}"#);
    assert_ne!(gone, text);

    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&gone)));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    let mut data = with_shells(6);
    data.repos.iter_mut().for_each(|repo| repo.synced_at = None);
    ui.app.on_message(ToUi::Snapshot(Box::new(data.clone())));
    ui.command(":agents");
    assert!(ui.shows("Loading..."), "{}", ui.text());

    let read = data.repos.iter_mut();
    read.for_each(|repo| repo.synced_at = Some(now()));
    ui.app.on_message(ToUi::Synced(data.ages()));
    ui.keys("2");
    assert!(ui.shows("Description"), "{}", ui.text());
}

/// Such as one that was added to the settings a moment ago.
#[test]
fn a_pull_request_of_an_unknown_repo_waits_until_all_were_read() {
    let id = PrId {
        repo: "shop/new".into(),
        number: 1,
    };
    let mut ui = with_pane_of(&ItemRef::Pr(id));
    let mut data = with_shells(6);
    data.repos[1].synced_at = None;
    ui.app.on_message(ToUi::Snapshot(Box::new(data.clone())));
    ui.command(":agents");
    assert!(ui.shows("Loading..."), "{}", ui.text());

    data.repos[1].synced_at = Some(now());
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));

    assert!(!ui.shows("Loading..."), "{}", ui.text());
}

/// Neither shows anything any more. An agent can still come: those of others are read later.
#[test]
fn programs_that_are_over_do_not_come_back() {
    let mut split = start(None);
    split.open("alpha");
    split.beside('v', "bravo");
    split.beside('v', "coral");
    let text = kept(&mut split).expect("something to keep");

    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&text)));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    let mut data = with_shells(3);
    data.shells[0].state = SessionState::Ended(How::Stopped);
    data.shells.remove(1);
    ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    let split = Split::of(ui);
    assert_eq!(split.titles(), ["coral"], "{}", split.ui.text());
    assert_eq!(split.lists(), 0, "{}", split.ui.text());
}

/// The list of the agents of others may only be read later.
#[test]
fn an_agent_comes_back_unless_it_has_ended() {
    let mut split = start(None);
    split.open("alpha");
    split.beside('v', "bravo");
    split.window("v");
    split.pick("claude on PAY-151");
    let text = kept(&mut split).expect("something to keep");
    let number = |snapshot: &Snapshot, change: fn(&mut Snapshot)| {
        let mut data = snapshot.clone();
        change(&mut data);
        let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&text)));
        ui.size = LARGE;
        ui.app.on_message(same_version());
        ui.app.on_message(ToUi::Snapshot(Box::new(data)));
        let split = Split::of(ui);
        split.ui.lines()[10].matches('│').count() + 1
    };
    let data = with_shells(6);
    assert_eq!(number(&data, |_| {}), 3);
    assert_eq!(number(&data, |data| data.sessions.clear()), 3);
    let end = |data: &mut Snapshot| {
        session_in(data, 151).state = SessionState::Ended(How::Stopped);
    };
    assert_eq!(number(&data, end), 2);
}

#[test]
fn if_all_are_over_the_list_is_there() {
    let mut split = start(None);
    split.open("alpha");
    split.beside('v', "bravo");
    let text = kept(&mut split).expect("something to keep");
    let mut ui = Ui::with(App::new(KeyMap::default()).with_kept_panes(Some(&text)));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(with_shells(0))));
    let split = Split::of(ui);
    assert_eq!((split.lists(), split.titles()), (1, vec![]));
}

/// Older versions could show the same twice.
#[test]
fn what_an_older_arrangement_shows_twice_comes_back_once() {
    let mut split = start(None);
    split.open("alpha");
    split.beside('v', "bravo");
    let text = kept(&mut split).expect("something to keep");
    let twice = text.replace(&id("bravo").to_string(), &id("alpha").to_string());
    assert_ne!(twice, text);
    let after = start(Some(&twice));
    assert_eq!(after.titles(), ["alpha"], "{}", after.ui.text());
}
