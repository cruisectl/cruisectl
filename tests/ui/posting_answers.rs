//! What an agent has said about the comment of an AI, posted on GitHub by the user.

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
const NOTE: &str = "An agent wrote this. Change it as you like. It gets public under your name.";

fn fixed(in_branch: Option<bool>) -> Answered {
    Answered::Fixed {
        commit: Sha("abc1234def".into()),
        in_branch,
    }
}

/// The remark of an AI about a line of #90, with this answer of an agent.
fn settled(answer: &Answered, change: impl Fn(&mut Thread)) -> Ui {
    settled_in(snapshot(), answer, change)
}

fn settled_in(snapshot: Snapshot, answer: &Answered, change: impl Fn(&mut Thread)) -> Ui {
    let change = |all: &mut Vec<Thread>| {
        let has = |thread: &&mut Thread| thread.remarks[0].text.contains("to_zoned");
        let thread = all.iter_mut().find(has).expect("a thread");
        let remark = &mut thread.remarks[0];
        remark.text = "Coverage is 85%.".into();
        remark.answer = Some(answer.clone());
        (remark.by_agent, remark.open) = (true, false);
        change(thread);
    };
    let mut ui = tab_with(snapshot, pr(90), REVIEW, threads(change));
    ui.click("Coverage is 85%.");
    ui
}

/// GitHub has no conversation for one of these.
fn general(thread: &mut Thread) {
    thread.kind = ThreadKind::Conversation;
    (thread.place, thread.can.resolve) = (None, false);
    thread.lines.clear();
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

#[test]
fn the_answer_of_an_agent_is_posted_after_the_user_has_read_it() {
    let rejected = Answered::Rejected(REASON.into());
    for (answer, body) in [(rejected, REASON), (fixed(Some(true)), "Fixed in abc1234.")] {
        for is_click in [false, true] {
            let mut ui = settled(&answer, |_| {});
            assert!(hints(&ui).contains("c Post"), "{}", hints(&ui));
            let effects = if is_click {
                ui.click("c Post")
            } else {
                ui.keys("c")
            };
            assert_eq!(effects, [], "it went out unread");
            assert!(words(&ui).contains(NOTE), "{}", ui.text());
            assert!(ui.shows(body), "{}", ui.text());
            assert_eq!(deed(&ui.ctrl('s')), reply(body));
        }
    }
}

#[test]
fn the_user_can_change_the_answer_before_it_is_posted() {
    let mut ui = settled(&Answered::Rejected(REASON.into()), |_| {});
    ui.keys("c");
    ui.keys(" Sorry!");
    let expected = reply(&format!("{REASON} Sorry!"));
    assert_eq!(deed(&ui.ctrl('s')), expected);
}

/// Nobody has written anything, so nothing gets lost.
#[test]
fn an_answer_that_was_not_changed_can_be_left_at_once() {
    let mut ui = settled(&Answered::Rejected(REASON.into()), |_| {});
    ui.keys("c");
    ui.key(KeyCode::Esc);
    assert!(!words(&ui).contains(NOTE), "{}", ui.text());
    assert!(hints(&ui).contains("c Post"), "{}", ui.text());
}

/// Those are words of the user.
#[test]
fn a_text_that_was_kept_is_not_called_the_words_of_an_agent() {
    let mut data = snapshot();
    data.texts.push(KeptText {
        id: Uuid::from_u128(7),
        me: None,
        deed: reply("I'll look on Monday."),
        notes: Vec::new(),
        at: Timestamp::UNIX_EPOCH,
    });
    let mut ui = settled_in(data, &Answered::Rejected(REASON.into()), |_| {});
    ui.keys("c");
    assert!(!words(&ui).contains(NOTE), "{}", ui.text());
    assert_eq!(deed(&ui.ctrl('s')), reply("I'll look on Monday."));
}

/// Below the pull request, nobody would know what it is about. In code, a name calls nobody.
#[test]
fn a_general_answer_says_what_it_is_about() {
    let mut ui = settled(&Answered::Rejected(REASON.into()), |thread| {
        general(thread);
        thread.remarks[0].text = "Coverage is 85%.\nAsk `@lena`".into();
    });
    assert!(hints(&ui).contains("c Post"), "{}", hints(&ui));
    ui.keys("c");
    let expected = Deed::Comment {
        pr: pr_id(90),
        body: format!("About `Coverage is 85%. Ask '@lena'`:\n\n{REASON}"),
    };
    assert_eq!(deed(&ui.ctrl('s')), expected);
}

#[test]
fn only_what_an_agent_has_said_and_everybody_can_check_is_offered() {
    let rejected = Answered::Rejected(REASON.into());
    let of_user: fn(&mut Thread) = |thread| thread.remarks[0].by_agent = false;
    let nothing: fn(&mut Thread) = |_| {};
    let cases = [
        // The form in which the user wrote it has promised that it stays here.
        (rejected, of_user),
        (fixed(None), nothing),
        (fixed(Some(false)), nothing),
        (Answered::Resolved, nothing),
        (Answered::Rejected("\u{202e} ".into()), nothing),
    ];
    for (answer, change) in cases {
        let mut ui = settled(&answer, change);
        assert!(hints(&ui).contains("c Answer"), "{answer:?} {}", hints(&ui));
        ui.keys("c");
        assert!(!words(&ui).contains(NOTE), "{}", ui.text());
        ui.keys("Hi");
        assert_eq!(deed(&ui.ctrl('s')), reply("Hi"), "{answer:?}");
    }
}

#[test]
fn an_answer_is_offered_only_once() {
    let answer = Answered::Rejected(REASON.into());
    let is_offered = |change: &dyn Fn(&mut Thread)| {
        let ui = settled(&answer, change);
        hints(&ui).contains("c Post")
    };
    // GitHub can change the ends of the lines.
    assert!(!is_offered(&|thread| with_mine(
        thread,
        "The clocks\r\ndon't matter.\n"
    )));
    assert!(is_offered(&|thread| with_mine(thread, "I'll look.")));
    // Somebody else has said the same.
    assert!(is_offered(&|thread| {
        with_mine(thread, REASON);
        thread.remarks[1].author = person("Lena");
    }));
    let about = format!("About `Coverage is 85%.`:\n\n{REASON}");
    assert!(!is_offered(&|thread| {
        general(thread);
        with_mine(thread, &about);
    }));
}

/// One commit can fix what two comments ask for, and each of them gets an answer.
#[test]
fn the_same_answer_in_another_conversation_does_not_count() {
    let change = |all: &mut Vec<Thread>| {
        let mut other = all[0].clone();
        (other.id, other.kind) = (ThreadId("other".into()), ThreadKind::Lines);
        with_mine(&mut other, "Fixed in abc1234.");
        all.push(other);
        let has = |thread: &&mut Thread| thread.remarks[0].text.contains("to_zoned");
        let remark = &mut all.iter_mut().find(has).expect("a thread").remarks[0];
        remark.text = "Coverage is 85%.".into();
        remark.answer = Some(fixed(Some(true)));
        (remark.by_agent, remark.open) = (true, false);
    };
    let mut ui = tab_with(snapshot(), pr(90), REVIEW, threads(change));
    ui.click("Coverage is 85%.");
    assert!(hints(&ui).contains("c Post"), "{}", ui.text());
}

/// What can't be seen must not go out under the name of the user.
#[test]
fn nothing_hidden_is_posted() {
    let answer = Answered::Rejected("No\u{202e} need.\n\u{200b}Really.".into());
    let mut ui = settled(&answer, |_| {});
    ui.keys("c");
    assert_eq!(deed(&ui.ctrl('s')), reply("No need.\nReally."));
}
