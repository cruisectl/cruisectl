//! That an agent has fixed the comment of an AI, posted on GitHub by the user.

use crossterm::event::KeyCode;
use cruisectl::domain::*;
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;
use jiff::Timestamp;
use uuid::Uuid;

use super::detail_support::*;
use super::support::*;

const REVIEW: &str = "5";
const REASON: &str = "The clocks don't matter.";
const NOTE: &str =
    "An agent fixed this. Change the text as you like. It gets public under your name.";
const FIXED: &str = "This is fixed as of abc1234.";
const ONLY_HERE: &str = "Only this computer knows.";

fn fixed(in_branch: Option<bool>) -> Answered {
    Answered::Fixed {
        commit: Sha("abc1234def".into()),
        in_branch,
    }
}

fn in_branch() -> Answered {
    fixed(Some(true))
}

/// The remark of an AI about a line of #90, with this answer of an agent.
fn settled(answer: &Answered, change: impl Fn(&mut Thread)) -> Ui {
    settled_in(snapshot(), answer, change)
}

fn settled_in(snapshot: Snapshot, answer: &Answered, change: impl Fn(&mut Thread)) -> Ui {
    let mut ui = among(snapshot, answer, |all| change(&mut all[0]));
    ui.click("Coverage is 85%.");
    ui
}

/// Its thread is the first one.
fn among(snapshot: Snapshot, answer: &Answered, change: impl Fn(&mut Vec<Thread>)) -> Ui {
    let change = |all: &mut Vec<Thread>| {
        let has = |thread: &Thread| thread.remarks[0].text.contains("to_zoned");
        let at = all.iter().position(has).expect("a thread");
        let mut thread = all.remove(at);
        let remark = &mut thread.remarks[0];
        remark.text = "Coverage is 85%.".into();
        remark.answer = Some(answer.clone());
        (remark.by_agent, remark.open) = (true, false);
        all.insert(0, thread);
        change(all);
    };
    tab_with(snapshot, pr(90), REVIEW, threads(change))
}

/// GitHub has no conversation for one of these.
fn general(thread: &mut Thread) {
    thread.kind = ThreadKind::Conversation;
    (thread.place, thread.can.resolve) = (None, false);
    thread.lines.clear();
}

/// Another general comment of the same AI, settled by the same agent.
fn general_with(thread: &Thread, id: &str, text: &str) -> Thread {
    let mut thread = thread.clone();
    general(&mut thread);
    thread.id = ThreadId(id.into());
    thread.remarks[0].id = RemarkId(id.into());
    thread.remarks[0].text = text.into();
    thread
}

/// GitHub makes a comment of its own of it.
fn below(all: &mut Vec<Thread>, text: &str) {
    let mut thread = all[0].clone();
    general(&mut thread);
    thread.id = ThreadId("below".into());
    with_mine(&mut thread, text);
    thread.remarks.remove(0);
    all.push(thread);
}

/// The user has written this in the same thread.
fn with_mine(thread: &mut Thread, text: &str) {
    let mut mine = thread.remarks[0].clone();
    mine.id = RemarkId("mine".into());
    mine.author = snapshot().github_me.expect("a login");
    (mine.from_ai, mine.by_agent, mine.answer) = (false, false, None);
    mine.text = text.into();
    thread.remarks.push(mine);
}

fn deed(effects: &[Effect]) -> Deed {
    match effects {
        [Effect::Send(ToEngine::Do { errand, .. })] => errand.deed.clone(),
        other => panic!("{other:?}"),
    }
}

/// What goes to the conversation of the remark.
fn reply(body: &str) -> Deed {
    Deed::Reply {
        pr: pr_id(90),
        thread: ThreadId("PRRT_9020".into()),
        body: body.into(),
    }
}

