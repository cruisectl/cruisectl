//! Only what is new since the user last looked at a pull request.

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::*;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use cruisectl::ui::keymap::KeyMap;
use jiff::{SignedDuration, Timestamp};

use super::detail_support::*;
use super::lists::assert_shows;
use super::split_support::Split;
use super::support::*;

const HINT: &str = "New commits came since you last looked, 2h ago.";
const NEW: &str = "Only what is new since you last looked, 2h ago.";
const NEW_LINE: &str = "self.alerts.raise(Alert::WebhookFailed(hook.id)).await;";
/// In all changes, but not among the new ones.
const OLD_LINE: &str = "for attempt in";
const GONE_LINE: &str = "        self.send(&hook).await";

fn old() -> SeenCommit {
    SeenCommit {
        commit: Sha("0ld".into()),
        at: ago(120),
    }
}

/// The user has seen an older commit of #88.
pub fn known() -> Snapshot {
    with(|s| {
        s.last_looks = vec![LastLook {
            pr: pr_id(88),
            newest: old(),
            before: None,
        }];
    })
}

fn row(kind: RowKind, old: Option<u32>, new: Option<u32>, text: &str) -> Row {
    Row {
        kind,
        old,
        new,
        text: text.into(),
        named: None,
    }
}

/// One line of the first file is new, and a merge brought another file.
pub fn added() -> Since {
    let lines = vec![
        row(RowKind::Removed, Some(44), None, "        self.log(&hook);"),
        row(
            RowKind::Added,
            None,
            Some(45),
            &format!("        {NEW_LINE}"),
        ),
        row(
            RowKind::Same,
            Some(45),
            Some(46),
            "        Err(Error::RetriesExhausted)",
        ),
        row(RowKind::Added, None, Some(47), "    // Moved."),
        row(RowKind::Added, None, Some(200), "    // Only here."),
    ];
    let file = |path: &str| FileChange {
        path: path.into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: 1,
        removed: 1,
        body: ChangeBody::Rows(vec![Hunk {
            named: None,
            header: "@@ -44,2 +45,2 @@".into(),
            lines: lines.clone(),
        }]),
    };
    Since::Added(Changes {
        head: head(),
        files: vec![file("src/from_main.rs"), file("src/webhook/retry.rs")],
        is_cut: false,
    })
}

pub fn head() -> Sha {
    pr_in(&mut snapshot(), 88).head.clone()
}

/// Lets the view read what it wants. GitHub finds this between the two commits.
fn read(ui: &mut Ui, since: &Result<Since, String>) -> Vec<Subject> {
    read_with(ui, since, |_| {})
}

/// The same with other changes or comments than in the demo.
pub fn read_with(
    ui: &mut Ui,
    since: &Result<Since, String>,
    change: impl Fn(&mut Content),
) -> Vec<Subject> {
    let mut asked = Vec::new();
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match &at {
            Subject::Since { .. } => since.clone().map(|x| Box::new(Content::Since(x))),
            at => {
                let answer = look_in_demo(at).map(|mut content| {
                    change(&mut content);
                    Box::new(content)
                });
                answer.map_err(|error| error.to_string())
            }
        };
        asked.push(at.clone());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    asked
}

/// The Changes tab of #88 in the state before the key.
fn changes(s: Snapshot) -> Ui {
    let mut ui = detail(s, story(142));
    ui.size = (100, 90);
    ui.keys("4");
    read(&mut ui, &Ok(added()));
    ui
}

/// The same after the key.
fn only_new(since: &Result<Since, String>) -> Ui {
    let mut ui = changes(known());
    ui.keys("d");
    read(&mut ui, since);
    ui
}

fn seen(effects: Vec<Effect>) -> Vec<(PrId, Sha)> {
    let seen = effects.into_iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Seen { pr, head }) => Some((pr, head)),
        _ => None,
    });
    seen.collect()
}

