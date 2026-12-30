//! `:ready`: an AI or the user says whether a story can be started, and its open questions
//! go to Jira only as the user has seen them.

use crossterm::event::MouseEventKind::ScrollDown;
use cruisectl::domain::*;
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;

use super::detail_support::{show, story, tab};
use super::lists::go_to;
use super::marks::{QUESTION, codex, mark, unclear, with_mark};
use super::new_story_support as new_story;
use super::posts_support as posts;
use super::support::*;

const QUESTIONS: &str = "1. Who gets the message?\n2. Until when?";

pub fn on_backlog(data: Snapshot, key: &str) -> Ui {
    let mut ui = Ui::showing(data);
    ui.command(":backlog");
    go_to(&mut ui, key);
    ui
}

fn with_questions(holds: Holds) -> Snapshot {
    with_mark(snapshot(), 142, mark(unclear(), codex(), holds))
}

/// The one request about a story, with its number.
pub fn asked(effects: &[Effect]) -> (u64, StoryRequest) {
    new_story::asked(effects)
}

pub fn key(name: &str) -> StoryKey {
    StoryKey(name.into())
}

#[test]
fn it_checks_the_story_under_the_cursor_and_can_be_stopped() {
    let mut ui = on_backlog(snapshot(), "PAY-155");

    let (_, request) = asked(&ui.command(":ready"));

    let StoryRequest::Ai(AiRequest::Check { id, story, agreed }) = request else {
        panic!("a check, not {request:?}");
    };
    assert_eq!((story, agreed), (key("PAY-155"), None));
    assert!(ui.shows("Checking a story"), "{}", ui.text());
    let (_, request) = asked(&ui.command(":ready"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
}

#[test]
fn it_checks_the_open_story() {
    let mut ui = tab(snapshot(), story(157), "2");

    let (_, request) = asked(&ui.command(":ready"));

    let is_it = |request: &StoryRequest| match request {
        StoryRequest::Ai(AiRequest::Check { story, .. }) => *story == key("PAY-157"),
        _ => false,
    };
    assert!(is_it(&request), "{request:?}");
}

#[test]
fn nothing_goes_to_an_ai_before_a_yes() {
    let mut ui = on_backlog(snapshot(), "PAY-155");
    let (ask, _) = asked(&ui.command(":ready"));
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: "May Claude Code check stories?".into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    new_story::answer(&mut ui, ask, question.clone());
    assert!(ui.shows("May Claude Code check stories?"));

    let (_, request) = asked(&ui.keys("y"));

    let StoryRequest::Ai(AiRequest::Check { story, agreed, .. }) = request else {
        panic!("a check, not {request:?}");
    };
    assert_eq!((story, agreed), (key("PAY-155"), Some(target)));

    let mut ui = on_backlog(snapshot(), "PAY-155");
    let (ask, _) = asked(&ui.command(":ready"));
    new_story::answer(&mut ui, ask, question);
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Nothing was sent."), "{}", ui.text());
}

#[test]
fn the_users_word_is_a_command() {
    let mut ui = on_backlog(changed_at(155, 7), "PAY-155");
    for (command, is_ready) in [(":ready yes", true), (":ready no", false)] {
        let (_, request) = asked(&ui.command(command));
        let key = key("PAY-155");
        let said = StoryRequest::SayReady {
            key,
            is_ready,
            seen: Some(minutes_ago(7)),
        };
        assert_eq!(request, said);
    }
}

fn minutes_ago(minutes: i64) -> jiff::Timestamp {
    now() - jiff::SignedDuration::from_mins(minutes)
}

/// The board, where Jira's last change of a story was this many minutes ago.
fn changed_at(number: u32, minutes: i64) -> Snapshot {
    let mut data = snapshot();
    let mut stories = data.stories.iter_mut();
    let name = format!("PAY-{number}");
    let story = stories.find(|story| story.key.0 == name).expect("a story");
    story.updated = Some(minutes_ago(minutes));
    data
}

/// The board already knows of a change that the open story doesn't show yet.
#[test]
fn a_word_in_an_open_story_is_about_what_it_shows() {
    let mut ui = posts::story_with(StoryDetails {
        updated: Some(minutes_ago(9)),
        ..posts::talk()
    });
    show(&mut ui, changed_at(142, 1));

    let (_, request) = asked(&ui.command(":ready yes"));

    let StoryRequest::SayReady { seen, .. } = request else {
        panic!("a word, not {request:?}");
    };
    assert_eq!(seen, Some(minutes_ago(9)));
}

#[test]
fn a_story_that_nobody_has_seen_yet_needs_a_yes() {
    let mut ui = on_backlog(snapshot(), "PAY-155");
    let (ask, _) = asked(&ui.command(":ready yes"));
    let seen_now = StoryRequest::SayReady {
        key: key("PAY-155"),
        is_ready: true,
        seen: Some(now()),
    };
    let question = StoryAnswer::HasChanged {
        question: "PAY-155 has changed. Is it ready as it is now?".into(),
        yes: Box::new(seen_now.clone()),
    };

    new_story::answer(&mut ui, ask, question.clone());

    assert!(ui.shows("Is it ready as it is now?"), "{}", ui.text());
    let (ask, request) = asked(&ui.keys("y"));
    assert_eq!(request, seen_now);
    let done = StoryAnswer::Done("PAY-155 counts as ready.".into());
    new_story::answer(&mut ui, ask, done);
    assert!(ui.shows("PAY-155 counts as ready."), "{}", ui.text());

    let (ask, _) = asked(&ui.command(":ready yes"));
    new_story::answer(&mut ui, ask, question);
    assert_eq!(ui.keys("n"), []);
}

/// It has another status, or somebody works on it already.
#[test]
fn the_menu_of_a_begun_story_offers_no_check() {
    let begun = |marked: Option<StoryMark>| {
        let mut data = snapshot();
        let in_progress = data
            .stories
            .iter()
            .find(|one| one.status.name == "In Progress");
        let status = in_progress.expect("a begun story").status.clone();
        let mut stories = data.stories.iter_mut();
        let story = stories.find(|one| one.key.0 == "PAY-155").expect("a story");
        story.status = status;
        if let Some(mark) = marked {
            data = with_mark(data, 155, mark);
        }
        let mut ui = on_backlog(data, "PAY-155");
        ui.size = (100, 45);
        ui.right_click("PAY-155");
        assert!(ui.shows("Menu (Space"), "{}", ui.text());
        ui
    };

    let ui = begun(None);
    assert!(!ui.shows("Check if it's ready"), "{}", ui.text());
    assert!(!ui.shows("Call it ready"), "{}", ui.text());

    let ui = begun(Some(mark(unclear(), codex(), Holds::Touched)));
    assert!(ui.shows("Check if it's ready"), "{}", ui.text());
    assert!(!ui.shows("Call it ready"), "{}", ui.text());
}

/// Another check would find the same.
#[test]
fn a_check_without_questions_is_not_asked_for_again() {
    for (readiness, text) in [
        (unclear(), "is unclear, but the check left no questions."),
        (
            Readiness::TooBig("Two.".into()),
            "is too big, but the check",
        ),
        (Readiness::Ready, "is ready, so it has no open questions."),
    ] {
        let mut mark = mark(readiness, codex(), Holds::Yes);
        mark.answer.questions.clear();
        let mut ui = on_backlog(with_mark(snapshot(), 155, mark), "PAY-155");

        assert_eq!(ui.command(":ready ask"), []);

        assert!(ui.shows(text), "{text}\n{}", ui.text());
        assert!(!ui.shows(":ready checks"), "{}", ui.text());
    }
}

/// The question of the engine about a draft that was there before.
fn asks_about(page: PostPage, question: &str) -> Ui {
    let mut ui = posts::form_with(PostPage {
        is_kept: true,
        ..page
    });
    let (ask, _) = posts::asked(&ui.ctrl('s'));
    let question = PostAnswer::Ask {
        id: posts::ID,
        question: question.into(),
        agree: posts::AGREE,
        audience: None,
    };
    posts::answer(&mut ui, ask, question);
    ui
}

#[test]
fn the_answer_says_what_it_does_with_the_text() {
    let mut time = posts::page(PostKind::Time);
    time.input.spent = "2h".into();
    let mut edit = posts::page(PostKind::Edit("10001".into()));
    edit.input.text = "Now with the refund.".into();
    let comment = posts::page(PostKind::Comment);

    for (page, answer) in [
        (time, "Log the time"),
        (edit, "Change the comment"),
        (comment, "Send"),
    ] {
        let ui = asks_about(page, "Is it right so?");
        let rows = ui.lines();
        let yes = rows.iter().find(|row| row.trim_end().ends_with("  y"));
        let yes = yes.unwrap_or_else(|| panic!("no yes\n{}", ui.text()));
        assert_eq!(yes.trim_end().trim_end_matches('y').trim(), answer);
    }
}

#[test]
fn a_draft_without_a_text_shows_none() {
    let mut page = posts::page(PostKind::Time);
    page.input.spent = "2h".into();

    let ui = asks_about(page, "Log 2h on PAY-142?");

    assert!(ui.shows("Log 2h on PAY-142?"), "{}", ui.text());
    assert!(!ui.shows("whole text"), "{}", ui.text());
}

#[test]
fn a_text_that_the_question_has_is_not_shown_twice() {
    let mut page = posts::page(PostKind::Edit("32".into()));
    page.input.text = "My words.".into();
    let theirs = |theirs: &str, mine: &str| {
        format!("In Jira now:\n│ {theirs}\nYours:\n│ {mine}\nChange your comment?")
    };

    let ui = asks_about(page.clone(), &theirs("Theirs.", "My words."));
    assert!(ui.shows("│ My words."), "{}", ui.text());
    assert!(!ui.shows("whole text"), "{}", ui.text());

    // A part of a line is not the whole text.
    let ui = asks_about(page, &theirs("My words. And more.", "My …"));
    assert!(ui.shows("This is the whole text:"), "{}", ui.text());
}

#[test]
fn everything_works_with_the_mouse() {
    let mut ui = on_backlog(with_questions(Holds::Yes), "PAY-155");
    ui.size = (100, 45);

    ui.right_click("PAY-155");
    let (_, request) = asked(&ui.click("Check if it's ready"));
    let StoryRequest::Ai(AiRequest::Check { id, .. }) = request else {
        panic!("a check, not {request:?}");
    };
    ui.right_click("PAY-155");
    let (_, request) = asked(&ui.click("Stop checking it"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
    ui.right_click("PAY-155");
    let (_, request) = asked(&ui.click("Call it ready"));
    assert!(matches!(
        request,
        StoryRequest::SayReady { is_ready: true, .. }
    ));

    go_to(&mut ui, "PAY-142");
    ui.right_click("PAY-142");
    let (_, request) = posts::asked(&ui.click("Ask its open questions in Jira"));
    assert!(matches!(request, PostRequest::Start { .. }));

    let mine = mark(Readiness::Ready, ReadyBy::Me, Holds::Yes);
    let mut ui = on_backlog(with_mark(snapshot(), 155, mine), "PAY-155");
    ui.size = (100, 45);
    ui.right_click("PAY-155");
    assert!(!ui.shows("Call it ready"), "{}", ui.text());
    let (_, request) = asked(&ui.click("Don't call it ready any more"));
    assert!(matches!(
        request,
        StoryRequest::SayReady {
            is_ready: false,
            ..
        }
    ));
}

#[test]
fn a_small_window_has_them_further_down_in_the_menu() {
    let mut ui = on_backlog(snapshot(), "PAY-155");
    ui.size = (80, 24);
    ui.right_click("PAY-155");
    let place = ui.place_of("Menu (Space");

    for _ in 0..20 {
        ui.mouse(ScrollDown, place);
    }

    let (_, request) = asked(&ui.click("Call it ready"));
    assert!(matches!(request, StoryRequest::SayReady { .. }));
}

#[test]
fn a_lost_engine_is_said() {
    let mut ui = on_backlog(snapshot(), "PAY-155");
    ui.command(":ready");

    ui.app.on_disconnect();

    let text = "The engine stopped while a story was checked.";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("Checking a story"));
}

/// The form for the questions about PAY-142, which had this draft before.
fn form(draft: &str) -> Ui {
    let mut ui = tab(with_questions(Holds::Yes), story(142), "2");
    ui.size = (100, 50);
    let (ask, request) = posts::asked(&ui.command(":ready ask"));
    let start = PostRequest::Start {
        key: key("PAY-142"),
        kind: PostKind::Comment,
    };
    assert_eq!(request, start);
    let mut page = posts::page(PostKind::Comment);
    page.input.text = draft.into();
    page.is_kept = !draft.is_empty();
    posts::answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));
    ui
}

fn confirmation(ui: &mut Ui) {
    let (ask, _) = posts::asked(&ui.ctrl('s'));
    let question = PostAnswer::Ask {
        id: posts::ID,
        question: "Send this comment to PAY-142?".into(),
        agree: posts::AGREE,
        audience: None,
    };
    posts::answer(ui, ask, question);
    ui.text();
}

#[test]
fn the_questions_begin_a_comment_that_the_user_can_change() {
    let mut ui = form("");
    assert!(ui.shows("1. Who gets the message?"), "{}", ui.text());

    ui.keys(" Please help.");

    let typed = posts::typed(&ui.ctrl('s')).input.text;
    assert_eq!(typed, format!("{QUESTIONS} Please help."));
}

#[test]
fn the_questions_are_a_draft_when_the_form_closes() {
    let mut ui = form("");

    let typed = posts::typed(&posts::close(&mut ui)).input.text;

    assert_eq!(typed, QUESTIONS);
}

#[test]
fn the_users_own_draft_stays() {
    let mut ui = form("My words.");
    let typed = posts::typed(&ui.ctrl('s')).input.text;
    assert_eq!(typed, format!("My words.\n\n{QUESTIONS}"));

    let before = format!("My words.\n\n{QUESTIONS}\nMore.");
    let mut ui = form(&before);
    let typed = posts::typed(&ui.ctrl('s')).input.text;
    assert_eq!(typed, before, "not twice");
}

#[test]
fn the_whole_text_is_shown_before_it_goes_to_jira() {
    let mut ui = form("");
    ui.keys(" Please help.");

    confirmation(&mut ui);

    for text in [
        "Send this comment to PAY-142?",
        "This is the whole text:",
        "│ 1. Who gets the message?",
        "│ 2. Until when? Please help.",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
    let (_, request) = posts::asked(&ui.keys("y"));
    let PostRequest::Send { post, agreed } = request else {
        panic!("it is sent, not {request:?}");
    };
    assert_eq!(agreed, Some(posts::AGREE));
    assert_eq!(post.input.text, format!("{QUESTIONS} Please help."));
}

#[test]
fn a_yes_waits_for_the_end_of_a_long_text() {
    let mut ui = form(&"A line of the draft.\n".repeat(80));
    confirmation(&mut ui);

    assert_eq!(ui.keys("y"), [], "{}", ui.text());

    ui.keys(&"j".repeat(60));
    assert!(ui.shows("│ 2. Until when?"), "{}", ui.text());
    assert!(!ui.keys("y").is_empty());
}

/// Its questions can be from a check that the mark doesn't tell about any more.
#[test]
fn an_older_draft_is_shown_as_a_whole_too() {
    let mut ui = tab(snapshot(), story(142), "2");
    ui.size = (100, 50);
    let (ask, _) = posts::asked(&ui.keys("c"));
    let mut page = posts::page(PostKind::Comment);
    page.input.text = format!("Hello\n- {QUESTION}");
    page.is_kept = true;
    posts::answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));

    confirmation(&mut ui);

    assert!(ui.shows("This is the whole text:"), "{}", ui.text());
}

