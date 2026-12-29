use super::*;
use crate::domain::copilot_review::{UNREAD_APPROVALS, UNREAD_PR, UNREAD_REVIEWS};
use crate::domain::fixtures::{self, at};
use crate::domain::{AiReview, Gap, Person, PrState, RemarkId, ThreadHead, ThreadId};

const CLEAN: &str = "c1ea";

fn sha(text: &str) -> Sha {
    Sha(text.into())
}

fn clean() -> CleanPoint {
    CleanPoint {
        commit: sha(CLEAN),
        at: at(100),
    }
}

fn person(name: &str) -> Person {
    Person {
        id: format!("of-{name}"),
        name: name.into(),
    }
}

/// The first comment of a thread about lines, by a person after it was clean.
fn note(id: &str) -> RemarkHead {
    RemarkHead {
        id: RemarkId(id.into()),
        author: person("lena"),
        from_ai: false,
        is_bot: false,
        kind: RemarkKind::Thread,
        at: at(200),
        sent: Some(at(200)),
        place: None,
        open: true,
        edited: None,
        edited_by: None,
        thread: Some(ThreadHead {
            id: ThreadId(id.into()),
            is_resolved: false,
            unread: 0,
        }),
    }
}

/// A review with a text that asks for changes.
fn refusal(id: &str) -> RemarkHead {
    RemarkHead {
        kind: RemarkKind::ChangesRequested,
        thread: None,
        ..note(id)
    }
}

fn review(verdict: Verdict) -> Review {
    Review {
        person: person("lena"),
        is_team: false,
        verdict,
        asked: Some(at(200)),
        commit: None,
        ai: None,
    }
}

fn commit(name: &str, parents: &[&str]) -> PrCommit {
    PrCommit {
        sha: sha(name),
        parents: parents.iter().map(|name| sha(name)).collect(),
        is_by_bot: false,
        is_empty: false,
    }
}

fn own(names: &[&str]) -> WorkCommits {
    WorkCommits {
        ours: names.iter().map(|name| sha(name)).collect(),
        unclear: HashSet::new(),
    }
}

fn known(commits: u32, conversations: u32, is_all: bool) -> Corrected {
    Corrected::Known {
        commits,
        conversations,
        sent_back: 0,
        is_all,
    }
}

fn shown(head: &str, remarks: Option<Vec<RemarkHead>>) -> (Pr, Evidence) {
    let pr = Pr {
        head: sha(head),
        remarks,
        reviewers: Vec::new(),
        ..fixtures::pr(1)
    };
    let evidence = Evidence {
        head: sha(head),
        checks: Vec::new(),
        runs: None,
        required: Vec::new(),
        ai_remarks: Vec::new(),
        conflict: None,
        changed_checks: Vec::new(),
        gaps: Vec::new(),
    };
    (pr, evidence)
}

fn with_remarks(remarks: impl IntoIterator<Item = RemarkHead>) -> Corrected {
    let (pr, evidence) = shown(CLEAN, Some(remarks.into_iter().collect()));
    clean().corrected((&pr, &evidence), None, None)
}

fn with_reviews(reviewers: Vec<Review>, remarks: Vec<RemarkHead>) -> Corrected {
    let (pr, evidence) = shown(CLEAN, Some(remarks));
    let pr = Pr { reviewers, ..pr };
    clean().corrected((&pr, &evidence), None, None)
}

fn with_commits(commits: Vec<PrCommit>, ours: &[&str]) -> Corrected {
    with_commits_of(commits, &own(ours))
}

/// The last one is the newest.
fn with_commits_of(commits: Vec<PrCommit>, ours: &WorkCommits) -> Corrected {
    let head = commits.last().expect("a commit").sha.clone();
    let (pr, evidence) = shown(&head.0, Some(Vec::new()));
    let commits = PrCommits {
        commits,
        is_all: true,
    };
    clean().corrected((&pr, &evidence), Some(&commits), Some(ours))
}

#[test]
fn nothing_after_it_was_clean_is_a_known_zero() {
    assert_eq!(with_remarks([]), known(0, 0, true));
}

