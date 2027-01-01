//! The user changes how an AI would split a pull request, with the keys and with the mouse.

use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;
use jiff::{SignedDuration, Timestamp};

use super::detail_support::*;
use super::new_story_support::{answer, asked};
use super::proposed_split::{changes, knows, part, proposal, with_split};
use super::support::*;

const FIRST: &str = "1. Send failed webhooks again";
const SECOND: &str = "2. Read the waiting time";
const KEPT: &str = "Your parts are kept. Only you see them.";

/// The page with the parts of #88.
fn form() -> Ui {
    let mut ui = with_split(|_| {});
    let effects = ui.command(":split change");
    assert_eq!(effects, [], "nothing is asked before the user keeps it");
    assert!(
        ui.shows("How to split shop/billing-api#88"),
        "{}",
        ui.text()
    );
    ui
}

/// What `Enter` lets the engine keep.
fn kept(ui: &mut Ui) -> (u64, SplitChange) {
    match asked(&ui.key(ENTER)) {
        (ask, StoryRequest::Ai(AiRequest::ChangeSplit(change))) => (ask, *change),
        other => panic!("a change of a split, not {other:?}"),
    }
}

fn files(change: &SplitChange) -> Vec<&[usize]> {
    change.parts.iter().map(|part| &part.files[..]).collect()
}

fn titles(change: &SplitChange) -> Vec<&str> {
    change.parts.iter().map(|part| &part.title[..]).collect()
}

/// A third part, so that one can go.
fn form_with_three() -> Ui {
    let mut ui = with_split(|known| known.said.parts.push(part("Tell the shop", &[3], &[1])));
    ui.command(":split change");
    ui
}

#[test]
fn all_parts_and_files_stand_in_one_list() {
    for (width, height) in [(80, 24), (160, 45)] {
        let mut ui = form();
        ui.size = (width, height);
        insta::assert_snapshot!(format!("changed_split_{width}x{height}"), ui.text());
    }
}

#[test]
fn a_part_moves_down_and_the_engine_hears_what_the_user_saw() {
    let mut ui = form();

    ui.keys("J");
    assert!(ui.shows("2. Send failed webhooks again"), "{}", ui.text());
    let (_, change) = kept(&mut ui);

    let known = proposal();
    assert_eq!(
        (change.pr.clone(), change.head.clone()),
        (known.pr, known.head)
    );
    assert_eq!(change.seen, known.said.parts);
    let titles = titles(&change);
    assert_eq!(
        titles,
        ["Read the waiting time", "Send failed webhooks again"]
    );
}

#[test]
fn a_file_moves_through_the_parts_with_the_cursor_on_it() {
    let mut ui = form();
    // The first file of the first part.
    ui.keys("jJ");
    ui.keys("J");
    assert!(ui.shows("In none of the parts"), "{}", ui.text());
    ui.keys("K");
    let (_, change) = kept(&mut ui);

    assert_eq!(files(&change), [&[1][..], &[1, 2, 0]]);
}

/// It is still in the other one.
#[test]
fn a_shared_file_that_leaves_one_part_stays_in_the_other() {
    let mut ui = form();
    ui.keys("jj");
    ui.keys("x");
    // The cursor is on the same file, in the second part now.
    ui.keys("K");
    let (_, change) = kept(&mut ui);

    assert_eq!(files(&change), [&[0, 1][..], &[2]]);
}

#[test]
fn a_file_of_no_part_goes_into_the_last_one() {
    let mut ui = form();
    ui.click("docs/webhooks.md");
    ui.keys("J");
    assert!(
        ui.shows("It is in none of the parts already."),
        "{}",
        ui.text()
    );
    ui.keys("K");
    let (_, change) = kept(&mut ui);

    assert_eq!(files(&change), [&[0, 1][..], &[1, 2, 3]]);
}

#[test]
fn a_part_gets_another_title() {
    let mut ui = form();
    ui.keys("j");
    ui.click(SECOND);
    ui.keys("r");
    ui.ctrl('u');
    ui.key(ENTER);
    assert!(
        ui.shows("Write a title of at most 200 characters."),
        "{}",
        ui.text()
    );
    // Its letters are no commands here.
    ui.keys("Join x");
    ui.key(ENTER);
    assert!(ui.shows("2. Join x"), "{}", ui.text());
    let (_, change) = kept(&mut ui);

    assert_eq!(titles(&change), ["Send failed webhooks again", "Join x"]);
}