#[test]
fn a_comment_of_the_user_is_sent_as_before() {
    let mut ui = tab(with_questions(Holds::Yes), story(142), "2");
    let (ask, _) = posts::asked(&ui.keys("c"));
    let page = posts::page(PostKind::Comment);
    posts::answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));
    ui.keys("Fine.");

    confirmation(&mut ui);

    assert!(!ui.shows("This is the whole text:"), "{}", ui.text());
}

#[test]
fn old_questions_and_no_questions_open_no_form() {
    let mut old = tab(with_questions(Holds::Changed), story(142), "2");
    old.size = (100, 45);
    old.right_click("Acceptance criteria");
    assert!(old.shows("Check if it's ready"), "{}", old.text());
    assert!(!old.shows("Ask its open questions"), "{}", old.text());
    old.key(ESC);
    assert_eq!(old.command(":ready ask"), []);
    assert!(old.shows("may have changed"), "{}", old.text());

    let mut none = tab(snapshot(), story(142), "2");
    assert_eq!(none.command(":ready ask"), []);
    assert!(none.shows("Nobody knows of open"), "{}", none.text());
}

#[test]
fn a_question_brings_no_control_characters_into_the_comment() {
    let odd = ReadyAnswer {
        questions: vec!["Who\u{1b}[2J pays?".into()],
        ..unclear().into()
    };
    let mut data = with_questions(Holds::Yes);
    let marked = data.stories.iter_mut().find_map(|one| one.mark.as_mut());
    let mark = marked.expect("a mark");
    mark.answer = odd;
    let mut ui = tab(data, story(142), "2");
    let (ask, _) = posts::asked(&ui.command(":ready ask"));
    let page = posts::page(PostKind::Comment);
    posts::answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));

    let text = posts::typed(&ui.ctrl('s')).input.text;

    assert!(!text.contains('\u{1b}'), "{text:?}");
}