#[test]
fn the_engine_hears_once_which_commit_was_seen() {
    let mut ui = detail(known(), story(142));
    assert_eq!(seen(ui.app.on_tick(now())), []);
    ui.keys("4");
    assert_eq!(seen(ui.app.on_tick(now())), [], "nothing is in front yet");
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = look_in_demo(&at).map(Box::new);
    let answer = answer.map_err(|error| error.to_string());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.blind_key(KeyCode::Char('j'));
    assert_eq!(seen(ui.app.on_tick(now())), [], "nothing was drawn yet");
    ui.app.on_disconnect();
    ui.keys("j");
    ui.app.on_message(same_version());
    assert_eq!(seen(ui.app.on_tick(now())), [], "nobody heard it");

    ui.keys("j");
    assert_eq!(seen(ui.app.on_tick(now())), [(pr_id(88), head())]);
    ui.keys("j");
    assert_eq!(seen(ui.app.on_tick(now())), []);
}

/// The last key can be the first one, and it ends the program.
#[test]
fn what_was_read_counts_as_seen_at_the_end_too() {
    for (command, end) in [(":qa", Effect::Quit), (":connect", Effect::SetUp)] {
        let mut ui = changes(known());
        let effects = ui.command(command);
        assert_eq!(effects.last(), Some(&end));
        assert_eq!(seen(effects), [(pr_id(88), head())], "{command}");
    }

    // A signal ends it as well.
    let mut ui = changes(known());
    ui.app.on_focus(false);
    assert_eq!(seen(ui.app.on_end()), [], "nobody did anything");
    ui.keys("j");
    assert_eq!(seen(ui.app.on_end()), [(pr_id(88), head())]);
}

