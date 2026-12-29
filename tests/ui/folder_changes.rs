//! What an agent has changed in its work folder, in the Changes tab of a story that has no pull
//! request yet.

use cruisectl::domain::folder_changes::{FolderChanges, FolderOwner};
use cruisectl::domain::put_aside::FirstOf;
use cruisectl::domain::work::{Phase, Step};
use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;
use insta::assert_snapshot;
use jiff::SignedDuration;
use uuid::Uuid;

use super::detail_support::*;
use super::support::*;
use super::works_support::{id, one, works_in};

const NEW: &str = "src/http/limit.rs";
const OLD: &str = "src/http/mod.rs";
/// Only in the new file.
const INSIDE: &str = "pub struct RateLimit";
const OTHER_REPO: &str = "shop/web";

fn owner() -> FolderOwner {
    FolderOwner::Session(Uuid::from_u128(151))
}

fn changes() -> Ui {
    tab(snapshot(), story(151), "4")
}

fn changed(change: impl Fn(&mut FolderChanges)) -> Ui {
    tab_with(snapshot(), story(151), "4", folder(change))
}

fn folder(change: impl Fn(&mut FolderChanges)) -> impl Fn(&mut Content) {
    move |content| {
        if let Content::FolderChanges(Some(found)) = content {
            change(found);
        }
    }
}

fn first_of(names: &[&str], total: usize) -> FirstOf<String> {
    FirstOf {
        first: names.iter().map(|name| (*name).into()).collect(),
        total,
    }
}