/// The text without the frame and the ends of rows.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '┃', '▌'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the key offers to post what is in the form.
fn is_offered(ui: &mut Ui) -> bool {
    let is_named = hints(ui).contains("c Post");
    ui.keys("c");
    assert_eq!(words(ui).contains(NOTE), is_named, "{}", ui.text());
    is_named
}

#[test]
fn that_an_agent_has_fixed_it_is_posted_after_the_user_has_read_it() {
    for is_click in [false, true] {
        let mut ui = settled(&in_branch(), |_| {});
        assert!(hints(&ui).contains("c Post"), "{}", hints(&ui));
        let effects = if is_click {
            ui.click("c Post")
        } else {
            ui.keys("c")
        };
        assert_eq!(effects, [], "it went out unread");
        assert!(words(&ui).contains(NOTE), "{}", ui.text());
        assert!(ui.shows(FIXED), "{}", ui.text());
        assert_eq!(deed(&ui.ctrl('s')), reply(FIXED));
    }
}

#[test]
fn the_user_can_change_the_answer_before_it_is_posted() {
    let mut ui = settled(&in_branch(), |_| {});
    ui.keys("c");
    ui.keys(" Thanks!");
    let expected = reply(&format!("{FIXED} Thanks!"));
    assert_eq!(deed(&ui.ctrl('s')), expected);
}

/// Nobody has written anything, so nothing gets lost.
#[test]
fn an_answer_that_was_not_changed_can_be_left_at_once() {
    let mut ui = settled(&in_branch(), |_| {});
    ui.keys("c");
    ui.key(KeyCode::Esc);
    assert!(!words(&ui).contains(NOTE), "{}", ui.text());
    assert!(hints(&ui).contains("c Post"), "{}", ui.text());
}

fn with_kept(deed: Deed) -> Snapshot {
    let mut data = snapshot();
    data.texts.push(KeptText {
        id: Uuid::from_u128(7),
        me: None,
        deed,
        notes: Vec::new(),
        at: Timestamp::UNIX_EPOCH,
    });
    data
}

/// Those are words of the user.
#[test]
fn a_text_that_was_kept_is_not_called_the_words_of_an_agent() {
    let data = with_kept(reply("I'll look on Monday."));
    let mut ui = settled_in(data, &in_branch(), |_| {});
    ui.keys("c");
    assert!(!words(&ui).contains(NOTE), "{}", ui.text());
    assert_eq!(deed(&ui.ctrl('s')), reply("I'll look on Monday."));
}

/// Below the pull request, nobody would know what it is about. In code, a name calls nobody.
#[test]
fn a_general_answer_says_what_it_is_about() {
    let mut ui = settled(&in_branch(), |thread| {
        general(thread);
        thread.remarks[0].text = "Coverage is 85%.\nAsk `@lena`, or @tom".into();
        thread.remarks[0].author.name = "some`bot".into();
    });
    ui.size = (80, 24);
    assert!(is_offered(&mut ui), "{}", ui.text());
    assert!(ui.shows("About `Coverage"), "{}", ui.text());
    assert!(ui.shows(FIXED), "{}", ui.text());
    let expected = comment(&format!(
        "About `Coverage is 85%. Ask @lena, or @tom` by `some'bot`:\n\n{FIXED}"
    ));
    assert_eq!(deed(&ui.ctrl('s')), expected);
}

fn comment(body: &str) -> Deed {
    Deed::Comment {
        pr: pr_id(90),
        body: body.into(),
    }
}

/// Why an agent has rejected the remark of an AI. The engine says that others may read this.
fn with_reason(size: (u16, u16), reason: &str, change: impl Fn(&mut Thread)) -> Ui {
    let reasons = |id| vec![(id, reason.into())];
    let mut ui = with_reasons(snapshot(), reasons, change);
    ui.size = size;
    ui.click("Coverage is 85%.");
    ui
}