#[test]
fn a_title_can_stay_as_it_was() {
    let mut ui = form();
    ui.keys("r");
    ui.keys(" and more");
    ui.key(ESC);

    assert!(ui.shows(FIRST) && !ui.shows("and more"), "{}", ui.text());
    // Nothing has changed, so there is nothing to keep or to lose.
    assert_eq!(ui.key(ENTER), []);
    assert!(!ui.shows("How to split shop"), "{}", ui.text());
}

#[test]
fn a_title_can_be_clicked_and_pasted_into() {
    let mut ui = form();
    ui.keys("r");
    let (x, y) = ui.place_of("Title > Send failed");
    let before_failed = u16::try_from("Title > Send ".len()).expect("a column");
    ui.mouse(LEFT, (x + before_failed, y));
    ui.app.on_paste("all\n");
    ui.keys(" ");
    ui.key(ENTER);
    // Without a title that is typed, there is nothing to paste into.
    ui.app.on_paste("more");
    let (_, change) = kept(&mut ui);

    assert_eq!(
        titles(&change),
        ["Send all failed webhooks again", "Read the waiting time"]
    );
}

/// A click on another row would give the typed title to that part.
#[test]
fn a_click_does_not_move_a_title_to_another_part() {
    let mut ui = form();
    ui.double_click(FIRST);
    ui.keys(" now");
    ui.click(SECOND);
    ui.key(ENTER);
    let (_, change) = kept(&mut ui);

    let titles = titles(&change);
    assert_eq!(
        titles,
        ["Send failed webhooks again now", "Read the waiting time"]
    );
}

#[test]
fn parts_can_be_joined_and_dropped_until_two_are_left() {
    let mut ui = form_with_three();
    ui.keys("m");
    assert!(ui.shows("2. Tell the shop"), "{}", ui.text());
    ui.keys("m");
    assert!(
        ui.shows("With fewer than two parts, nothing is split."),
        "{}",
        ui.text()
    );
    ui.keys("x");
    assert!(
        ui.shows("With fewer than two parts, nothing is split."),
        "{}",
        ui.text()
    );
    let (_, change) = kept(&mut ui);
    assert_eq!(files(&change), [&[0, 1, 2][..], &[3]]);

    let mut ui = form_with_three();
    ui.click("3. Tell the shop");
    ui.keys("m");
    assert!(
        ui.shows("There is no part after this one."),
        "{}",
        ui.text()
    );
    ui.keys("x");
    // The cursor stays on a part.
    ui.keys("K");
    let (_, change) = kept(&mut ui);
    assert_eq!(files(&change), [&[1, 2][..], &[0, 1]]);
}

#[test]
fn it_goes_no_further_than_the_ends() {
    let mut ui = form();
    let end = "It can't go any further.";
    ui.keys("K");
    assert!(ui.shows(end), "{}", ui.text());
    ui.keys("j");
    assert!(!ui.shows(end), "{}", ui.text());
    ui.keys("K");
    assert!(ui.shows(end), "{}", ui.text());
    ui.click(SECOND);
    assert!(!ui.shows(end), "{}", ui.text());
    ui.keys("J");
    assert!(ui.shows(end), "{}", ui.text());
}

/// Nobody has to close the page and lose all of it.
#[test]
fn the_parts_of_the_ai_come_back_before_anything_was_kept() {
    let mut ui = form();
    assert!(!ui.shows("o Reset"), "{}", ui.text());
    ui.keys("J");
    ui.keys("jx");
    ui.keys("o");

    assert!(ui.shows(FIRST) && !ui.shows("o Reset"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), [], "nothing has changed");
    assert!(!ui.shows("How to split shop"), "{}", ui.text());
}

/// Also after the user has kept others before.
#[test]
fn the_parts_of_the_ai_come_back() {
    let by_ai = proposal().said.parts;
    let mut ui = with_split(|known| {
        known.said.by_ai = Some(known.said.parts.clone());
        known.said.parts.reverse();
    });
    assert!(ui.shows("You have changed these parts."), "{}", ui.text());
    ui.command(":split change");
    ui.click("Reset");
    assert!(ui.shows(FIRST) && !ui.shows("Reset"), "{}", ui.text());
    let (_, change) = kept(&mut ui);

    assert_eq!(change.parts, by_ai);
}

