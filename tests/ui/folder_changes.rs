//! What an agent has changed in its work folder, in the Changes tab of a story that has no pull
//! request yet.

use cruisectl::domain::folder_changes::{FolderChanges, FolderOwner, LeftOutFile, WhyLeftOut};
use cruisectl::domain::put_aside::FirstOf;
use cruisectl::domain::work::{Phase, Step, WorkView};
use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;
use insta::assert_snapshot;
use jiff::{SignedDuration, Timestamp};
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

fn left_out(files: &[(Option<&str>, WhyLeftOut)], total: usize) -> FirstOf<LeftOutFile> {
    let file = |(path, why): &(Option<&str>, WhyLeftOut)| LeftOutFile {
        path: path.map(String::from),
        why: *why,
    };
    FirstOf {
        first: files.iter().map(file).collect(),
        total,
    }
}

/// The first row with this text on the screen.
fn row_of(ui: &Ui, text: &str) -> usize {
    let all = ui.text();
    let row = all.lines().position(|line| line.contains(text));
    row.unwrap_or_else(|| panic!("no {text}\n{all}"))
}

/// With the pull request that the demo has for another story, which is in the repo of the agent.
fn with_pr(mut s: Snapshot, state: PrState) -> Snapshot {
    let pr = pr_in(&mut s, 88);
    pr.story = Some(StoryKey("PAY-151".into()));
    pr.state = state;
    s
}

fn hours_ago(hours: i64) -> Timestamp {
    now() - SignedDuration::from_hours(hours)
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
    // The key isn't about the story, as it is about files here.
    let mut none = none;
    none.keys("e");
    assert!(none.bottom().contains("no file to open"), "{}", none.text());

    let same = changed(|found| found.changes.files.clear());
    assert!(same.shows("Nothing has changed"), "{}", same.text());
    assert!(!same.shows("There is no work folder"), "{}", same.text());
}

#[test]
fn files_that_were_left_out_have_a_reason_below_the_changes() {
    let files = [
        (Some("one, two.env"), WhyLeftOut::LooksPrivate),
        (Some("vendor/tool"), WhyLeftOut::OtherRepo),
        (Some("a\u{202e}b.env"), WhyLeftOut::LooksPrivate),
        (None, WhyLeftOut::AgentLogin),
        (Some("c\u{1b}[31m.txt"), WhyLeftOut::Hidden),
    ];
    let mut ui = changed(|found| found.left_out = left_out(&files, 9));
    let text = ui.text();
    assert!(ui.shows("9 files aren't shown here."), "{text}");
    assert!(!text.contains(['\u{202e}', '\u{1b}']), "{text}");
    // Each in a row of its own.
    let rows: Vec<_> = text.lines().map(str::trim).collect();
    for name in ["one, two.env", "a<U+202E>b.env", "vendor/tool"] {
        assert!(rows.contains(&name), "{name}\n{text}");
    }
    assert!(row_of(&ui, INSIDE) < row_of(&ui, "one, two.env"), "{text}");
    assert!(ui.shows("4 more files are not named here."), "{text}");
    ui.size = (80, 60);
    ui.keys("G");
    assert_snapshot!("left_out", ui.text());

    // Then something has changed.
    let only = changed(|found| {
        found.changes.files.clear();
        found.left_out = left_out(&files[..1], 1);
    });
    assert!(only.shows("1 file isn't shown here."), "{}", only.text());
    assert!(only.shows("one, two.env"), "{}", only.text());
    assert!(!only.shows("Nothing has changed"), "{}", only.text());
}

#[test]
fn many_files_that_were_left_out_do_not_push_the_changes_away() {
    let names: Vec<_> = (0..200).map(|x| format!("vendor/{x}/server.key")).collect();
    let files = names
        .iter()
        .map(|name| (Some(&**name), WhyLeftOut::LooksPrivate));
    let files: Vec<_> = files.collect();
    let mut ui = changed(|found| found.left_out = left_out(&files, 900));
    ui.size = (80, 24);
    assert!(ui.shows("2 files"), "{}", ui.text());
    assert!(ui.shows("900 files aren't shown here."), "{}", ui.text());
}