/// Answers the open question.
fn tell(ui: &mut Ui, seconds: i64, answer: Result<Content, &str>) {
    let at = now() + SignedDuration::from_secs(seconds);
    let (ask, at) = ui.looks_for(at).expect("a question");
    assert!(matches!(at, Subject::FolderChanges(_)), "{at:?}");
    let answer = answer.map(Box::new).map_err(String::from);
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

/// The agent on PAY-151 and another one on it, in another repo.
fn two_folders() -> Snapshot {
    with(|s| {
        let first = session_in(s, 151).clone();
        s.sessions.push(Session {
            id: Uuid::from_u128(9),
            repo: OTHER_REPO.into(),
            since: first.since - SignedDuration::from_mins(5),
            ..first
        });
    })
}

#[test]
fn a_story_without_a_pull_request_shows_what_its_agent_has_changed() {
    let mut ui = changes();
    ui.size = (80, 45);
    assert_snapshot!(ui.text());
    ui.size = (120, 30);
    assert_snapshot!("wide", ui.text());
}

#[test]
fn it_is_read_again_while_it_is_open() {
    let mut ui = changes();
    let later = |seconds| now() + SignedDuration::from_secs(seconds);

    assert_eq!(ui.looks_for(later(29)), None);
    let (_, at) = ui.looks_for(later(30)).expect("a question");
    assert_eq!(at, Subject::FolderChanges(owner()));
}

#[test]
fn the_cursor_stays_on_its_line_while_the_agent_goes_on() {
    let mut ui = changes();
    ui.click(INSIDE);
    let line = cursor(&ui);

    let mut content = look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    folder(|found| {
        found.changes.files.remove(1);
        found.changes.head = Sha("0123abc".into());
    })(&mut content);
    tell(&mut ui, 30, Ok(content));

    assert!(!ui.shows(OLD), "{}", ui.text());
    assert_eq!(cursor(&ui), line);
}

/// The lines could be others by now.
#[test]
fn a_selection_ends_when_the_files_change() {
    let mut ui = changes();
    ui.click(INSIDE);
    ui.keys("Vj");
    let same = look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    tell(&mut ui, 30, Ok(same.clone()));
    assert!(ui.shows("2 lines selected"), "{}", ui.text());

    let mut other = same;
    folder(|found| found.changes.files[1].added = 9)(&mut other);
    tell(&mut ui, 60, Ok(other));
    assert!(!ui.shows("selected"), "{}", ui.text());
}

#[test]
fn a_folder_that_cannot_be_read_is_not_called_unchanged() {
    let mut ui = detail(snapshot(), story(151));
    ui.keys("4");
    assert!(ui.shows("Loading"), "{}", ui.text());
    tell(&mut ui, 0, Err("The work folder can't be read."));

    assert!(ui.shows("The work folder can't be read."), "{}", ui.text());
    assert!(!ui.shows("Nothing has changed"), "{}", ui.text());
    assert!(!ui.shows("no work folder"), "{}", ui.text());

    // What was there before says how old it is.
    let mut ui = changes();
    tell(&mut ui, 180, Err("The work folder can't be read."));
    for minutes in [3, 4] {
        let at = now() + SignedDuration::from_mins(minutes);
        let text = lines(&ui.buffer_at(at)).join("\n");
        let age = format!("This is from {minutes}m ago.");
        assert!(text.contains(&age), "{text}");
        assert!(text.contains(INSIDE), "{text}");
    }
}

#[test]
fn a_missing_folder_and_one_without_changes_are_told_apart() {
    let none = tab_with(snapshot(), story(151), "4", |content| {
        *content = Content::FolderChanges(None);
    });
    assert!(none.shows("No pull request yet."), "{}", none.text());
    assert!(none.shows("There is no work folder"), "{}", none.text());
    assert!(!none.shows("Nothing has changed"), "{}", none.text());
    // Then the key is about the story, as on the other tabs.
    assert!(none.hints().contains("Edit"), "{}", none.text());

    let same = changed(|found| found.changes.files.clear());
    assert!(same.shows("Nothing has changed"), "{}", same.text());
    assert!(!same.shows("There is no work folder"), "{}", same.text());
}

#[test]
fn files_that_were_left_out_are_named() {
    let some = changed(|found| found.left_out = first_of(&[".env", "a\u{1b}[31mb"], 5));
    let text = some.text();
    assert!(text.contains(".env"), "{text}");
    assert!(text.contains("and 3 more"), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(text.contains(INSIDE), "{text}");

    // Then something has changed.
    let only = changed(|found| {
        found.changes.files.clear();
        found.left_out = first_of(&[".env"], 1);
    });
    assert!(only.shows(".env"), "{}", only.text());
    assert!(!only.shows("Nothing has changed"), "{}", only.text());
}

#[test]
fn the_name_of_the_branch_is_made_safe() {
    let ui = changed(|found| found.branch = "one\u{202e}two".into());
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());
    assert!(ui.shows("one"), "{}", ui.text());
}

/// Neither GitHub nor the browser has these files.
#[test]
fn a_file_without_lines_does_not_send_the_user_to_github() {
    let bodies = [
        (ChangeBody::TooLarge, "The change is too large."),
        (ChangeBody::Binary, "The file is binary."),
        (ChangeBody::NoPatch, "No line of text is different"),
        (ChangeBody::Unreadable, "can't be read"),
        (ChangeBody::OnlyRenamed, "The name changed"),
    ];
    for (body, why) in bodies {
        let ui = changed(|found| found.changes.files[0].body = body.clone());
        let text = ui.text();
        assert!(ui.shows(why), "{text}");
        assert!(
            !text.contains("GitHub") && !text.contains("browser"),
            "{text}"
        );
    }
    let cut = changed(|found| found.changes.is_cut = true);
    let text = cut.text();
    assert!(cut.shows("There are more files."), "{text}");
    assert!(
        !text.contains("GitHub") && !text.contains("browser"),
        "{text}"
    );
}

#[test]
fn files_fold_with_the_key_and_the_mouse() {
    let mut ui = changes();
    ui.click(INSIDE);
    ui.key(ENTER);
    assert!(!ui.shows(INSIDE), "{}", ui.text());
    assert_eq!(cursor(&ui), format!("❯▸ {NEW}   new   +14 -0"));

    ui.double_click(&format!("▸ {NEW}"));
    assert!(ui.shows(INSIDE), "{}", ui.text());

    // A search sees all of it.
    ui.double_click(&format!("▾ {NEW}"));
    assert!(!ui.shows(INSIDE), "{}", ui.text());
    ui.keys("/RateLimit");
    ui.key(ENTER);
    assert!(ui.shows(INSIDE), "{}", ui.text());
}

#[test]
fn lines_can_be_copied() {
    let mut ui = changes();
    ui.click(INSIDE);
    ui.keys("Vj");
    let effects = ui.keys("y");
    let code = "pub struct RateLimit {\n    per_minute: u32,";
    assert_eq!(effects, [Effect::Copy(code.into())]);
}

#[test]
fn a_right_click_offers_only_what_works() {
    let mut ui = changes();
    ui.right_click(INSIDE);
    assert_snapshot!(ui.text());
}

/// They need a pull request, and must do nothing else instead.
#[test]
fn keys_that_need_a_pull_request_say_so() {
    for (key, why) in [
        ("c", "A note on a line needs a pull request"),
        ("e", "Only files of a pull request open here"),
        ("d", "Only the changes of a pull request"),
    ] {
        let mut ui = changes();
        ui.click(INSIDE);
        let effects = ui.keys(key);
        assert_eq!(effects, [], "{key}");
        assert!(ui.bottom().contains(why), "{key}\n{}", ui.text());
    }
}

#[test]
fn the_folders_of_two_repos_can_be_switched() {
    let mut ui = tab(two_folders(), story(151), "4");
    assert!(ui.shows("1 of 2"), "{}", ui.text());
    assert!(ui.shows(INSIDE), "{}", ui.text());

    ui.keys("l");
    assert!(ui.shows("2 of 2"), "{}", ui.text());
    assert!(ui.shows(OTHER_REPO), "{}", ui.text());
    assert!(!ui.shows(INSIDE), "{}", ui.text());
    let (_, at) = ui.looks_for(now()).expect("a question");
    let other = FolderOwner::Session(Uuid::from_u128(9));
    assert_eq!(at, Subject::FolderChanges(other));

    // New data doesn't change that.
    show(&mut ui, two_folders());
    assert!(ui.shows("2 of 2"), "{}", ui.text());

    let (x, y) = ui.place_of("h/l to switch");
    ui.mouse(LEFT, (x, y));
    assert!(ui.shows("1 of 2"), "{}", ui.text());
    assert!(ui.shows(INSIDE), "{}", ui.text());
}

/// The cursor was on a line of the other one.
#[test]
fn another_folder_begins_at_its_top() {
    let mut ui = tab(two_folders(), story(151), "4");
    ui.click(&format!("▾ {OLD}"));
    ui.keys("l");
    let at = Subject::FolderChanges(owner());
    tell(&mut ui, 0, Ok(look_in_demo(&at).expect("the demo has it")));
    assert!(
        cursor(&ui).contains("No pull request yet."),
        "{}",
        ui.text()
    );
}

#[test]
fn a_folder_stays_in_front_when_another_session_goes_on_in_it() {
    let mut ui = tab(two_folders(), story(151), "4");
    ui.keys("l");
    let mut later = two_folders();
    let first = later.sessions.last().expect("just added").clone();
    later.sessions.push(Session {
        id: Uuid::from_u128(10),
        since: first.since + SignedDuration::from_mins(1),
        ..first
    });
    show(&mut ui, later);

    assert!(ui.shows("2 of 2"), "{}", ui.text());
    let (_, at) = ui.looks_for(now()).expect("a question");
    let other = FolderOwner::Session(Uuid::from_u128(10));
    assert_eq!(at, Subject::FolderChanges(other));
}

#[test]
fn two_works_of_one_repo_are_told_apart() {
    let data = || {
        let mut s = one(|work| work.has_begun = true);
        let works = works_in(&mut s);
        let mut other = works[0].clone();
        other.id = id(7);
        other.branch = "PAY-155-second".into();
        other.since = works[0].since - SignedDuration::from_mins(5);
        works.push(other);
        s
    };
    let mut ui = detail(data(), story(155));
    ui.keys("4l");
    assert!(
        ui.shows("2 of 2") && ui.shows("PAY-155-second"),
        "{}",
        ui.text()
    );

    show(&mut ui, data());

    assert!(
        ui.shows("2 of 2") && ui.shows("PAY-155-second"),
        "{}",
        ui.text()
    );
}

/// It works in the same folder.
#[test]
fn a_session_that_goes_on_replaces_the_one_before() {
    let s = with(|s| {
        let first = session_in(s, 151).clone();
        s.sessions.push(Session {
            id: Uuid::from_u128(9),
            since: first.since + SignedDuration::from_mins(5),
            ..first
        });
    });
    let mut ui = detail(s, story(151));
    ui.keys("4");
    assert!(!ui.shows("of 2"), "{}", ui.text());
    let (_, at) = ui.looks_for(now()).expect("a question");
    let newest = FolderOwner::Session(Uuid::from_u128(9));
    assert_eq!(at, Subject::FolderChanges(newest));
}

#[test]
fn a_new_pull_request_takes_its_place() {
    let mut ui = changes();
    let with_pr = with(|s| {
        let pr = pr_in(s, 88).clone();
        s.prs.push(Pr {
            id: pr_id(99),
            story: Some(StoryKey("PAY-151".into())),
            title: "Limit the rate".into(),
            ..pr
        });
    });
    show(&mut ui, with_pr);

    assert!(ui.shows("#99 Limit the rate"), "{}", ui.text());
    assert!(!ui.shows(INSIDE), "{}", ui.text());
    let (_, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(at, Subject::Changes(pr_id(99)));
}

/// The keys would change something that nobody sees.
#[test]
fn the_folders_cannot_be_switched_behind_a_pull_request() {
    let mut s = two_folders();
    pr_in(&mut s, 88).story = Some(StoryKey("PAY-151".into()));
    let mut ui = tab(s, story(151), "4");
    assert!(ui.shows("#88 "), "{}", ui.text());
    ui.keys("l");
    assert!(ui.bottom().contains("tab"), "{}", ui.text());
}

#[test]
fn a_pull_request_that_nobody_can_know_is_not_called_missing() {
    let s = with(|s| s.repos[0].knows_prs = false);
    let ui = tab(s, story(151), "4");
    assert!(ui.shows("Not all repos were read."), "{}", ui.text());
    assert!(!ui.shows("No pull request yet"), "{}", ui.text());
    assert!(ui.shows(INSIDE), "{}", ui.text());
}

#[test]
fn a_draft_that_an_agent_makes_by_itself_is_shown_too() {
    let begun = |has_begun| one(|work| work.has_begun = has_begun);
    let mut ui = detail(begun(true), story(155));
    ui.keys("4");
    let (_, at) = ui.looks_for(now()).expect("a question");
    let work = works_in(&mut begun(true))[0].id;
    assert_eq!(at, Subject::FolderChanges(FolderOwner::Work(work)));

    // Before that, there is nothing to look at.
    let mut ui = detail(begun(false), story(155));
    ui.keys("4");
    assert_eq!(ui.looks_for(now()), None);
    assert!(ui.shows("No pull request yet."), "{}", ui.text());
}

/// They would be in the way of each other, so there is only one at a time in a repo.
#[test]
fn a_work_that_goes_on_comes_before_a_session_of_its_repo_and_one_that_is_over_after_it() {
    let asked = |phase: Phase| {
        let mut s = one(|work| {
            work.has_begun = true;
            work.phase = phase;
        });
        let repo = works_in(&mut s)[0].repo.clone();
        let session = snapshot().sessions[0].clone();
        s.sessions.push(Session {
            id: Uuid::from_u128(9),
            story: StoryKey("PAY-155".into()),
            repo,
            ..session
        });
        let mut ui = detail(s, story(155));
        ui.keys("4");
        assert!(!ui.shows("of 2"), "{}", ui.text());
        ui.looks_for(now()).expect("a question").1
    };
    let work = asked(Phase::Doing(Step::Build));
    assert!(
        matches!(work, Subject::FolderChanges(FolderOwner::Work(_))),
        "{work:?}"
    );
    let session = asked(Phase::Dropped);
    let its = FolderOwner::Session(Uuid::from_u128(9));
    assert_eq!(session, Subject::FolderChanges(its));
}

/// Such as when its story is on another board.
#[test]
fn a_work_without_its_story_has_the_tab_too() {
    let s = one(|work| {
        work.id = id(7);
        work.has_begun = true;
        work.story = StoryKey("OPS-1".into());
    });
    let mut ui = detail(s, ItemRef::Work(id(7)));
    ui.keys("4");
    let (_, at) = ui.looks_for(now()).expect("a question");
    let work = FolderOwner::Work(id(7));
    assert_eq!(at, Subject::FolderChanges(work));
}
