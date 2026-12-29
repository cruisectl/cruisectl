//! A hint of an AI becomes a part of the user's review, or goes away. GitHub gets nothing of
//! it before the user has chosen a verdict.

use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, ToEngine};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::hints::{ALERT, FIRST, MARK, WORDS, hints, knows, line, place, with_hints};
use super::new_story_support::{answer, asked};
use super::reviewing::{answers, asks};
use super::since::{added, head, known, read_with};
use super::support::*;

/// In the list above the files.
const AT: &str = "src/webhook/retry.rs:45";
const TITLE: &str = "The title promises more.";
const FROM_AI: &str = "An AI wrote this. Change it until it says what you mean.";
const OLDER: &str = "Its hint was about an older commit. Check that it still fits.";
const GONE: &str = "This line can't be found in the new changes. Type :hints to ask again.";
const LEAVE: &str = "Throw your text away?";

fn file(path: &str) -> FileChange {
    let Ok(Content::Changes(changes)) = look_in_demo(&Subject::Changes(pr_id(88))) else {
        panic!("no changes");
    };
    let mut files = changes.files.into_iter();
    files.find(|file| file.path == path).expect("the file")
}

/// As the form makes it.
fn note(body: &str) -> LineRemark {
    let file = file(FIRST);
    let ChangeBody::Rows(hunks) = &file.body else {
        panic!("no lines");
    };
    let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    let row = rows.find(|row| row.text.contains(ALERT));
    let note = LineRemark::about(FIRST, &[row.expect("the line")], body);
    note.expect("a note").within(&file)
}

fn draft(lines: Vec<LineRemark>) -> ReviewDraft {
    ReviewDraft {
        of: pr_id(88).into(),
        head: head(),
        verdict: None,
        body: String::new(),
        lines,
        lost: Vec::new(),
        given: Vec::new(),
        folder: None,
        at: now(),
    }
}

/// The form that `c` opens here, with these notes on the computer.
fn form(ui: &mut Ui, notes: Option<ReviewDraft>) {
    let effects = ui.keys("c");
    let (ask, request) = asks(&effects);
    assert_eq!(request, DraftRequest::Read(pr_id(88).into()));
    answers(ui, ask, notes);
}

/// What the engine is asked to keep, and nothing else happens.
fn saved(effects: &[Effect]) -> (Option<LineRemark>, Option<LineRemark>) {
    assert_eq!(effects.len(), 1, "{effects:?}");
    match asks(effects).1 {
        DraftRequest::Note {
            of,
            head: at,
            was,
            now,
            ..
        } => {
            assert_eq!((of, at), (pr_id(88).into(), head()));
            (was.map(|note| *note), now.map(|note| *note))
        }
        other => panic!("a note, not {other:?}"),
    }
}

/// The verdict that goes out, and the text.
fn sent(effects: &[Effect]) -> (ReviewKind, String) {
    let deed = effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::Do { errand, .. }) => Some(errand.deed.clone()),
        _ => None,
    });
    match deed {
        Some(Deed::Review { verdict, body, .. }) => (verdict, body),
        other => panic!("a review, not {other:?}"),
    }
}

/// Its words below its line, between the code.
fn between() -> String {
    format!("{MARK}{WORDS}")
}

/// The user reviews it for a colleague.
fn theirs(change: impl FnOnce(&mut KnownHints)) -> Ui {
    let mut known = hints();
    change(&mut known);
    let s = with(|s| pr_in(s, 88).author = person("Lena"));
    let mut ui = tab_with(s, story(142), "4", knows(&known));
    ui.size = (120, 120);
    ui
}

