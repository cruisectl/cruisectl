//! What happens to a comment when something goes wrong: the text is never lost,
//! and it is never sent twice by itself.

use crossterm::event::KeyCode;
use cruisectl::domain::*;
use cruisectl::ui::app::Effect;
use cruisectl::ui::editor::Edited;
use uuid::Uuid;

use super::posts_support::*;
use super::support::*;

fn edited(text: &str) -> Edited {
    Edited {
        text: Some(text.into()),
        ..Edited::default()
    }
}

#[test]
fn what_is_typed_is_saved_by_itself() {
    let mut ui = form();
    ui.keys("It");
    let first = tick(&mut ui, 1);
    let (ask, request) = asked(&first);
    assert!(matches!(request, PostRequest::Keep(_)));
    assert_eq!(typed(&first).input.text, "It");
    ui.keys(" works");
    let is_ours = |effect: &Effect| format!("{effect:?}").contains("Keep");
    assert!(!tick(&mut ui, 2).iter().any(is_ours), "one after the other");

    let kept = PostAnswer::Kept {
        id: ID,
        version: typed(&first).typing.now,
        moved: None,
    };
    answer(&mut ui, ask, kept);
    let second = typed(&tick(&mut ui, 3));
    assert_eq!(second.input.text, "It works");
    assert_eq!(second.typing.seen, [typed(&first).typing.now]);
    assert!(!tick(&mut ui, 4).iter().any(is_ours), "nothing is new");
}

/// Without a new word, the engine keeps the version of before.
#[test]
fn a_window_goes_on_with_the_version_that_the_engine_has() {
    let mut ui = form();
    let save = |ui: &mut Ui, seconds, version: Option<Uuid>| {
        let effects = tick(ui, seconds);
        let typing = typed(&effects).typing;
        let version = version.unwrap_or(typing.now);
        let kept = PostAnswer::Kept {
            id: ID,
            version,
            moved: None,
        };
        answer(ui, asked(&effects).0, kept);
        typing
    };
    ui.keys("I");
    let one = save(&mut ui, 1, None).now;
    ui.keys("t");
    ui.key(BACKSPACE);
    let two = save(&mut ui, 2, Some(one)).now;

    ui.keys("t");
    let third = save(&mut ui, 3, None);
    assert_eq!(third.seen, [one, two]);
    ui.keys(" works");
    assert_eq!(typed(&tick(&mut ui, 4)).typing.seen, [third.now]);
}

#[test]
fn a_refused_comment_stays_in_the_form() {
    let mut ui = form();
    ui.keys("It works.");
    let (ask, _) = asked(&ui.ctrl('s'));
    let why = "Jira doesn't let you comment here.".to_string();
    answer(&mut ui, ask, PostAnswer::NotSent { id: ID, why });
    assert!(ui.shows("Jira doesn't let you comment here."));
    assert!(ui.shows("It works."));
    let again = typed(&ui.ctrl('s'));
    assert_eq!(again.input.text, "It works.");
}

#[test]
fn a_question_is_answered_before_anything_is_sent() {
    let question = "Your comment was changed in Jira.\nThere: Old\nHere: New\nReplace it?";
    let ask_user = || PostAnswer::Ask {
        id: ID,
        question: question.into(),
        agree: AGREE,
        audience: None,
    };
    let mut ui = form();
    ui.keys("New");
    let (ask, _) = asked(&ui.ctrl('s'));
    answer(&mut ui, ask, ask_user());
    assert!(ui.shows("There: Old") && ui.shows("Here: New"));
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Who sees it"), "the text is still open");

    let (ask, _) = asked(&ui.ctrl('s'));
    answer(&mut ui, ask, ask_user());
    let (_, request) = asked(&ui.keys("y"));
    let PostRequest::Send { agreed, .. } = request else {
        panic!("it is sent");
    };
    assert_eq!(agreed, Some(AGREE));
}

