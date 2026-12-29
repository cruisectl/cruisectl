//! Answers that an AI prepared for the comments of colleagues: only the author sees them, and
//! GitHub gets nothing before the author has read it in a form and sent it.

use cruisectl::domain::replies::*;
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;

use super::detail_support::*;
use super::new_story_support::{answer, asked};
use super::reviewing::asks;
use super::support::*;

/// Of the user, with a comment of Jonas and an older one of Lena.
const NUMBER: u32 = 85;
const REVIEW: &str = "5";
const COMMENT: &str = "Finance imports the old name.";
const OTHER_COMMENT: &str = "A shorter test name would be easier to read.";
const DRAFT: &str = "Both names stay until March.";
const CHANGE: &str = "Name the test after what it checks.";
const NOTE: &str = "An AI wrote this and changed no code for it. Change it until it says what \
                    you mean. It gets public under your name.";
const OLDER: &str = "Something was written or changed here since, so check that it still fits.";
const UNSEEN: &str = "This one is new to the AI. :answers asks again.";
const LEAVE: &str = "Throw your text away?";

fn talk() -> Vec<Thread> {
    match look_in_demo(&Subject::Talk(pr_id(NUMBER))) {
        Ok(Content::Talk(talk)) => talk.threads,
        other => panic!("a talk, not {other:?}"),
    }
}

fn about<'a>(all: &'a [Thread], text: &str) -> &'a Thread {
    let has = |thread: &&Thread| thread.remarks[0].text.contains(text);
    all.iter().find(has).expect("a thread")
}

fn proposal(thread: &Thread, what: Proposed) -> Proposal {
    Proposal {
        what,
        asked: AskedThread::new(thread),
        is_away: false,
    }
}

/// For the comments as they are in the demo.
fn known() -> KnownReplies {
    let all = talk();
    let mut s = snapshot();
    KnownReplies {
        pr: pr_id(NUMBER),
        head: pr_in(&mut s, NUMBER).head.clone(),
        by: "Claude Code".into(),
        at: ago(120),
        said: Replies {
            proposals: vec![
                proposal(about(&all, COMMENT), Proposed::Reply(DRAFT.into())),
                proposal(about(&all, OTHER_COMMENT), Proposed::Change(CHANGE.into())),
            ],
            gaps: Vec::new(),
            made_up: 0,
        },
    }
}

fn knows(known: &KnownReplies) -> impl Fn(&mut Content) {
    move |content| {
        if let Content::Replies(replies) = content {
            *replies = Some(Box::new(known.clone()));
        }
    }
}

/// The Review tab, for which an AI has prepared this.
fn prepared(change: impl FnOnce(&mut KnownReplies)) -> Ui {
    prepared_in(snapshot(), change, |_| {})
}

/// The same, but this was written since.
fn prepared_in(
    s: Snapshot,
    change: impl FnOnce(&mut KnownReplies),
    since: impl Fn(&mut Vec<Thread>),
) -> Ui {
    let mut known = known();
    change(&mut known);
    let since = threads(since);
    let mut ui = tab_with(s, pr(NUMBER), REVIEW, |content| {
        knows(&known)(content);
        since(content);
    });
    ui.size = (120, 90);
    ui
}

/// Nobody has asked an AI.
fn review() -> Ui {
    let mut ui = tab(snapshot(), pr(NUMBER), REVIEW);
    ui.size = (120, 60);
    ui
}

#[track_caller]
fn shows(ui: &Ui, texts: &[&str]) {
    for text in texts {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

/// The text without the frame and the ends of rows.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '┃', '▌'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn says(ui: &Ui, text: &str) {
    assert!(words(ui).contains(text), "{text}\n{}", ui.text());
}

#[track_caller]
fn hides(ui: &Ui, texts: &[&str]) {
    for text in texts {
        assert!(!words(ui).contains(text), "{text}\n{}", ui.text());
    }
}

fn deed(effects: &[Effect]) -> Deed {
    match effects {
        [Effect::Send(ToEngine::Do { errand, .. })] => errand.deed.clone(),
        other => panic!("{other:?}"),
    }
}

fn reply(body: &str) -> Deed {
    Deed::Reply {
        pr: pr_id(NUMBER),
        thread: about(&talk(), COMMENT).id.clone(),
        body: body.into(),
    }
}

/// A colleague writes this below the comment.
fn with_more(thread: &mut Thread, text: &str) {
    let mut more = thread.remarks[0].clone();
    more.id = RemarkId("later".into());
    more.text = text.into();
    thread.remarks.push(more);
}

/// GitHub has no conversation for one of these.
fn general(thread: &mut Thread) {
    thread.kind = ThreadKind::Conversation;
    (thread.place, thread.can.resolve) = (None, false);
    thread.lines.clear();
}

fn at<'a>(all: &'a mut [Thread], text: &str) -> &'a mut Thread {
    let has = |thread: &&mut Thread| thread.remarks.iter().any(|x| x.text.contains(text));
    all.iter_mut().find(has).expect("a thread")
}