#[test]
fn each_conversation_about_lines_counts_once() {
    let answer = RemarkHead {
        id: RemarkId("answer".into()),
        author: person("sam"),
        ..note("one")
    };

    let corrected = with_remarks([note("one"), answer, note("two")]);

    assert_eq!(corrected, known(0, 2, true));
}

#[test]
fn what_was_said_before_it_was_clean_does_not_count() {
    let before = RemarkHead {
        at: at(50),
        sent: Some(at(50)),
        ..note("before")
    };
    // An answer doesn't begin a conversation.
    let answer = RemarkHead {
        thread: before.thread.clone(),
        ..note("answer")
    };
    // It was written before, but nobody could see it.
    let sent_later = RemarkHead {
        at: at(50),
        ..note("later")
    };

    assert_eq!(with_remarks([before, answer]), known(0, 0, true));
    assert_eq!(with_remarks([sent_later]), known(0, 1, true));
}

/// Neither is a correction by the team, also if a person answers it.
#[test]
fn an_ai_or_a_bot_does_not_count() {
    for (from_ai, is_bot) in [(true, false), (false, true)] {
        let of_program = |head: RemarkHead| RemarkHead {
            from_ai,
            is_bot,
            ..head
        };
        let first = of_program(note("one"));
        let corrected = with_remarks([first, note("one"), of_program(refusal("two"))]);
        assert_eq!(corrected, known(0, 0, true), "{from_ai} {is_bot}");
    }
    let of_ai = Review {
        ai: Some(AiReview {
            effort: None,
            first_line: String::new(),
        }),
        ..review(Verdict::ChangesRequested)
    };
    assert_eq!(with_reviews(vec![of_ai], Vec::new()), known(0, 0, true));
}

/// Such as "Looks good", which nobody can tell from a wish.
#[test]
fn a_general_comment_does_not_count() {
    let general = RemarkHead {
        thread: None,
        ..note("general")
    };

    assert_eq!(with_remarks([general]), known(0, 0, true));
}

#[test]
fn a_review_that_asks_for_changes_counts_with_and_without_a_text() {
    let asks = || review(Verdict::ChangesRequested);
    assert_eq!(with_remarks([refusal("one")]), known(0, 1, true));
    assert_eq!(with_reviews(vec![asks()], Vec::new()), known(0, 1, true));
    // It is the same review.
    let both = with_reviews(vec![asks()], vec![refusal("one")]);
    assert_eq!(both, known(0, 1, true));
    let of_sam = Review {
        person: person("sam"),
        ..asks()
    };
    let two = with_reviews(vec![asks(), of_sam], vec![refusal("one")]);
    assert_eq!(two, known(0, 2, true));
    // The first review had a text, and the second one has none.
    let old = RemarkHead {
        at: at(50),
        sent: None,
        ..refusal("old")
    };
    assert_eq!(with_reviews(vec![asks()], vec![old]), known(0, 1, true));
    let before = Review {
        asked: Some(at(50)),
        ..asks()
    };
    assert_eq!(with_reviews(vec![before], Vec::new()), known(0, 0, true));
    let undated = Review {
        asked: None,
        ..asks()
    };
    assert_eq!(with_reviews(vec![undated], Vec::new()), known(0, 0, false));
    for verdict in [Verdict::Approved, Verdict::Commented, Verdict::Waiting] {
        let undated = Review {
            asked: None,
            ..review(verdict)
        };
        let reviews = vec![undated, review(verdict)];
        assert_eq!(with_reviews(reviews, Vec::new()), known(0, 0, true));
    }
}

/// GitHub doesn't say whether it was an approval or asked for changes.
#[test]
fn a_dismissed_review_leaves_it_open() {
    let dismissed = |asked: Option<Timestamp>| Review {
        asked,
        ..review(Verdict::Dismissed)
    };
    let later = dismissed(Some(at(200)));
    let with = |review: &Review| with_reviews(vec![review.clone()], Vec::new());
    assert_eq!(with(&later), known(0, 0, false));
    assert_eq!(with(&dismissed(None)), known(0, 0, false));
    assert_eq!(with(&dismissed(Some(at(50)))), known(0, 0, true));
    let of_ai = Review {
        ai: Some(AiReview {
            effort: None,
            first_line: String::new(),
        }),
        ..later.clone()
    };
    assert_eq!(with(&of_ai), known(0, 0, true));
    // Something else shows a correction.
    let both = with_reviews(vec![later], vec![note("one")]);
    assert_eq!(both, known(0, 1, false));
}

