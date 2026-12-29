//! What stops a pull request, apart from its checks.

use super::*;
use crate::domain::work::Phase;
use crate::domain::{
    Flaw, Person, RemarkHead, Review, SessionState, ThreadHead, ThreadId, Verdict,
};

fn with_reviews(reviewers: Vec<Review>) -> Pr {
    Pr {
        reviewers,
        ..fine()
    }
}

fn judged(person: Person, verdict: Verdict) -> Review {
    Review {
        verdict,
        ..review(person, 3)
    }
}

fn copilot() -> Person {
    Person {
        id: "bot".into(),
        name: "copilot".into(),
    }
}

/// The review of this AI is missing.
fn pending() -> Cleanliness {
    Cleanliness::Unknown(vec![Gap::AiReviewPending("copilot".into())])
}

fn turns(why: &WhyStuck) -> Vec<(String, StuckTurn)> {
    let reasons = why.reasons.iter();
    reasons.map(|x| (x.why.short(), x.turn.clone())).collect()
}

#[test]
fn all_reasons_are_there_and_mine_come_first() {
    let gaps = Vec::new();
    let flaws = vec![Flaw::Conflict];
    let pr = Pr {
        draft: true,
        clean: Cleanliness::NotClean { flaws, gaps },
        merge: blocked(vec![
            MergeBlock::NoRight,
            MergeBlock::Draft,
            MergeBlock::Conflict,
            MergeBlock::CheckFailed("test".into()),
            MergeBlock::CheckRunning("lint".into()),
            MergeBlock::ReviewMissing,
        ]),
        remarks: Some(vec![remark(lena(), 7)]),
        ..with_reviews(vec![review(jonas(), 3)])
    };
    let mut s = with_pr(pr);
    s.sessions = vec![session("PAY-1", SessionState::Stalled, 5)];
    let expected = [
        ("claude has stalled", StuckTurn::You),
        ("conflicts", StuckTurn::You),
        ("\"test\" failed", StuckTurn::You),
        ("a comment by Lena is open", StuckTurn::You),
        ("still a draft", StuckTurn::You),
        ("you may not merge here", StuckTurn::Somebody),
        (
            "the review by Jonas is missing",
            StuckTurn::Person("Jonas".into()),
        ),
        ("\"lint\" isn't finished", StuckTurn::Nobody),
    ];
    let expected = expected.map(|(text, turn)| (text.to_string(), turn));
    assert_eq!(turns(&why(&s)), expected);
    assert_eq!(why(&s), WhyStuck::of_pr(&pr_id(1), &s));
}

#[test]
fn a_missing_review_names_who_has_to_give_it() {
    let team = Review {
        is_team: true,
        ..review(jonas(), 4)
    };
    let theirs = Pr {
        author: lena(),
        ..with_reviews(vec![review(alex(), 2), team, review(jonas(), 3)])
    };
    let why = of_pr(theirs);
    let expected = [
        ("the review by Alex is missing", StuckTurn::You),
        (
            "the review by Jonas is missing",
            StuckTurn::Person("Jonas".into()),
        ),
        ("the review by Jonas (team) is missing", StuckTurn::Somebody),
    ];
    let expected = expected.map(|(text, turn)| (text.to_string(), turn));
    assert_eq!(turns(&why), expected);
    let since: Vec<_> = why.reasons.iter().map(|x| x.since).collect();
    assert_eq!(since, [2, 3, 4].map(|second| Some(at(second))));

    let unknown = Review {
        asked: None,
        ..review(lena(), 3)
    };
    assert_eq!(only(&of_pr(with_reviews(vec![unknown]))).since, None);
}

#[test]
fn a_review_that_nobody_was_asked_for_is_the_turn_of_the_author() {
    let missing = |reviewers| Pr {
        merge: blocked(vec![MergeBlock::ReviewMissing]),
        ..with_reviews(reviewers)
    };
    let why = of_pr(missing(Vec::new()));
    let expected = StuckBy::Merge(MergeBlock::ReviewMissing);
    assert_eq!(
        (&only(&why).why, &only(&why).turn),
        (&expected, &StuckTurn::You)
    );

    // An AI can't give the approval that is missing.
    let pr = Pr {
        clean: pending(),
        ..missing(vec![review(copilot(), 3)])
    };
    let expected = [
        ("an approval is missing", StuckTurn::You),
        ("the review by copilot is missing", StuckTurn::Nobody),
    ];
    let expected = expected.map(|(text, turn)| (text.to_string(), turn));
    assert_eq!(turns(&of_pr(pr)), expected);

    let owner = |reviewers| Pr {
        merge: blocked(vec![MergeBlock::CodeOwnerMissing]),
        ..with_reviews(reviewers)
    };
    assert_eq!(only(&of_pr(owner(Vec::new()))).turn, StuckTurn::You);
    let of_ai = Pr {
        clean: pending(),
        ..owner(vec![review(copilot(), 3)])
    };
    assert_eq!(of_pr(of_ai).reasons[0].turn, StuckTurn::You);
    let asked = of_pr(owner(vec![review(lena(), 3)]));
    assert_eq!(asked.reasons.len(), 2);
    assert!(asked.reasons.iter().all(|x| x.turn != StuckTurn::You));
}