/// Answers all questions so many seconds later with changes that end at this commit.
/// Returns what the engine hears.
fn push(ui: &mut Ui, seconds: i64, head: &str, since: &Result<Since, String>) -> Vec<(PrId, Sha)> {
    let at = now() + SignedDuration::from_secs(seconds);
    let mut told = Vec::new();
    loop {
        ui.buffer();
        let effects = ui.app.on_tick(at);
        let ask = effects.iter().find_map(|effect| match effect {
            Effect::Send(ToEngine::Look { ask, at }) => Some((*ask, at.clone())),
            _ => None,
        });
        told.extend(seen(effects));
        let Some((ask, about)) = ask else {
            return told;
        };
        let answer = match &about {
            Subject::Since { .. } => since.clone().map(|x| Box::new(Content::Since(x))),
            about => {
                let mut content = look_in_demo(about).expect("the demo has it");
                if let Content::Changes(changes) = &mut content {
                    changes.head = Sha(head.into());
                }
                Ok(Box::new(content))
            }
        };
        let at = about;
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
}

/// The view reads new commits by itself, also at night.
#[test]
fn commits_that_come_while_nobody_is_there_are_new_later() {
    let mut ui = changes(known());
    for (hours, head) in [(1, "aaaa"), (9, "bbbb")] {
        assert_eq!(push(&mut ui, hours * 3600, head, &Ok(added())), []);
    }
    let at = now() + SignedDuration::from_secs(9 * 3600 + 1);
    let moved = MouseEventKind::Moved;
    ui.mouse(moved, (5, 5));
    assert_eq!(seen(ui.app.on_tick(at)), [], "somebody moved the desk");

    let size = std::mem::replace(&mut ui.size, (10, 3));
    ui.keys("j");
    assert_eq!(seen(ui.app.on_tick(at)), [], "there is no room to show it");
    ui.size = size;

    ui.mouse(MouseEventKind::ScrollDown, (5, 15));
    assert_eq!(seen(ui.app.on_tick(at)), [(pr_id(88), Sha("bbbb".into()))]);
    ui.keys("d");
    let since = Subject::Since {
        pr: pr_id(88),
        from: old().commit,
        to: Sha("bbbb".into()),
    };
    assert_eq!(ui.looks_for(at).expect("a question").1, since);
}

#[test]
fn a_commit_is_not_seen_while_its_changes_are_missing() {
    let mut ui = only_new(&Ok(added()));
    let _ = ui.app.on_tick(now());
    push(&mut ui, 30, "f00d", &Err("You're offline.".into()));
    assert!(ui.shows("! You're offline."), "{}", ui.text());
    ui.keys("j");
    assert_eq!(seen(ui.app.on_tick(now())), []);

    let mut ui = changes(known());
    ui.keys("d");
    let _ = ui.app.on_tick(now());
    assert!(ui.shows("Loading..."), "{}", ui.text());
    let mut fresh = detail(known(), story(142));
    fresh.keys("4j");
    assert_eq!(seen(fresh.app.on_tick(now())), []);
}

/// Another window can be ahead of this one.
#[test]
fn an_older_answer_does_not_undo_what_another_window_has_seen() {
    let mut ui = changes(snapshot());
    let newer = SeenCommit {
        commit: Sha("bbbb".into()),
        at: now() + SignedDuration::from_secs(600),
    };
    let look = LastLook {
        pr: pr_id(88),
        newest: newer,
        before: Some(SeenCommit {
            commit: head(),
            at: now(),
        }),
    };
    show(&mut ui, with(|s| s.last_looks = vec![look.clone()]));
    assert!(!ui.shows("since you last looked"), "{}", ui.text());
    ui.keys("j");
    assert_eq!(seen(ui.app.on_tick(now())), []);
}

/// Somebody has taken the newest commit back.
#[test]
fn a_commit_that_the_user_knows_is_not_new() {
    let mut ui = changes(known());
    ui.keys("j");
    let _ = ui.app.on_tick(now());
    push(&mut ui, 60, "0ld", &Ok(added()));
    assert!(!ui.shows("since you last looked"), "{}", ui.text());
    ui.keys("j");
    let _ = ui.app.on_tick(now());
    assert!(!ui.shows("since you last looked"), "{}", ui.text());
}

/// This window heard of one commit, and another window goes on.
#[test]
fn what_another_window_has_seen_counts_here_too() {
    let mut ui = changes(known());
    ui.keys("j");
    let _ = ui.app.on_tick(now());
    let look = LastLook {
        pr: pr_id(88),
        newest: SeenCommit {
            commit: Sha("bbbb".into()),
            at: now() + SignedDuration::from_secs(1200),
        },
        before: Some(SeenCommit {
            commit: head(),
            at: now(),
        }),
    };
    show(&mut ui, with(|s| s.last_looks = vec![look.clone()]));
    push(&mut ui, 1300, "bbbb", &Ok(added()));
    ui.keys("d");
    let at = now() + SignedDuration::from_secs(1301);
    let (_, since) = ui.looks_for(at).expect("a question");
    let from = head();
    assert!(
        matches!(&since, Subject::Since { from: x, .. } if *x == from),
        "{since:?}"
    );
}

#[test]
fn what_is_between_two_commits_is_read_only_once() {
    let mut ui = only_new(&Ok(added()));
    let at = now() + SignedDuration::from_secs(60);
    let mut asked = Vec::new();
    while let Some((ask, at)) = ui.looks_for(at) {
        asked.push(at.clone());
        let why = Err("Not now.".into());
        ui.app.on_message(ToUi::Look {
            ask,
            at,
            answer: why,
        });
    }
    assert!(!asked.is_empty());
    let is_since = |at: &Subject| matches!(at, Subject::Since { .. });
    assert!(!asked.iter().any(is_since), "{asked:?}");
}

#[test]
fn new_commits_are_told_and_one_key_shows_only_them() {
    let mut ui = changes(known());
    assert!(ui.shows(HINT) && ui.shows(OLD_LINE), "{}", ui.text());
    assert!(hints(&ui).contains("d Only new"), "{}", ui.text());

    ui.keys("d");
    let since = Subject::Since {
        pr: pr_id(88),
        from: old().commit,
        to: head(),
    };
    assert!(ui.shows(NEW) && ui.shows("Loading..."), "{}", ui.text());
    assert!(!ui.shows(OLD_LINE), "{}", ui.text());
    assert!(read(&mut ui, &Ok(added())).contains(&since));

    assert!(ui.shows(NEW_LINE) && !ui.shows(OLD_LINE), "{}", ui.text());
    insta::assert_snapshot!(ui.text());
    ui.click("d All changes");
    assert!(ui.shows(HINT) && ui.shows(OLD_LINE), "{}", ui.text());
}

#[test]
fn what_is_new_stays_while_the_engine_already_knows_the_new_commit() {
    let mut ui = only_new(&Ok(added()));
    let s = with(|s| {
        s.last_looks = vec![LastLook {
            pr: pr_id(88),
            newest: SeenCommit {
                commit: head(),
                at: now(),
            },
            before: Some(old()),
        }];
    });
    show(&mut ui, s);
    assert!(ui.shows(NEW_LINE) && ui.shows(NEW), "{}", ui.text());
    ui.keys("d");
    assert!(ui.shows(HINT), "{}", ui.text());
}

#[test]
fn a_file_from_elsewhere_is_only_counted() {
    let ui = only_new(&Ok(added()));

    assert!(!ui.shows("src/from_main.rs"), "{}", ui.text());
    let text = "1 other file changed that the pull request doesn't change";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(ui.shows("1 file   +1 -1"), "{}", ui.text());
}

/// A merge brought the first one, which doesn't count.
#[test]
fn the_new_files_are_numbered_by_themselves() {
    let Since::Added(mut new) = added() else {
        panic!("no changes");
    };
    let mut second = new.files[1].clone();
    second.path = "tests/webhook_retry.rs".into();
    new.files.push(second);
    let ui = only_new(&Ok(Since::Added(new.clone())));
    assert!(ui.shows("file 1 of 2, +1 -1"), "{}", ui.text());
    assert!(ui.shows("file 2 of 2, +1 -1"), "{}", ui.text());

    // GitHub didn't list all that is new.
    new.is_cut = true;
    let ui = only_new(&Ok(Since::Added(new)));
    assert!(ui.shows("file 2 of more than 2, +1 -1"), "{}", ui.text());
}

/// Then nobody knows which files the pull request changes.
#[test]
fn a_file_stays_if_the_list_of_all_files_is_cut() {
    let mut ui = detail(known(), story(142));
    ui.size = (100, 90);
    ui.keys("4");
    let cut = |content: &mut Content| {
        if let Content::Changes(changes) = content {
            changes.is_cut = true;
        }
    };
    read_with(&mut ui, &Ok(added()), cut);
    ui.keys("d");
    read_with(&mut ui, &Ok(added()), cut);
    assert!(ui.shows("src/from_main.rs"), "{}", ui.text());
    assert!(ui.shows("file 2 of 2, "), "{}", ui.text());
}

/// Its number is that of the version before the whole pull request.
#[test]
fn a_comment_on_a_removed_line_stands_above_the_new_changes() {
    let mut ui = detail(known(), story(142));
    ui.size = (100, 90);
    ui.keys("4");
    let asked = threads(|threads| {
        threads.truncate(1);
        let thread = &mut threads[0];
        thread.lines = vec![row(
            RowKind::Removed,
            Some(44),
            None,
            "        self.log(&hook);",
        )];
        thread.place = Some(FilePlace {
            path: "src/webhook/retry.rs".into(),
            line: Some(44),
        });
        thread.is_outdated = false;
        thread.is_resolved = false;
        thread.remarks.truncate(1);
        thread.remarks[0].open = true;
    });
    read_with(&mut ui, &Ok(added()), &asked);
    ui.keys("d");
    read_with(&mut ui, &Ok(added()), &asked);
    let text = "Line 44, which isn't shown here:";
    assert!(ui.shows(text), "{}", ui.text());
}

#[test]
fn without_the_old_commit_everything_is_shown_and_why() {
    for (since, why) in [
        (Since::Rewritten, "Somebody has rewritten the branch"),
        (Since::Gone, "GitHub no longer has the commit that you saw"),
    ] {
        let ui = only_new(&Ok(since));
        assert!(ui.shows(why) && ui.shows(OLD_LINE), "{}", ui.text());
        assert!(ui.shows("these are all changes."), "{}", ui.text());
    }
}

#[test]
fn what_could_not_be_read_is_not_taken_for_nothing_new() {
    let mut ui = only_new(&Err("You're offline.".into()));
    assert!(ui.shows("! You're offline."), "{}", ui.text());
    assert!(!ui.shows("Nothing in its files is new."), "{}", ui.text());
    ui.keys("d");
    assert!(ui.shows(OLD_LINE), "{}", ui.text());

    let none = Changes {
        head: head(),
        files: Vec::new(),
        is_cut: true,
    };
    let ui = only_new(&Ok(Since::Added(none.clone())));
    let text = "GitHub doesn't list all that is new here. \"All changes\" shows everything.";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("browser to see"), "{}", ui.text());
    let Since::Added(some) = added() else {
        panic!("no changes");
    };
    let some = Changes {
        is_cut: true,
        ..some
    };
    let ui = only_new(&Ok(Since::Added(some)));
    assert!(ui.shows(text) && ui.shows(NEW_LINE), "{}", ui.text());
    assert!(!ui.shows("There are more files."), "{}", ui.text());
    let whole = Changes {
        is_cut: false,
        ..none
    };
    let ui = only_new(&Ok(Since::Added(whole)));
    assert!(ui.shows("Nothing in its files is new."), "{}", ui.text());
}