/// Nobody could correct it any more.
#[test]
fn what_people_say_after_the_merge_does_not_count() {
    let merged = |at_second: i64, reviewers: Vec<Review>, remarks: Vec<RemarkHead>| {
        let (pr, evidence) = shown(CLEAN, Some(remarks));
        let state = PrState::Merged(at(at_second));
        let pr = Pr {
            state,
            reviewers,
            ..pr
        };
        clean().corrected((&pr, &evidence), None, None)
    };
    // All of them are from second 200.
    for (at_second, count) in [(199, 0), (200, 1), (201, 1)] {
        let all = known(0, count, true);
        assert_eq!(merged(at_second, Vec::new(), vec![note("one")]), all);
        assert_eq!(merged(at_second, Vec::new(), vec![refusal("one")]), all);
        let asks = vec![review(Verdict::ChangesRequested)];
        assert_eq!(merged(at_second, asks, Vec::new()), all);
        let dismissed = vec![review(Verdict::Dismissed)];
        let is_none = count == 0;
        assert_eq!(
            merged(at_second, dismissed, Vec::new()),
            known(0, 0, is_none)
        );
    }
}

#[test]
fn comments_that_nobody_could_read_are_not_none() {
    let (pr, evidence) = shown(CLEAN, None);
    let unread = clean().corrected((&pr, &evidence), None, None);
    assert_eq!(unread, known(0, 0, false));

    let gap = |what: &str| Gap::SourceFailed(what.into());
    for (gap, is_all) in [
        (Gap::MoreThanWeRead("comments".into()), false),
        (gap("comments"), false),
        (gap(UNREAD_REVIEWS), false),
        (gap(UNREAD_APPROVALS), false),
        (gap(UNREAD_PR), false),
        (gap("changed files"), true),
        (Gap::NotReadYet, false),
        // All of it was read, and only a check can still be missing.
        (Gap::JustChanged, true),
        (Gap::ChecksNotReadable, true),
    ] {
        let (pr, evidence) = shown(CLEAN, Some(vec![note("one")]));
        let gaps = vec![gap];
        let evidence = Evidence { gaps, ..evidence };
        let corrected = clean().corrected((&pr, &evidence), None, None);
        assert_eq!(corrected, known(0, 1, is_all), "{:?}", evidence.gaps);
    }
}

#[test]
fn commits_of_people_after_the_clean_one_count() {
    let commits = vec![
        commit("a", &["main"]),
        commit(CLEAN, &["a"]),
        commit("ours", &[CLEAN]),
        commit("one", &["ours"]),
        commit("two", &["one"]),
    ];

    assert_eq!(with_commits(commits, &["a", "ours"]), known(2, 0, true));
}

/// GitHub sorts them, and after a merge an older one can be behind the clean one.
#[test]
fn only_what_the_clean_commit_lacks_came_after_it() {
    let commits = vec![
        commit("a", &["main"]),
        commit("new", &[CLEAN]),
        commit(CLEAN, &["a", "side"]),
        commit("side", &["a"]),
        commit("newest", &["new"]),
    ];

    assert_eq!(with_commits(commits, &[]), known(2, 0, true));
}

/// "Update branch" on GitHub corrects nothing.
#[test]
fn a_merge_or_a_commit_of_a_bot_does_not_count() {
    let bot = PrCommit {
        is_by_bot: true,
        ..commit("bot", &["merge"])
    };
    let commits = vec![
        commit(CLEAN, &["main"]),
        commit("merge", &[CLEAN, "newer main"]),
        bot,
    ];

    assert_eq!(with_commits(commits, &[]), known(0, 0, true));
}

/// It is made to start the checks again.
#[test]
fn a_commit_without_a_change_does_not_count() {
    let empty = PrCommit {
        is_empty: true,
        ..commit("empty", &[CLEAN])
    };

    let corrected = with_commits(vec![commit(CLEAN, &["main"]), empty], &[]);

    assert_eq!(corrected, known(0, 0, true));
}