#[test]
fn it_says_that_ignored_files_are_missing() {
    let ui = changes();
    assert!(
        ui.shows("Files that Git ignores aren't shown"),
        "{}",
        ui.text()
    );
}

/// Nobody has counted its lines.
#[test]
fn a_file_that_was_not_read_has_no_sizes() {
    for body in [ChangeBody::TooLarge, ChangeBody::Unreadable] {
        let ui = changed(|found| {
            let file = &mut found.changes.files[0];
            (file.added, file.removed) = (0, 0);
            file.body = body.clone();
        });
        assert!(!ui.shows("+0 -0"), "{}", ui.text());
    }
}

/// A comma at the end looks as if something was cut.
#[test]
fn the_number_of_a_file_without_sizes_ends_its_row() {
    for body in [ChangeBody::TooLarge, ChangeBody::Unreadable] {
        let mut ui = changed(|found| {
            let file = &mut found.changes.files[0];
            (file.added, file.removed) = (0, 0);
            file.body = body.clone();
        });
        let row_with = |ui: &Ui, mark: &str| {
            let text = ui.text();
            let row = text
                .lines()
                .find(|row| row.contains(&format!("{mark} {NEW}")));
            row.unwrap_or_else(|| panic!("{text}"))
                .trim_end()
                .to_owned()
        };
        let marks = if ui.shows(&format!("▾ {NEW}")) {
            ["▾", "▸"]
        } else {
            ["▸", "▾"]
        };
        for mark in marks {
            let row = row_with(&ui, mark);
            assert!(row.ends_with("  file 1 of 2"), "{row}");
            ui.double_click(&format!("{mark} {NEW}"));
        }
    }
}

#[test]
fn a_cut_list_without_a_file_is_not_called_unchanged() {
    let ui = changed(|found| {
        found.changes.files.clear();
        found.changes.is_cut = true;
    });
    assert!(
        ui.shows("Files have changed, but none is listed"),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("Nothing has changed"), "{}", ui.text());
    assert!(!ui.shows("GitHub listed"), "{}", ui.text());
}

/// The look before could take longer than that, and a new question would end it.
#[test]
fn nothing_is_asked_again_before_the_answer_is_there() {
    let mut ui = changes();
    let later = |seconds| now() + SignedDuration::from_secs(seconds);
    assert!(ui.looks_for(later(30)).is_some());
    for seconds in [60, 90, 600] {
        assert_eq!(ui.looks_for(later(seconds)), None);
    }
}

#[test]
fn the_name_of_the_branch_is_made_safe() {
    let ui = changed(|found| found.branch = "one\u{202e}two".into());
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());
    assert!(ui.shows("one<U+202E>two"), "{}", ui.text());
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
    let row = cursor(&ui);
    assert!(row.starts_with(&format!("❯▸ {NEW}   new  ")), "{row}");
    assert!(row.ends_with("  file 1 of 2, +14 -0"), "{row}");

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
fn the_same_keys_say_so_while_nothing_is_there_to_see() {
    let files = "Only files of a pull request open here";
    for (key, loading, unread) in [
        (
            "c",
            "The changes aren't here yet",
            "The changes couldn't be read",
        ),
        ("e", files, files),
    ] {
        let mut ui = detail(snapshot(), story(151));
        ui.keys("4");
        assert!(ui.shows("Loading"), "{}", ui.text());
        ui.keys(key);
        assert!(ui.bottom().contains(loading), "{key}\n{}", ui.text());

        let mut ui = detail(snapshot(), story(151));
        ui.keys("4");
        tell(&mut ui, 0, Err("The work folder can't be read."));
        ui.keys(key);
        assert!(ui.bottom().contains(unread), "{key}\n{}", ui.text());
    }
}

/// The agent of the other folder says nothing about this one.
#[test]
fn only_the_agent_of_this_folder_can_change_it() {
    let content = || look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    for is_first_at_work in [true, false] {
        let mut s = two_folders();
        let ended = if is_first_at_work {
            s.sessions.last_mut().expect("just added")
        } else {
            session_in(&mut s, 151)
        };
        ended.state = SessionState::Finished;
        let mut ui = tab(s, story(151), "4");
        assert_eq!(
            ui.shows("can change at any time"),
            is_first_at_work,
            "{}",
            ui.text()
        );

        ui.keys("l");
        tell(&mut ui, 0, Ok(content()));
        assert!(ui.shows("2 of 2") && ui.shows(INSIDE), "{}", ui.text());
        assert_ne!(
            ui.shows("can change at any time"),
            is_first_at_work,
            "{}",
            ui.text()
        );
    }
}

