//! The questions of the setup on the whole screen.

use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use cruisectl::config::setup::{
    AboutQuestion, SetupError, SetupStep, StepEnd, Talk, Ticked, Ticks, Wait, wait_for,
};
use cruisectl::ui::guide::Guide;
use cruisectl::ui::theme::Theme;

use super::guide_support::*;
use super::support::{BACKSPACE, ENTER, ESC};

const SIZES: [(u16, u16); 3] = [SMALL, (160, 45), (40, 12)];
const SITE: &str = "Your Jira site, such as example.atlassian.net";
const REJECTED: &str = "Jira didn't accept this login. The token may be wrong or expired. \
    Create a new one at https://id.atlassian.com/manage-profile/security/api-tokens, then run: \
    cruisectl login jira\n\nYou can try again here.\n";
const MEANS: &str = "cruisectl reads their pull requests and builds.";

fn name(what: &str, (columns, rows): (u16, u16)) -> String {
    format!("guide_{what}_{columns}x{rows}")
}

fn runtime() -> tokio::runtime::Runtime {
    let mut builder = tokio::runtime::Builder::new_current_thread();
    builder.enable_all().build().expect("a runtime")
}

#[test]
fn several_answers() {
    for size in SIZES {
        let person = Person::new(size, [key(KeyCode::Down), key(ENTER)]);
        let mut guide = person.guide();
        at_the_repos(&mut guide);
        guide.explain(AboutQuestion::meaning(MEANS));

        let ticked = guide.tick_or_name(&ticks(&repos())).expect("answered");

        assert_eq!(ticked.places, [0, 1]);
        let frame = person.frame_with("Which repos");
        insta::assert_snapshot!(name("several", size), frame);
    }
}

#[test]
fn a_field_after_a_login_that_failed() {
    for size in SIZES {
        let person = Person::new(size, [key(ENTER)]);
        let mut guide = person.guide();
        guide.plan("First start", &ALL_STEPS);
        guide.begin(SetupStep::Jira);
        guide.say(REJECTED).expect("said");
        guide.explain(AboutQuestion::meaning(
            "It is what your browser shows after https:// when Jira is open.",
        ));

        let site = guide.ask(SITE, Some("example.atlassian.net"));

        assert_eq!(site.expect("answered"), "example.atlassian.net");
        let frame = person.frame_with("Your Jira site");
        insta::assert_snapshot!(name("field", size), frame);
    }
}