#[test]
fn the_answers_stand_below_their_comments() {
    let ui = prepared(|known| known.said.made_up = 1);

    shows(
        &ui,
        &[
            "Answers from Claude Code  2h ago, only you see this",
            "1 more answer was about a comment that it didn't get, so it isn't here.",
            "AI draft",
            &format!("│ {DRAFT}"),
            "The AI would change the code",
            &format!("│ {CHANGE}"),
        ],
    );
    says(&ui, "An AI wrote them and changed no code for them.");
    hides(&ui, &[OLDER, UNSEEN, "new commits"]);
    let text = ui.text();
    let place = |words: &str| text.find(words).expect("on the screen");
    assert!(place(COMMENT) < place(DRAFT), "{text}");
}

#[test]
fn what_only_the_user_can_answer_is_said() {
    let ui = prepared(|known| {
        known.said.proposals[0].what = Proposed::Decide("Only you know the plan.".into());
        known.said.proposals[1].what = Proposed::Nothing;
    });
    shows(
        &ui,
        &[
            "The AI leaves this to you",
            "│ Only you know the plan.",
            "The AI sees nothing to answer here",
        ],
    );
}

#[test]
fn github_gets_nothing_before_the_yes() {
    for is_click in [false, true] {
        let mut ui = prepared(|_| {});
        ui.click(DRAFT);
        assert!(ui.hints().contains("c Use draft"), "{}", ui.hints());

        let effects = if is_click {
            ui.click("c Use draft")
        } else {
            ui.keys("c")
        };

        assert_eq!(effects, [], "it went out unread");
        says(&ui, NOTE);
        shows(&ui, &["Answer Jonas", DRAFT]);
        hides(&ui, &[OLDER]);
        assert_eq!(deed(&ui.ctrl('s')), reply(DRAFT));
    }
}