/// `reasons` gets the ID of the remark.
fn with_reasons(
    data: Snapshot,
    reasons: impl Fn(RemarkId) -> Vec<(RemarkId, String)>,
    change: impl Fn(&mut Thread),
) -> Ui {
    let to_threads = threads(|all: &mut Vec<Thread>| {
        let has = |thread: &Thread| thread.remarks[0].text.contains("to_zoned");
        let at = all.iter().position(has).expect("a thread");
        let mut thread = all.remove(at);
        let remark = &mut thread.remarks[0];
        remark.text = "Coverage is 85%.".into();
        remark.answer = Some(Answered::Rejected(REASON.into()));
        (remark.by_agent, remark.open) = (true, false);
        change(&mut thread);
        all.insert(0, thread);
    });
    let mut ui = tab_with(data, pr(90), REVIEW, |content| {
        to_threads(content);
        if let Content::Talk(talk) = content {
            talk.for_others = reasons(talk.threads[0].remarks[0].id.clone());
        }
    });
    ui.size = (120, 40);
    ui
}
const WHY_NOTE: &str = "An agent wrote why. Check that everybody may read it, and change it as \
    you like. It gets public under your name.";

#[test]
fn why_an_agent_has_rejected_it_is_posted_after_the_user_has_read_it() {
    let mut ui = with_reason((120, 40), "Clocks don't matter.", |_| {});
    assert!(hints(&ui).contains("c Post"), "{}", hints(&ui));
    assert_eq!(ui.keys("c"), [], "it went out unread");
    assert!(words(&ui).contains(WHY_NOTE), "{}", ui.text());
    assert!(!words(&ui).contains(NOTE), "{}", ui.text());
    let text = "This stays as it is.\n\nClocks don't matter.";
    assert_eq!(deed(&ui.ctrl('s')), reply(text));
}

#[test]
fn the_reason_of_another_remark_is_never_offered() {
    for has_own in [true, false] {
        let reasons = |id| {
            let other = (RemarkId("other".into()), "Of another one.".into());
            let own = has_own.then(|| (id, "Its own.".into()));
            [other].into_iter().chain(own).collect()
        };
        let mut ui = with_reasons(snapshot(), reasons, |_| {});
        ui.click("Coverage is 85%.");
        ui.keys("c");
        assert!(!ui.shows("Of another one."), "{}", ui.text());
        assert_eq!(ui.shows("Its own."), has_own, "{}", ui.text());
    }
}

/// Those are words of the user.
#[test]
fn a_text_that_was_kept_is_not_called_the_reason_of_an_agent() {
    let data = with_kept(reply("I'll look on Monday."));
    let mut ui = with_reasons(data, |id| vec![(id, "Its own.".into())], |_| {});
    ui.click("Coverage is 85%.");
    ui.keys("c");
    assert!(!words(&ui).contains("An agent wrote"), "{}", ui.text());
    assert_eq!(deed(&ui.ctrl('s')), reply("I'll look on Monday."));
}

#[test]
fn a_reason_below_the_pull_request_says_what_it_is_about() {
    let mut ui = with_reason((120, 40), "Clocks don't matter.", |thread| {
        general(thread);
        thread.remarks[0].author.name = "some-bot".into();
    });
    ui.keys("c");
    let expected = "About `Coverage is 85%.` by `some-bot`:\n\nThis stays as it is.\n\n\
        Clocks don't matter.";
    assert_eq!(deed(&ui.ctrl('s')), comment(expected));
}

/// The user may have answered already, or has said why themselves.
#[test]
fn a_reason_is_not_offered_twice_and_only_if_an_agent_wrote_it() {
    let changes: [fn(&mut Thread); 3] = [
        |thread| with_mine(thread, "We leave it."),
        |thread| thread.remarks[0].by_agent = false,
        |thread| thread.remarks[0].answer = Some(Answered::Resolved),
    ];
    for change in changes {
        let mut ui = with_reason((120, 40), REASON, change);
        assert!(!hints(&ui).contains("c Post"), "{}", hints(&ui));
        ui.keys("c");
        assert!(!words(&ui).contains("This stays"), "{}", ui.text());
    }
}