#[test]
fn only_the_work_of_this_folder_can_change_it() {
    let mut s = one(|work| work.has_begun = true);
    let works = works_in(&mut s);
    let mut other = works[0].clone();
    other.id = id(7);
    other.repo = OTHER_REPO.into();
    other.phase = Phase::Dropped;
    works.push(other);
    let content = || look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    let mut ui = detail(s, story(155));
    ui.keys("4");
    tell(&mut ui, 0, Ok(content()));
    assert!(ui.shows("can change at any time"), "{}", ui.text());

    ui.keys("l");
    tell(&mut ui, 0, Ok(content()));
    assert!(ui.shows(OTHER_REPO) && ui.shows(INSIDE), "{}", ui.text());
    assert!(!ui.shows("can change at any time"), "{}", ui.text());
}

/// Both were read already.
#[test]
fn each_folder_shows_its_own_files() {
    let mut ui = tab(two_folders(), story(151), "4");
    ui.keys("l");
    let mut other = look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    folder(|found| found.changes.files.truncate(1))(&mut other);
    folder(|found| found.changes.files[0].path = "web/only-here.ts".into())(&mut other);
    tell(&mut ui, 0, Ok(other));
    assert!(ui.shows("web/only-here.ts"), "{}", ui.text());

    ui.keys("h");
    assert!(ui.shows(NEW) && !ui.shows("only-here"), "{}", ui.text());
    ui.keys("l");
    assert!(ui.shows("only-here") && !ui.shows(NEW), "{}", ui.text());
}

