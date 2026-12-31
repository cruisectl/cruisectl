//! Answers to the comments of colleagues: only for the author, only what still waits, and
//! only by a program that may see the code.

use serde_json::json;

use super::consent::consent;
use super::hints::{
    after_an_upgrade, delete_copy, done, elsewhere, failed, here, moves, on_disk, only_codex_for,
    repo, runs_at,
};
use super::*;
use crate::domain::replies::{Proposed, PutReplyAway, Replies, ReplyGap};
use crate::domain::{
    Content, KnownReplies, Link, Person, PrId, PrState, Remark, RemarkId, RemarkKind, Subject,
    Talk, Thread, ThreadId, ThreadKind, ThreadRights,
};
use crate::engine::core::tests::github::{of_demo, tell};
use crate::engine::state::State;
use crate::ports::PortError;
use crate::service::Service;

const RUN: Uuid = Uuid::from_u128(12);
const REPO: &str = "shop/billing-api";
/// Of the user.
const NUMBER: u32 = 88;
const STORY: &str = "PAY-142";
const COMMENT: &str = "Why three attempts?";
const DRAFT: &str = "The bank asks for three.";
const PREPARED: &str = "Claude Code has prepared answers in shop/billing-api#88.";
const KNOWN: &str = "Nothing has changed since Claude Code looked at shop/billing-api#88.";

fn pr() -> PrId {
    PrId {
        repo: REPO.into(),
        number: NUMBER,
    }
}

fn answer() -> Answer {
    let reply = json!({"thread": "1", "kind": "reply", "words": DRAFT});
    Answer::Checked(json!({"answers": [reply]}))
}

/// A comment of a colleague that waits for the user.
fn remark(id: &str, text: &str) -> Remark {
    Remark {
        id: RemarkId(id.into()),
        author: Person {
            id: "id-of-anna".into(),
            name: "anna".into(),
        },
        from_ai: false,
        is_bot: false,
        kind: RemarkKind::Thread,
        at: jiff::Timestamp::UNIX_EPOCH,
        sent: None,
        edited: None,
        edited_by: None,
        text: text.into(),
        named: None,
        is_cut: false,
        answer: None,
        by_agent: false,
        open: true,
    }
}

fn thread(remarks: Vec<Remark>) -> Thread {
    Thread {
        id: ThreadId("PRRT_7".into()),
        kind: ThreadKind::Lines,
        place: None,
        lines: Vec::new(),
        about: None,
        is_resolved: false,
        is_outdated: false,
        can: ThreadRights {
            reply: true,
            resolve: true,
            reopen: false,
        },
        remarks,
        unread: 0,
    }
}

fn talk(remarks: Vec<Remark>) -> Talk {
    Talk {
        threads: vec![thread(remarks)],
        has_pending_review: false,
        is_cut: false,
        is_refused: false,
        for_others: Vec::new(),
    }
}

async fn author_with_comment(settings: &str) -> Author {
    let a = author_with(settings).await;
    a.has_text("Adds three attempts.");
    a.w.t.fake.tell_talk(Ok(talk(vec![remark("1", COMMENT)])));
    a
}

/// The repo and the user have allowed Claude, and it has an answer.
async fn commented() -> Author {
    let a = author_with_comment(&repo("/nowhere", "\"claude\"")).await;
    a.agree_to("Replies");
    a.ai.say(Ok(answer()));
    a
}

fn replies_to(pr: PrId) -> AiRequest {
    AiRequest::Replies {
        id: RUN,
        pr,
        agreed: None,
    }
}

impl Author {
    async fn prepares(&self) -> StoryAnswer {
        self.ask(replies_to(pr())).await
    }

    async fn prepared(&self) -> Option<KnownReplies> {
        let content = self.w.t.engine.look_at(Subject::Replies(pr())).await;
        match *content.expect("answers") {
            Content::Replies(known) => known.map(|known| *known),
            other => panic!("answers, not {other:?}"),
        }
    }

    /// As the user sees it.
    async fn thread(&self) -> Thread {
        let content = self.w.t.engine.look_at(Subject::Talk(pr())).await;
        match *content.expect("a talk") {
            Content::Talk(mut talk) => talk.threads.remove(0),
            other => panic!("a talk, not {other:?}"),
        }
    }

    async fn on_disk(&self) -> usize {
        self.w.t.engine.saved().await;
        let store = open_store(&self.w.t.dir);
        store.said::<Replies>().expect("answers").items.len()
    }
}

