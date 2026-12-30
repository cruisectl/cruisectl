//! How an AI would split a pull request: only once the user asks, only for them, and as
//! nothing that has been checked.

use cruisectl::domain::*;
use cruisectl::protocol::ToUi;

use super::detail_support::*;
use super::hints::{ALERT, hints, knows as knows_hints};
use super::new_story_support::{answer, asked};
use super::since::head;
use super::support::*;

const WAITS: &str = "AI looks at how to split";

fn file(path: &str, lines: u32) -> SplitFile {
    SplitFile {
        path: path.into(),
        lines,
    }
}

pub fn part(title: &str, files: &[usize], criteria: &[usize]) -> ProposedPart {
    ProposedPart {
        title: title.into(),
        words: format!("Why {title} stands here."),
        files: files.into(),
        criteria: criteria.into(),
    }
}

pub fn proposal() -> KnownSplit {
    KnownSplit {
        pr: pr_id(88),
        head: head(),
        by: "Claude Code".into(),
        at: ago(120),
        said: ProposedSplit {
            why: "The loop can go before its settings.".into(),
            by_ai: None,
            parts: vec![
                part("Send failed webhooks again", &[0, 1], &[0]),
                part("Read the waiting time", &[1, 2], &[]),
            ],
            files: vec![
                file("src/webhook/retry.rs", 9),
                file("tests/webhook_retry.rs", 7),
                file("config/shared.toml", 1),
                file("docs/webhooks.md", 30),
                file("assets/logo.png", 0),
            ],
            generated: vec!["Cargo.lock".into()],
            criteria: vec![
                "Failed webhooks are sent again".into(),
                "An alert names the shop".into(),
            ],
            made_up: 1,
            gaps: vec![HintGap::File {
                path: "assets/logo.png".into(),
                why: NoLines::Binary,
            }],
        },
    }
}

pub fn knows(known: &KnownSplit) -> impl Fn(&mut Content) {
    move |content| {
        if let Content::Split(split) = content {
            *split = Some(Box::new(known.clone()));
        }
    }
}

/// The changes of #88, for which an AI has said this.
pub fn with_split(change: impl FnOnce(&mut KnownSplit)) -> Ui {
    let mut known = proposal();
    change(&mut known);
    let mut ui = tab_with(snapshot(), story(142), "4", knows(&known));
    ui.size = (120, 120);
    ui
}

/// The changes of #88. Nobody has asked an AI.
pub fn changes() -> Ui {
    let mut ui = tab(snapshot(), story(142), "4");
    ui.size = (120, 90);
    ui
}