#[test]
fn a_token_and_one_of_two() {
    let acts = [
        Act::Type("typed-token"),
        key(ENTER),
        key(KeyCode::Down),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    let mut guide = person.guide();
    guide.plan("Set up", &ALL_STEPS);
    guide.begin(SetupStep::Jira);
    guide.explain(AboutQuestion::meaning(
        "It goes into the keyring of your system.",
    ));
    let token = guide
        .secret("Jira API token")
        .expect("answered")
        .expect("a token");
    assert_eq!(token.expose(), "typed-token");
    insta::assert_snapshot!("guide_token_80x24", person.frame_with("Jira API token"));

    guide.end(
        SetupStep::Jira,
        StepEnd::Partly("the token isn't saved".into()),
    );
    guide.begin(SetupStep::Board);
    let boards = ["Payments".to_string(), "Web (without sprints)".to_string()];
    assert_eq!(guide.choose("your board", &boards).expect("answered"), 1);
    insta::assert_snapshot!("guide_one_80x24", person.frame_with("Payments"));
}

/// Asks everything once and returns the answers.
fn ask_all(guide: &mut Guide) -> (String, String, bool, usize, Ticked) {
    let site = guide.ask("Site", None).expect("a site");
    let token = guide.secret("Token").expect("a secret").expect("a token");
    let is_yes = guide.agree("Connect it now?").expect("a yes or no");
    let boards = ["Payments".to_string(), "Web".to_string()];
    let board = guide.choose("your board", &boards).expect("a board");
    let ticked = guide.tick_or_name(&ticks(&repos())).expect("repos");
    (site, token.expose().into(), is_yes, board, ticked)
}

#[test]
fn every_question_works_with_keys_and_with_the_mouse() {
    let space = key(KeyCode::Char(' '));
    let with_keys = vec![
        Act::Type("a.example"),
        key(ENTER),
        Act::Type("secret"),
        key(ENTER),
        key(KeyCode::Down),
        key(ENTER),
        key(KeyCode::Down),
        key(ENTER),
        space.clone(),
        key(KeyCode::Down),
        key(KeyCode::Down),
        space,
        key(ENTER),
    ];
    let with_mouse = vec![
        Act::Paste("a.example"),
        Act::Click("Go on"),
        Act::Paste("secret"),
        Act::Click("Go on"),
        Act::Click("No"),
        Act::Click("Go on"),
        Act::Click("Web"),
        Act::Click("Go on"),
        Act::Click("~/work/billing-api"),
        Act::Click("alex/notes"),
        Act::Click("Go on with 2 repos"),
    ];
    for acts in [with_keys, with_mouse] {
        let person = Person::new(SMALL, acts);
        let (site, token, is_yes, board, ticked) = ask_all(&mut person.guide());
        assert_eq!(
            (&*site, &*token, is_yes, board),
            ("a.example", "secret", false, 1)
        );
        assert_eq!(ticked.places, [1, 2]);
        assert_eq!(ticked.named, None);
        assert!(person.is_done());
    }
}

#[test]
fn every_question_can_be_left_with_keys_and_with_the_mouse() {
    type Ask = fn(&mut Guide) -> Result<(), SetupError>;
    let asks: [Ask; 5] = [
        |guide| guide.ask("Site", None).map(drop),
        |guide| guide.secret("Token").map(drop),
        |guide| guide.agree("Connect it now?").map(drop),
        |guide| guide.choose("your board", &["Payments".into()]).map(drop),
        |guide| guide.tick_or_name(&ticks(&repos())).map(drop),
    ];
    for ask in asks {
        for (act, is_skip) in [
            (key(ESC), true),
            (Act::Click("Skip this step"), true),
            (Act::Click("Esc Skip"), true),
            (ctrl('c'), false),
            (Act::Click("Ctrl+c Stop"), false),
        ] {
            let person = Person::new(SMALL, [act.clone()]);
            let left = ask(&mut person.guide());
            let is_right = match left {
                Err(SetupError::Skipped) => is_skip,
                Err(SetupError::Cancelled) => !is_skip,
                _ => false,
            };
            assert!(is_right, "{act:?} gives {left:?}");
        }
    }
}

/// Such as from a terminal that tells all keys apart.
#[test]
fn a_released_key_does_nothing() {
    let acts = [
        released(ESC),
        released(ENTER),
        released(KeyCode::Char('x')),
        Act::Type("a"),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    assert_eq!(person.guide().ask("Site", None).expect("answered"), "a");
}

/// Whoever knows the lines of text types `n` and Enter.
#[test]
fn a_letter_answers_a_yes_or_no() {
    for (typed, wanted) in [
        ("", true),
        ("y", true),
        ("n", false),
        ("N", false),
        ("ny", true),
    ] {
        let person = Person::new(SMALL, [Act::Type(typed), key(ENTER)]);
        let answer = person.guide().agree("Connect it now?").expect("answered");
        assert_eq!(answer, wanted, "{typed:?}");
    }
}

#[test]
fn done_steps_stay_with_what_came_out() {
    let person = Person::new(SMALL, [key(ENTER), key(ESC)]);
    let mut guide = person.guide();
    at_the_repos(&mut guide);
    guide.tick_or_name(&ticks(&repos())).expect("answered");
    let first = person.frame_with("Which repos");
    assert!(first.contains("step 3 of 4"), "{first}");
    guide.end(SetupStep::Repos, StepEnd::skipped());
    guide.begin(SetupStep::GitHub);
    guide.ask("Host", None).expect_err("skipped");

    let frame = person.frame_with("Host");
    let row = |name: &str| {
        let found = frame.lines().find(|line| line.contains(name));
        found
            .unwrap_or_else(|| panic!("no {name}:\n{frame}"))
            .to_string()
    };
    assert!(row("Jira ").contains("✓ Jira"), "{frame}");
    assert!(row("Jira ").contains("connected as Alex"), "{frame}");
    assert!(row("Board ").contains("PAY, Payments"), "{frame}");
    assert!(row("Repos ").contains("– Repos"), "{frame}");
    assert!(row("Repos ").contains("skipped"), "{frame}");
    assert!(row("GitHub ").contains("? GitHub"), "{frame}");
    assert!(row("GitHub ").contains("you choose now"), "{frame}");
    assert!(frame.contains("step 4 of 4"), "{frame}");
}

#[test]
fn a_text_without_room_shows_that_it_goes_on() {
    let person = Person::new((40, 30), [key(ENTER)]);
    let mut guide = person.guide();
    guide.plan("Set up", &ALL_STEPS);
    let who = "connected as Alexandra Longname, but the token isn't saved";
    guide.end(SetupStep::Jira, StepEnd::Partly(who.into()));
    guide.begin(SetupStep::Repos);
    let long = "~/work/a-folder-with-a-long-name/and-its-repo";
    let options = [option(long, "shop/repo", true)];
    guide.tick_or_name(&ticks(&options)).expect("answered");
    let frame = person.frame_with("Which repos");
    assert!(
        frame.contains("! Jira     connected as Alexandra L…"),
        "{frame}"
    );
    // Folders differ at their end.
    assert!(frame.contains("[x] …/and-its-repo"), "{frame}");
}

/// It would be a promise about nothing.
#[test]
fn only_what_is_done_is_called_saved() {
    let saved = "What you have set up so far is saved.";
    let person = Person::new((80, 40), [key(ESC), key(ESC)]);
    let mut guide = person.guide();
    guide.plan("First start", &ALL_STEPS);
    guide.begin(SetupStep::Jira);
    guide.ask("Site", None).expect_err("skipped");
    guide.end(SetupStep::Jira, StepEnd::skipped());
    guide.begin(SetupStep::Repos);
    guide.ask("Folder", None).expect_err("skipped");
    assert!(!person.was_shown(saved));

    let person = Person::new((80, 40), [key(ESC)]);
    let mut guide = person.guide();
    at_the_repos(&mut guide);
    guide.ask("Folder", None).expect_err("skipped");
    assert!(person.was_shown(saved));
}

/// Only a click with the left button counts, and only once.
#[test]
fn other_buttons_of_the_mouse_do_nothing() {
    let acts = [
        Act::Wheel("Skip this step", MouseEventKind::Down(MouseButton::Right)),
        Act::Wheel("Skip this step", MouseEventKind::Up(MouseButton::Left)),
        Act::Wheel("Skip this step", MouseEventKind::Moved),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    assert!(person.guide().agree("Connect it now?").expect("answered"));
}

#[test]
fn the_arrow_stays_in_the_list() {
    let downs = || std::iter::repeat_n(key(KeyCode::Down), 9);
    let up_and_on = || [key(KeyCode::Up), key(ENTER)];
    let options = ["a", "b", "c"].map(String::from);
    let person = Person::new(SMALL, downs().chain(up_and_on()));
    assert_eq!(person.guide().choose("one", &options).expect("answered"), 1);

    // In a list to choose from, letters mean nothing.
    let acts = [key(KeyCode::Down), Act::Type("yn"), key(ENTER)];
    let person = Person::new(SMALL, acts);
    let chosen = person
        .guide()
        .choose("one", &["a".into(), "b".into(), "c".into()]);
    assert_eq!(chosen.expect("answered"), 1);

    let last = [key(KeyCode::Up), key(KeyCode::Char(' ')), key(ENTER)];
    let person = Person::new(SMALL, downs().chain(last));
    let ticked = person.guide().tick_or_name(&ticks(&repos()));
    assert_eq!(ticked.expect("answered").places, [0, 1, 2]);
}

/// As in the lists of cruisectl itself. Whoever is used to it would tick the wrong repo.
#[test]
fn j_and_k_move_in_every_list() {
    let options = ["a", "b", "c"].map(String::from);
    let person = Person::new(SMALL, [Act::Type("jjk"), key(ENTER)]);
    assert_eq!(person.guide().choose("one", &options).expect("answered"), 1);

    let person = Person::new(SMALL, [Act::Type("j"), key(ENTER)]);
    assert!(!person.guide().agree("Connect it now?").expect("answered"));

    let person = Person::new(SMALL, [Act::Type("jjk "), key(ENTER)]);
    let ticked = person.guide().tick_or_name(&ticks(&repos()));
    assert_eq!(ticked.expect("answered").places, [0]);

    // In a field they are letters.
    let acts = [Act::Click("Another folder"), Act::Type("~/jk"), key(ENTER)];
    let person = Person::new(SMALL, acts);
    let ticked = person.guide().tick_or_name(&ticks(&repos()));
    assert_eq!(ticked.expect("answered").named.as_deref(), Some("~/jk"));

    // Together with Ctrl, some terminals send them for Enter and other keys.
    let person = Person::new(SMALL, [Act::Type("j"), ctrl('j'), ctrl('k'), key(ENTER)]);
    assert_eq!(person.guide().choose("one", &options).expect("answered"), 1);
}

#[test]
fn only_ctrl_c_stops_at_a_question() {
    let letters = ('a'..='z').filter(|c| *c != 'c').map(ctrl);
    let others = [
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Delete,
        KeyCode::F(1),
        KeyCode::F(10),
    ];
    let last = [ctrl('u'), Act::Type("PAY"), key(ENTER)];
    let person = Person::new(SMALL, letters.chain(others.map(key)).chain(last));
    let project = person.guide().ask("Key of your Jira project", None);
    assert_eq!(project.expect("answered"), "PAY");

    let person = Person::new(SMALL, [Act::Type("PAY"), ctrl('c')]);
    let project = person.guide().ask("Key of your Jira project", None);
    assert!(matches!(project, Err(SetupError::Cancelled)));
}

#[test]
fn the_arrow_can_begin_at_another_answer() {
    let ways = ["gh".to_string(), "token".to_string()];
    for (first, chosen) in [(0, 0), (1, 1), (9, 1)] {
        let person = Person::new(SMALL, [key(ENTER), key(ENTER)]);
        let mut guide = person.guide();
        guide.explain(AboutQuestion {
            first,
            ..AboutQuestion::default()
        });
        assert_eq!(guide.choose("your login", &ways).expect("answered"), chosen);
        // It counts for one question.
        assert_eq!(guide.choose("your login", &ways).expect("answered"), 0);
    }
}

/// Saving can take a moment, and until then nothing can be clicked.
#[test]
fn an_answer_is_followed_by_a_sign_of_life() {
    let person = Person::new(SMALL, [key(ENTER)]);
    person.guide().agree("Connect it now?").expect("answered");
    let desk = person.desk.borrow();
    assert!(desk.text().contains("One moment..."), "{}", desk.text());
    for gone in ["Connect it now?", "Go on", "Ctrl+c"] {
        assert!(!desk.text().contains(gone), "{}", desk.text());
    }
}

#[test]
fn the_token_is_on_no_screen() {
    let token = "ATATT-s3cret-token";
    for act in [
        Act::Type(token),
        Act::Paste(token),
        Act::Paste("ATATT-s3cret-token\r\nmore"),
    ] {
        for size in [SMALL, (40, 12), (20, 5)] {
            let person = Person::new(size, [act.clone(), Act::Resize(60, 20), key(ENTER)]);
            let mut guide = person.guide();
            let typed = guide
                .secret("Jira API token")
                .expect("answered")
                .expect("a token");
            assert_eq!(typed.expose(), token);
            let left = guide.leave().unseen;
            assert!(left.is_empty(), "{left:?}");
            for frame in &person.desk.borrow().frames {
                for part in ["ATA", "s3c", "ret", "token-", "more"] {
                    assert!(!frame.contains(part), "{part}:\n{frame}");
                }
            }
            let dots = "•".repeat(token.len());
            assert!(person.frame_with("•").contains(&dots));
        }
    }
}

#[test]
fn a_token_can_be_corrected() {
    let acts = [
        Act::Type("wrong"),
        ctrl('u'),
        Act::Type(" righty"),
        key(BACKSPACE),
        ctrl('x'),
        key(KeyCode::Left),
        Act::Type(" "),
        key(ENTER),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    let mut guide = person.guide();
    let typed = guide.secret("Token").expect("answered").expect("a token");
    assert_eq!(typed.expose(), "right");
    assert!(guide.secret("Token").expect("answered").is_none());
}

/// Whoever copies one often copies a line end or an invisible sign too.
#[test]
fn a_pasted_token_loses_what_is_around_it() {
    let person = Person::new(
        SMALL,
        [Act::Paste("\r\n to\u{1b}ken\u{202e} \nmore"), key(ENTER)],
    );
    let typed = person.guide().secret("Token").expect("answered");
    assert_eq!(typed.expect("a token").expose(), "token");
}

#[test]
fn a_very_long_token_stays_whole() {
    const LONG: &str = "0123456789012345678901234567890123456789012345678901234567890123";
    let pastes = std::iter::repeat_n(Act::Paste(LONG), 40);
    let person = Person::new((40, 12), pastes.chain([Act::Type("x"), key(ENTER)]));
    let typed = person.guide().secret("Token").expect("answered");
    let wanted = format!("{}x", LONG.repeat(40));
    assert_eq!(typed.expect("a token").expose(), wanted);
    // One column stays free for the cursor.
    let frame = person.frame_with("•");
    assert_eq!(frame.matches('•').count(), 36, "{frame}");
}

#[test]
fn names_from_jira_are_cleaned() {
    let odd = "x\u{1b}[2J\u{202e}y";
    let person = Person::new((80, 40), std::iter::repeat_n(key(ENTER), 6));
    let mut guide = person.guide();
    guide.plan("First start", &ALL_STEPS);
    guide.begin(SetupStep::Jira);
    guide.end(SetupStep::Jira, StepEnd::Done(odd.into()));
    guide.begin(SetupStep::Board);
    guide.say(odd).expect("said");
    let about = |typed: &str| AboutQuestion {
        meaning: odd.into(),
        typed: typed.into(),
        ..AboutQuestion::default()
    };
    guide.explain(about(odd));
    guide.ask(odd, None).expect("answered");
    guide.explain(about(""));
    guide.secret(odd).expect("answered");
    guide.agree(odd).expect("answered");
    guide.choose(odd, &[odd.into()]).expect("answered");
    let options = [option(odd, odd, true)];
    guide.tick_or_name(&ticks(&options)).expect("answered");
    let typed = Ticks {
        typed: odd,
        ..ticks(&options)
    };
    let named = guide.tick_or_name(&typed).expect("answered").named;
    assert_eq!(named.as_deref(), Some("x[2Jy"));

    let desk = person.desk.borrow();
    for frame in &desk.frames {
        assert!(!frame.contains(['\u{1b}', '\u{202e}']), "{frame:?}");
    }
    assert!(desk.text().contains("x[2Jy") || person.was_shown("x[2Jy"));
    drop(desk);
    guide.say(odd).expect("said");
    // Whoever writes it cleans it.
    assert_eq!(guide.leave().unseen, [odd]);
}

#[test]
fn the_hidden_cursor_follows_the_choice() {
    let names = [
        "~/work/billing-api",
        "~/work/web-shop",
        "~/code/notes",
        "Another folder",
    ];
    // One more than there are rows.
    let downs = std::iter::repeat_n(key(KeyCode::Down), names.len());
    let person = Person::new(SMALL, downs.chain([key(ESC)]));
    person
        .guide()
        .tick_or_name(&ticks(&repos()))
        .expect_err("skipped");

    let desk = person.desk.borrow();
    let frames = desk.frames.iter().zip(&desk.cursors);
    for ((frame, cursor), name) in frames.zip(names.iter().chain(["Another folder"].iter())) {
        let row = frame.lines().position(|line| line.contains(name));
        assert_eq!(cursor.map(|at| usize::from(at.y)), row, "{name}:\n{frame}");
        assert!(
            frame
                .lines()
                .nth(row.expect("there"))
                .is_some_and(|line| line.contains('❯'))
        );
    }
}

#[test]
fn a_small_window_still_shows_the_question() {
    let many: Vec<_> = (0..40)
        .map(|n| option(&format!("~/work/repo-{n}"), "shop/repo", true))
        .collect();
    for downs in [0, 20, 40] {
        for size in [(40, 12), (80, 24), (45, 14)] {
            let acts = std::iter::repeat_n(key(KeyCode::Down), downs).chain([key(ESC)]);
            let person = Person::new(size, acts);
            let mut guide = person.guide();
            at_the_repos(&mut guide);
            guide.say(REJECTED).expect("said");
            guide.explain(AboutQuestion::meaning(MEANS));
            guide.tick_or_name(&ticks(&many)).expect_err("skipped");

            let text = person.frame_with("Which repos");
            let chosen = if downs == 40 {
                "Another folder".into()
            } else {
                format!("~/work/repo-{downs} ")
            };
            let row = text
                .lines()
                .find(|line| line.contains('❯'))
                .unwrap_or_default();
            assert!(
                format!("{row} ").contains(&chosen),
                "{size:?} {downs}:\n{text}"
            );
            for part in [
                "Which repos do you want to add?",
                "Go on with 40 repos",
                "Skip this step",
                "Ctrl+c",
                if downs == 40 { "" } else { "Space" },
            ] {
                assert!(text.contains(part), "{part} {size:?}:\n{text}");
            }
        }
    }
}

/// The steps are the longest part of the first questions. In some heights they pushed out
/// where the user types.
#[test]
fn every_window_shows_where_to_type() {
    let refused = "This isn't a site in Jira Cloud. The address of one has a name before \
        .atlassian.net, like example.atlassian.net. A Jira on a server of its own doesn't work \
        with cruisectl.";
    let steps = [&ALL_STEPS[..], &[SetupStep::Agents, SetupStep::Work]].concat();
    let sizes = [40, 60, 80].into_iter();
    let sizes = sizes.flat_map(|columns| (10..=30).map(move |height| (columns, height)));
    for (size, said) in sizes.flat_map(|size| [(size, ""), (size, refused)]) {
        let person = Person::new(size, [key(ENTER)]);
        let mut guide = person.guide();
        guide.plan("First start", &steps);
        guide.begin(SetupStep::Jira);
        guide.say(said).expect("said");
        guide.explain(AboutQuestion::meaning(
            "You can paste the address that your browser shows when Jira is open.",
        ));
        guide.ask(SITE, None).expect("answered");

        let text = person.frame_with("Your Jira site");
        for part in ["example.atlassian.net", "❯", "Go on", "Ctrl+c"] {
            assert!(text.contains(part), "{part} {size:?}:\n{text}");
        }
    }
}

#[test]
fn no_size_is_too_small_to_go_on() {
    for (width, height) in [(1, 1), (3, 2), (10, 3), (30, 5), (200, 4), (12, 30)] {
        let person = Person::new(
            (width, height),
            [
                Act::Type("a"),
                key(ENTER),
                Act::Type("b"),
                key(ENTER),
                key(ENTER),
            ],
        );
        let mut guide = person.guide();
        at_the_repos(&mut guide);
        guide.say(REJECTED).expect("said");
        assert_eq!(guide.ask(SITE, None).expect("answered"), "a");
        assert!(guide.secret("Token").expect("answered").is_some());
        let ticked = guide.tick_or_name(&ticks(&repos())).expect("answered");
        assert_eq!(ticked.places, [0, 1]);
    }
}

/// The question and the answer under the arrow go last.
#[test]
fn in_a_tiny_window_the_answer_can_be_seen() {
    let long = "Which of all these repos do you want to add?";
    let options = repos();
    for height in [3, 2] {
        let person = Person::new((30, height), [key(KeyCode::Down), key(ENTER)]);
        let mut guide = person.guide();
        guide.say(REJECTED).expect("said");
        let asked = Ticks {
            question: long,
            ..ticks(&options)
        };
        guide.tick_or_name(&asked).expect("answered");
        let frame = person.frame_with("❯ [x] ~/work/web-shop");
        assert!(frame.contains("Which of all these"), "{frame}");
    }

    // A key that is cut off helps nobody.
    let person = Person::new((24, 24), [key(ENTER)]);
    let mut guide = person.guide();
    guide.tick_or_name(&ticks(&options)).expect("answered");
    let frame = person.frame_with("Go on");
    let row = frame.lines().find(|line| line.contains("Go on"));
    let row = row.expect("a way on");
    assert!(row.contains('…') && row.ends_with("Enter"), "{frame}");
}

#[test]
fn another_folder_can_be_named() {
    let down = || key(KeyCode::Down);
    let to_other = || vec![down(), down(), down()];
    let mut acts = vec![key(KeyCode::Char(' '))];
    acts.extend(to_other());
    // Enter opens the field, and there a space is text.
    acts.extend([key(ENTER), Act::Type("~/my code"), key(ENTER)]);
    let person = Person::new(SMALL, acts);
    let mut guide = person.guide();
    let ticked = guide.tick_or_name(&ticks(&repos())).expect("answered");
    let named = Some("~/my code".to_string());
    assert_eq!(
        ticked,
        Ticked {
            places: vec![1],
            named
        }
    );
    drop(guide);

    // It closes without leaving the step, and without a folder there is nothing to look for.
    for close in [key(ESC), Act::Click("Back to the list")] {
        let acts = vec![
            Act::Click("Another folder"),
            Act::Type("~/x"),
            close,
            Act::Click("Another folder"),
            ctrl('u'),
            key(ENTER),
            key(KeyCode::Up),
            key(ENTER),
        ];
        let person = Person::new(SMALL, acts);
        let ticked = person
            .guide()
            .tick_or_name(&ticks(&repos()))
            .expect("answered");
        assert_eq!(
            ticked,
            Ticked {
                places: vec![0, 1],
                named: None
            }
        );
    }
}

#[test]
fn a_folder_counts_only_if_it_was_typed_for_it() {
    let to_field = || [Act::Click("Another folder"), Act::Type("~/x")];
    let up = || key(KeyCode::Up);
    for (acts, wanted) in [
        // It counts wherever the arrow is by now.
        ([&to_field()[..], &[up(), key(ENTER)]].concat(), Some("~/x")),
        (
            [&to_field()[..], &[key(ESC), up(), key(ENTER)]].concat(),
            None,
        ),
        (vec![Act::Paste("~/x"), key(ENTER)], None),
        // The first Enter only closes the empty field.
        (
            vec![
                Act::Click("Another folder"),
                key(ENTER),
                up(),
                key(KeyCode::Char(' ')),
                key(ENTER),
            ],
            None,
        ),
    ] {
        let person = Person::new(SMALL, acts.clone());
        let ticked = person.guide().tick_or_name(&ticks(&repos()));
        assert_eq!(
            ticked.expect("answered").named.as_deref(),
            wanted,
            "{acts:?}"
        );
        assert!(person.is_done(), "{acts:?}");
    }
}

#[test]
fn a_folder_that_was_wrong_can_be_corrected() {
    let acts = [Act::Type("k"), key(ENTER)];
    let person = Person::new(SMALL, acts);
    let mut wrong = repos();
    wrong.truncate(1);
    let ticks = Ticks {
        typed: "~/wor",
        ..ticks(&wrong)
    };
    let ticked = person.guide().tick_or_name(&ticks).expect("answered");
    assert_eq!(ticked.named.as_deref(), Some("~/work"));
}

#[test]
fn what_was_typed_can_be_corrected() {
    let person = Person::new(SMALL, [Act::Type("Y"), key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    guide.explain(AboutQuestion {
        typed: "PA".into(),
        ..AboutQuestion::default()
    });
    assert_eq!(guide.ask("Project", None).expect("answered"), "PAY");
    // It belonged to that question only.
    assert_eq!(guide.ask("Project", None).expect("answered"), "");
}

#[test]
fn a_click_puts_the_cursor_into_an_answer() {
    let acts = [
        Act::Type("shp.com"),
        Act::Click("p.com"),
        Act::Type("o"),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    assert_eq!(
        person.guide().ask("Site", None).expect("answered"),
        "shop.com"
    );

    let acts = [
        Act::Click("Another folder"),
        Act::Type("~/zq"),
        Act::Click("zq"),
        Act::Type("x"),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    let ticked = person.guide().tick_or_name(&ticks(&repos()));
    assert_eq!(ticked.expect("answered").named.as_deref(), Some("~/xzq"));
}

/// The answer of the last try is older.
#[test]
fn what_was_typed_goes_before_an_older_answer() {
    let person = Person::new(SMALL, [Act::Type("x.com"), key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    guide.explain(AboutQuestion {
        typed: "alex@".into(),
        ..AboutQuestion::default()
    });
    let before = Some("old@x.com");
    assert_eq!(guide.ask("Email", before).expect("answered"), "alex@x.com");
    assert_eq!(guide.ask("Email", before).expect("answered"), "old@x.com");
}

/// The terminal shows its cursor there, and a screen reader follows it.
#[test]
fn the_cursor_stands_where_the_user_types() {
    type Ask = fn(&mut Guide);
    let asks: [(&[Act], &str, u16, Ask); 4] = [
        (&[Act::Type("abc")], "abc", 3, |guide| {
            guide.ask("Site", None).expect_err("stopped");
        }),
        (&[Act::Type("abc"), key(KeyCode::Left)], "abc", 2, |guide| {
            guide.ask("Site", None).expect_err("stopped");
        }),
        (&[Act::Type("abc")], "•••", 3, |guide| {
            guide.secret("Token").expect_err("stopped");
        }),
        (
            &[Act::Click("Another folder"), Act::Type("~/x")],
            "~/x",
            3,
            |guide| {
                guide.tick_or_name(&ticks(&repos())).expect_err("stopped");
            },
        ),
    ];
    for (acts, text, behind, ask) in asks {
        let person = Person::new(SMALL, [acts, &[ctrl('c')]].concat());
        ask(&mut person.guide());
        let desk = person.desk.borrow();
        let start = desk.place_of(text);
        assert_eq!(
            desk.typing_at,
            (start.x + behind, start.y).into(),
            "{}",
            desk.text()
        );
    }
}

/// Not every question stands for its whole step.
#[test]
fn a_question_says_what_leaving_it_means() {
    let person = Person::new(SMALL, [Act::Click("Not now")]);
    let mut guide = person.guide();
    guide.explain(AboutQuestion {
        skip: Some("Not now"),
        ..AboutQuestion::default()
    });
    let left = guide.agree("Connect it now?");
    assert!(matches!(left, Err(SetupError::Skipped)), "{left:?}");
}

/// Lines of text need it, and here a row of its own says it.
#[test]
fn a_question_can_have_other_words() {
    let person = Person::new(SMALL, [key(ENTER)]);
    let mut guide = person.guide();
    guide.explain(AboutQuestion {
        question: Some("Folder to search".into()),
        can_be_empty: true,
        ..AboutQuestion::default()
    });
    guide
        .ask("Folder to search (Enter to skip)", None)
        .expect("answered");
    let frame = person.frame_with("Folder to search");
    assert!(!frame.contains("Enter to skip"), "{frame}");
    assert!(frame.contains("Go on without one"), "{frame}");
}

#[test]
fn a_long_message_can_be_read_to_the_end() {
    let acts = [key(KeyCode::PageDown), key(KeyCode::PageDown), key(ENTER)];
    let click = [Act::Click("PgDn"), Act::Click("PgDn"), key(ENTER)];
    let down = MouseEventKind::ScrollDown;
    let wheel: Vec<_> = std::iter::repeat_n(Act::Wheel("PgDn", down), 2)
        .chain([key(ENTER)])
        .collect();
    for acts in [acts.to_vec(), click.to_vec(), wheel] {
        let person = Person::new((40, 12), acts);
        let mut guide = person.guide();
        guide.plan("First start", &ALL_STEPS);
        guide.begin(SetupStep::Jira);
        guide.say(REJECTED).expect("said");
        guide.ask(SITE, None).expect("answered");
        for part in ["didn't accept", "wrong or expired", "try again here."] {
            assert!(person.was_shown(part), "{part}");
        }
        assert!(guide.leave().unseen.is_empty(), "all of it was seen");
    }
}

/// Else it looks as if Enter had only thrown the answer away.
#[test]
fn what_is_new_can_be_seen_in_every_window() {
    const WELCOME: &str = "This connects your Jira account. To look around first: \
        cruisectl --demo\nYou need an API token from \
        https://id.atlassian.com/manage-profile/security/api-tokens\n";
    const WRONG: &str = "Please type your email, like alex@example.com.";
    let runtime = runtime();
    for height in 12..=30 {
        for columns in [40, 60, 80] {
            for (before, end) in [(WELCOME, "api-token"), (REJECTED, "try again here.")] {
                let person = Person::new((columns, height), [key(ENTER), key(ENTER)]);
                let mut guide = person.guide();
                guide.plan("First start", &ALL_STEPS);
                guide.begin(SetupStep::Jira);
                wait_for(&mut guide, &runtime, Wait::JiraLogin, async {}).expect("done");
                guide.say(before).expect("said");
                guide.ask(SITE, None).expect("answered");
                guide.say(WRONG).expect("said");
                guide.ask("Your Jira email", None).expect("answered");

                let frame = person.frame_with("Your Jira email");
                let words = frame.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(words.contains(WRONG), "{columns}x{height}:\n{frame}");
                // What had no room above it isn't called seen.
                if !person.was_shown(end) {
                    assert_eq!(guide.leave().unseen, [before], "{columns}x{height}");
                }
            }
        }
    }
}

#[test]
fn what_is_new_stays_when_the_window_gets_smaller() {
    let acts = [
        key(ENTER),
        Act::Resize(40, 12),
        key(KeyCode::PageUp),
        key(ENTER),
    ];
    let person = Person::new(SMALL, acts);
    let mut guide = person.guide();
    guide.say(REJECTED).expect("said");
    guide.ask(SITE, None).expect("answered");
    guide.say("Please type your email.").expect("said");
    guide.ask("Your Jira email", None).expect("answered");
    let desk = person.desk.borrow();
    let [.., small, back, _] = &desk.frames[..] else {
        panic!("too few frames");
    };
    assert!(small.contains("Please type your email."), "{small}");
    // The older text is still there.
    assert!(!back.contains("Please type your email."), "{back}");
}

/// In a small window the wheel is faster than there are rows.
#[test]
fn the_wheel_leaves_out_no_row() {
    let wheel = Act::Wheel("1", MouseEventKind::ScrollDown);
    let long: Vec<_> = (100..120).map(|n| format!("row {n}")).collect();
    for size in [(40, 12), (49, 12), (80, 24)] {
        let person = Person::new(
            size,
            std::iter::repeat_n(wheel.clone(), 20).chain([key(ENTER)]),
        );
        let mut guide = person.guide();
        guide.say(&long.join("\n")).expect("said");
        guide.tick_or_name(&ticks(&repos())).expect("answered");
        for row in &long {
            assert!(person.was_shown(row), "{row} {size:?}");
        }
        assert!(guide.leave().unseen.is_empty(), "{size:?}");
    }
}

/// Whoever jumps to the end hasn't seen what is between.
#[test]
fn a_row_that_was_left_out_was_not_seen() {
    let person = Person::new(
        (40, 12),
        [
            key(KeyCode::PageDown),
            Act::Resize(40, 40),
            Act::Resize(40, 12),
            key(ENTER),
            key(ENTER),
        ],
    );
    let mut guide = person.guide();
    let long: Vec<_> = (100..180).map(|n| format!("row {n}")).collect();
    guide.say(&long.join("\n")).expect("said");
    guide.ask(SITE, None).expect("answered");
    assert_eq!(guide.leave().unseen, [long.join("\n")]);
}

#[test]
fn the_next_question_shows_a_text_from_its_start() {
    // More than there is room for, even without a question.
    let long: Vec<_> = (100..140).map(|n| format!("row {n}")).collect();
    let person = Person::new((40, 12), [key(KeyCode::PageDown), key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    guide.say(&long.join("\n")).expect("said");
    guide.ask(SITE, None).expect("answered");
    guide.ask("Your Jira email", None).expect("answered");
    let frame = person.frame_with("Your Jira email");
    assert!(frame.contains("row 100"), "{frame}");
}

/// Also if the user has scrolled in the older one while something was at work.
#[test]
fn a_new_text_is_shown_wherever_the_last_one_was() {
    let long: Vec<_> = (100..140).map(|n| format!("row {n}")).collect();
    let person = Person::new((40, 12), [key(ENTER), key(KeyCode::PageDown)]);
    let mut guide = person.guide();
    guide.say(&long.join("\n")).expect("said");
    guide.ask(SITE, None).expect("answered");
    // Until the key was pressed.
    let work = std::future::poll_fn(|_| {
        if person.is_done() {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    });
    wait_for(&mut guide, &runtime(), Wait::Keyring, work).expect("done");
    person.then(key(ENTER));
    guide.say("Please type your email.").expect("said");
    guide.ask("Your Jira email", None).expect("answered");
    let frame = person.frame_with("Your Jira email");
    assert!(frame.contains("Please type your email."), "{frame}");
}

#[test]
fn what_nobody_could_see_comes_back_at_the_end() {
    let person = Person::new((40, 12), [key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    guide.say("Short.").expect("said");
    guide.ask(SITE, None).expect("answered");
    guide.say(REJECTED).expect("said");
    // Only its start has room.
    guide.ask(SITE, None).expect("answered");
    guide.say("Saved your board.").expect("said");

    assert_eq!(guide.leave().unseen, [REJECTED, "Saved your board."]);
    assert!(guide.leave().unseen.is_empty(), "only once");
}

/// After the last row, one key back shows what was before.
#[test]
fn a_message_does_not_scroll_past_its_end() {
    let page = |code, count| std::iter::repeat_n(key(code), count);
    let acts = page(KeyCode::PageDown, 30).chain(page(KeyCode::PageUp, 1));
    let person = Person::new((40, 12), acts.chain([key(ENTER)]));
    let mut guide = person.guide();
    guide.plan("First start", &ALL_STEPS);
    guide.say(REJECTED).expect("said");
    guide.ask(SITE, None).expect("answered");
    let desk = person.desk.borrow();
    // The last frame belongs to the answer.
    let [.., at_end, before, _] = &desk.frames[..] else {
        panic!("too few frames");
    };
    assert!(at_end.contains("try again here."), "{at_end}");
    assert!(!before.contains("try again here."), "{before}");
}

/// While something is saved there is more room, but only for a moment.
#[test]
fn what_only_flashed_by_was_not_seen() {
    let person = Person::new((40, 13), [key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    guide.say(REJECTED).expect("said");
    guide.explain(AboutQuestion::meaning(MEANS));
    guide.tick_or_name(&ticks(&repos())).expect("answered");
    let busy = person.frame_with("One moment...");
    assert!(busy.contains("try again here."), "{busy}");
    guide.tick_or_name(&ticks(&repos())).expect("answered");
    assert_eq!(guide.leave().unseen, [REJECTED]);
}

/// A reason stays until the user has tried again, other words until the next answer.
#[test]
fn a_reason_stays_until_the_next_try() {
    let person = Person::new(SMALL, [key(ENTER), key(ENTER), key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    let runtime = runtime();
    wait_for(&mut guide, &runtime, Wait::JiraLogin, async {}).expect("done");
    guide.say("Jira said no.").expect("said");
    guide.ask("Site", None).expect("answered");
    guide.say("That is no site.").expect("said");
    guide.ask("Site again", None).expect("answered");
    guide.ask("Email", None).expect("answered");
    let frame = person.frame_with("Email");
    assert!(frame.contains("Jira said no."), "{frame}");
    assert!(!frame.contains("That is no site."), "{frame}");

    // These waits try nothing that a reason belongs to.
    for wait in [Wait::Keyring, Wait::Folders, Wait::OtherFolder] {
        let person = Person::new(SMALL, [key(ENTER), key(ENTER), key(ENTER)]);
        let mut guide = person.guide();
        guide.ask("Site", None).expect("answered");
        wait_for(&mut guide, &runtime, wait, async {}).expect("done");
        guide.say("That is not a folder.").expect("said");
        guide.ask("Folder", None).expect("answered");
        guide.ask("Projects", None).expect("answered");
        let frame = person.frame_with("Folder");
        assert!(frame.contains("That is not a folder."), "{frame}");
        let frame = person.frame_with("Projects");
        assert!(!frame.contains("That is not a folder."), "{frame}");
    }
    assert!(person.frame_with("Site again").contains("That is no site."));

    wait_for(&mut guide, &runtime, Wait::JiraLogin, async {}).expect("done");
    guide.ask("Project", None).expect("answered");
    assert!(!person.frame_with("Project").contains("Jira said no."));
    assert!(guide.leave().unseen.is_empty());
}

#[test]
fn waiting_can_be_left() {
    for (act, is_skip) in [
        (key(ESC), true),
        (Act::Click("Skip this step"), true),
        (ctrl('c'), false),
        (Act::Click("Ctrl+c"), false),
    ] {
        let person = Person::new(SMALL, [key(ENTER), Act::Type("x"), act]);
        let mut guide = person.guide();
        guide.plan("Set up", &ALL_STEPS);
        guide.begin(SetupStep::Jira);
        let left = wait_for(
            &mut guide,
            &runtime(),
            Wait::JiraLogin,
            std::future::pending::<()>(),
        );
        let is_right = match left {
            Err(SetupError::Skipped) => is_skip,
            Err(SetupError::Cancelled) => !is_skip,
            _ => false,
        };
        assert!(is_right, "{left:?}");
        let frame = person.frame_with("Asking Jira...");
        assert!(frame.contains("● Jira"), "{frame}");
        assert!(!frame.contains("Go on"), "{frame}");
    }
}

#[test]
fn a_wait_says_where_leaving_it_leads() {
    for (wait, way, hint) in [
        (Wait::Folders, "Skip this step", "Esc Skip"),
        (Wait::OtherFolder, "Back to the list", "Esc Back"),
    ] {
        let person = Person::new(SMALL, [key(ENTER), Act::Click(way)]);
        let mut guide = person.guide();
        guide.ask("Folder", None).expect("answered");
        let left = wait_for(&mut guide, &runtime(), wait, std::future::pending::<()>());
        assert!(matches!(left, Err(SetupError::Skipped)), "{left:?}");
        let frame = person.frame_with("Looking for repos...");
        assert!(frame.contains(hint), "{frame}");
    }
}

/// While the setup saves something, nobody asks for keys.
#[test]
fn a_stop_that_came_meanwhile_is_not_lost() {
    for (last, is_stopped) in [(ctrl('c'), true), (key(ESC), false)] {
        let acts = [key(ENTER), key(ENTER), last];
        let person = Person::new(SMALL, acts);
        let mut guide = person.guide();
        guide.ask("Site", None).expect("answered");
        assert_eq!(guide.leave().is_stopped, is_stopped);
        assert!(!guide.leave().is_stopped, "only once");
    }
}

#[test]
fn work_that_takes_a_moment_gets_done() {
    let person = Person::new(SMALL, []);
    let mut guide = person.guide();
    let work = async {
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        7
    };
    let done = wait_for(&mut guide, &runtime(), Wait::GitHubLogin, work);
    assert_eq!(done.expect("done"), 7);
    assert!(person.was_shown("Asking GitHub..."));
}

/// `cruisectl` starts without a question most of the time.
#[test]
fn the_terminal_is_taken_only_for_a_question() {
    let person = Person::new(SMALL, [key(ENTER), key(ENTER)]);
    let mut guide = person.guide();
    guide.plan("Set up", &ALL_STEPS);
    guide.say("Hello.").expect("said");
    assert_eq!(guide.leave().unseen, ["Hello."]);
    assert_eq!(person.desk.borrow().opened, 0);

    guide.ask("Site", None).expect("answered");
    guide.ask("Email", None).expect("answered");
    assert_eq!(person.desk.borrow().opened, 1);
    assert!(person.desk.borrow().is_open);
    guide.leave();
    assert!(!person.desk.borrow().is_open);
}

/// Signs and colors are never the only ones to say something.
#[test]
fn it_can_be_read_without_colors_and_signs() {
    let theme = Theme::new(false).with_plain_signs(true);
    let person = Person::with_theme(SMALL, theme, [key(KeyCode::Down), key(ENTER)]);
    let mut guide = person.guide();
    at_the_repos(&mut guide);
    guide.tick_or_name(&ticks(&repos())).expect("answered");
    let frame = person.frame_with("Which repos");
    assert!(frame.is_ascii(), "{frame}");
    for part in [
        "connected as Alex",
        "you choose now",
        "later",
        "> [x] ~/work/web-shop",
        "[ ] ~/code/notes",
    ] {
        assert!(frame.contains(part), "{part}:\n{frame}");
    }
}