#[test]
fn every_key_can_be_clicked() {
    let mut ui = form_with_three();
    ui.click("J Down");
    ui.click("K Up");
    ui.click("m Join");
    ui.click("r Rename");
    ui.click("Esc Leave it");
    ui.click("src/webhook/retry.rs");
    ui.click("x Take out");
    let (_, change) = asked_by_click(&mut ui);

    assert_eq!(files(&change), [&[1, 2][..], &[3]]);
}

fn asked_by_click(ui: &mut Ui) -> (u64, SplitChange) {
    match asked(&ui.click("Enter Keep")) {
        (ask, StoryRequest::Ai(AiRequest::ChangeSplit(change))) => (ask, *change),
        other => panic!("a change of a split, not {other:?}"),
    }
}

#[test]
fn it_closes_once_the_parts_are_kept() {
    let mut ui = form();
    ui.keys("J");
    let (ask, _) = kept(&mut ui);
    // Nobody knows yet whether it was kept.
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows("How to split shop"), "{}", ui.text());

    answer(&mut ui, ask, StoryAnswer::Done(KEPT.into()));

    assert!(
        !ui.shows("How to split shop/billing-api#88"),
        "{}",
        ui.text()
    );
    assert!(ui.shows(KEPT), "{}", ui.text());
    let read = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(read, Some(Subject::Split(pr_id(88))));
}

#[test]
fn what_was_not_kept_is_still_there() {
    let mut ui = form();
    ui.keys("J");
    let (ask, first) = kept(&mut ui);

    answer(
        &mut ui,
        ask,
        StoryAnswer::Failed("The disk is full.".into()),
    );

    assert!(ui.shows("The disk is full."), "{}", ui.text());
    let (_, again) = kept(&mut ui);
    assert_eq!(again, first);
}

#[test]
fn changes_go_only_after_a_yes() {
    let mut ui = form();
    ui.keys("J");
    ui.key(ESC);
    assert!(
        ui.shows("Throw your changes of the parts away?"),
        "{}",
        ui.text()
    );
    ui.keys("n");
    assert!(ui.shows("2. Send failed webhooks again"), "{}", ui.text());
    ui.key(ESC);
    ui.keys("y");
    assert!(!ui.shows("How to split shop"), "{}", ui.text());
}