/// Nobody may post something that they couldn't know of.
#[test]
fn a_long_reason_shows_its_start_and_that_there_is_more() {
    let reason = format!("First. {} Last.", "It is so. ".repeat(190));
    for size in [(80, 24), (120, 24)] {
        let mut ui = with_reason(size, &reason, |_| {});
        ui.keys("c");
        assert!(ui.shows("This stays as it is."), "{}", ui.text());
        assert!(!ui.shows("Last."), "{}", ui.text());
        assert!(words(&ui).contains("more rows below"), "{}", ui.text());
        for _ in 0..60 {
            ui.key(KeyCode::Down);
        }
        assert!(ui.shows("Last."), "{}", ui.text());
        assert!(!words(&ui).contains("more rows below"), "{}", ui.text());
    }
    let mut ui = with_reason((80, 24), "Short.", |_| {});
    ui.keys("c");
    assert!(ui.shows("Short."), "{}", ui.text());
    assert!(!words(&ui).contains("below"), "{}", ui.text());
}

/// Without a text from the engine, the reason can name a folder or the story.
#[test]
fn only_a_fix_that_everybody_can_look_at_is_offered() {
    let rejected = Answered::Rejected(REASON.into());
    let of_user: fn(&mut Thread) = |thread| thread.remarks[0].by_agent = false;
    let nothing: fn(&mut Thread) = |_| {};
    let cases = [
        (rejected, nothing),
        (in_branch(), of_user),
        (fixed(None), nothing),
        (fixed(Some(false)), nothing),
        (Answered::Resolved, nothing),
    ];
    for (answer, change) in cases {
        let mut ui = settled(&answer, change);
        assert!(hints(&ui).contains("c Answer"), "{answer:?} {}", hints(&ui));
        assert!(!is_offered(&mut ui), "{answer:?}");
        ui.keys("Hi");
        assert_eq!(deed(&ui.ctrl('s')), reply("Hi"), "{answer:?}");
    }
}

/// Whatever it says, or else a changed answer would go out a second time.
#[test]
fn nothing_is_offered_once_the_user_has_answered_in_the_conversation() {
    for text in [FIXED, "Fixed in def5678.", "Thanks, done!"] {
        let mut ui = settled(&in_branch(), |thread| with_mine(thread, text));
        assert!(!is_offered(&mut ui), "{text}");
    }
    // Somebody else has said it.
    let mut ui = settled(&in_branch(), |thread| {
        with_mine(thread, FIXED);
        thread.remarks[1].author = person("Lena");
    });
    assert!(is_offered(&mut ui));
    // The user has written before the comment.
    let mut ui = among(snapshot(), &in_branch(), |all| {
        with_mine(&mut all[0], "Please look at this.");
        all[0].remarks.rotate_right(1);
    });
    ui.click("Please look at this.");
    ui.key(ENTER);
    ui.click("Coverage is 85%.");
    assert!(is_offered(&mut ui), "{}", ui.text());
    // An AI that works with the login of the user has written the comments.
    let mut ui = settled(&in_branch(), |thread| {
        with_mine(thread, "Coverage is low.");
        thread.remarks[1].from_ai = true;
        thread.remarks[0].author = thread.remarks[1].author.clone();
    });
    assert!(is_offered(&mut ui));
}

#[test]
fn a_general_answer_is_offered_only_once() {
    let is_offered = |text: &str| {
        let mut ui = among(snapshot(), &in_branch(), |all| {
            let mut thread = general_with(&all[0], "one", "Coverage is 85%.");
            thread.remarks[0].author.name = "some-bot".into();
            all[0] = thread;
            below(all, text);
        });
        ui.click("Coverage is 85%.");
        is_offered(&mut ui)
    };
    let about = "About `Coverage is 85%.` by `some-bot`:";
    // GitHub can change the ends of the lines.
    assert!(!is_offered(&format!("{about}\r\n\r\n{FIXED}\n")));
    assert!(!is_offered(&format!("Hi! {about} done, thanks.")));
    // It is about something else.
    assert!(is_offered(FIXED));
}