/// "All changes" is no better then.
#[test]
fn without_a_whole_list_anywhere_the_browser_shows_the_rest() {
    let Since::Added(added) = added() else {
        panic!("no changes");
    };
    let cut = |files| {
        let head = head();
        Ok(Since::Added(Changes {
            head,
            files,
            is_cut: true,
        }))
    };
    for since in [cut(Vec::new()), cut(added.files)] {
        let mut ui = detail(known(), story(142));
        ui.size = (100, 90);
        ui.keys("4");
        let all_cut = |content: &mut Content| {
            if let Content::Changes(changes) = content {
                changes.is_cut = true;
            }
        };
        read_with(&mut ui, &since, all_cut);
        ui.keys("d");
        read_with(&mut ui, &since, all_cut);
        let text = "GitHub doesn't list all that is new here. The browser shows everything.";
        assert!(ui.shows(text), "{}", ui.text());
        assert!(!ui.shows("\"All changes\" shows"), "{}", ui.text());
    }
}

#[test]
fn the_key_says_why_it_does_nothing() {
    let mut ui = changes(snapshot());
    assert!(!ui.shows("since you last looked"), "{}", ui.text());
    assert!(!hints(&ui).contains("Only new"), "{}", ui.text());
    ui.keys("d");
    let text = " You see this pull request for the first time, so all of it is new.";
    assert_eq!(ui.bottom(), text);

    ui.keys("5d");
    assert_eq!(ui.bottom(), " Use this in the Changes tab.");
    let mut ui = detail(known(), story(142));
    ui.keys("4d");
    let text = " The changes aren't here yet. Try again in a moment.";
    assert_eq!(ui.bottom(), text);
}