#[test]
fn it_asks_about_the_commit_on_the_screen_and_can_be_stopped() {
    let mut ui = changes();

    let (_, request) = asked(&ui.command(":split"));

    let StoryRequest::Ai(AiRequest::Split {
        id,
        pr,
        head: at,
        agreed,
        gives_up,
    }) = request
    else {
        panic!("a question for a split, not {request:?}");
    };
    assert_eq!((pr, at, agreed), (pr_id(88), head(), None));
    assert_eq!(gives_up, None);
    let last = ui.text().lines().last().map(str::to_owned);
    assert!(
        last.is_some_and(|last| last.contains(WAITS)),
        "{}",
        ui.text()
    );
    assert!(ui.shows("Only you see what it says."), "{}", ui.text());
    let (_, request) = asked(&ui.command(":split"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
}

/// Both cost usage, so stopping one must not end or start the other.
#[test]
fn hints_and_a_split_can_be_under_way_at_once() {
    let mut ui = changes();
    let (_, hints) = asked(&ui.command(":hints"));
    let (_, split) = asked(&ui.command(":split"));
    let StoryRequest::Ai(AiRequest::Hints { id: hints, .. }) = hints else {
        panic!("a question for hints, not {hints:?}");
    };
    let StoryRequest::Ai(AiRequest::Split { id: split, .. }) = split else {
        panic!("a question for a split, not {split:?}");
    };

    for (command, id) in [(":split", split), (":hints", hints)] {
        let (_, request) = asked(&ui.command(command));
        assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
    }
}

#[test]
fn each_pull_request_of_a_story_is_asked_about_by_itself() {
    let mut ui = detail(two_prs(), story(142));
    ui.keys("4");
    ui.read();
    let (_, request) = asked(&ui.command(":split"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Split { pr, .. }) if pr == pr_id(88)));

    ui.keys("l");
    // The demo doesn't know this one.
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(at, Subject::Changes(pr_id(77)));
    let changes = look_in_demo(&Subject::Changes(pr_id(88))).expect("changes");
    let answer = Ok(Box::new(changes));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    let (_, request) = asked(&ui.command(":split"));

    let is_new =
        matches!(&request, StoryRequest::Ai(AiRequest::Split { pr, .. }) if *pr == pr_id(77));
    assert!(is_new, "{request:?}");
}

#[test]
fn no_change_goes_to_an_ai_before_a_yes() {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: "May Claude Code see these changes?".into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    let mut ui = changes();
    let (ask, _) = asked(&ui.command(":split"));
    answer(&mut ui, ask, question.clone());
    assert!(ui.shows("May Claude Code see these changes?"));

    let (_, request) = asked(&ui.keys("y"));

    let StoryRequest::Ai(AiRequest::Split { pr, agreed, .. }) = request else {
        panic!("a question for a split, not {request:?}");
    };
    assert_eq!((pr, agreed), (pr_id(88), Some(target)));

    let mut ui = changes();
    let (ask, _) = asked(&ui.command(":split"));
    answer(&mut ui, ask, question);
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Nothing was sent."), "{}", ui.text());
}

#[test]
fn it_says_where_it_works() {
    let mut ui = tab(snapshot(), story(142), "1");
    assert_eq!(ui.command(":split"), []);
    let why = "Open the Changes tab of a pull request first.";
    assert_eq!(ui.bottom().trim(), why);

    let merged = with(|s| pr_in(s, 88).state = PrState::Merged(ago(5)));
    let mut ui = tab(merged, story(142), "4");
    assert_eq!(ui.command(":split"), []);
    assert_eq!(ui.bottom().trim(), "This pull request isn't open any more.");

    let mut ui = changes();
    ui.keys("?");
    assert_eq!(ui.command(":split"), []);
    assert!(ui.shows("Close this first."), "{}", ui.text());
}

#[test]
fn a_right_click_has_it_too() {
    let mut ui = changes();
    ui.right_click(ALERT);
    let (ask, request) = asked(&ui.click("Ask an AI how to split it (:split)"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Split { .. })));

    ui.right_click(ALERT);
    assert!(ui.shows("Get hints from an AI (:hints)"), "{}", ui.text());
    let (_, request) = asked(&ui.click("Stop asking how to split it (:split)"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Stop { .. })));
    answer(&mut ui, ask, StoryAnswer::Failed("Stopped.".into()));
    assert!(!ui.shows(WAITS), "{}", ui.text());
}

#[test]
fn a_new_proposal_shows_at_once() {
    let mut ui = changes();
    let (ask, _) = asked(&ui.command(":split"));
    assert_eq!(ui.looks_for(now()), None, "nothing is due yet");

    let done = "Claude Code has looked at how to split shop/billing-api#88.";
    answer(&mut ui, ask, StoryAnswer::Done(done.into()));

    let bottom = ui.bottom();
    assert!(bottom.contains(done), "{bottom}");
    assert!(
        bottom.contains("Its proposal stands above the files."),
        "{bottom}"
    );
    ui.read_changed(knows(&proposal()));
    assert!(
        ui.shows("How Claude Code would split this"),
        "{}",
        ui.text()
    );
}