/// It has an answer of its own, below it.
#[test]
fn a_comment_at_a_line_with_the_same_words_does_not_count() {
    let mut ui = among(snapshot(), &in_branch(), |all| {
        let mut at_line = all[0].clone();
        at_line.id = ThreadId("line".into());
        at_line.remarks[0].id = RemarkId("line".into());
        with_mine(&mut at_line, "About `First thing` by `some-bot`: done.");
        all[0] = general_with(&all[0], "one", "First thing");
        all[0].remarks[0].author.name = "some-bot".into();
        at_line.remarks[0].text = "First thing".into();
        at_line.remarks[0].author = all[0].remarks[0].author.clone();
        all.push(at_line);
    });
    ui.click("General");
    assert!(is_offered(&mut ui), "{}", ui.text());
}

/// One commit can fix what two comments ask for, and each of them gets an answer.
#[test]
fn an_answer_in_another_conversation_does_not_count() {
    let mut ui = among(snapshot(), &in_branch(), |all| {
        let mut other = all[0].clone();
        other.id = ThreadId("other".into());
        other.remarks[0].text = "Another one".into();
        with_mine(&mut other, FIXED);
        all.push(other);
    });
    ui.click("Coverage is 85%.");
    assert!(is_offered(&mut ui));
}

#[test]
fn nothing_is_offered_if_an_answer_can_be_there_unread() {
    let mut ui = settled(&in_branch(), |thread| thread.unread = 1);
    assert!(!is_offered(&mut ui));

    let mut data = snapshot();
    data.github_me = None;
    let mut ui = settled_in(data, &in_branch(), |_| {});
    assert!(!is_offered(&mut ui));

    for (is_general, is_cut) in [(true, true), (true, false), (false, true)] {
        let change = |all: &mut Vec<Thread>| {
            let mut thread = general_with(&all[0], "one", "Coverage is 85%.");
            if !is_general {
                (thread.kind, thread.can.reply) = (ThreadKind::Lines, true);
            }
            let remark = &mut thread.remarks[0];
            remark.answer = Some(in_branch());
            (remark.from_ai, remark.by_agent, remark.open) = (true, true, false);
            all.insert(0, thread);
        };
        let change = |content: &mut Content| {
            threads(change)(content);
            let Content::Talk(talk) = content else {
                panic!("no talk");
            };
            talk.is_cut = is_cut;
        };
        let mut ui = tab_with(snapshot(), pr(90), REVIEW, change);
        ui.click("Coverage is 85%.");
        assert_eq!(is_offered(&mut ui), !(is_general && is_cut), "{is_general}");
    }
}

/// Many bots begin each of their comments with the same line.
#[test]
fn an_answer_names_the_words_that_github_shows() {
    let start = "<!-- made by\n\na `bot` > here -->\n";
    for (text, name) in [
        (format!("{start}First thing"), "First thing"),
        (
            format!("{start}## First *thing*\n\nMore"),
            "First thing More",
        ),
        (
            "<p>First <b>thing</b></p>\n\nMore".into(),
            "First thing More",
        ),
        (
            "First <!-- no --><i title=\"x\">thing</i>".into(),
            "First thing",
        ),
        ("[First](https://example.com) thing".into(), "First thing"),
        (
            "<div open\n\n<!-- a > b -->\nFirst thing".into(),
            "First thing",
        ),
    ] {
        let mut ui = among(snapshot(), &in_branch(), |all| {
            all[0] = general_with(&all[0], "one", &text);
            all[0].remarks[0].author.name = "some-bot".into();
        });
        ui.click("General");
        assert!(is_offered(&mut ui), "{text}");
        let expected = comment(&format!("About `{name}` by `some-bot`:\n\n{FIXED}"));
        assert_eq!(deed(&ui.ctrl('s')), expected, "{text}");
    }
}