#[test]
fn a_selection_ends_when_another_session_goes_on() {
    let mut ui = changes();
    ui.click(INSIDE);
    ui.keys("Vj");
    assert!(ui.shows("2 lines selected"), "{}", ui.text());
    let later = with(|s| {
        let first = session_in(s, 151).clone();
        s.sessions.push(Session {
            id: Uuid::from_u128(9),
            since: first.since + SignedDuration::from_mins(5),
            ..first
        });
    });
    show(&mut ui, later);
    let content = look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    // Before the new answer too, as nobody knows what it brings.
    assert!(!ui.shows("selected"), "{}", ui.text());
    tell(&mut ui, 0, Ok(content));
    assert!(!ui.shows("selected"), "{}", ui.text());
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

/// `h` and `l` go to the tab beside only where there aren't several.
#[test]
fn the_keys_stop_at_the_first_and_the_last_folder() {
    let mut ui = tab(two_folders(), story(151), "4");
    ui.keys("h");
    let first = " This is the first work folder. Shift+Tab goes to the tab before.";
    assert_eq!(ui.bottom(), first);
    ui.keys("ll");
    let last = " This is the last work folder. Tab goes to the next tab.";
    assert_eq!(ui.bottom(), last);
    assert!(ui.shows("2 of 2"), "{}", ui.text());

    let mut ui = changes();
    ui.keys("h");
    assert_eq!(open_tab(&ui), "3 Agent");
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
fn the_cursor_stays_when_another_session_goes_on_in_the_same_folder() {
    let mut ui = changes();
    ui.click(INSIDE);
    let line = cursor(&ui);
    show(
        &mut ui,
        with(|s| {
            let first = session_in(s, 151).clone();
            s.sessions.push(Session {
                id: Uuid::from_u128(9),
                since: first.since + SignedDuration::from_mins(5),
                ..first
            });
        }),
    );
    let same = look_in_demo(&Subject::FolderChanges(owner())).expect("the demo has it");
    tell(&mut ui, 0, Ok(same));
    assert_eq!(cursor(&ui), line);
}

#[test]
fn a_new_pull_request_takes_its_place() {
    let mut ui = changes();
    ui.click("mod router;");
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
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert!(ui.bottom().contains("#99 is there now."), "{}", ui.text());
    assert_eq!(at, Subject::Changes(pr_id(99)));
    // The row of before is another line there.
    let changes = look_in_demo(&Subject::Changes(pr_id(88))).expect("the demo has it");
    let answer = Ok(Box::new(changes));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(row_of(&ui, "❯") < row_of(&ui, "▾ "), "{}", ui.text());
}

/// Whoever has gone to another tab in the meantime doesn't see its changes.
#[test]
fn a_new_pull_request_is_not_told_on_another_tab() {
    let mut ui = changes();
    show(&mut ui, with_pr(snapshot(), PrState::Open));
    ui.keys("1");
    ui.looks_for(now());
    assert!(!ui.shows("is there now"), "{}", ui.text());
}

/// It has all that its agent does.
#[test]
fn an_open_pull_request_stands_for_the_folder_of_its_repo_only() {
    let mut ui = tab(with_pr(snapshot(), PrState::Open), story(151), "4");
    assert!(ui.shows("#88 ") && !ui.shows("of 2"), "{}", ui.text());
    ui.keys("l");
    assert_eq!(open_tab(&ui), "5 Review");

    let mut ui = tab(with_pr(two_folders(), PrState::Open), story(151), "4");
    assert!(ui.shows("#88 ") && ui.shows("1 of 2"), "{}", ui.text());
    ui.keys("l");
    assert!(ui.shows(OTHER_REPO) && ui.shows("2 of 2"), "{}", ui.text());
    assert!(
        ui.shows("This repo has no pull request yet."),
        "{}",
        ui.text()
    );
    let (_, at) = ui.looks_for(now()).expect("a question");
    let other = FolderOwner::Session(Uuid::from_u128(9));
    assert_eq!(at, Subject::FolderChanges(other));

    // What the keys do is about what is in front, not about the pull request behind it.
    for (key, why) in [
        ("c", "The changes aren't here yet"),
        ("e", "Only files of a pull request open here"),
        ("d", "Only the changes of a pull request"),
    ] {
        let effects = ui.keys(key);
        assert_eq!(effects, [], "{key}");
        assert!(ui.bottom().contains(why), "{key}\n{}", ui.text());
    }
    // The other tabs still have it.
    ui.keys("5");
    assert!(ui.shows("#88 ") && !ui.shows("of 2"), "{}", ui.text());
    ui.keys("4");
    assert!(ui.shows("2 of 2"), "{}", ui.text());
    ui.keys("h");
    assert!(ui.shows("#88 ") && ui.shows("1 of 2"), "{}", ui.text());
}

#[test]
fn after_a_closed_pull_request_the_folder_comes_first() {
    let closed = || with_pr(snapshot(), PrState::Closed(hours_ago(9)));
    let mut ui = tab(closed(), story(151), "4");
    assert!(ui.shows("work folder   2 of 2"), "{}", ui.text());
    assert!(ui.shows("Pull request #88 is closed."), "{}", ui.text());
    assert!(ui.shows(INSIDE), "{}", ui.text());

    // Who goes to the old one stays there.
    ui.keys("h");
    show(&mut ui, closed());
    assert!(ui.shows("#88 ") && ui.shows("1 of 2"), "{}", ui.text());
}

/// The state of the agent on PAY-151, whose pull request was merged nine hours ago.
fn after_a_merge(state: SessionState, since: Timestamp) -> Snapshot {
    let mut s = with_pr(snapshot(), PrState::Merged(hours_ago(9)));
    let session = session_in(&mut s, 151);
    (session.state, session.since) = (state, since);
    s
}

/// The folder has nothing new then, but the main branch in it can be older than the merge.
#[test]
fn after_a_merge_the_folder_is_there_only_if_an_agent_has_gone_on() {
    let first = |state, since| tab(after_a_merge(state, since), story(151), "4");

    let ui = first(SessionState::Finished, hours_ago(10));
    assert!(ui.shows("#88 ") && !ui.shows("of 2"), "{}", ui.text());

    let ui = first(SessionState::Working, hours_ago(10));
    assert!(ui.shows("work folder   2 of 2"), "{}", ui.text());
    assert!(ui.shows("Pull request #88 is merged."), "{}", ui.text());

    for state in [SessionState::Finished, waiting(Wants::Answer)] {
        let mut ui = first(state, hours_ago(1));
        assert!(ui.shows("#88 ") && ui.shows("1 of 2"), "{}", ui.text());
        ui.keys("l");
        assert!(ui.shows("work folder   2 of 2"), "{}", ui.text());
    }
}

/// Its changes are ready just then.
#[test]
fn a_folder_stays_in_front_when_its_agent_ends_after_a_merge() {
    let mut ui = tab(
        after_a_merge(SessionState::Working, hours_ago(1)),
        story(151),
        "4",
    );
    ui.click(INSIDE);
    let line = cursor(&ui);
    for state in [waiting(Wants::Answer), SessionState::Finished] {
        show(&mut ui, after_a_merge(state, now()));
        assert!(ui.shows("work folder   2 of 2"), "{}", ui.text());
        assert_eq!(cursor(&ui), line);
    }
}

#[test]
fn a_work_that_asks_after_a_merge_keeps_its_folder_until_it_is_over() {
    let after = |change: fn(&mut WorkView)| {
        let mut s = one(|work| {
            work.has_begun = true;
            change(work);
        });
        let story = Some(works_in(&mut s)[0].story.clone());
        let pr = pr_in(&mut s, 88);
        pr.story = story;
        pr.state = PrState::Merged(hours_ago(9));
        let repo = pr.id.repo.clone();
        works_in(&mut s)[0].repo = repo;
        s
    };
    let mut ui = detail(after(|work| work.since = hours_ago(10)), story(155));
    ui.keys("4");
    assert!(ui.shows("work folder   2 of 2"), "{}", ui.text());

    let asks = |work: &mut WorkView| {
        work.trouble = Some("The tests don't run.".into());
        work.since = hours_ago(1);
    };
    show(&mut ui, after(asks));
    assert!(ui.shows("work folder   2 of 2"), "{}", ui.text());

    show(&mut ui, after(|work| work.phase = Phase::Merged));
    assert!(ui.shows("#88 ") && !ui.shows("of 2"), "{}", ui.text());
}

/// Only what happened last tells whether the folder has something new.
#[test]
fn the_pull_request_that_ended_last_counts() {
    for (merged, closed, has_folder) in [(9, 2, true), (2, 9, false)] {
        let mut s = with_pr(snapshot(), PrState::Merged(hours_ago(merged)));
        let other = Pr {
            id: pr_id(99),
            state: PrState::Closed(hours_ago(closed)),
            ..pr_in(&mut s, 88).clone()
        };
        s.prs.push(other);
        let session = session_in(&mut s, 151);
        (session.state, session.since) = (SessionState::Finished, hours_ago(10));
        let ui = tab(s, story(151), "4");
        assert_eq!(ui.shows("work folder"), has_folder, "{}", ui.text());
    }
}

/// Such as when its story is on another board. The title has the pull request already, but not
/// that there is more.
#[test]
fn a_pull_request_without_its_story_says_that_there_is_a_folder_too() {
    let without_story = |s: Snapshot| {
        let mut s = with_pr(s, PrState::Closed(hours_ago(9)));
        s.stories.retain(|story| story.key.0 != "PAY-151");
        s
    };
    let mut ui = detail(without_story(snapshot()), pr(88));
    ui.keys("4h");
    assert!(ui.shows("1 of 2"), "{}", ui.text());

    let mut alone = without_story(snapshot());
    alone.sessions.clear();
    let mut ui = detail(alone, pr(88));
    ui.keys("4");
    let twice = ui.text().matches("#88").count();
    assert_eq!(twice, 1, "{}", ui.text());
}

#[test]
fn a_work_whose_pull_request_is_not_here_is_not_said_to_have_none() {
    for (phase, why) in [
        (None, "Pull request #4711 isn't here yet."),
        (Some(Phase::Merged), "This work is merged."),
    ] {
        let s = one(|work| {
            work.has_begun = true;
            work.pr = Some(pr_id(4711));
            work.phase = phase.unwrap_or(work.phase);
        });
        let mut ui = detail(s, story(155));
        ui.keys("4");
        assert!(ui.shows(why), "{}", ui.text());
        assert!(!ui.shows("No pull request yet"), "{}", ui.text());
    }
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