#[track_caller]
fn shows(ui: &Ui, texts: &[&str]) {
    for text in texts {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

#[test]
fn github_gets_nothing_before_the_verdict() {
    for place in [AT.to_string(), format!("│ {WORDS}"), between()] {
        let mut ui = theirs(|_| {});
        ui.click(&place);
        assert!(ui.hints().contains("c Note"), "{}", ui.text());

        form(&mut ui, None);

        shows(&ui, &["Note on", "line 45", WORDS, FROM_AI]);
        assert!(!ui.shows(OLDER), "{}", ui.text());
        assert_eq!(saved(&ui.ctrl('s')), (None, Some(note(WORDS))));
    }
}

#[test]
fn the_words_of_a_hint_can_be_changed_first() {
    let mut ui = theirs(|_| {});
    ui.click(AT);
    form(&mut ui, None);

    ui.keys(" Is that on purpose?");

    let words = format!("{WORDS} Is that on purpose?");
    assert_eq!(saved(&ui.ctrl('s')), (None, Some(note(&words))));
}

/// The cursor on the line itself is not on the hint.
#[test]
fn a_note_of_the_user_gets_no_words_of_an_ai() {
    let mut ui = theirs(|_| {});
    ui.click(ALERT);

    form(&mut ui, None);

    assert!(!ui.shows(FROM_AI), "{}", ui.text());
    assert!(!ui.shows(WORDS), "{}", ui.text());
}

#[test]
fn selected_lines_count_more_than_a_hint_between_them() {
    let mut ui = theirs(|_| {});
    ui.click(ALERT);
    ui.keys("V");
    ui.click(&between());

    form(&mut ui, None);

    shows(&ui, &["Note on"]);
    assert!(!ui.shows(FROM_AI), "{}", ui.text());
}

#[test]
fn the_verdict_is_never_chosen_beforehand() {
    let mut ui = theirs(|_| {});
    ui.click(TITLE);
    assert!(ui.hints().contains("c Into the review"), "{}", ui.text());

    form(&mut ui, None);

    shows(&ui, &["Review", "Not chosen yet", TITLE, FROM_AI]);
    assert_eq!(ui.ctrl('s'), []);
    shows(&ui, &["Choose your verdict first."]);
    for (name, verdict) in [
        ("Request changes", ReviewKind::RequestChanges),
        ("Comment", ReviewKind::Comment),
        ("Approve", ReviewKind::Approve),
    ] {
        ui.click(name);
        assert_eq!(sent(&ui.ctrl('s')), (verdict, TITLE.into()));
        ui = theirs(|_| {});
        ui.click(TITLE);
        form(&mut ui, None);
    }
}

/// GitHub allows nothing else there, so there is nothing to choose.
#[test]
fn on_your_own_code_a_hint_goes_into_a_comment() {
    let mut known = hints();
    known.said.places = vec![place(HintPlace::Texts, TITLE)];
    let s = with(|s| pr_in(s, 88).author = s.github_me.clone().expect("a login"));
    let mut ui = tab_with(s, story(142), "4", knows(&known));
    ui.size = (120, 120);
    ui.click(TITLE);
    form(&mut ui, None);

    assert!(!ui.shows("Not chosen yet"), "{}", ui.text());
    assert_eq!(sent(&ui.ctrl('s')), (ReviewKind::Comment, TITLE.into()));
}

#[test]
fn a_hint_without_a_line_names_its_file_in_the_text() {
    for words in [
        "It tests one failure only.",
        "The waiting time could be too long.",
    ] {
        let mut ui = theirs(|_| {});
        ui.click(words);
        form(&mut ui, None);

        ui.click("Comment");
        let (_, text) = sent(&ui.ctrl('s'));

        let path = if words.starts_with("It") {
            "tests/webhook_retry.rs"
        } else {
            FIRST
        };
        assert_eq!(text, format!("`{path}`: {words}"));
    }
}

/// On GitHub, the path would be Markdown. The author of the pull request has chosen it.
#[test]
fn the_path_in_front_of_a_hint_calls_nobody_and_hides_nothing() {
    for path in ["docs/@anna", "src/__init__.py", "src/<!--x.rs"] {
        let mut ui = theirs(|known| {
            known.said.places = vec![place(HintPlace::File(path.into()), "It may be wrong.")];
        });
        ui.click("It may be wrong.");
        form(&mut ui, None);
        ui.click("Comment");
        let (_, text) = sent(&ui.ctrl('s'));
        assert_eq!(text, format!("`{path}`: It may be wrong."));
    }
}

/// What the form shows is what goes out.
#[test]
fn a_hint_brings_no_signs_that_nobody_sees() {
    let words = "Bad \u{1b}red\u{202e} and \u{200b}zero\u{7} end";
    for at in [HintPlace::Texts, line(FIRST, Side::New, 45)] {
        let is_line = matches!(at, HintPlace::Line(..));
        let mut ui = theirs(|known| known.said.places = vec![place(at, words)]);
        ui.click("Bad ");
        form(&mut ui, None);
        let text = if is_line {
            saved(&ui.ctrl('s')).1.expect("a note").body
        } else {
            ui.click("Comment");
            sent(&ui.ctrl('s')).1
        };
        assert_eq!(text, "Bad red and zero end");
    }
}

/// Its line, which had another number in the older commit.
fn older(change: impl FnOnce(&mut LineRemark)) -> impl FnOnce(&mut KnownHints) {
    move |known| {
        let mut seen = LineRemark {
            line: 900,
            ..note("")
        };
        change(&mut seen);
        known.head = Sha("0ld".into());
        known.said.places = vec![RiskyPlace {
            line: Some(Box::new(seen)),
            ..place(line(FIRST, Side::New, 900), WORDS)
        }];
    }
}

#[test]
fn a_hint_about_an_older_commit_finds_its_line_or_says_so() {
    let at = "src/webhook/retry.rs:900";
    let mut ui = theirs(older(|_| {}));
    ui.click(at);
    form(&mut ui, None);
    shows(&ui, &["line 45", WORDS, FROM_AI, OLDER]);
    assert_eq!(saved(&ui.ctrl('s')), (None, Some(note(WORDS))));

    // Its line isn't there any more, or an older version hasn't saved what it was.
    let no_line = |known: &mut KnownHints| {
        older(|_| {})(known);
        known.said.places[0].line = None;
    };
    let gone = theirs(older(|seen| seen.code = "gone();".into()));
    for mut ui in [gone, theirs(no_line)] {
        ui.click(at);
        assert!(!ui.hints().contains("c Note"), "{}", ui.text());
        assert_eq!(ui.keys("c"), []);
        shows(&ui, &["Comment on #88", GONE]);
    }
}

#[test]
fn a_hint_for_the_text_says_if_it_is_older() {
    let mut ui = theirs(|known| known.head = Sha("0ld".into()));
    ui.click(TITLE);
    form(&mut ui, None);
    shows(&ui, &[TITLE, FROM_AI, OLDER]);
}

/// There, only the note on the lines before the new ones can't be written.
#[test]
fn a_hint_becomes_a_note_also_while_only_new_changes_show() {
    let s = with(|s| {
        pr_in(s, 88).author = person("Lena");
        s.last_looks = known().last_looks;
    });
    let mut ui = detail(s, story(142));
    ui.size = (120, 120);
    ui.keys("4");
    read_with(&mut ui, &Ok(added()), knows(&hints()));
    ui.keys("d");
    read_with(&mut ui, &Ok(added()), knows(&hints()));
    shows(&ui, &["Only what is new"]);

    ui.click(AT);
    form(&mut ui, None);

    assert_eq!(saved(&ui.ctrl('s')), (None, Some(note(WORDS))));
}

#[test]
fn a_hint_replaces_no_note_that_is_there() {
    let mine = LineRemark {
        id: uuid::Uuid::from_u128(1),
        ..note("Mine.")
    };
    let mut ui = theirs(|_| {});
    ui.click(AT);
    form(&mut ui, Some(draft(vec![mine.clone()])));

    // Nobody has changed anything, so nothing would get lost.
    ui.key(ESC);
    assert!(!ui.shows(LEAVE), "{}", ui.text());
    form(&mut ui, Some(draft(vec![mine.clone()])));

    let both = format!("Mine.\n\n{WORDS}");
    let now = saved(&ui.ctrl('s'));
    assert_eq!(now, (Some(mine.clone()), Some(note(&both))));

    // A second time, it is there already.
    let has_both = LineRemark {
        body: both.clone(),
        ..mine
    };
    let mut ui = theirs(|_| {});
    ui.click(AT);
    form(&mut ui, Some(draft(vec![has_both.clone()])));
    let now = saved(&ui.ctrl('s'));
    assert_eq!(now, (Some(has_both), Some(note(&both))));
}

fn with_kept(ui: &mut Ui, verdict: ReviewKind, body: &str, lines: Vec<LineRemark>) {
    let s = with(|s| {
        pr_in(s, 88).author = person("Lena");
        s.texts.push(KeptText {
            id: uuid::Uuid::from_u128(1),
            me: s.github_me.as_ref().map(|me| me.id.clone()),
            deed: Deed::Review {
                pr: pr_id(88),
                head: head(),
                verdict,
                body: body.into(),
                lines,
            },
            notes: Vec::new(),
            at: now(),
        });
    });
    show(ui, s);
}

#[test]
fn a_hint_replaces_no_text_that_was_kept_for_later() {
    let mut ui = theirs(|_| {});
    with_kept(&mut ui, ReviewKind::Comment, "", vec![note("Mine.")]);
    ui.click(AT);
    form(&mut ui, Some(draft(vec![note("Before.")])));
    let (_, now) = saved(&ui.ctrl('s'));
    assert_eq!(now, Some(note(&format!("Mine.\n\n{WORDS}"))));

    for verdict in [ReviewKind::Comment, ReviewKind::RequestChanges] {
        let mut ui = theirs(|_| {});
        with_kept(&mut ui, verdict, "Mine.", Vec::new());
        ui.click(TITLE);
        form(&mut ui, None);
        shows(&ui, &["Not chosen yet"]);
        ui.click("Approve");
        let text = format!("Mine.\n\n{TITLE}");
        assert_eq!(sent(&ui.ctrl('s')), (ReviewKind::Approve, text));
    }
}

/// What stays after `Esc` and `n`.
fn kept_after(ui: &mut Ui) -> (String, Vec<LineRemark>) {
    ui.key(ESC);
    shows(ui, &[LEAVE]);
    let (_, request) = asks(&ui.keys("n"));
    let DraftRequest::KeepText { deed, .. } = request else {
        panic!("{request:?}");
    };
    let Deed::Review { body, lines, .. } = *deed else {
        panic!("a review");
    };
    (body, lines)
}

/// The form has shown both together, and says that it keeps them.
#[test]
fn a_hint_behind_a_kept_text_is_kept_with_it() {
    let mut ui = theirs(|_| {});
    with_kept(&mut ui, ReviewKind::Comment, "First hint.", Vec::new());
    ui.click(TITLE);
    form(&mut ui, None);
    let both = format!("First hint.\n\n{TITLE}");
    assert_eq!(kept_after(&mut ui), (both, Vec::new()));

    let mut ui = theirs(|_| {});
    with_kept(&mut ui, ReviewKind::Comment, "", vec![note("Mine.")]);
    ui.click(AT);
    form(&mut ui, None);
    let both = note(&format!("Mine.\n\n{WORDS}"));
    assert_eq!(kept_after(&mut ui), (String::new(), vec![both]));
}

/// The line of a kept note can be gone, so its words go into the text, too.
#[test]
fn a_hint_replaces_no_kept_note_without_a_line() {
    let mut ui = theirs(|_| {});
    let s = with(|s| {
        pr_in(s, 88).author = person("Lena");
        s.texts.push(KeptText {
            id: uuid::Uuid::from_u128(1),
            me: s.github_me.as_ref().map(|me| me.id.clone()),
            deed: Deed::Review {
                pr: pr_id(88),
                head: Sha("0ld".into()),
                verdict: ReviewKind::Comment,
                body: String::new(),
                lines: vec![note("Mine.")],
            },
            notes: Vec::new(),
            at: now(),
        });
    });
    show(&mut ui, s);
    ui.click(TITLE);
    form(&mut ui, None);

    ui.click("Comment");
    let (_, text) = sent(&ui.ctrl('s'));

    assert_eq!(text, format!("`{AT}`: Mine.\n\n{TITLE}"));
}

/// Somebody who collects hints for the text chooses the verdict at the end.
#[test]
fn a_text_that_was_kept_without_a_verdict_comes_back_with_each() {
    let mut ui = theirs(|_| {});
    ui.click(TITLE);
    form(&mut ui, None);
    ui.keys(" Really?");
    ui.key(ESC);
    let (_, request) = asks(&ui.keys("n"));
    let DraftRequest::KeepText { deed, .. } = request else {
        panic!("{request:?}");
    };
    let Deed::Review { verdict, body, .. } = *deed else {
        panic!("a review");
    };

    for key in ["a", "x"] {
        let mut ui = theirs(|_| {});
        with_kept(&mut ui, verdict, &body, Vec::new());
        ui.click(ALERT);
        ui.keys(key);
        shows(&ui, &["Verdict", &format!("{TITLE} Really?")]);
        assert!(!ui.shows("Not chosen yet"), "{}", ui.text());
    }
}

/// The hint is still there, so nothing would get lost.
#[test]
fn only_a_text_that_the_user_has_changed_needs_a_question() {
    for at in [AT, TITLE] {
        let mut ui = theirs(|_| {});
        ui.click(at);
        form(&mut ui, None);
        ui.key(ESC);
        assert!(!ui.shows(LEAVE), "{}", ui.text());
        assert!(!ui.shows(FROM_AI), "{}", ui.text());

        form(&mut ui, None);
        ui.keys("!");
        ui.key(ESC);
        assert!(ui.shows(LEAVE), "{}", ui.text());
    }
}

fn wish(effects: &[Effect]) -> (u64, PutAway) {
    match asked(effects) {
        (ask, StoryRequest::Ai(AiRequest::PutAway(wish))) => (ask, *wish),
        (_, other) => panic!("a hint to put away, not {other:?}"),
    }
}

#[test]
fn a_hint_can_be_put_away_and_brought_back() {
    let mut now = hints();
    let mut ui = theirs(|_| {});
    ui.click(&between());
    assert!(ui.hints().contains("x Put away"), "{}", ui.text());

    let (ask, put) = wish(&ui.keys("x"));

    let expected = PutAway {
        pr: pr_id(88),
        head: head(),
        place: now.said.places[0].clone(),
        is_away: true,
    };
    assert_eq!(put, expected);
    now.said.places[0].is_away = true;
    answer(&mut ui, ask, StoryAnswer::Done(String::new()));
    ui.read_changed(knows(&now));

    shows(&ui, &[&format!("Put away: {AT}")]);
    assert!(!ui.shows(WORDS), "{}", ui.text());
    assert!(!ui.shows(MARK), "{}", ui.text());
    ui.click(AT);
    assert!(ui.hints().contains("x Bring back"), "{}", ui.text());
    let (_, back) = wish(&ui.keys("x"));
    assert!(!back.is_away);
}

/// The same key again brings it back. It must not put the next one away.
#[test]
fn the_cursor_stays_on_a_hint_that_was_put_away() {
    let mut now = hints();
    let mut ui = theirs(|_| {});
    // Its last row in the list.
    ui.click(WORDS);
    let (ask, put) = wish(&ui.keys("x"));
    now.said.places[0].is_away = true;
    answer(&mut ui, ask, StoryAnswer::Done(String::new()));
    ui.read_changed(knows(&now));

    assert!(
        cursor(&ui).contains(&format!("Put away: {AT}")),
        "{}",
        ui.text()
    );
    let (_, back) = wish(&ui.keys("x"));
    assert_eq!(back.place.at, put.place.at);
    assert!(!back.is_away);
}

/// It doesn't show then.
#[test]
fn a_hint_behind_the_help_stays() {
    let mut ui = theirs(|_| {});
    ui.click(AT);
    ui.keys("?");
    assert!(!ui.shows(WORDS), "{}", ui.text());
    assert_eq!(ui.keys("x"), []);
    let before = ui.text();
    ui.right_click("Half a page down");
    assert_eq!(ui.text(), before);
}

#[test]
fn a_right_click_makes_a_note_and_puts_away() {
    let mut ui = theirs(|_| {});
    ui.right_click(AT);
    wish(&ui.click("Put away (x)"));

    let mut ui = theirs(|_| {});
    ui.right_click(AT);
    let effects = ui.click("Note (c)");
    assert_eq!(asks(&effects).1, DraftRequest::Read(pr_id(88).into()));
    shows(&ui, &["Note on"]);
}

/// Beside a hint, the key still asks for changes.
#[test]
fn only_a_hint_goes_away() {
    let mut ui = theirs(|_| {});
    ui.click(ALERT);
    assert!(!ui.hints().contains("Put away"), "{}", ui.text());
    let effects = ui.keys("x");
    assert_eq!(asks(&effects).1, DraftRequest::Read(pr_id(88).into()));
    shows(&ui, &["Verdict"]);
}

#[test]
fn a_hint_that_could_not_be_put_away_says_so() {
    let why = "These hints have changed meanwhile. Look at them again.";
    let mut ui = theirs(|_| {});
    ui.click(AT);
    let (ask, _) = wish(&ui.keys("x"));

    answer(&mut ui, ask, StoryAnswer::Failed(why.into()));

    let mut others = hints();
    others.said.places[0].words = "Other words.".into();
    ui.read_changed(knows(&others));
    shows(&ui, &[why, "Other words."]);

    ui.app.on_disconnect();
    ui.click(AT);
    assert_eq!(ui.keys("x"), []);
}

#[test]
fn a_hint_on_its_way_into_a_note() {
    let mut ui = with_hints(|_| {});
    ui.size = (100, 24);
    ui.keys("/45");
    ui.key(ENTER);
    form(&mut ui, None);
    insta::assert_snapshot!(ui.text());
}

/// Both menus name what the keys do here, and not what they do beside a hint.
#[test]
fn the_menus_say_what_happens_to_a_hint() {
    for (at, note) in [
        (AT, "Make the hint a note"),
        (TITLE, "Put the hint into the review"),
    ] {
        let mut ui = theirs(|_| {});
        ui.size = (120, 60);
        ui.right_click(at);
        shows(&ui, &[&format!("{note} (c)"), "Put the hint away (x)"]);
        assert!(!ui.text().contains("Request changes"), "{}", ui.text());
        wish(&ui.click("Put the hint away (x)"));

        ui.click(at);
        ui.keys(" ");
        shows(&ui, &[note, "Put the hint away"]);
        assert!(!ui.text().contains("Request changes"), "{}", ui.text());
    }

    let mut ui = theirs(|known| known.said.places[0].is_away = true);
    ui.size = (120, 60);
    ui.right_click("Put away: src/webhook/retry.rs:45");
    shows(&ui, &["Bring the hint back (x)"]);
}