fn note_about(ui: &mut Ui, text: &str) -> Vec<Effect> {
    ui.click(text);
    ui.keys("c")
}

/// A note goes to GitHub with the numbers of the whole pull request.
#[test]
fn a_note_on_a_new_line_is_about_the_whole_pull_request() {
    let place = |ui: &mut Ui| {
        note_about(ui, NEW_LINE);
        ui.read();
        ui.text()
    };
    let new = place(&mut only_new(&Ok(added())));
    let all = place(&mut changes(known()));
    let place = "Note on \"src/webhook/retry.rs\", line 45";
    assert!(new.contains(place), "{new}");
    assert!(all.contains(place), "{all}");

    // GitHub takes no note there, or takes it for another line.
    for text in ["self.log(&hook);", "// Moved.", "// Only here."] {
        let mut ui = only_new(&Ok(added()));
        assert_eq!(note_about(&mut ui, text), []);
        let why = "This line can't have a note here. Press Esc and then d to see all changes.";
        assert_shows(&ui, &["Comment on #88", why]);
    }
}

#[test]
fn the_reason_against_a_note_names_your_own_key() {
    let way = "Press Esc and then z";
    for (keys, is_named) in [(vec!["z".to_string()], true), (Vec::new(), false)] {
        let own = [("only_new".to_string(), keys)].into();
        let keymap = KeyMap::with(&own).expect("valid keys");
        let mut ui = list_with(keymap, known(), &[story(142)]);
        ui.key(ENTER);
        ui.size = (100, 90);
        ui.keys("4");
        read(&mut ui, &Ok(added()));
        // The menu does it without a key, too.
        ui.keys(" ");
        ui.keys("only what is new");
        ui.key(ENTER);
        read(&mut ui, &Ok(added()));
        note_about(&mut ui, "// Only here.");
        assert_shows(
            &ui,
            &["Comment on #88", "This line can't have a note here."],
        );
        assert_eq!(ui.shows(way), is_named, "{}", ui.text());
        assert!(!ui.shows("Press Esc and then {"), "{}", ui.text());
        assert_eq!(ui.shows("to see all changes"), is_named, "{}", ui.text());
    }
}