#[test]
fn a_closed_form_keeps_its_text() {
    let mut ui = form();
    ui.keys("Half a tho");
    ui.key(ESC);
    let effects = ui.key(ESC);
    assert_eq!(typed(&effects).input.text, "Half a tho");
    kept(&mut ui, asked(&effects).0);
    assert!(ui.bottom().contains("Kept as a draft"), "{}", ui.bottom());

    let mut empty = form();
    let (_, request) = asked(&empty.key(ESC));
    assert!(matches!(request, PostRequest::Drop { id: ID, .. }));
}

#[test]
fn looking_at_a_draft_from_before_does_not_throw_it_away() {
    let mut page = page(PostKind::Comment);
    page.is_kept = true;
    page.input.text = "From yesterday".into();
    let mut ui = form_with(page);
    receive(&mut ui, unsent(PostStage::Writing));
    ui.key(ESC);
    assert_eq!(ui.key(ESC), []);
    assert!(ui.bottom().contains("Kept as a draft"), "{}", ui.bottom());
}

#[test]
fn throwing_a_text_away_asks_first() {
    let mut ui = form();
    ui.keys("No");
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw this text away?"));
    let (_, request) = dropped(&ui.keys("y"));
    assert!(matches!(request, PostRequest::Drop { id: ID, .. }));
    assert!(!ui.shows("Who sees it"));
}

/// There is nothing to lose, also after the last letter is gone again.
#[test]
fn an_empty_form_closes_without_a_question() {
    for page in [page(PostKind::Comment), time_page()] {
        for typed in [&[][..], &[KeyCode::Char('9'), KeyCode::Backspace]] {
            let mut ui = form_with(page.clone());
            for key in typed {
                ui.key(*key);
            }
            let effects = ui.ctrl('x');
            assert!(!ui.shows("Throw this text away?"), "{}", ui.text());
            assert!(!ui.shows("Ctrl+x"), "it is closed: {}", ui.text());
            let (_, request) = dropped(&effects);
            assert!(matches!(request, PostRequest::Drop { id: ID, .. }));
        }
    }
}

/// Without any text of its own, there can still be something in Jira.
#[test]
fn an_empty_form_still_asks_if_jira_may_have_something() {
    let mut page = page(PostKind::Comment);
    page.may_be_there = true;
    let mut ui = form_with(page);
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw away  "), "{}", ui.text());
}

/// Else the change would be gone without a word, and an empty text is a mistake there.
#[test]
fn a_comment_of_jira_whose_text_was_deleted_still_asks() {
    let mut page = page(PostKind::Edit("10001".into()));
    page.input.text = "No".into();
    let mut ui = form_with(page);
    ui.key(KeyCode::Backspace);
    ui.key(KeyCode::Backspace);
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw this text away?"), "{}", ui.text());
}

/// Logged time as the engine opens it, with the time of now as its start.
pub fn time_page() -> PostPage {
    let mut page = page(PostKind::Time);
    page.input.started = "2026-12-28 04:00".into();
    page
}

#[test]
fn a_start_that_was_typed_is_asked_about() {
    let mut ui = form_with(time_page());
    ui.key(KeyCode::Tab);
    for _ in "04:00".chars() {
        ui.key(KeyCode::Backspace);
    }
    ui.keys("09:15");
    assert!(ui.shows("2026-12-28 09:15"), "{}", ui.text());
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw this text away?"), "{}", ui.text());
}

/// The start of a draft was typed before, although it is as the form was opened.
#[test]
fn a_draft_that_has_only_a_start_is_asked_about() {
    let page = PostPage {
        is_kept: true,
        ..time_page()
    };
    let mut ui = form_with(page);
    assert_eq!(ui.ctrl('x'), []);
    assert!(ui.shows("Throw this text away?"), "{}", ui.text());
}

/// One answer settles it.
#[test]
fn the_form_behind_a_question_is_not_counted_as_another_one() {
    let mut ui = form();
    ui.keys("No");
    ui.ctrl('x');
    assert!(ui.shows("Throw this text away?"));
    assert!(!ui.shows("more)"), "{}", ui.text());
}