#[test]
fn nothing_is_offered_for_a_comment_that_an_answer_cannot_name() {
    for text in ["", "\u{200b}", "<!-- only for bots -->", "<!-- it goes on"] {
        let mut ui = among(snapshot(), &in_branch(), |all| {
            all[0] = general_with(&all[0], "one", text);
        });
        ui.click("General");
        assert!(!is_offered(&mut ui), "{text}");
    }
    // Two of the same AI look the same.
    let with_twin = |by: &str| {
        let mut ui = among(snapshot(), &in_branch(), |all| {
            all[0] = general_with(&all[0], "one", "Coverage is 85%.");
            let mut twin = general_with(&all[0], "two", "Coverage *is* 85%.");
            if !by.is_empty() {
                twin.remarks[0].author.name = by.into();
            }
            all.push(twin);
        });
        ui.click("Coverage is 85%.");
        is_offered(&mut ui)
    };
    assert!(!with_twin(""));
    assert!(with_twin("other-bot"));
}

/// Its name says which comment it answers.
#[test]
fn a_kept_answer_comes_back_only_at_its_own_comment() {
    let body = "About `First thing` by `some-bot`:\n\nDone. Thanks!";
    let at = |place: &str, body: &str| {
        let mut ui = among(with_kept(comment(body)), &in_branch(), |all| {
            all[0] = general_with(&all[0], "one", "First thing");
            all[0].remarks[0].author.name = "some-bot".into();
            all.insert(1, general_with(&all[0], "two", "Second thing"));
            all.insert(2, general_with(&all[0], "three", "<!-- nothing -->"));
        });
        if place != "Reviewers" {
            ui.click(place);
        }
        ui.keys("c");
        words(&ui).contains("Thanks!")
    };
    assert!(at("First thing", body));
    assert!(!at("Second thing", body));
    // Without a comment under the cursor, it can be found again.
    assert!(at("Reviewers", body));
    // Nobody knows what these are about.
    assert!(at("Second thing", "Done. Thanks!"));
    assert!(at("Second thing", "About `main`: done. Thanks!"));
}

/// Others can read it by then.
#[test]
fn what_the_user_has_answered_is_not_only_on_this_computer() {
    let rejected = Answered::Rejected(REASON.into());
    for answer in [in_branch(), rejected.clone()] {
        let mut ui = settled(&answer, |_| {});
        ui.key(ENTER);
        assert!(words(&ui).contains(ONLY_HERE), "{}", ui.text());
        let mut ui = settled(&answer, |thread| with_mine(thread, "Done."));
        ui.key(ENTER);
        assert!(words(&ui).contains("the reviewing one agrees"));
        assert!(!words(&ui).contains(ONLY_HERE), "{}", ui.text());
    }
    // Nobody can tell what an answer to this one would look like.
    let mut ui = among(snapshot(), &in_branch(), |all| {
        all[0] = general_with(&all[0], "one", "<!-- only for bots -->");
    });
    ui.click("General");
    ui.key(ENTER);
    assert!(words(&ui).contains("the reviewing one agrees"));
    assert!(!words(&ui).contains(ONLY_HERE), "{}", ui.text());
    // The form for it has said that it stays here.
    let mut ui = settled(&rejected, |thread| {
        with_mine(thread, "Done.");
        thread.remarks[0].by_agent = false;
    });
    ui.key(ENTER);
    assert!(words(&ui).contains(ONLY_HERE), "{}", ui.text());
}

#[test]
fn two_quick_clicks_or_keys_send_nothing() {
    let mut ui = settled(&in_branch(), |_| {});
    assert_eq!(ui.double_click("c Post"), []);
    let mut ui = settled(&in_branch(), |_| {});
    assert_eq!(ui.keys("ccc"), []);
}
