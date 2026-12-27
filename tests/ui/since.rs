//! Only what is new since the user last looked at a pull request.

use cruisectl::domain::*;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::{SignedDuration, Timestamp};

use super::detail_support::*;
use super::support::*;

const HINT: &str = "New commits came since you last looked, 2h ago.";
const NEW: &str = "Only what is new since you last looked, 2h ago.";
const NEW_LINE: &str = "self.alerts.raise(Alert::WebhookFailed(hook.id)).await;";
/// In all changes, but not among the new ones.
const OLD_LINE: &str = "for attempt in";

fn old() -> SeenCommit {
    SeenCommit {
        commit: Sha("0ld".into()),
        at: ago(120),
    }
}

/// The user has seen an older commit of #88.
fn known() -> Snapshot {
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
    }
}

/// One line of the first file is new, and a merge brought another file.
fn added() -> Since {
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
        old_path: None,
        kind: ChangeKind::Modified,
        added: 1,
        removed: 1,
        body: ChangeBody::Rows(vec![Hunk {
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

fn head() -> Sha {
    pr_in(&mut snapshot(), 88).head.clone()
}

/// Lets the view read what it wants. GitHub finds this between the two commits.
fn read(ui: &mut Ui, since: &Result<Since, String>) -> Vec<Subject> {
    read_with(ui, since, |_| {})
}

/// The same with other changes or comments than in the demo.
fn read_with(
    ui: &mut Ui,
    since: &Result<Since, String>,
    change: impl Fn(&mut Content),
) -> Vec<Subject> {
    let github = cruisectl::demo::ports(now()).github;
    let mut asked = Vec::new();
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match &at {
            Subject::Since { .. } => since.clone().map(|x| Box::new(Content::Since(x))),
            at => {
                let answer = wait(github.look(at)).map(|mut content| {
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
    let answer = wait(cruisectl::demo::ports(now()).github.look(&at)).map(Box::new);
    let answer = answer.map_err(|error| error.to_string());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.app.on_disconnect();
    assert_eq!(seen(ui.app.on_tick(now())), [], "nobody would hear it");
    ui.app.on_message(same_version());

    assert_eq!(seen(ui.app.on_tick(now())), [(pr_id(88), head())]);
    assert_eq!(seen(ui.app.on_tick(now())), []);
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
    assert!(ui.shows("GitHub listed no files, but there are some."));
    let whole = Changes {
        is_cut: false,
        ..none
    };
    let ui = only_new(&Ok(Since::Added(whole)));
    assert!(ui.shows("Nothing in its files is new."), "{}", ui.text());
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
        let why = " This line can't have a note here. Press d to see all changes";
        assert!(ui.bottom().starts_with(why), "{}", ui.bottom());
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
        pr: pr.id,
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

/// More commits come while the user reads.
#[test]
fn what_is_new_goes_on_from_the_same_commit() {
    let mut ui = only_new(&Ok(added()));
    let at: Timestamp = now() + SignedDuration::from_secs(20);
    let (ask, about) = ui.looks_for(at).expect("a question");
    assert_eq!(about, Subject::Changes(pr_id(88)));
    let answer = wait(cruisectl::demo::ports(now()).github.look(&about));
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
    assert_eq!(seen(effects), [(pr_id(88), Sha("f00d".into()))]);
    assert!(!ui.shows(NEW_LINE), "those are of an older commit");
}