#[test]
fn a_lost_engine_leaves_the_text_in_the_form() {
    let mut ui = form();
    ui.keys("It works.");
    ui.ctrl('s');
    ui.app.on_disconnect();
    assert!(ui.shows("It works."));
    ui.key(ESC);
    assert_eq!(ui.key(ESC), []);
    assert!(ui.shows("the last words aren't saved"));

    ui.app.on_message(same_version());
    assert_eq!(typed(&tick(&mut ui, 5)).input.text, "It works.");
}

#[test]
fn a_form_stops_warning_once_the_engine_is_back() {
    const WARNING: &str = "the last words aren't saved";
    let mut ui = form();
    ui.keys("It works.");
    ui.app.on_disconnect();
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows(WARNING), "{}", ui.text());
    ui.app.on_message(same_version());
    assert!(!ui.shows(WARNING), "{}", ui.text());
}

#[test]
fn the_text_can_be_written_in_the_users_editor() {
    let mut ui = form();
    ui.keys("Draft");
    let effects = ui.ctrl('e');
    let lent = effects.iter().find_map(|effect| match effect {
        Effect::EditPost(about) => Some(about),
        _ => None,
    });
    let lent = lent.expect("the editor starts");
    assert_eq!((lent.draft, &*lent.input.text), (ID, "Draft"));
    assert_eq!(typed(&effects).input.text, "Draft", "it is saved before");

    ui.app.on_edited(edited("From the editor\n"));
    assert!(ui.shows("From the editor"));
    assert_eq!(typed(&ui.ctrl('s')).input.text, "From the editor\n");
}

#[test]
fn a_broken_editor_asks_about_what_it_saved() {
    let mut ui = form();
    ui.keys("Draft");
    ui.ctrl('e');
    ui.app.on_edited(Edited {
        why: Some("The editor ended with an error.".into()),
        ..edited("Half")
    });
    assert!(ui.shows("ended with an error") && ui.shows("Half"));
    ui.keys("n");
    assert!(ui.shows("Draft"));
}

#[test]
fn a_text_that_a_closed_window_left_is_offered() {
    let mut page = page(PostKind::Comment);
    let file = uuid::Uuid::from_u128(9);
    page.found = Some(FoundText {
        file,
        field: None,
        text: "From before".into(),
    });
    let mut ui = form_with(page);
    assert!(ui.shows("From before"));
    ui.keys("y");
    let sent = typed(&ui.ctrl('s'));
    assert_eq!(sent.input.text, "From before");
    assert_eq!(sent.typing.edited, [KnownText::of(file, "From before")]);
}

#[test]
fn a_text_that_a_closed_window_left_waits_after_a_no() {
    let mut page = page(PostKind::Comment);
    page.found = Some(FoundText {
        file: Uuid::from_u128(9),
        field: None,
        text: "From before".into(),
    });
    let mut ui = form_with(page);
    assert_eq!(ui.keys("n"), []);
    let says = "The other text waits. Open this again to use it.";
    assert!(ui.bottom().contains(says), "{}", ui.bottom());
}

#[test]
fn unsent_ones_are_announced_and_opened_again() {
    let mut ui = Ui::showing(unsent(PostStage::Missing));
    assert!(ui.bottom().contains(":unsent"), "{}", ui.bottom());
    ui.command(":unsent");
    let entry = "Comment on PAY-142 (probably not sent): It works";
    assert!(ui.shows(entry), "{}", ui.text());
    let (ask, request) = asked(&ui.keys("1"));
    assert_eq!(request, PostRequest::Open { id: ID });
    let mut page = page(PostKind::Comment);
    page.input.text = "It works offline.".into();
    answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));
    assert!(ui.shows("It works offline."));

    let mut none = Ui::demo();
    none.command(":unsent");
    assert!(none.bottom().contains("Jira has all"), "{}", none.bottom());
}