#[tokio::test(start_paused = true)]
async fn the_author_gets_a_draft_for_the_comment_of_a_colleague() {
    let a = commented().await;
    assert_eq!(a.prepared().await, None);

    assert_eq!(a.prepares().await, done(PREPARED));

    let known = a.prepared().await.expect("answers");
    let now = a.w.t.now();
    let shown = now.prs.iter().find(|known| known.id == pr());
    let head = &shown.expect("the pull request").head;
    assert_eq!((&known.pr, &known.head), (&pr(), head));
    assert_eq!(known.by, "Claude Code");
    let [proposal] = &known.said.proposals[..] else {
        panic!("one proposal")
    };
    assert_eq!(proposal.what, Proposed::Reply(DRAFT.into()));
    assert!(proposal.fits(&a.thread().await));
    let [sent] = &a.sent()[..] else {
        panic!("one question")
    };
    assert_eq!(sent["title"], "Token refresh");
    assert_eq!(sent["text"], "Adds three attempts.");
    assert!(sent["threads"].to_string().contains(COMMENT), "{sent}");
}

/// Somebody can say more while the drafts wait.
#[tokio::test(start_paused = true)]
async fn a_draft_fits_until_somebody_writes_again() {
    let a = commented().await;
    a.prepares().await;
    let more = vec![remark("1", COMMENT), remark("2", "Ah, I see.")];
    a.w.t.fake.tell_talk(Ok(talk(more)));

    let known = a.prepared().await.expect("answers");

    assert!(!known.said.proposals[0].fits(&a.thread().await));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_the_yes() {
    let a = author_with_comment(&repo("/nowhere", "\"claude\"")).await;
    a.ai.say(Ok(answer()));

    let (question, agreed) = consent(a.prepares().await);

    let begins =
        format!("May Claude Code prepare answers to the comments in your pull requests of {REPO}?");
    assert!(question.starts_with(&begins), "{question}");
    for part in [
        "its comments",
        "with those around them",
        "the names of their files",
        "names can stay",
        "Only you see",
        "all repos",
    ] {
        assert!(question.contains(part), "{part} in {question}");
    }
    assert!(a.sent().is_empty());
    assert_eq!(a.prepared().await, None);
    let request = AiRequest::Replies {
        id: RUN,
        pr: pr(),
        agreed: Some(agreed),
    };
    assert_eq!(a.ask(request).await, done(PREPARED));
}

/// They get something else.
#[tokio::test(start_paused = true)]
async fn a_yes_for_something_else_is_none_for_comments() {
    let a = author_with_comment(&repo("/nowhere", "\"claude\"")).await;
    for purpose in ["Write", "Check", "Improve", "Hints"] {
        a.agree_to(purpose);
        consent(a.prepares().await);
    }
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_allows_no_agent_sends_no_comment() {
    let a = author_with_comment(&repo("/nowhere", "")).await;
    a.agree_to("Replies");
    let why = failed(a.prepares().await);
    let begins = format!("Your settings let no AI program see the code of {REPO}");
    assert!(why.starts_with(&begins), "{why}");
    assert!(a.sent().is_empty());
}

/// The user was told so when they handed over its story.
#[tokio::test(start_paused = true)]
async fn comments_go_to_no_ai_service_after_a_promise() {
    // It counts also as long as nobody knows what is on the board.
    for has_board in [true, false] {
        let a = commented().await;
        a.hands_over(STORY, |saved| {
            saved.work.repo = "shop/other".into();
            saved.work.branch = "x".into();
            saved.work.pr = None;
            saved.beside.only_here = true;
        });
        if !has_board {
            a.w.t.engine.change(State::empty_board);
        }
        let why = failed(a.prepares().await);
        let promised = "When you handed over PAY-142, cruisectl said that its code goes to no AI \
                        service";
        assert!(why.contains(promised), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// The AI gets the comments and the text beside them.
#[tokio::test(start_paused = true)]
async fn each_issue_in_the_comments_counts() {
    for (text, comment, handed) in [
        ("As in `shop/ops#4`", COMMENT, "shop/ops#4"),
        ("", "As in **shop/ops**#4?", "shop/ops#4"),
        ("", "As in #4?", "shop/billing-api#4"),
    ] {
        let a = commented().await;
        a.has_text(text);
        a.w.t.fake.tell_talk(Ok(talk(vec![remark("1", comment)])));
        a.hands_over(handed, |saved| {
            saved.work.pr = None;
            saved.beside.only_here = true;
        });

        let why = failed(a.prepares().await);

        let told = format!("When you handed over {handed}");
        assert!(why.contains(&told), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// The pull request names this issue of a repo that no entry in the settings names, and one
/// of them allows only models on this computer.
async fn author_beside_a_local_repo(issue: &StoryKey, link: Link) -> Author {
    let settings = repo("/nowhere", "\"claude\"")
        + "[[repos]]\npath = \"/app\"\nagents = [\"opencode: ollama/*\"]\n";
    let a = author_with_comment(&settings).await;
    a.agree_to("Replies");
    a.ai.say(Ok(answer()));
    let mut data = of_demo(&a.w.t).await;
    let mut prs = data.prs.iter_mut();
    let its = prs.find(|known| known.id == pr()).expect("it");
    (its.branch, its.title) = ("feat/refresh".into(), "Token refresh".into());
    its.also.clear();
    its.issues.named = vec![(issue.clone(), link)];
    tell(&a.w.t, data);
    a.w.t.engine.sync().await;
    a
}

/// Everybody can mention an issue of a repo that isn't theirs, but the one that the pull
/// request is about counts.
#[tokio::test(start_paused = true)]
async fn comments_follow_the_limit_of_the_issue_of_the_pull_request() {
    for (link, is_its_issue) in [(Link::Guess, false), (Link::Closes, true)] {
        let issue = StoryKey("shop/pay#1".into());
        let a = author_beside_a_local_repo(&issue, link).await;
        if is_its_issue {
            a.w.t.engine.change(|state| {
                let mut stories = state.board.stories.iter_mut();
                let story = stories.find(|story| story.key.0 == STORY);
                story.expect("it").key = issue;
            });
        }

        let answer = a.prepares().await;

        if is_its_issue {
            let why = failed(answer);
            assert!(why.contains("don't say which repo is shop/pay"), "{why}");
        } else {
            assert!(matches!(answer, StoryAnswer::Done(_)), "{answer:?}");
        }
        assert_eq!(a.sent().is_empty(), is_its_issue);
    }
}

/// Nobody can tell yet which one it is about.
#[tokio::test(start_paused = true)]
async fn before_the_board_is_read_the_limits_of_all_named_issues_count() {
    for link in [Link::Guess, Link::Closes] {
        let a = author_beside_a_local_repo(&StoryKey("shop/pay#1".into()), link).await;
        a.w.t.engine.change(State::empty_board);

        let why = failed(a.prepares().await);

        assert!(why.contains("don't say which repo is shop/pay"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// The question names no story, so it can't say something wrong about one.
#[tokio::test(start_paused = true)]
async fn answers_need_no_board() {
    let a = commented().await;
    a.w.t.engine.change(State::empty_board);
    assert_eq!(a.prepares().await, done(PREPARED));
}

/// `gh` can log in somebody else without a word to cruisectl.
#[tokio::test(start_paused = true)]
async fn drafts_are_not_shown_to_another_person_on_github() {
    let a = commented().await;
    a.ai.take(60);
    let task = a.start(replies_to(pr())).await;
    a.w.t.engine.change(|state| {
        let me = state.github.data.me.as_mut();
        me.expect("a person").id = "another".into();
    });
    let why = failed(task.await.expect("no panic"));
    assert!(why.starts_with("The login changed meanwhile"), "{why}");
    assert_eq!(a.prepared().await, None);
}

/// The AI would get the same again, but its drafts belong to the comments that are there now.
#[tokio::test(start_paused = true)]
async fn drafts_go_on_to_the_same_words_that_are_new_on_github() {
    let edited = |one: Remark| Remark {
        edited: Some(jiff::Timestamp::from_second(500).expect("a time")),
        ..one
    };
    let bot = |open| Remark {
        is_bot: true,
        open,
        ..remark("2", "Coverage fell.")
    };
    // Longer than what the AI gets of one comment.
    let long = |end: &str| remark("1", &format!("{}{end}", "word ".repeat(2_000)));
    let mut again = talk(vec![remark("9", COMMENT)]);
    again.threads[0].id = ThreadId("PRRT_9".into());
    let cases = [
        ("written again", talk(vec![remark("1", COMMENT)]), again),
        (
            "edited and taken back",
            talk(vec![remark("1", COMMENT)]),
            talk(vec![edited(remark("1", COMMENT))]),
        ),
        (
            "edited behind the cut",
            talk(vec![long("Shall it stay?")]),
            talk(vec![edited(long("Shall it go?"))]),
        ),
        (
            "a bot's remark was seen",
            talk(vec![remark("1", COMMENT), bot(true)]),
            talk(vec![remark("1", COMMENT), bot(false)]),
        ),
    ];
    for (what, before, now) in cases {
        let a = commented().await;
        a.w.t.fake.tell_talk(Ok(before));
        a.prepares().await;
        let first = a.prepared().await.expect("answers");
        a.w.t.fake.tell_talk(Ok(now));
        let thread = a.thread().await;
        assert!(!first.said.proposals[0].fits(&thread), "{what}");

        assert_eq!(a.prepares().await, done(KNOWN), "{what}");

        let known = a.prepared().await.expect("answers");
        assert!(known.said.proposals[0].fits(&thread), "{what}");
        assert_eq!(known.said.proposals[0].what, first.said.proposals[0].what);
        let of_thread = |gap: &ReplyGap| match gap {
            ReplyGap::Thread(id, _) => *id == thread.id,
            _ => true,
        };
        assert!(known.said.gaps.iter().all(of_thread), "{what}");
        assert_eq!(a.sent().len(), 1, "{what}");
        let a = a.restarted().await;
        a.has_text("Adds three attempts.");
        assert_eq!(a.prepared().await, Some(known), "{what}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_same_comments_are_paid_for_once() {
    let a = commented().await;
    a.prepares().await;
    let first = a.prepared().await;

    assert_eq!(a.prepares().await, done(KNOWN));
    let a = a.restarted().await;
    a.has_text("Adds three attempts.");
    assert_eq!(a.prepared().await, first);
    assert_eq!(a.prepares().await, done(KNOWN));
    assert_eq!(a.sent().len(), 1);

    let more = vec![remark("1", COMMENT), remark("2", "And why in code?")];
    a.w.t.fake.tell_talk(Ok(talk(more)));
    a.ai.say(Ok(answer()));
    assert_eq!(a.prepares().await, done(PREPARED));
    assert_eq!(a.sent().len(), 2);
}

/// The only draft, put away or brought back.
async fn put_away(a: &Author, is_away: bool) -> PutReplyAway {
    let known = a.prepared().await.expect("answers");
    let draft = &known.said.proposals[0];
    PutReplyAway {
        pr: pr(),
        thread: draft.thread().clone(),
        what: draft.what.clone(),
        is_away,
    }
}

async fn is_away(a: &Author) -> bool {
    a.prepared().await.expect("answers").said.proposals[0].is_away
}

fn turn(wish: PutReplyAway) -> AiRequest {
    AiRequest::PutReplyAway(Box::new(wish))
}

#[tokio::test(start_paused = true)]
async fn a_rejected_draft_stays_away() {
    let a = commented().await;
    a.prepares().await;
    let before = a.prepared().await;

    assert_eq!(a.ask(turn(put_away(&a, true).await)).await, done(""));

    assert!(is_away(&a).await);
    // The same question again costs nothing and doesn't bring it back.
    assert_eq!(a.prepares().await, done(KNOWN));
    assert!(is_away(&a).await);
    let a = a.restarted().await;
    a.has_text("Adds three attempts.");
    assert!(is_away(&a).await);

    assert_eq!(a.ask(turn(put_away(&a, false).await)).await, done(""));
    assert_eq!(a.prepared().await, before);
    assert_eq!(a.sent().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_draft_that_has_changed_meanwhile_is_not_put_away() {
    let a = commented().await;
    a.prepares().await;
    let wish = put_away(&a, true).await;
    let mut other_words = wish.clone();
    other_words.what = Proposed::Reply("Something else.".into());
    let mut other_thread = wish.clone();
    other_thread.thread = ThreadId("PRRT_8".into());
    let mut of_another = wish;
    of_another.pr.number = 1;

    for wish in [other_words, other_thread, of_another] {
        let why = failed(a.ask(turn(wish)).await);
        assert_eq!(
            why,
            "These answers have changed meanwhile. Look at them again."
        );
    }

    assert!(!is_away(&a).await);
}

#[tokio::test(start_paused = true)]
async fn a_talk_that_could_not_be_read_asks_nothing() {
    let a = commented().await;
    a.w.t.fake.tell_talk(Err(PortError::Offline));
    failed(a.prepares().await);
    assert!(a.sent().is_empty());
    assert_eq!(a.prepared().await, None);
}

#[tokio::test(start_paused = true)]
async fn a_cut_talk_is_said() {
    let a = commented().await;
    let cut = Talk {
        is_cut: true,
        ..talk(vec![remark("1", COMMENT)])
    };
    a.w.t.fake.tell_talk(Ok(cut));
    a.prepares().await;
    let known = a.prepared().await.expect("answers");
    assert!(known.said.gaps.contains(&ReplyGap::MoreComments));
}

#[tokio::test(start_paused = true)]
async fn before_answers_the_user_reads_whether_they_cost_usage() {
    let settings = "[ai]\nprograms = [\"opencode: ollama/qwen3:8b\"]\n".to_string()
        + &repo(
            "/nowhere",
            "\"opencode: ollama/qwen3:8b\", \"claude\", \"opencode\"",
        );
    for (place, is_paid) in [(here(), false), (elsewhere(), true)] {
        let a = author_with_comment(&settings).await;
        runs_at(&a, place);
        let (question, _) = consent(a.prepares().await);
        assert_eq!(question.contains("usage"), is_paid, "{question}");
    }
}

/// There, others wait for somebody else.
#[tokio::test(start_paused = true)]
async fn the_pull_request_of_a_colleague_gets_no_drafts() {
    let a = commented().await;
    let theirs = PrId { number: 91, ..pr() };
    let why = "shop/billing-api#91 isn't your pull request, so its comments don't wait for you.";
    assert_eq!(failed(a.ask(replies_to(theirs)).await), why);
    assert!(a.sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nobody_pays_if_no_comment_waits() {
    let a = commented().await;
    let settled = Remark {
        open: false,
        ..remark("1", COMMENT)
    };
    a.w.t.fake.tell_talk(Ok(talk(vec![settled])));
    let why = "No comment of a colleague waits for you in shop/billing-api#88, so nothing was \
               sent.";
    assert_eq!(failed(a.prepares().await), why);
    assert!(a.sent().is_empty());
}

/// What nobody could read may well be a comment that waits.
#[tokio::test(start_paused = true)]
async fn comments_that_could_not_be_read_are_not_taken_for_none() {
    let waits = |open, unread| {
        let mut talk = talk(vec![Remark {
            open,
            ..remark("1", COMMENT)
        }]);
        talk.threads[0].unread = unread;
        talk
    };
    let refused = Talk {
        threads: Vec::new(),
        is_cut: true,
        is_refused: true,
        ..waits(true, 0)
    };
    for talk in [waits(true, 3), waits(false, 3), refused] {
        let a = commented().await;
        a.w.t.fake.tell_talk(Ok(talk));
        let why = "cruisectl couldn't read all comments in shop/billing-api#88, so nothing was \
                   sent. Look at them on GitHub.";
        assert_eq!(failed(a.prepares().await), why);
        assert!(a.sent().is_empty());
    }
}

/// Nothing of Jira may get into a public answer.
#[tokio::test(start_paused = true)]
async fn nothing_of_the_story_is_sent() {
    let a = commented().await;
    *a.w.t.fake.reworded.lock().expect("lock") = |story| {
        story.title = "Confidential plan".into();
        story.criteria = vec!["Confidential plan".into()];
    };
    assert_eq!(a.prepares().await, done(PREPARED));
    let sent = a.sent()[0].to_string();
    let title = a.w.t.story(STORY).title;
    assert!(!sent.contains(&title) && !sent.contains("Confidential"));
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_is_none_leaves_the_older_drafts() {
    let a = commented().await;
    a.prepares().await;
    let first = a.prepared().await;
    a.has_text("Another text");
    a.ai.say(Ok(Answer::Checked(json!({"verdict": "approve"}))));
    let why = "The AI didn't answer as asked, so there are no drafts. Try again.";
    assert_eq!(failed(a.prepares().await), why);
    assert_eq!(a.prepared().await, first);
}

#[tokio::test(start_paused = true)]
async fn the_log_has_no_word_of_the_comments_or_the_drafts() {
    let a = commented().await;
    a.prepares().await;
    let log = a.w.t.now().log.clone();
    let what = "prepare answers in a pull request with Claude Code";
    assert_eq!((&*log[0].what, &*log[0].result), (what, "ok"));
    let text = format!("{log:?}");
    for word in ["attempts", "bank", "anna"] {
        assert!(!text.contains(word), "the log has {word}");
    }
}

#[tokio::test(start_paused = true)]
async fn drafts_go_with_either_logout() {
    for service in [Service::Jira, Service::Github] {
        let a = commented().await;
        a.prepares().await;
        assert_eq!(a.on_disk().await, 1);
        a.w.t.engine.logged_out(service);
        assert_eq!(a.prepared().await, None);
        assert_eq!(a.on_disk().await, 0);
    }
}

#[tokio::test(start_paused = true)]
async fn drafts_go_with_the_closed_pull_request() {
    let a = commented().await;
    a.prepares().await;
    assert_eq!(a.on_disk().await, 1);
    let mut data = of_demo(&a.w.t).await;
    let mut prs = data.prs.iter_mut();
    let closed = prs.find(|known| known.id == pr()).expect("it");
    closed.state = PrState::Merged(jiff::Timestamp::now());
    tell(&a.w.t, data);
    a.w.t.engine.sync().await;
    assert_eq!(a.prepared().await, None);
    assert_eq!(a.on_disk().await, 0);
}

#[tokio::test(start_paused = true)]
async fn another_person_on_github_gets_no_drafts_of_the_first() {
    let a = commented().await;
    a.prepares().await;
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);
    a.w.t.engine.sync().await;
    assert_eq!(a.prepared().await, None);
    assert_eq!(a.on_disk().await, 0);
}

#[tokio::test(start_paused = true)]
async fn an_upgrade_keeps_the_drafts() {
    let a = commented().await;
    a.prepares().await;
    let before = a.prepared().await;
    assert_eq!(a.on_disk().await, 1);

    let a = after_an_upgrade(a);
    a.w.t.engine.sync().await;

    assert!(before.is_some());
    assert_eq!(a.prepared().await, before);
}

/// Without a copy of the database, only the drafts themselves tell whose they are.
#[tokio::test(start_paused = true)]
async fn after_an_upgrade_drafts_of_another_person_go_from_the_disk() {
    let a = commented().await;
    a.prepares().await;
    a.on_disk().await;
    let mut data = of_demo(&a.w.t).await;
    data.me.as_mut().expect("a person").id = "another".into();
    tell(&a.w.t, data);

    let a = after_an_upgrade(a);
    delete_copy(&a);
    a.w.t.engine.sync().await;

    assert_eq!(a.prepared().await, None);
    a.w.t.engine.saved().await;
    assert_eq!(on_disk::<Replies>(&a), []);
}

#[tokio::test(start_paused = true)]
async fn a_saved_draft_is_not_written_again() {
    let a = commented().await;
    a.prepares().await;
    a.w.t.engine.saved().await;
    let mut store = open_store(&a.w.t.dir);
    let mut other = store.said::<Replies>().expect("answers").items.remove(0);
    store.forget_all_said::<Replies>().expect("forget");
    other.told.pr.number = 1;

    a.w.t.engine.change(|state| state.keep_said(other.clone()));

    a.w.t.engine.saved().await;
    assert_eq!(store.said::<Replies>().expect("answers").items, [other]);
}

/// The AI doesn't get the story, but the code belongs to it.
#[tokio::test(start_paused = true)]
async fn the_limits_of_a_story_that_moved_count_for_answers_too() {
    // The board has it, or no story of its old project any more, or wasn't read yet.
    let boards: [fn(&mut State); 3] = [
        |_| {},
        |state| state.board.stories.clear(),
        State::empty_board,
    ];
    for board in boards {
        let a = author_with_comment(&only_codex_for("OPS")).await;
        a.agree_to("Replies");
        a.w.t.engine.change(board);
        moves(&a, STORY, "OPS-9");

        let why = failed(a.prepares().await);

        assert!(why.contains("stories of OPS"), "{why}");
        assert!(a.sent().is_empty());
    }
}

/// Then nobody knows whose limits count.
#[tokio::test(start_paused = true)]
async fn no_answers_are_prepared_if_the_story_can_not_be_read() {
    let a = commented().await;
    a.w.t.fake.on_story(after(60));

    let why = failed(a.prepares().await);

    assert!(why.starts_with("PAY-142 can be the story of "), "{why}");
    assert!(why.contains("nothing was sent"), "{why}");
    assert!(a.sent().is_empty());
}