#[test]
fn notes_on_older_lines_are_only_counted() {
    let mut s = known();
    let pr = pr_in(&mut s, 88).clone();
    let note = |number: u32, text: &str| {
        let row = row(RowKind::Added, None, Some(number), text);
        LineRemark::about("src/webhook/retry.rs", &[&row], &format!("On {number}")).expect("a note")
    };
    let attempt = "        for attempt in 0..self.max_retries {";
    s.reviews = vec![ReviewDraft {
        given: Vec::new(),
        folder: None,
        of: pr.id.into(),
        head: pr.head,
        verdict: None,
        body: String::new(),
        lines: vec![note(39, attempt), note(45, &format!("        {NEW_LINE}"))],
        lost: Vec::new(),
        at: now(),
    }];
    let mut ui = changes(s);
    assert!(ui.shows("On 39") && ui.shows("On 45"), "{}", ui.text());
    ui.keys("d");
    read(&mut ui, &Ok(added()));

    let hidden = "1 note of yours is about lines that aren't shown here.";
    assert!(ui.shows(hidden) && ui.shows("On 45"), "{}", ui.text());
    assert!(!ui.shows("On 39"), "{}", ui.text());
}

/// The number is that of the old version, and here it stands for another line.
#[test]
fn a_note_on_a_removed_line_is_only_counted() {
    let mut s = known();
    let pr = pr_in(&mut s, 88).clone();
    let gone = row(RowKind::Removed, Some(39), None, GONE_LINE);
    let note = LineRemark::about("src/webhook/retry.rs", &[&gone], "On the old one");
    s.reviews = vec![ReviewDraft {
        given: Vec::new(),
        folder: None,
        of: pr.id.into(),
        head: pr.head,
        verdict: None,
        body: String::new(),
        lines: vec![note.expect("a note")],
        lost: Vec::new(),
        at: now(),
    }];
    let Since::Added(mut new) = added() else {
        panic!("no changes");
    };
    let ChangeBody::Rows(hunks) = &mut new.files[1].body else {
        panic!("no lines");
    };
    let line = row(RowKind::Same, Some(39), Some(39), "    // Line 39.");
    hunks[0].lines.insert(0, line);
    let mut ui = changes(s);
    assert!(ui.shows("On the old one"), "{}", ui.text());
    ui.keys("d");
    read(&mut ui, &Ok(Since::Added(new)));

    let hidden = "1 note of yours is about lines that aren't shown here.";
    assert!(ui.shows(hidden), "{}", ui.text());
    assert!(!ui.shows("On the old one"), "{}", ui.text());
}