#[test]
fn nobody_but_the_ai_itself_is_taken_for_one() {
    let team = Review {
        is_team: true,
        ..review(copilot(), 3)
    };
    let pr = Pr {
        clean: pending(),
        ..with_reviews(vec![review(lena(), 3), team])
    };
    let turns: Vec<_> = of_pr(pr).reasons.into_iter().map(|x| x.turn).collect();
    // The AI itself isn't among them, but its review is missing too.
    let lena = StuckTurn::Person("Lena".into());
    assert_eq!(turns, [lena, StuckTurn::Somebody, StuckTurn::Nobody]);
}

#[test]
fn whoever_wants_changes_is_named_once() {
    let wants = |reviewers| Pr {
        merge: blocked(vec![MergeBlock::ChangesRequested]),
        ..with_reviews(reviewers)
    };
    let why = of_pr(wants(vec![judged(lena(), Verdict::ChangesRequested)]));
    let reason = only(&why);
    assert_eq!(reason.why.short(), "Lena wants changes");
    assert_eq!((&reason.turn, reason.since), (&StuckTurn::You, Some(at(3))));
    assert_eq!(reason.opens, StuckPlace::Talk(None));
    // GitHub's list of reviews can be cut.
    assert_eq!(texts(&of_pr(wants(Vec::new()))), ["changes wanted"]);

    for verdict in [Verdict::Approved, Verdict::Commented, Verdict::Dismissed] {
        let pr = with_reviews(vec![judged(lena(), verdict)]);
        assert!(of_pr(pr).is_free(), "{verdict:?}");
    }
}

#[test]
fn open_comments_are_counted_for_each_person_since_the_oldest() {
    let settled = RemarkHead {
        open: false,
        ..remark(jonas(), 1)
    };
    let pr = Pr {
        remarks: Some(vec![
            remark(lena(), 9),
            remark(jonas(), 8),
            settled,
            remark(lena(), 7),
        ]),
        ..fine()
    };
    let why = of_pr(pr.clone());
    let expected = ["2 comments by Lena are open", "a comment by Jonas is open"];
    assert_eq!(texts(&why), expected);
    assert_eq!(why.reasons[0].since, Some(at(7)));
    let oldest = remark(lena(), 7).id;
    assert_eq!(why.reasons[0].opens, StuckPlace::Talk(Some(oldest)));

    // An agent doesn't answer people by itself.
    let mut s = with_pr(pr);
    s.sessions = vec![session("PAY-1", SessionState::Working, 5)];
    assert!(
        super::why(&s)
            .reasons
            .iter()
            .all(|x| x.turn == StuckTurn::You)
    );
    s.prs[0].author = jonas();
    let turn = &super::why(&s).reasons[0].turn;
    assert_eq!(*turn, StuckTurn::Person("Jonas".into()));
}

#[test]
fn comments_of_an_ai_are_counted_apart_and_after_the_others() {
    let of_ai = |second| RemarkHead {
        from_ai: true,
        ..remark(jonas(), second)
    };
    let flaw = |remark: &RemarkHead| Flaw::OpenAiRemark(remark.id.clone());
    let (one, two) = (of_ai(4), of_ai(5));
    let clean = Cleanliness::NotClean {
        flaws: vec![flaw(&one), flaw(&two)],
        gaps: Vec::new(),
    };
    let settled = of_ai(1);
    let first = one.id.clone();
    let pr = Pr {
        clean,
        draft: true,
        remarks: Some(vec![settled, one, two]),
        ..fine()
    };
    let why = of_pr(pr);
    assert_eq!(
        texts(&why),
        ["still a draft", "2 comments of an AI are open"]
    );
    assert_eq!(why.reasons[1].since, Some(at(4)));
    assert_eq!(why.reasons[1].opens, StuckPlace::Talk(Some(first)));
}