#[test]
fn the_parts_stand_above_the_files_with_all_that_they_leave_out() {
    let known = proposal();
    let known = knows(&known);
    let mut ui = tab_with(snapshot(), story(142), "4", move |content| {
        known(content);
        // A settled comment has the sign that a part must never have.
        threads(Vec::clear)(content);
    });
    ui.size = (120, 120);

    for text in [
        "How Claude Code would split this  2h ago, only you see this",
        "Nobody has checked that each part works without",
        "│ The loop can go before its settings.",
        "1. │ Send failed webhooks again",
        "9 to 16 changed lines in 2 files",
        "│ Why Send failed webhooks again stands here.",
        "│ Criterion: Failed webhooks are sent again",
        "src/webhook/retry.rs (9 lines)",
        "tests/webhook_retry.rs (7 lines, also in another part)",
        "2. │ Read the waiting time",
        "1 to 8 changed lines in 2 files",
        "config/shared.toml (1 line)",
        "In none of the parts: 2 files",
        "docs/webhooks.md (30 lines)",
        "assets/logo.png (nobody counted its lines)",
        "None of the parts says that it meets:",
        "│ An alert names the shop",
        "1 more file was written by a program. It follows from the others.",
        "It also named 1 file that isn't in this pull request.",
        "assets/logo.png (not a text)",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
    let place = |text| ui.place_of(text).1;
    assert!(place("How Claude") < place("3 files"), "{}", ui.text());
    assert!(!ui.shows("✓"), "nothing was checked\n{}", ui.text());
    assert!(!ui.shows("No known file"), "{}", ui.text());
    assert!(!ui.shows("splits nothing"), "{}", ui.text());
}

#[test]
fn a_change_that_should_stay_one_says_so() {
    let ui = with_split(|known| {
        known.said.parts.clear();
        known.said.made_up = 0;
        known.said.gaps.clear();
    });

    let text = "It would leave this as one pull request.";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("In none of the parts"), "{}", ui.text());
    assert!(!ui.shows("None of the parts"), "{}", ui.text());
    assert!(!ui.shows("It also named"), "{}", ui.text());
}

/// 0 lines would look like a part that is quickly read.
#[test]
fn a_part_without_a_known_file_has_no_size() {
    let ui = with_split(|known| known.said.parts[0].files.clear());

    let text = "No known file, so nobody knows how big this part is.";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("0 changed lines"), "{}", ui.text());
    assert!(!ui.shows("splits nothing"), "{}", ui.text());
    // It does say what it would meet.
    let text = "Criterion: Failed webhooks are sent again";
    assert!(ui.shows(text), "{}", ui.text());
    let text = "No part with a known file says that it meets:";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("None of the parts"), "{}", ui.text());
}

/// Only its name has changed, and that was read.
#[test]
fn a_file_that_was_only_moved_has_no_lines() {
    let ui = with_split(|known| known.said.files[3] = file("src/moved.rs", 0));

    assert!(ui.shows("src/moved.rs (0 lines)"), "{}", ui.text());
}

/// GitHub counts the lines of a file that the AI must not see.
#[test]
fn a_file_that_the_ai_did_not_get_can_have_lines() {
    let ui = with_split(|known| {
        known.said.gaps = vec![HintGap::File {
            path: "docs/webhooks.md".into(),
            why: NoLines::Private,
        }];
    });

    assert!(ui.shows("docs/webhooks.md (30 lines)"), "{}", ui.text());
}