/// They are nowhere else.
#[test]
fn a_new_proposal_replaces_changed_parts_only_after_a_yes() {
    let mut ui = with_split(|known| known.said.by_ai = Some(Vec::new()));

    assert_eq!(ui.command(":split"), []);
    assert!(
        ui.shows("You have changed the parts of this split."),
        "{}",
        ui.text()
    );
    assert_eq!(ui.keys("n"), []);
    ui.command(":split");
    // Another window can change them in the meantime, and the user has not said yes to that.
    let others = with_parts(vec![part("Others", &[0], &[]), part("More", &[1], &[])]);
    reads_later(&mut ui, &others);
    let (_, request) = asked(&ui.keys("y"));

    let StoryRequest::Ai(AiRequest::Split { id, gives_up, .. }) = request else {
        panic!("a question for a split, not {request:?}");
    };
    assert_eq!(gives_up, Some(proposal().said.parts));
    // To stop it needs no yes.
    let (_, request) = asked(&ui.command(":split"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
}

/// So the user sees at once which parts are there now, and is asked about those.
#[test]
fn a_refused_proposal_shows_what_another_window_has_kept() {
    let mut ui = with_split(|_| {});
    let (ask, _) = asked(&ui.command(":split"));
    let others = with_parts(vec![part("Others", &[0], &[]), part("More", &[1], &[])]);

    answer(&mut ui, ask, StoryAnswer::Failed("They stay.".into()));

    reads_now(&mut ui, &others);
    assert!(ui.shows("They stay."), "{}", ui.text());
    assert_eq!(ui.command(":split"), []);
    assert!(
        ui.shows("You have changed the parts of this split."),
        "{}",
        ui.text()
    );
}

/// A file can be gone since the AI has named it. That isn't the user's doing.
#[test]
fn the_parts_of_the_ai_come_back_also_with_a_file_in_only_one() {
    let mut ui = with_split(|known| {
        let by_ai = vec![part("All", &[0, 1], &[0]), part("Nothing", &[], &[])];
        known.said.by_ai = Some(by_ai);
    });
    ui.command(":split change");
    ui.keys("o");

    let (_, change) = kept(&mut ui);

    assert_eq!(files(&change), [&[0, 1][..], &[]]);
}

fn with_parts(parts: Vec<ProposedPart>) -> KnownSplit {
    let mut known = proposal();
    known.said.by_ai = Some(Vec::new());
    known.said.parts = parts;
    known
}

fn reads_later(ui: &mut Ui, known: &KnownSplit) {
    reads_until(ui, known, now() + SignedDuration::from_secs(60));
}

fn reads_now(ui: &mut Ui, known: &KnownSplit) {
    reads_until(ui, known, now());
}

fn reads_until(ui: &mut Ui, known: &KnownSplit, at: Timestamp) {
    while let Some((ask, at)) = ui.looks_for(at) {
        let mut content = look_in_demo(&at).expect("the demo has it");
        knows(known)(&mut content);
        let answer = Ok(Box::new(content));
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
}

/// The changes are here, but the engine has said this about the split, or nothing yet.
fn without_split(answer: Option<&str>) -> Ui {
    let mut ui = detail(snapshot(), story(142));
    ui.size = (120, 90);
    ui.keys("4");
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match (&at, answer) {
            (Subject::Split(_), None) => break,
            (Subject::Split(_), Some(why)) => Err(why.into()),
            _ => look_in_demo(&at)
                .map(Box::new)
                .map_err(|error| error.to_string()),
        };
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    ui
}

#[test]
fn it_says_why_there_are_no_parts() {
    let cases = vec![
        (
            changes(),
            "Nobody has said yet how to split this. :split asks an AI.",
        ),
        (
            with_split(|known| known.said.parts.clear()),
            "The AI would leave this as one pull request, so there are no parts.",
        ),
        (
            with_split(|known| known.head = Sha("0ld".into())),
            "These parts are about an older commit. :split asks again.",
        ),
        (
            detail(snapshot(), story(142)),
            "Open the Changes tab of a pull request first.",
        ),
        (
            without_split(None),
            "How to split this isn't here yet. Try again in a moment.",
        ),
        (
            without_split(Some("The engine is busy.")),
            "cruisectl couldn't read how to split this. It tries again by itself.",
        ),
    ];
    for (mut ui, why) in cases {
        assert_eq!(ui.command(":split change"), []);
        assert!(ui.shows(why), "{why}: {}", ui.text());
        assert!(!ui.shows("How to split shop"), "{}", ui.text());
    }
}

#[test]
fn a_right_click_has_it_only_if_there_are_parts() {
    let entry = "Change the parts (:split change)";
    let mut ui = with_split(|_| {});
    ui.right_click("Send failed webhooks again");
    ui.click(entry);
    assert!(
        ui.shows("How to split shop/billing-api#88"),
        "{}",
        ui.text()
    );

    let mut ui = changes();
    ui.right_click("src/webhook/retry.rs");
    assert!(ui.shows("(:split)") && !ui.shows(entry), "{}", ui.text());
}

/// Text of an AI, and names of files from anybody.
#[test]
fn nothing_strange_reaches_the_terminal() {
    let mut ui = with_split(|known| {
        known.said.parts[0].title = "Ends\u{1b}[2J \u{202e}here".into();
        known.said.files[0].path = "src/\u{1b}]0;x\u{7}\u{202e}a.rs".into();
    });
    ui.command(":split change");
    ui.keys("r");
    let text = ui.text();
    assert!(text.contains("How to split shop"), "{text}");
    assert!(!text.contains(['\u{1b}', '\u{7}', '\u{202e}']), "{text}");
}

/// An image has something in it, although nobody counts its lines.
#[test]
fn a_file_without_known_lines_is_not_called_empty() {
    let mut ui = form();
    let logo = "assets/logo.png (nobody counted its lines)";
    assert!(ui.shows(logo), "{}", ui.text());
    ui.click("assets/logo.png");
    ui.keys("K");

    assert!(ui.shows(logo), "{}", ui.text());
    let size = "(1 to 8 changed lines in 3 files, not all counted)";
    assert!(ui.shows(size), "{}", ui.text());
    kept(&mut ui);
}

/// What the terminal can't show isn't in the typed title, so it would be another one.
#[test]
fn a_title_that_nobody_changed_is_no_change() {
    let mut ui = with_split(|known| known.said.parts[0].title = "Send\u{202e} it".into());
    ui.command(":split change");
    ui.keys("r");
    ui.key(ENTER);

    assert_eq!(ui.key(ENTER), []);
    assert!(!ui.shows("How to split shop"), "{}", ui.text());
}

/// Such as for hints, which can take minutes.
#[test]
fn an_answer_to_something_else_leaves_the_page_open() {
    let mut ui = with_split(|_| {});
    let (hints, _) = asked(&ui.command(":hints"));
    ui.command(":split change");
    ui.keys("J");
    let (ask, _) = kept(&mut ui);

    answer(
        &mut ui,
        hints,
        StoryAnswer::Done("Here are the hints.".into()),
    );
    assert!(ui.shows("2. Send failed webhooks again"), "{}", ui.text());

    answer(&mut ui, ask, StoryAnswer::Done(KEPT.into()));
    assert!(!ui.shows("How to split shop"), "{}", ui.text());
}

/// In a window without room nobody sees that it is there.
#[test]
fn a_half_typed_title_is_not_lost_without_a_warning() {
    let mut ui = form();
    ui.keys("r");
    ui.keys(" now");
    ui.size = (20, 5);
    ui.text();

    assert_eq!(ui.command(":q"), []);
    assert!(ui.command(":q").contains(&Effect::Quit));
}

const TOO_FEW_FILES: &str = "At least two parts need a file.";

#[test]
fn parts_without_files_are_not_kept() {
    let mut ui = form();
    // The first part loses both of its files.
    ui.keys("jx");
    ui.click(FIRST);
    ui.keys("jx");

    assert!(
        ui.shows("1. Send failed webhooks again (no file)"),
        "{}",
        ui.text()
    );
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows(TOO_FEW_FILES), "{}", ui.text());

    ui.click(SECOND);
    ui.keys("jK");
    let (_, change) = kept(&mut ui);
    assert_eq!(files(&change), [&[1][..], &[2]]);
}

/// The AI didn't name anything wrong there.
#[test]
fn a_part_that_the_user_has_emptied_is_not_called_unknown() {
    let mut ui = with_split(|known| {
        known.said.parts.push(part("Tell the shop", &[], &[]));
        known.said.by_ai = Some(known.said.parts.clone());
        known.said.parts[0].files.clear();
    });
    let text = ui.text();
    assert!(
        text.contains("It has no file. You have taken all out."),
        "{text}"
    );
    let unknown = "No known file, so nobody knows how big this part is.";
    assert_eq!(text.matches(unknown).count(), 1, "{text}");

    ui.command(":split change");
    assert!(
        ui.shows("1. Send failed webhooks again (no file)"),
        "{}",
        ui.text()
    );
    assert!(
        ui.shows("3. Tell the shop (no known file)"),
        "{}",
        ui.text()
    );
}

/// Also the way out, with every key that the page can have.
#[test]
fn all_keys_have_room_in_a_small_window() {
    let mut ui = form_with_three();
    ui.size = (80, 24);
    ui.text();
    ui.keys("J");
    insta::assert_snapshot!("changed_split_with_all_keys_80x24", ui.text());
    ui.click("Esc Cancel");
    assert!(
        ui.shows("Throw your changes of the parts away?"),
        "{}",
        ui.text()
    );
}

/// Otherwise two files of one folder look the same.
#[test]
fn a_long_path_and_a_long_title_keep_what_matters() {
    let mut ui = with_split(|known| {
        let deep = "services/billing/src/main/java/com/example/shop/billing/webhooks/delivery";
        known.said.files[0].path = format!("{deep}/RetryPolicy.java");
        known.said.files[1].path = format!("{deep}/RetryQueue.java");
        known.said.parts[0].title = "Send the webhooks that failed once more, with a waiting \
                                     time that grows after each try"
            .into();
    });
    ui.command(":split change");
    ui.size = (80, 24);
    insta::assert_snapshot!("changed_split_with_long_names_80x24", ui.text());
}

/// It is on its way, so there is nothing that could be thrown away.
#[test]
fn the_page_can_be_closed_before_the_engine_has_answered() {
    let mut ui = form();
    ui.keys("J");
    let (ask, _) = kept(&mut ui);

    assert_eq!(ui.key(ESC), []);
    assert!(!ui.shows("How to split shop"), "{}", ui.text());
    assert!(!ui.shows("Throw your changes"), "{}", ui.text());

    answer(&mut ui, ask, StoryAnswer::Done(KEPT.into()));
    assert!(ui.shows(KEPT), "{}", ui.text());
}

/// Nobody will answer any more, so the next Enter has to send it again.
#[test]
fn the_parts_can_be_kept_again_after_the_engine_was_gone() {
    let mut ui = form();
    ui.keys("J");
    let (_, first) = kept(&mut ui);
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot())));

    let (_, again) = kept(&mut ui);
    assert_eq!(again, first);
}