#[test]
fn threads_are_only_told_if_no_open_comment_stands_for_them() {
    let in_thread = |second, thread: &str, is_resolved| RemarkHead {
        thread: Some(ThreadHead {
            id: ThreadId(thread.into()),
            is_resolved,
            unread: 0,
        }),
        ..remark(lena(), second)
    };
    let with = |remarks, count| Pr {
        merge: blocked(vec![MergeBlock::OpenThreads(count)]),
        remarks,
        open_threads: Some(count),
        ..fine()
    };
    let both = Some(vec![in_thread(1, "a", false), in_thread(2, "b", false)]);
    assert_eq!(
        texts(&of_pr(with(both, 2))),
        ["2 comments by Lena are open"]
    );
    // Both are in one thread, and the other one has an answer but isn't resolved.
    let one = Some(vec![
        in_thread(1, "a", false),
        in_thread(2, "a", false),
        in_thread(3, "c", true),
    ]);
    let texts_of_one = texts(&of_pr(with(one, 2)));
    assert_eq!(
        texts_of_one,
        ["3 comments by Lena are open", "2 open threads"]
    );

    let unread = of_pr(with(None, 2));
    assert_eq!(only(&unread).why, StuckBy::UnreadThreads(2));
    assert_eq!(
        unread.unread,
        [StuckUnread::OfPr(pr_id(1), Gap::NotReadYet)]
    );
}

#[test]
fn only_my_own_pull_request_needs_my_right_to_merge() {
    let with = |author, gaps: Vec<Gap>| Pr {
        author,
        merge: MergeState::Blocked {
            by: vec![MergeBlock::NoRight],
            gaps,
        },
        ..fine()
    };
    let mine = of_pr(with(alex(), Vec::new()));
    assert_eq!(texts(&mine), ["you may not merge here"]);
    assert!(of_pr(with(lena(), Vec::new())).is_free());
    let unknown = |author| of_pr(with(author, vec![Gap::RightUnknown])).unread.len();
    assert_eq!((unknown(alex()), unknown(lena())), (1, 0));
}

#[test]
fn what_github_does_not_explain_opens_its_page() {
    let pr = Pr {
        merge: blocked(vec![MergeBlock::UnknownReason]),
        ..fine()
    };
    let url = pr.url.clone();
    assert_eq!(only(&of_pr(pr)).opens, StuckPlace::Web(url));
}

#[test]
fn a_place_in_the_merge_queue_passes_by_itself() {
    let pr = Pr {
        merge: blocked(vec![MergeBlock::InQueue]),
        ..fine()
    };
    assert_eq!(only(&of_pr(pr)).turn, StuckTurn::Nobody);
}

/// The list and GitHub's word on merging can be of different ages.
#[test]
fn a_draft_and_a_conflict_count_wherever_they_are_from() {
    let flaws = vec![Flaw::Conflict];
    let gaps = Vec::new();
    let pr = Pr {
        draft: true,
        clean: Cleanliness::NotClean { flaws, gaps },
        ..fine()
    };
    assert_eq!(texts(&of_pr(pr)), ["conflicts", "still a draft"]);
}

#[test]
fn a_gap_is_named_if_it_can_hide_a_reason() {
    let unread = |clean: Vec<Gap>, merge: Vec<Gap>| {
        let pr = Pr {
            clean: Cleanliness::Unknown(clean),
            merge: MergeState::Unknown(merge),
            ..fine()
        };
        of_pr(pr).unread
    };
    let of_pr = |gap| StuckUnread::OfPr(pr_id(1), gap);
    // Each once, and what makes the others doubtful first.
    let both = unread(
        vec![Gap::RequiredUnknown, Gap::MergeStatePending],
        vec![Gap::MergeStatePending, Gap::ChecksNotReadable],
    );
    let expected = [
        Gap::ChecksNotReadable,
        Gap::RequiredUnknown,
        Gap::MergeStatePending,
    ];
    assert_eq!(both, expected.map(of_pr));
    let early = unread(vec![Gap::JustChanged], Vec::new());
    assert_eq!(early, [of_pr(Gap::JustChanged)]);

    let who = || "copilot".to_string();
    for gap in [
        Gap::ChecksChanged("ci.yml".into()),
        Gap::NoCheckRan,
        Gap::AiReviewOutdated(who()),
        Gap::AiReviewUnclear {
            who: who(),
            says: String::new(),
        },
    ] {
        assert_eq!(unread(vec![gap.clone()], Vec::new()), [], "{gap:?}");
    }
}