/// The window with the stories of one site. Both sites have the same keys.
pub fn site(name: &str) -> Snapshot {
    let account = JiraAccount {
        site: name.into(),
        email: "alex@shop.example".into(),
        board: cruisectl::domain::BoardId::Jira(7),
    };
    Snapshot {
        account: Some(account),
        ..real_snapshot()
    }
}

const OTHER_ACCOUNT: &str = "The Jira account changed, so nothing was changed.";

#[test]
fn a_late_question_goes_with_its_account() {
    let title = "The title at the first site. Is it ready?";
    let yes = StoryRequest::SayReady {
        key: key("PAY-155"),
        is_ready: true,
        seen: Some(now()),
    };
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let changed = StoryAnswer::HasChanged {
        question: title.into(),
        yes: Box::new(yes),
    };
    let consent = StoryAnswer::NeedsAiConsent {
        question: title.into(),
        target: Box::new(target),
        unsaved: Vec::new(),
    };
    for (command, late) in [(":ready yes", changed), (":ready", consent)] {
        for is_other in [false, true] {
            let mut ui = on_backlog(site("shop.example"), "PAY-155");
            let (ask, _) = asked(&ui.command(command));
            if is_other {
                show(&mut ui, site("other.example"));
            }

            new_story::answer(&mut ui, ask, late.clone());

            assert_eq!(ui.shows(title), !is_other, "{command}\n{}", ui.text());
            assert_eq!(ui.shows(OTHER_ACCOUNT), is_other, "{}", ui.text());
            assert_eq!(ui.keys("y").is_empty(), is_other, "{command}");
        }
    }
}