#[test]
fn a_commit_that_can_be_of_the_agent_or_the_user_leaves_it_open() {
    let ours = WorkCommits {
        unclear: HashSet::from([sha("one"), sha("before")]),
        ..own(&["ours"])
    };
    let commits = |last: &str| {
        vec![
            commit("before", &["main"]),
            commit(CLEAN, &["before"]),
            commit(last, &[CLEAN]),
        ]
    };
    assert_eq!(with_commits_of(commits("one"), &ours), known(0, 0, false));
    // What was before the clean one doesn't matter.
    assert_eq!(with_commits_of(commits("ours"), &ours), known(0, 0, true));
    let mut both = commits("one");
    both.push(commit("theirs", &["one"]));
    assert_eq!(with_commits_of(both, &ours), known(1, 0, false));
}

#[test]
fn commits_that_nobody_could_read_or_compare_are_not_none() {
    let list = |is_all| PrCommits {
        commits: vec![commit(CLEAN, &["main"]), commit("theirs", &[CLEAN])],
        is_all,
    };
    let ours = own(&[]);
    let look = |head: &str, commits: Option<&PrCommits>, ours: Option<&WorkCommits>| {
        let (pr, evidence) = shown(head, Some(Vec::new()));
        clean().corrected((&pr, &evidence), commits, ours)
    };
    let whole = list(true);

    assert_eq!(look("theirs", None, Some(&ours)), known(0, 0, false));
    // They could all be ours.
    assert_eq!(look("theirs", Some(&whole), None), known(0, 0, false));
    let cut = list(false);
    assert_eq!(look("theirs", Some(&cut), Some(&ours)), known(1, 0, false));
    // The list is from another moment.
    let newer = look("newer", Some(&whole), Some(&ours));
    assert_eq!(newer, known(1, 0, false));
    // Somebody has rewritten the branch.
    let rewritten = with_commits(vec![commit("b", &["main"]), commit("d", &["b"])], &[]);
    assert_eq!(rewritten, known(0, 0, false));
}

#[test]
fn what_was_seen_once_still_counts() {
    let next = known(1, 3, true).and_now(known(2, 0, true));
    assert_eq!(next, known(2, 3, true));
    let fewer = known(2, 1, true).and_now(known(1, 1, true));
    assert_eq!(fewer, known(2, 1, true));
    // Whether it is all depends on the newest look.
    assert_eq!(
        known(1, 0, true).and_now(known(1, 0, false)),
        known(1, 0, false)
    );
    assert_eq!(
        known(1, 0, false).and_now(known(1, 0, true)),
        known(1, 0, true)
    );
    assert_eq!(
        known(1, 0, true).and_now(Corrected::Unknown),
        known(1, 0, false)
    );
    let first = Corrected::Unknown.and_now(known(0, 1, true));
    assert_eq!(first, known(0, 1, true));
    let nothing = Corrected::Unknown.and_now(Corrected::Unknown);
    assert_eq!(nothing, Corrected::Unknown);
}

#[test]
fn what_the_user_sent_back_still_counts() {
    let sent = |conversations, sent_back, is_all| Corrected::Known {
        commits: 0,
        conversations,
        sent_back,
        is_all,
    };
    assert_eq!(Corrected::Unknown.sent_back(), sent(0, 1, false));
    assert_eq!(sent(2, 1, true).sent_back(), sent(2, 2, true));
    assert_eq!(Corrected::NeverClean.sent_back(), Corrected::NeverClean);
    let next = sent(0, 1, false).and_now(known(0, 1, true));
    assert_eq!(next, sent(1, 1, true));
    assert_eq!(sent(0, 1, true).unwatched(), sent(0, 1, false));
}

#[test]
fn a_pull_request_that_nobody_watches_can_have_more() {
    assert_eq!(known(1, 2, true).unwatched(), known(1, 2, false));
    assert_eq!(Corrected::Unknown.unwatched(), Corrected::Unknown);
    assert_eq!(Corrected::NeverClean.unwatched(), Corrected::NeverClean);
}