#[test]
fn several_files_that_nobody_wrote_or_that_are_not_there_are_counted() {
    let ui = with_split(|known| {
        known.said.generated.push("package-lock.json".into());
        known.said.made_up = 3;
    });

    for text in [
        "2 more files were written by a program. They follow from the others.",
        "It also named 3 files that aren't in this pull request.",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

#[test]
fn parts_with_the_same_files_split_nothing() {
    let ui = with_split(|known| known.said.parts[1].files = vec![1, 0]);

    let text = "It has the same files as part 1, so this splits nothing.";
    assert_eq!(ui.text().matches(text).count(), 1, "{}", ui.text());
}

#[test]
fn many_files_do_not_push_the_changes_away() {
    let ui = with_split(|known| {
        let files = (0..500).map(|number| file(&format!("src/f{number}.rs"), 2));
        known.said.files = files.collect();
        known.said.parts = vec![part("All", &(0..300).collect::<Vec<_>>(), &[])];
    });

    assert!(ui.shows("600 changed lines in 300 files"), "{}", ui.text());
    assert!(!ui.shows("600 to 600"), "{}", ui.text());
    assert!(ui.shows("and 290 more"), "{}", ui.text());
    assert!(ui.shows("In none of the parts: 200 files"), "{}", ui.text());
    assert!(ui.shows("and 190 more"), "{}", ui.text());
    assert!(ui.shows("3 files"), "{}", ui.text());
}

#[test]
fn a_proposal_about_an_older_commit_says_so() {
    assert!(!with_split(|_| {}).shows("older commit"));
    let ui = with_split(|known| known.head = Sha("0123abc".into()));

    let text = "This is about an older commit. :split asks again.";
    assert!(ui.shows(text), "{}", ui.text());
}

#[test]
fn a_proposal_that_cannot_be_read_is_not_taken_for_none() {
    let mut ui = detail(snapshot(), story(142));
    ui.size = (120, 90);
    ui.keys("4");
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match at {
            Subject::Split(_) => Err("The database is broken.".into()),
            _ => look_in_demo(&at)
                .map(Box::new)
                .map_err(|error| error.to_string()),
        };
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }

    let text = "! Split: The database is broken.";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(ui.shows("3 files"), "{}", ui.text());
}

/// Whoever wrote the pull request can make an AI say anything.
#[test]
fn nothing_in_it_passes_for_a_part_of_the_page() {
    let ui = with_split(|known| {
        known.said.why = "Fine.\n\n 3 files   +0 -0\u{1b}[31m".into();
        known.said.parts[0].title = "One\n 2. Approved".into();
        known.said.parts[0].words = "Good.\nIn none of the parts: nothing".into();
        known.said.files[0].path = "src/\u{202e}sr.a".into();
    });

    assert!(ui.shows("│ 3 files +0 -0"), "{}", ui.text());
    assert!(ui.shows("1. │ One 2. Approved"), "{}", ui.text());
    assert!(ui.shows("│ In none of the parts: nothing"), "{}", ui.text());
    assert!(ui.shows("src/sr.a (9 lines)"), "{}", ui.text());
    assert!(!ui.text().contains(['\u{1b}', '\u{202e}']));
}

/// Nothing else on the page has an age then.
#[test]
fn it_grows_older_on_the_screen() {
    let no_comments = |content: &mut Content| {
        knows(&proposal())(content);
        threads(Vec::clear)(content);
    };
    let ui = tab_with(snapshot(), story(142), "4", no_comments);
    assert!(ui.shows("2h ago, only you"), "{}", ui.text());

    let later = ui.buffer_at(now() + jiff::SignedDuration::from_hours(3));

    let row = |y| (0..80).map(|x| later[(x, y)].symbol()).collect::<String>();
    let page: Vec<String> = (0..90).map(row).collect();
    let is_there = page.iter().any(|line| line.contains("5h ago, only you"));
    assert!(is_there, "{}", page.join("\n"));
}

#[test]
fn it_moves_neither_the_cursor_nor_the_selection() {
    let mut ui = changes();
    ui.click("for attempt in");
    // Without a selection, only the line under the cursor would be copied.
    ui.keys("Vjj");
    let below = cursor(&ui);

    let (ask, _) = asked(&ui.command(":split"));
    answer(&mut ui, ask, StoryAnswer::Done("Done.".into()));
    ui.read_changed(knows(&proposal()));

    assert_eq!(cursor(&ui), below, "{}", ui.text());
    let copied = format!("{:?}", ui.keys("y"));
    assert!(copied.contains("for attempt in"), "{copied}");
}

#[test]
fn hints_that_come_above_it_do_not_move_the_cursor_in_it() {
    let mut ui = with_split(|_| {});
    ui.click("2. │ Read the waiting time");
    let (ask, _) = asked(&ui.command(":hints"));
    answer(&mut ui, ask, StoryAnswer::Done("Done.".into()));
    ui.read_changed(|content| {
        knows_hints(&hints())(content);
        knows(&proposal())(content);
    });

    assert!(ui.shows("Hints from"), "{}", ui.text());
    let cursor = cursor(&ui);
    assert!(cursor.contains("2. │ Read the waiting time"), "{cursor}");
}

#[test]
fn an_engine_that_stops_does_not_leave_the_user_waiting() {
    let mut ui = changes();
    ui.command(":split");

    ui.app.on_disconnect();

    assert!(!ui.shows(WAITS), "{}", ui.text());
    assert!(ui.shows("Type :split to start again."), "{}", ui.text());
}

#[test]
fn the_proposal_on_both_sizes() {
    let both = |content: &mut Content| {
        knows_hints(&hints())(content);
        knows(&proposal())(content);
    };
    for size in [(160, 80), (80, 60)] {
        let mut ui = tab_with(snapshot(), story(142), "4", both);
        ui.size = size;
        ui.click("How Claude");
        let name = format!("split_{}x{}", size.0, size.1);
        insta::assert_snapshot!(name.as_str(), ui.text());
    }
}