/// It would stop that one, and say nothing about this story.
#[test]
fn a_check_at_another_site_is_not_the_one_of_this_story() {
    let mut ui = on_backlog(site("shop.example"), "PAY-155");
    ui.command(":ready");
    show(&mut ui, site("other.example"));
    go_to(&mut ui, "PAY-155");

    let (_, request) = asked(&ui.command(":ready"));

    let is_check = matches!(request, StoryRequest::Ai(AiRequest::Check { .. }));
    assert!(is_check, "{request:?}");
}

/// The form knows whose comment it is, and the engine refuses another account.
#[test]
fn late_questions_for_jira_stay_with_their_account() {
    let marked = mark(unclear(), codex(), Holds::Yes);
    let first = with_mark(site("shop.example"), 142, marked);
    let account = first.account.clone();
    let mut ui = on_backlog(first, "PAY-142");
    let (ask, _) = posts::asked(&ui.command(":ready ask"));
    show(&mut ui, site("other.example"));
    let page = posts::page(PostKind::Comment);
    posts::answer(&mut ui, ask, PostAnswer::Page(Box::new(page)));

    let effects = ui.ctrl('s');

    let [Effect::Send(ToEngine::Post { account: whose, .. })] = &effects[..] else {
        panic!("one comment, not {effects:?}");
    };
    assert_eq!(*whose, account);
}

/// Its request goes back to the first account, so the note doesn't get lost.
#[test]
fn a_late_question_about_a_note_is_still_asked() {
    let mut ui = on_backlog(site("shop.example"), "PAY-155");
    let (ask, _) = asked(&ui.command(":ai Pay by card"));
    show(&mut ui, site("other.example"));
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };

    let consent = StoryAnswer::NeedsAiConsent {
        question: "May Claude Code write stories?".into(),
        target: Box::new(target),
        unsaved: Vec::new(),
    };
    new_story::answer(&mut ui, ask, consent);

    assert!(ui.shows("May Claude Code write stories?"), "{}", ui.text());
}