fn in_thread(remark: RemarkHead) -> RemarkHead {
    let id = ThreadId("a".into());
    let is_resolved = false;
    RemarkHead {
        thread: Some(ThreadHead {
            id,
            is_resolved,
            unread: 0,
        }),
        ..remark
    }
}

#[test]
fn nobody_has_to_answer_what_the_author_wrote() {
    for author in [alex(), lena()] {
        let its_own = in_thread(remark(author.clone(), 5));
        let pr = Pr {
            author,
            remarks: Some(vec![its_own]),
            ..fine()
        };
        assert!(of_pr(pr.clone()).is_free());
        // GitHub still wants its thread to be resolved.
        let merge = blocked(vec![MergeBlock::OpenThreads(1)]);
        assert_eq!(texts(&of_pr(Pr { merge, ..pr })), ["1 open thread"]);
    }
}

#[test]
fn a_fix_that_nobody_can_confirm_is_named_and_hides_no_thread() {
    let of_ai = |second| RemarkHead {
        from_ai: true,
        ..in_thread(remark(jonas(), second))
    };
    let remarks = vec![of_ai(4), of_ai(5)];
    let gaps = remarks.iter().map(|x| Gap::FixUnconfirmed(x.id.clone()));
    let why = of_pr(Pr {
        clean: Cleanliness::Unknown(gaps.collect()),
        merge: blocked(vec![MergeBlock::OpenThreads(1)]),
        remarks: Some(remarks),
        ..fine()
    });
    assert_eq!(texts(&why), ["1 open thread"]);
    assert_eq!(why.unread.len(), 1, "the same words only once");
}

#[test]
fn a_weakened_check_is_a_reason_until_its_agent_asks_about_it() {
    use crate::domain::weakened::WeakId;
    let flaw = |id: &str| Flaw::Weakened(WeakId(id.into()));
    let with = |flaws| Pr {
        clean: Cleanliness::NotClean {
            flaws,
            gaps: Vec::new(),
        },
        ..fine()
    };
    let one = of_pr(with(vec![flaw("a")]));
    let reason = only(&one);
    assert_eq!(reason.why.short(), "a change may weaken the checks");
    assert_eq!(
        (&reason.turn, &reason.opens),
        (&StuckTurn::You, &StuckPlace::Pr)
    );

    let mut s = with_pr(with(vec![flaw("a"), flaw("b"), Flaw::Conflict]));
    let work = WorkView {
        pr: Some(pr_id(1)),
        ..work("PAY-1", Phase::WithTeam, 5)
    };
    let id = work.id;
    s.works = Some(vec![work]);
    let known = why(&s);
    assert_eq!(
        texts(&known),
        ["2 changes may weaken the checks", "conflicts"]
    );
    assert_eq!(known.reasons[0].opens, StuckPlace::Work(id));

    let holds = crate::domain::samples::holds();
    let mut asks = holds.into_iter();
    let asks = asks.find(|hold| StopKind::of(hold) == StopKind::WeakenedChecks);
    let work = &mut s.works.as_mut().expect("works")[0];
    (work.phase, work.hold) = (Phase::Checking, asks);
    let asked = ["claude asks about weakened checks", "conflicts"];
    assert_eq!(texts(&why(&s)), asked);
    s.works.as_mut().expect("works")[0].trouble = Some("The disk is full.".into());
    let in_trouble = [
        "claude can't go on: \"The disk is full\"",
        "2 changes may weaken the checks",
        "conflicts",
    ];
    assert_eq!(texts(&why(&s)), in_trouble);
    s.works.as_mut().expect("works")[0].trouble = None;
    // It asks about those of another pull request.
    s.works.as_mut().expect("works")[0].pr = Some(pr_id(2));
    assert_eq!(why(&s).reasons.len(), 3);
}

#[test]
fn an_ai_that_is_asked_again_is_named_although_its_last_review_is_there() {
    let missing = "the review by copilot is missing";
    let gap = || Gap::AiReviewPending("copilot".into());
    for reviewers in [Vec::new(), vec![judged(copilot(), Verdict::Commented)]] {
        let why = of_pr(Pr {
            clean: pending(),
            merge: MergeState::Unknown(vec![gap()]),
            ..with_reviews(reviewers)
        });
        assert_eq!(texts(&why), [missing]);
        assert_eq!(only(&why).turn, StuckTurn::Nobody);
    }
    let waiting = Pr {
        clean: pending(),
        ..with_reviews(vec![review(copilot(), 3)])
    };
    assert_eq!(only(&of_pr(waiting)).since, Some(at(3)));
}