#[test]
fn a_draft_can_be_changed_or_left() {
    let mut ui = prepared(|_| {});
    ui.click(DRAFT);
    ui.keys("c");
    // The user doesn't know it yet, so they read it from its start.
    ui.keys("Yes. ");
    assert_eq!(deed(&ui.ctrl('s')), reply(&format!("Yes. {DRAFT}")));

    // The draft is still there, so nothing would get lost.
    let mut ui = prepared(|_| {});
    ui.click(DRAFT);
    ui.keys("c");
    ui.key(ESC);
    hides(&ui, &[LEAVE, NOTE]);
    ui.keys("c");
    ui.keys("Yes. ");
    ui.key(ESC);
    shows(&ui, &[LEAVE]);
    let (_, request) = asks(&ui.keys("n"));
    let DraftRequest::KeepText { deed, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(*deed, reply(&format!("Yes. {DRAFT}")));
}

/// Whoever goes to the comment itself wants to write themselves.
#[test]
fn a_comment_without_the_cursor_on_its_draft_has_an_empty_form() {
    for at in [COMMENT, "src/export.rs:52"] {
        let mut ui = prepared(|_| {});
        ui.click(at);
        assert!(ui.hints().contains("c Answer"), "{}", ui.hints());
        ui.keys("c");
        hides(&ui, &[NOTE, DRAFT]);
    }
    // There is no draft yet, only what to change.
    let mut ui = prepared(|_| {});
    ui.click(CHANGE);
    assert!(ui.hints().contains("c Answer"), "{}", ui.hints());
    ui.keys("c");
    hides(&ui, &[NOTE]);
}

/// The AI only answers people.
#[test]
fn a_draft_is_for_the_person_who_waits() {
    let ai_first = |all: &mut Vec<Thread>| {
        let thread = at(all, COMMENT);
        let mut first = thread.remarks[0].clone();
        first.id = RemarkId("ai".into());
        first.author = person("Robot");
        (first.from_ai, first.text) = (true, "Check this.".into());
        thread.remarks.insert(0, first);
    };
    let mut all = talk();
    ai_first(&mut all);
    let asked = AskedThread::new(at(&mut all, COMMENT));
    let mut ui = prepared_in(
        snapshot(),
        |known| known.said.proposals[0].asked = asked,
        ai_first,
    );
    ui.click(DRAFT);
    ui.keys("c");
    shows(&ui, &["Answer Jonas", DRAFT]);
    hides(&ui, &[OLDER]);
}

/// Those are words of the user.
#[test]
fn a_text_that_was_kept_is_not_called_the_words_of_an_ai() {
    let s = with(|s| {
        s.texts.push(KeptText {
            id: uuid::Uuid::from_u128(7),
            me: None,
            deed: reply("I'll look on Monday."),
            notes: Vec::new(),
            at: now(),
        });
    });
    let changed = |all: &mut Vec<Thread>| with_more(at(all, COMMENT), "Well?");
    let mut ui = prepared_in(s, |_| {}, changed);
    ui.click(DRAFT);
    ui.keys("c");
    hides(&ui, &[NOTE, OLDER]);
    assert_eq!(deed(&ui.ctrl('s')), reply("I'll look on Monday."));
}

#[test]
fn a_draft_about_an_older_comment_says_so() {
    let changed = |all: &mut Vec<Thread>| with_more(at(all, COMMENT), "And after March?");
    let mut ui = prepared_in(snapshot(), |_| {}, changed);
    assert_eq!(words(&ui).matches(OLDER).count(), 1, "{}", ui.text());

    ui.click(DRAFT);
    ui.keys("c");

    says(&ui, NOTE);
    says(&ui, OLDER);
    shows(&ui, &[DRAFT]);

    // Lines that it is about can be others by now.
    let mut ui = prepared(|known| known.head = Sha("0ld".into()));
    says(
        &ui,
        "The pull request has new commits since. :answers asks again.",
    );
    ui.click(DRAFT);
    ui.keys("c");
    says(&ui, OLDER);
}

/// Reads all again, with these comments on GitHub now.
fn read_later(ui: &mut Ui, known: &KnownReplies, all: &[Thread]) {
    let later = now() + SignedDuration::from_secs(20);
    while let Some((ask, about)) = ui.looks_for(later) {
        let mut content = look_in_demo(&about).expect("the comments");
        knows(known)(&mut content);
        threads(|threads| *threads = all.to_vec())(&mut content);
        let answer = Ok(Box::new(content));
        ui.app.on_message(ToUi::Look {
            ask,
            at: about,
            answer,
        });
    }
}

#[test]
fn the_cursor_stays_at_the_conversation_once_it_is_answered() {
    let mut ui = prepared(|_| {});
    ui.click(DRAFT);

    // The other one is the last row then, where a cursor that lost its place ends up.
    let mut all = talk();
    for text in [COMMENT, OTHER_COMMENT] {
        at(&mut all, text).remarks[0].open = false;
    }
    read_later(&mut ui, &known(), &all);

    hides(&ui, &[DRAFT]);
    assert!(cursor(&ui).contains("src/export.rs:52"), "{}", ui.text());
}

/// Whoever has folded and unfolded a conversation sees all of it also once it is answered.
/// Others wait before and after it, where a cursor that lost its place could end up.
#[test]
fn the_cursor_stays_at_a_conversation_that_stays_unfolded() {
    let mut all = talk();
    let mut third = at(&mut all, OTHER_COMMENT).clone();
    third.id = ThreadId("third".into());
    let remark = &mut third.remarks[0];
    (remark.id, remark.author) = (RemarkId("third".into()), person("Mia"));
    (remark.text, remark.at) = ("Is this still needed?".into(), ago(1));
    let mut known = known();
    let draft = |text: &str| Proposed::Reply(text.into());
    known.said.proposals[1].what = draft(SECOND);
    known
        .said
        .proposals
        .push(proposal(&third, draft("Yes, until May.")));
    all.push(third);
    let mut ui = tab_with(snapshot(), pr(NUMBER), REVIEW, |content| {
        knows(&known)(content);
        threads(|threads| threads.clone_from(&all))(content);
    });
    ui.size = (120, 90);
    ui.click(SECOND);
    ui.key(ENTER);
    ui.key(ENTER);
    ui.click(SECOND);

    at(&mut all, OTHER_COMMENT).remarks[0].open = false;
    read_later(&mut ui, &known, &all);

    hides(&ui, &[SECOND]);
    shows(&ui, &[OTHER_COMMENT, DRAFT, "Yes, until May."]);
    ui.keys("c");
    shows(&ui, &["Answer Lena"]);
}

/// The user has answered, or the colleague has closed it.
#[test]
fn an_answer_goes_once_nobody_waits_any_more() {
    let mine = |all: &mut Vec<Thread>| {
        for thread in all {
            for remark in &mut thread.remarks {
                remark.open = false;
            }
        }
    };
    let mut ui = prepared_in(snapshot(), |_| {}, mine);
    hides(&ui, &[DRAFT, CHANGE, "Answers from"]);
    ui.click("src/export.rs:52");
    ui.key(ENTER);
    shows(&ui, &[COMMENT]);
    hides(&ui, &[DRAFT]);
}

#[test]
fn a_comment_that_the_ai_did_not_get_says_so() {
    let ui = prepared(|known| {
        known.said.proposals.remove(0);
    });
    assert_eq!(words(&ui).matches(UNSEEN).count(), 1, "{}", ui.text());

    let id = about(&talk(), COMMENT).id.clone();
    let ui = prepared(|known| {
        known.said.proposals.remove(0);
        let gap = |gap| ReplyGap::Thread(id.clone(), gap);
        known.said.gaps = vec![
            ReplyGap::Title,
            ReplyGap::Text,
            ReplyGap::MoreComments,
            gap(ThreadGap::NoRoom),
        ];
    });
    hides(&ui, &[UNSEEN]);
    shows(
        &ui,
        &[
            "the end of the title",
            "the end of the text of the pull request",
            "some comments",
            "The AI didn't get this comment, because there was no room for it.",
        ],
    );
}

/// The AI doesn't get these, so asking again would change nothing.
#[test]
fn a_comment_of_a_bot_is_not_called_new() {
    let of_bot = |all: &mut Vec<Thread>| at(all, COMMENT).remarks[0].is_bot = true;
    let ui = prepared_in(
        snapshot(),
        |known| {
            known.said.proposals.remove(0);
        },
        of_bot,
    );
    hides(&ui, &[UNSEEN]);
    shows(&ui, &[COMMENT, CHANGE]);
}

/// Nobody sees on the page that there are more remarks.
#[test]
fn remarks_that_were_not_read_are_counted() {
    let ui = prepared(|known| {
        let gap = |id: &str| ReplyGap::Thread(ThreadId(id.into()), ThreadGap::NewestUnread);
        known.said.gaps = vec![gap("one"), gap("two")];
    });
    shows(
        &ui,
        &["It didn't get: the newest remarks in 2 conversations."],
    );
}

#[test]
fn what_the_ai_did_not_get_of_a_comment_stands_below_its_answer() {
    let id = about(&talk(), COMMENT).id.clone();
    let ui = prepared(|known| {
        let gap = |gap| ReplyGap::Thread(id.clone(), gap);
        known.said.gaps = vec![gap(ThreadGap::PrivateLines), gap(ThreadGap::LongRemark)];
    });
    says(
        &ui,
        "The AI didn't get: the lines, which look like a key or a login, the end of a remark.",
    );
    hides(&ui, &[UNSEEN]);
}

/// Below the pull request, nobody would know what it is about.
#[test]
fn a_draft_for_a_general_comment_names_it() {
    let mut all = talk();
    let thread = at(&mut all, COMMENT);
    thread.remarks[0].text = "Can both stay?".into();
    general(thread);
    let asked = AskedThread::new(thread);
    let mut ui = prepared_in(
        snapshot(),
        |known| known.said.proposals[0].asked = asked,
        |all| {
            let thread = at(all, COMMENT);
            thread.remarks[0].text = "Can both stay?".into();
            general(thread);
        },
    );
    ui.click(DRAFT);

    ui.keys("c");

    says(&ui, NOTE);
    let body = format!("About `Can both stay?` by `Jonas`:\n\n{DRAFT}");
    let pr = pr_id(NUMBER);
    assert_eq!(deed(&ui.ctrl('s')), Deed::Comment { pr, body });
}

const SECOND: &str = "The shorter one is fine.";

/// Both comments stand below the pull request itself, and each has a draft.
fn two_general() -> Vec<Thread> {
    let mut all = talk();
    for text in [COMMENT, OTHER_COMMENT] {
        let thread = at(&mut all, text);
        thread.remarks.truncate(1);
        general(thread);
    }
    all
}

/// The user has written this below the pull request since, so nobody waits any more.
fn after_writing(ui: &mut Ui, known: &KnownReplies, body: &str) {
    let mut all = two_general();
    for remark in all.iter_mut().flat_map(|thread| &mut thread.remarks) {
        remark.open = false;
    }
    let mut mine = at(&mut all, COMMENT).clone();
    mine.id = ThreadId("mine".into());
    let remark = &mut mine.remarks[0];
    remark.id = RemarkId("mine".into());
    remark.author = snapshot().github_me.expect("a login");
    (remark.text, remark.at) = (body.into(), now());
    all.push(mine);

    read_later(ui, known, &all);
}

fn with_two_drafts() -> (Ui, KnownReplies) {
    let all = two_general();
    let mut known = known();
    known.said.proposals = vec![
        proposal(about(&all, COMMENT), Proposed::Reply(DRAFT.into())),
        proposal(about(&all, OTHER_COMMENT), Proposed::Reply(SECOND.into())),
    ];
    let mut ui = tab_with(snapshot(), pr(NUMBER), REVIEW, |content| {
        knows(&known)(content);
        threads(|threads| threads.clone_from(&all))(content);
    });
    ui.size = (120, 90);
    (ui, known)
}

/// What the user posts from the draft at this comment.
fn posted(ui: &mut Ui, draft: &str) -> String {
    ui.click(draft);
    ui.keys("c");
    let Deed::Comment { body, .. } = deed(&ui.ctrl('s')) else {
        panic!("a comment below the pull request");
    };
    body
}

/// GitHub can't say which comment such an answer is about, so nobody waits in any of them.
#[test]
fn an_answer_to_one_general_comment_leaves_the_draft_for_another() {
    let (mut ui, known) = with_two_drafts();
    let body = posted(&mut ui, DRAFT);

    let (mut ui, _) = with_two_drafts();
    after_writing(&mut ui, &known, &body);

    assert_eq!(ui.text().matches("AI draft").count(), 1, "{}", ui.text());
    shows(&ui, &["Answers from Claude Code", &format!("│ {SECOND}")]);
    ui.click(SECOND);
    assert!(ui.hints().contains("c Use draft"), "{}", ui.hints());
    let body = posted(&mut ui, SECOND);
    assert!(body.contains("by `Lena`"), "{body}");
    assert!(body.ends_with(SECOND), "{body}");
}

#[test]
fn a_draft_that_is_left_can_be_folded_or_put_away() {
    let (mut ui, mut known) = with_two_drafts();
    after_writing(&mut ui, &known, "Thanks to both of you!");
    shows(&ui, &[DRAFT, SECOND]);

    ui.click(SECOND);
    assert!(ui.hints().contains("Fold"), "{}", ui.hints());
    ui.key(ENTER);
    hides(&ui, &[SECOND]);
    ui.key(ENTER);
    shows(&ui, &[SECOND]);

    known.said.proposals[0].is_away = true;
    known.said.proposals[1].what = Proposed::Nothing;
    let (mut ui, _) = with_two_drafts();
    after_writing(&mut ui, &known, "Thanks to both of you!");
    hides(&ui, &[DRAFT, "nothing to answer"]);
    // It can still come back.
    ui.click(COMMENT);
    ui.key(ENTER);
    shows(&ui, &["Put away: AI draft"]);
}

/// The user has dealt with it here, without an answer.
#[test]
fn no_draft_is_left_for_a_comment_that_is_settled() {
    let (_, known) = with_two_drafts();
    let mut all = two_general();
    for text in [COMMENT, OTHER_COMMENT] {
        let remark = &mut at(&mut all, text).remarks[0];
        (remark.open, remark.answer) = (false, Some(Answered::Seen));
    }
    let ui = tab_with(snapshot(), pr(NUMBER), REVIEW, |content| {
        knows(&known)(content);
        threads(|threads| threads.clone_from(&all))(content);
    });
    hides(&ui, &[DRAFT, SECOND, "Answers from"]);
}

fn wish(effects: &[Effect]) -> (u64, PutReplyAway) {
    match asked(effects) {
        (ask, StoryRequest::Ai(AiRequest::PutReplyAway(wish))) => (ask, *wish),
        (_, other) => panic!("an answer to put away, not {other:?}"),
    }
}

#[test]
fn an_answer_can_be_put_away_and_brought_back() {
    let mut now = known();
    let mut ui = prepared(|_| {});
    ui.click(DRAFT);
    assert!(ui.hints().contains("x Put away"), "{}", ui.hints());

    let (ask, put) = wish(&ui.keys("x"));

    let expected = PutReplyAway {
        pr: pr_id(NUMBER),
        thread: about(&talk(), COMMENT).id.clone(),
        what: Proposed::Reply(DRAFT.into()),
        is_away: true,
    };
    assert_eq!(put, expected);
    now.said.proposals[0].is_away = true;
    answer(&mut ui, ask, StoryAnswer::Done(String::new()));
    ui.read_changed(knows(&now));

    hides(&ui, &[DRAFT]);
    shows(&ui, &["Put away: AI draft", CHANGE]);
    // The same key again brings it back, so the cursor has to be seen there.
    assert!(cursor(&ui).contains("Put away"), "{}", ui.text());
    assert!(ui.hints().contains("x Bring back"), "{}", ui.hints());
    assert!(ui.hints().contains("c Answer"), "{}", ui.hints());
    let (_, back) = wish(&ui.keys("x"));
    assert!(!back.is_away);
}

/// Whoever has put it away doesn't have to know how good it was.
#[test]
fn an_answer_that_is_away_has_no_remarks_about_it() {
    let id = about(&talk(), COMMENT).id.clone();
    let missing = "The AI didn't get";
    let page = |is_away| {
        let changed = |all: &mut Vec<Thread>| with_more(at(all, COMMENT), "And after March?");
        let change = |known: &mut KnownReplies| {
            known.said.proposals[0].is_away = is_away;
            known.said.gaps = vec![ReplyGap::Thread(id.clone(), ThreadGap::LongRemark)];
        };
        prepared_in(snapshot(), change, changed)
    };
    says(&page(false), OLDER);
    says(&page(false), missing);
    let ui = page(true);
    shows(&ui, &["Put away: AI draft"]);
    hides(&ui, &[OLDER, missing]);
}

/// There, the key does what it always does: only a comment of an AI can be rejected.
#[test]
fn beside_an_answer_the_key_puts_nothing_away() {
    let mut ui = prepared(|_| {});
    ui.click(COMMENT);
    assert!(!ui.hints().contains("Put away"), "{}", ui.hints());
    assert_eq!(ui.keys("x"), []);
    shows(&ui, &["A person wrote this. Answer it with c."]);
}

#[test]
fn an_answer_that_could_not_be_put_away_says_so() {
    let why = "These answers have changed meanwhile. Look at them again.";
    let mut ui = prepared(|_| {});
    ui.click(DRAFT);
    let (ask, _) = wish(&ui.keys("x"));

    answer(&mut ui, ask, StoryAnswer::Failed(why.into()));

    let mut others = known();
    others.said.proposals[0].what = Proposed::Reply("Other words.".into());
    ui.read_changed(knows(&others));
    shows(&ui, &[why, "Other words."]);
}

#[test]
fn the_menus_say_what_happens_to_an_answer() {
    let mut ui = prepared(|_| {});
    ui.right_click(DRAFT);
    shows(&ui, &["Use draft (c)", "Put away (x)"]);
    wish(&ui.click("Put away (x)"));

    ui.click(DRAFT);
    ui.keys(" ");
    shows(&ui, &["Use draft", "Put away"]);
}

fn needs_yes() -> (AiTarget, StoryAnswer) {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: "May Claude Code see these comments?".into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    (target, question)
}

fn is_for_replies(request: StoryRequest) -> (uuid::Uuid, PrId, Option<AiTarget>) {
    match request {
        StoryRequest::Ai(AiRequest::Replies { id, pr, agreed }) => (id, pr, agreed),
        other => panic!("a question for answers, not {other:?}"),
    }
}

#[test]
fn it_asks_about_the_pull_request_in_front_and_can_be_stopped() {
    let mut ui = review();

    let (_, request) = asked(&ui.command(":answers"));

    let (id, pr, agreed) = is_for_replies(request);
    assert_eq!((pr, agreed), (pr_id(NUMBER), None));
    shows(&ui, &["AI prepares answers", "Only you see them."]);
    let (_, request) = asked(&ui.command(":answers"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
}

#[test]
fn no_comment_goes_to_an_ai_before_a_yes() {
    let (target, question) = needs_yes();
    let mut ui = review();
    let (ask, _) = asked(&ui.command(":answers"));
    answer(&mut ui, ask, question.clone());
    shows(&ui, &["May Claude Code see these comments?"]);
    let (_, request) = asked(&ui.keys("y"));
    let (_, pr, agreed) = is_for_replies(request);
    assert_eq!((pr, agreed), (pr_id(NUMBER), Some(target)));

    let mut ui = review();
    let (ask, _) = asked(&ui.command(":answers"));
    answer(&mut ui, ask, question);
    assert_eq!(ui.keys("n"), []);
    shows(&ui, &["Nothing was sent."]);
}

#[test]
fn looking_at_comments_asks_no_ai() {
    let mut ui = detail(snapshot(), pr(NUMBER));
    ui.keys(REVIEW);
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = look_in_demo(&at).map(Box::new);
        let answer = answer.map_err(|error| error.to_string());
        ui.app.on_message(ToUi::Look { ask, at, answer });
        let sent = format!("{:?}", ui.app.on_tick(now()));
        assert!(!sent.contains("NewStory"), "{sent}");
    }
    ui.size = (120, 90);
    hides(&ui, &["Answers from", "AI draft", UNSEEN]);
}

#[test]
fn it_says_where_it_works() {
    let elsewhere = "Open the Review tab of your pull request first.";
    for keys in ["1", "4"] {
        let mut ui = tab(snapshot(), pr(NUMBER), keys);
        assert_eq!(ui.command(":answers"), []);
        assert_eq!(ui.bottom().trim(), elsewhere);
    }

    let mut ui = detail(snapshot(), pr(NUMBER));
    ui.keys(REVIEW);
    assert_eq!(ui.command(":answers"), []);
    assert_eq!(
        ui.bottom().trim(),
        "The comments aren't here yet. Try again in a moment."
    );

    let cases = [
        with(|s| pr_in(s, NUMBER).state = PrState::Merged(ago(5))),
        with(|s| pr_in(s, NUMBER).author = person("Lena")),
    ];
    let whys = [
        "This pull request isn't open any more.",
        "This isn't your pull request, so its comments don't wait for you.",
    ];
    for (s, why) in cases.into_iter().zip(whys) {
        let mut ui = tab(s, pr(NUMBER), REVIEW);
        assert_eq!(ui.command(":answers"), []);
        assert_eq!(ui.bottom().trim(), why);
    }

    let none = threads(Vec::clear);
    let mut ui = tab_with(snapshot(), pr(NUMBER), REVIEW, none);
    assert_eq!(ui.command(":answers"), []);
    assert_eq!(
        ui.bottom().trim(),
        "No comment of a colleague waits for you here."
    );
}

/// Nobody has to learn first that somebody else's comments don't wait for them.
#[test]
fn answers_are_only_read_for_the_users_own_pull_request() {
    let asks = |s: Snapshot| {
        let mut ui = detail(s, pr(NUMBER));
        ui.keys(REVIEW);
        let mut all = Vec::new();
        while let Some((ask, at)) = ui.looks_for(now()) {
            let answer = look_in_demo(&at).map(Box::new);
            let answer = answer.map_err(|error| error.to_string());
            all.push(at.clone());
            ui.app.on_message(ToUi::Look { ask, at, answer });
        }
        all
    };
    let (talk, replies) = (
        Subject::Talk(pr_id(NUMBER)),
        Subject::Replies(pr_id(NUMBER)),
    );
    assert_eq!(asks(snapshot()), [talk.clone(), replies]);
    let theirs = with(|s| pr_in(s, NUMBER).author = person("Lena"));
    assert_eq!(asks(theirs), [talk]);
}

#[test]
fn a_right_click_has_it_too() {
    let mut ui = review();
    ui.right_click(COMMENT);
    let (ask, request) = asked(&ui.click("Prepare answers with an AI (:answers)"));
    is_for_replies(request);

    ui.right_click(COMMENT);
    let (_, request) = asked(&ui.click("Stop preparing answers (:answers)"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Stop { .. })));
    answer(&mut ui, ask, StoryAnswer::Failed("Stopped.".into()));

    ui.keys("1");
    ui.right_click("Rename export columns");
    assert!(!ui.shows(":answers"), "{}", ui.text());
}

#[test]
fn new_answers_show_at_once() {
    let mut ui = review();
    let (ask, _) = asked(&ui.command(":answers"));
    assert_eq!(ui.looks_for(now()), None, "nothing is due yet");

    let done = "Claude Code has prepared answers in shop/billing-api#85.";
    answer(&mut ui, ask, StoryAnswer::Done(done.into()));

    let bottom = ui.bottom();
    assert!(bottom.contains(done), "{bottom}");
    assert!(bottom.contains("below the comments"), "{bottom}");
    ui.read_changed(knows(&known()));
    shows(&ui, &["Answers from Claude Code", DRAFT]);
}

/// Not the comments, which this names last.
#[test]
fn it_says_what_stands_below_the_comments() {
    let start = "Nothing has changed since Claude Code looked at shop/billing-api#85.";
    let mut ui = review();
    ui.size = (160, 60);
    let (ask, _) = asked(&ui.command(":answers"));
    answer(&mut ui, ask, StoryAnswer::Done(start.into()));
    let expected = format!("{start} Its answers stand below the comments.");
    assert!(ui.bottom().contains(&expected), "{}", ui.bottom());
}

#[test]
fn an_engine_that_stops_says_how_to_go_on() {
    let mut ui = review();
    asked(&ui.command(":answers"));
    ui.app.on_disconnect();
    says(&ui, "Type :answers to start again.");
}

#[test]
fn answers_that_cannot_be_read_are_not_taken_for_none() {
    let mut ui = detail(snapshot(), pr(NUMBER));
    ui.size = (120, 90);
    ui.keys(REVIEW);
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match at {
            Subject::Replies(_) => Err("The database is broken.".into()),
            _ => look_in_demo(&at)
                .map(Box::new)
                .map_err(|error| error.to_string()),
        };
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    shows(&ui, &["! Answers: The database is broken.", COMMENT]);
}

/// The AI has read words of strangers, and its own can look like a part of the page.
#[test]
fn no_row_of_an_answer_can_pass_for_a_part_of_the_page() {
    let mut ui = prepared(|known| {
        let text = "One.\nResolved  3\n\u{1b}[31mFixed in abc1234.\u{202e}";
        known.said.proposals[0].what = Proposed::Reply(text.into());
        known.by = "Claude\u{1b}[31m Code".into();
    });
    shows(&ui, &["│ One.", "│ Resolved 3", "│ [31mFixed in abc1234."]);
    assert!(!ui.text().contains('\u{202e}'));
    ui.click("One.");
    ui.keys("c");
    let Deed::Reply { body, .. } = deed(&ui.ctrl('s')) else {
        panic!("a reply");
    };
    assert_eq!(body, "One.\nResolved  3\n[31mFixed in abc1234.");
}

#[test]
fn a_folded_conversation_folds_its_answer_too() {
    let mut ui = prepared(|_| {});
    ui.click(DRAFT);
    ui.key(ENTER);
    hides(&ui, &[DRAFT]);
    assert!(cursor(&ui).contains("src/export.rs:52"), "{}", ui.text());
    ui.key(ENTER);
    shows(&ui, &[DRAFT]);
}

#[test]
fn answers_beside_the_comments() {
    let mut ui = prepared(|_| {});
    ui.size = (100, 45);
    insta::assert_snapshot!(ui.text());
}