/// The list names each one by itself, so the story behind it doesn't matter.
#[test]
fn an_unsent_one_opens_although_the_story_behind_the_list_got_its_pull_request() {
    let mut ui = story_with(talk());
    let mut before = unsent(PostStage::Writing);
    let prs = std::mem::take(&mut before.prs);
    receive(&mut ui, before.clone());
    ui.command(":unsent");
    assert!(ui.shows("Comment on PAY-142"), "{}", ui.text());
    receive(&mut ui, Snapshot { prs, ..before });

    let effects = ui.keys("1");

    assert_eq!(asked(&effects).1, PostRequest::Open { id: ID });
}

#[test]
fn unsent_ones_stand_under_the_comments() {
    let mut ui = story_with(talk());
    receive(
        &mut ui,
        unsent(PostStage::Refused("It is too long.".into())),
    );
    assert!(ui.shows("Not sent yet") && ui.shows("Jira refused it"));
    assert!(ui.shows("It is too long."), "{}", ui.text());
    at(&mut ui, "It works offline.");
    let (_, request) = asked(&ui.key(ENTER));
    assert_eq!(request, PostRequest::Open { id: ID });
}

#[test]
fn one_on_its_way_cannot_be_opened() {
    let mut ui = story_with(talk());
    receive(&mut ui, unsent(PostStage::Sending));
    at(&mut ui, "It works offline.");
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.bottom().contains("on its way"), "{}", ui.bottom());
}

/// The engine crashed after the comment went out, and finds it in Jira after its restart.
#[test]
fn a_form_says_that_its_comment_is_in_jira_after_a_crash() {
    const GONE: &str = "Jira has it, or it was thrown away.";
    let back = |ui: &mut Ui| {
        ui.app.on_disconnect();
        ui.app.on_message(same_version());
        receive(ui, unsent(PostStage::Unclear));
    };
    let mut ui = form();
    ui.keys("It works offline.");
    ui.ctrl('s');
    back(&mut ui);
    let (ask, _) = asked(&tick(&mut ui, 5));
    receive(&mut ui, unsent(PostStage::Unclear));
    kept(&mut ui, ask);
    assert!(!ui.shows(GONE), "{}", ui.text());

    receive(&mut ui, snapshot());
    assert!(ui.shows(GONE), "{}", ui.text());
    assert!(ui.shows("It works offline."), "it stays open for the user");
    ui.key(ESC);
    assert_eq!(ui.key(ESC), []);
    assert!(!ui.shows("Who sees it"), "{}", ui.text());
    assert!(ui.bottom().contains(GONE), "{}", ui.bottom());

    // Whoever typed on hears it from the engine, which keeps the new words.
    let mut ui = form();
    ui.keys("It works offline.");
    ui.ctrl('s');
    back(&mut ui);
    let (ask, _) = asked(&tick(&mut ui, 5));
    kept(&mut ui, ask);
    ui.keys(" Always.");
    receive(&mut ui, snapshot());
    assert!(!ui.shows(GONE), "{}", ui.text());
    let saved = typed(&tick(&mut ui, 7)).input.text;
    assert_eq!(saved, "It works offline. Always.");
}

/// Its draft was never there, so it can't be gone.
#[test]
fn a_new_comment_is_not_called_gone() {
    let mut ui = form();
    ui.keys("It works");
    let (ask, _) = asked(&ui.ctrl('s'));
    receive(&mut ui, unsent(PostStage::Sending));
    receive(&mut ui, snapshot());
    assert!(!ui.shows("thrown away"), "the answer is on its way");
    let why = "Jira refused it.".to_string();
    answer(&mut ui, ask, PostAnswer::NotSent { id: ID, why });
    receive(&mut ui, snapshot());
    assert!(!ui.shows("thrown away"), "{}", ui.text());

    // A snapshot from before its save can come after the answer.
    let mut ui = form();
    ui.keys("It works");
    let (ask, _) = asked(&tick(&mut ui, 5));
    kept(&mut ui, ask);
    receive(&mut ui, snapshot());
    assert!(!ui.shows("thrown away"), "{}", ui.text());
}