/// GitHub takes a note only within one part.
#[test]
fn a_note_over_two_parts_of_the_whole_pull_request_is_refused() {
    let halve = |content: &mut Content| {
        let Content::Changes(changes) = content else {
            return;
        };
        let ChangeBody::Rows(hunks) = &mut changes.files[0].body else {
            panic!("no lines");
        };
        let lines = &mut hunks[0].lines;
        let end = lines.iter().position(|row| row.new == Some(46));
        let lines = lines.split_off(end.expect("the line"));
        let header = "@@ -40 +46,2 @@".into();
        hunks.push(Hunk {
            named: None,
            header,
            lines,
        });
    };
    let mut ui = detail(known(), story(142));
    ui.size = (100, 90);
    ui.keys("4");
    read_with(&mut ui, &Ok(added()), halve);
    ui.keys("d");
    read_with(&mut ui, &Ok(added()), halve);

    ui.click(NEW_LINE);
    // A comment stands between the two.
    ui.keys("Vjj");
    assert!(ui.shows("2 lines selected"), "{}", ui.text());
    ui.keys("c");
    let why = "This line can't have a note here. Press Esc and then d to see all changes.";
    assert_shows(&ui, &["Comment on #88", why]);
}

/// The changes of #88 in a pane beside a shell, which has the keys.
fn beside_a_shell() -> Split {
    let mut split = Split::new((220, 60));
    split.open("alpha");
    split.list_beside('v');
    split.keys("/PAY-142");
    split.key(ENTER);
    split.keys("gs");
    split.ui.keys("4");
    split.ui.read();
    assert!(split.ui.shows(OLD_LINE), "{}", split.ui.text());
    split.window("h");
    split
}

#[test]
fn only_a_pane_in_view_counts_as_seen() {
    let mut split = beside_a_shell();
    push(&mut split.ui, 30, "f00d", &Ok(added()));
    let hears = |split: &mut Split| {
        let is_seen = |x: &&ToEngine| matches!(x, ToEngine::Seen { head, .. } if head.0 == "f00d");
        split.told().iter().filter(is_seen).count()
    };
    // There is only room for the pane with the keys.
    split.ui.size = (80, 24);
    let text = split.ui.text();
    assert!(
        text.contains("alpha") && !text.contains("Changes"),
        "{text}"
    );
    split.keys("j");
    split.tick();
    assert_eq!(hears(&mut split), 0);

    split.ui.size = (220, 60);
    assert!(split.ui.shows(OLD_LINE), "{}", split.ui.text());
    split.keys("j");
    split.tick();
    assert_eq!(hears(&mut split), 1);
}

/// More commits come while the user reads.
#[test]
fn what_is_new_goes_on_from_the_same_commit() {
    let mut ui = only_new(&Ok(added()));
    let at: Timestamp = now() + SignedDuration::from_secs(20);
    let (ask, about) = ui.looks_for(at).expect("a question");
    assert_eq!(about, Subject::Changes(pr_id(88)));
    let answer = look_in_demo(&about);
    let Ok(Content::Changes(mut changes)) = answer else {
        panic!("no changes");
    };
    changes.head = Sha("f00d".into());
    let answer = Ok(Box::new(Content::Changes(changes)));
    ui.app.on_message(ToUi::Look {
        ask,
        at: about,
        answer,
    });

    let mut asked = Vec::new();
    let effects = ui.app.on_tick(at);
    asked.extend(effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Look { at, .. }) => Some(at.clone()),
        _ => None,
    }));
    let since = Subject::Since {
        pr: pr_id(88),
        from: old().commit,
        to: Sha("f00d".into()),
    };
    assert_eq!(asked, [since]);
    let told = seen(effects);
    assert!(!told.iter().any(|(_, head)| head.0 == "f00d"), "{told:?}");
    assert!(!ui.shows(NEW_LINE), "those are of an older commit");
}
