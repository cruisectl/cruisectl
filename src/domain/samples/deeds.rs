//! Every deed on GitHub.

use uuid::Uuid;

use super::{alex, at, key, pr_id, review_draft, sha, status};
use crate::domain::proof::{ProofState, Why};
use crate::domain::work::{FindingId, LeftOut, Open, WeakId};
use crate::domain::{
    AboutWork, Answered, ChangeSize, Consent, Deed, DeedId, Doubt, Effort, Errand, Generated,
    HowBig, KeptText, Left, MergeMethod, Most, Owners, PartHash, Pr, RemarkId, RerunWhat,
    ReviewKind, ReviewTrip, Run, RunState, SeenRemark, Sha, Snapshot, StartNames, TextAround,
    ThreadId, ToReview, ToTeam, Unproven, fixtures,
};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(Deed, RerunWhat, Effort, Consent) = |deed, rerun, effort, consent| {
    match deed {
        Deed::Link { .. }
        | Deed::ForgetLink { .. }
        | Deed::Answer { .. }
        | Deed::ForgetAnswer { .. }
        | Deed::Comment { .. }
        | Deed::Reply { .. }
        | Deed::Resolve { .. }
        | Deed::Review { .. }
        | Deed::Open { .. }
        | Deed::SetDraft { .. }
        | Deed::AskReviewers { .. }
        | Deed::AskCopilot { .. }
        | Deed::Describe { .. }
        | Deed::Retitle { .. }
        | Deed::Merge { .. }
        | Deed::DeleteBranch { .. }
        | Deed::Rerun { .. }
        | Deed::Cancel { .. }
        | Deed::Start { .. }
        | Deed::Deploy { .. } => {}
    }
    match rerun {
        RerunWhat::All | RerunWhat::Failed | RerunWhat::Job(_) => {}
    }
    match effort {
        Effort::Lite | Effort::Balanced | Effort::Max => {}
    }
    match consent {
        Consent::None | Consent::Yes | Consent::Typed(_) => {}
    }
};

pub fn consents() -> [Consent; 3] {
    [
        Consent::None,
        Consent::Yes,
        Consent::Typed("production".into()),
    ]
}

/// A merge with what the user wants to happen after it.
pub fn errand() -> Errand {
    Errand {
        deed: Deed::Merge {
            pr: pr_id(),
            head: sha(),
            base: "main".into(),
            method: Some(MergeMethod::Squash),
            title: "Add card form".into(),
            body: String::new(),
        },
        then: Some(Deed::DeleteBranch {
            pr: pr_id(),
            branch: "feat/card".into(),
            head: sha(),
        }),
        text: Some(Uuid::nil().into()),
        start: None,
        story: None,
        team: None,
    }
}

/// A pull request that goes to the team, with its story.
pub fn team_errand() -> Errand {
    let ready = Deed::SetDraft {
        pr: pr_id(),
        head: sha(),
        draft: false,
    };
    let [story, ..] = to_review();
    Errand {
        story: Some(story),
        team: Some(to_team()),
        ..ready.into()
    }
}

/// Every field, and none is empty.
pub fn to_team() -> ToTeam {
    let left = |point, what: &str, reason: Option<&str>| Left {
        point,
        what: Some(what.into()),
        reason: reason.map(Into::into),
        is_needless: false,
    };
    let check = Open::Weakened(WeakId("w1".into()));
    let comment = Open::Remark(RemarkId("r1".into()));
    let finding = Open::Finding(FindingId("f1".into()));
    let export = Left {
        is_needless: true,
        ..left(
            Open::Finding(FindingId("f3".into())),
            "An export of all payments",
            None,
        )
    };
    let tidy = Open::Finding(FindingId("f2".into()));
    let (wrong, once) = ("The old test was wrong.", "It is used only once.");
    ToTeam {
        owners: Owners {
            names: vec!["@shop/pay".into(), "@lena".into()],
            unread: Some("2 changed files have names that can't be read.".into()),
        },
        size: HowBig::Known {
            size: ChangeSize {
                lines: 1_240,
                files: 31,
                is_cut: true,
                largest: vec![("src/pay.rs".into(), 700)],
                generated: Generated {
                    lines: 7_800,
                    files: 3,
                },
            },
            most: Most::Set(300),
        },
        work: Some(AboutWork {
            accepted: vec![left(check, "tests/pay.rs, line 12", Some(wrong))],
            left_out: vec![LeftOut {
                name: "a.rs".into(),
                lines: Some(2),
            }],
            rejected: vec![left(comment, "Use a constant here.", Some(once))],
            disputed: vec![left(tidy, "The names differ.", Some("They have to."))],
            findings: vec![left(finding, "The amount can be negative.", None), export],
            more_needless: 2,
            unproven: vec![Unproven {
                criterion: "Visa works".into(),
                state: ProofState::Missing(Why::NotSeen),
                open: None,
            }],
            unread: vec!["what became of the comments".into()],
            notes: vec!["Some of what the review has said can't be read any more.".into()],
        }),
    }
}

pub fn to_review() -> [ToReview; 4] {
    let trip = ReviewTrip {
        key: key(),
        account: None,
        from: status("In Progress"),
        to: status("In Review"),
        column: Some("Review".into()),
    };
    [
        ToReview::Goes(Box::new(trip)),
        ToReview::There {
            key: key(),
            status: "In Review".into(),
        },
        ToReview::Stays {
            key: key(),
            why: "Nobody can tell where it goes.".into(),
        },
        ToReview::OnlyOpenOrClosed(key()),
    ]
}

/// A start with what the user saw before it.
pub fn start_errand() -> Errand {
    let start = Deed::Start {
        repo: "shop/pay".into(),
        workflow: 3,
        branch: "main".into(),
        inputs: vec![("target".into(), "staging".into())],
    };
    Errand {
        start: Some(StartNames {
            workflow: "Deploy".into(),
            file: "deploy.yml".into(),
            unset: vec!["note".into()],
        }),
        ..start.into()
    }
}

pub fn doubt() -> Doubt {
    Doubt {
        id: DeedId("0a1b".into()),
        at: at(5),
        what: "GitHub: comment".into(),
        target: "shop/pay#12".into(),
        since: at(6),
        is_taken: false,
    }
}

pub fn kept_text() -> KeptText {
    KeptText {
        notes: Vec::new(),
        id: Uuid::nil(),
        me: Some(alex().id),
        deed: Deed::Comment {
            pr: pr_id(),
            body: "Thanks!".into(),
        },
        at: at(5),
    }
}

pub fn deeds() -> Vec<Deed> {
    [
        on_this_computer(),
        talk(),
        changes_of_the_pr(),
        runs(),
        added_later(),
    ]
    .concat()
}

fn on_this_computer() -> Vec<Deed> {
    vec![
        Deed::Link {
            pr: pr_id(),
            story: Some(key()),
        },
        Deed::ForgetLink { pr: pr_id() },
        Deed::Answer {
            pr: pr_id(),
            remark: RemarkId("IC_1".into()),
            answer: Answered::Seen,
            edited: None,
        },
    ]
}

/// At the end, because saved rows are numbered by their place here.
fn added_later() -> Vec<Deed> {
    let remark = || RemarkId("IC_1".into());
    vec![
        Deed::ForgetAnswer {
            pr: pr_id(),
            remark: remark(),
        },
        Deed::Answer {
            pr: pr_id(),
            remark: remark(),
            answer: Answered::Seen,
            edited: Some(at(2)),
        },
        Deed::Resolve {
            pr: pr_id(),
            thread: ThreadId("PRRT_1".into()),
            resolved: true,
            seen: vec![SeenRemark {
                id: remark(),
                edited: Some(at(2)),
            }],
        },
    ]
}

fn talk() -> Vec<Deed> {
    let thread = || ThreadId("PRRT_1".into());
    let kinds = [
        ReviewKind::Approve,
        ReviewKind::RequestChanges,
        ReviewKind::Comment,
    ];
    let reviews = kinds.map(|verdict| Deed::Review {
        pr: pr_id(),
        head: sha(),
        verdict,
        body: "Almost there.".into(),
        lines: review_draft().lines,
    });
    let others = [
        Deed::Comment {
            pr: pr_id(),
            body: "Thanks!".into(),
        },
        Deed::Reply {
            pr: pr_id(),
            thread: thread(),
            body: "Done.".into(),
        },
        Deed::Resolve {
            pr: pr_id(),
            thread: thread(),
            resolved: true,
            seen: Vec::new(),
        },
    ];
    others.into_iter().chain(reviews).collect()
}

fn changes_of_the_pr() -> Vec<Deed> {
    let copilot = [Effort::Lite, Effort::Balanced, Effort::Max];
    let copilot = copilot.map(|effort| Deed::AskCopilot {
        pr: pr_id(),
        head: sha(),
        effort,
    });
    let drafts = [true, false].map(|draft| Deed::SetDraft {
        pr: pr_id(),
        head: sha(),
        draft,
    });
    let others = [
        Deed::Open {
            repo: "shop/pay".into(),
            branch: "feat/card".into(),
            base: "main".into(),
            title: "Add card form".into(),
            body: "## Why".into(),
            draft: true,
        },
        Deed::AskReviewers {
            pr: pr_id(),
            head: sha(),
            people: vec!["lena".into()],
        },
        Deed::Describe {
            pr: pr_id(),
            part: "How to test it".into(),
            was: PartHash(Some("9f8e".into())),
            around: Some(TextAround {
                text: "## Tests".into(),
                was: PartHash(Some("7c6b".into())),
            }),
        },
        Deed::Retitle {
            pr: pr_id(),
            title: "feat: add card form".into(),
            was: "Add card form".into(),
        },
        Deed::Merge {
            pr: pr_id(),
            head: sha(),
            base: "main".into(),
            method: Some(MergeMethod::Squash),
            title: "Add card form (#12)".into(),
            body: "Closes PAY-1".into(),
        },
        Deed::DeleteBranch {
            pr: pr_id(),
            branch: "feat/card".into(),
            head: sha(),
        },
    ];
    others.into_iter().chain(copilot).chain(drafts).collect()
}

fn runs() -> Vec<Deed> {
    let repo = || "shop/pay".to_string();
    let reruns = [RerunWhat::All, RerunWhat::Failed, RerunWhat::Job(9)];
    let reruns = reruns.map(|what| Deed::Rerun {
        repo: repo(),
        run: 7,
        attempt: 2,
        what,
    });
    let deployments = [true, false].map(|approve| Deed::Deploy {
        repo: repo(),
        run: 7,
        attempt: 2,
        head: sha(),
        environments: vec![(5, "production".into())],
        approve,
        comment: "Go".into(),
    });
    let others = [
        Deed::Cancel {
            repo: repo(),
            run: 7,
            attempt: 2,
            force: false,
        },
        Deed::Start {
            repo: "shop/pay".into(),
            workflow: 3,
            branch: "main".into(),
            inputs: vec![("target".into(), "staging".into())],
        },
    ];
    others
        .into_iter()
        .chain(reruns)
        .chain(deployments)
        .collect()
}

/// The snapshot knows the pull request and the run of all the sample deeds.
pub fn snapshot_of_deeds(change: impl FnOnce(Pr) -> Pr) -> Snapshot {
    let deed_pr = super::pr();
    let deed_run = super::run();
    Snapshot {
        prs: vec![change(Pr {
            title: "Add card form".into(),
            head: Sha("a1b2c3d4e5".into()),
            base: "main".into(),
            id: deed_pr.id.clone(),
            ..fixtures::pr(1)
        })],
        runs: vec![Run {
            id: deed_run.id,
            repo: deed_run.repo,
            workflow: "deploy".into(),
            branch: "main".into(),
            ..fixtures::run(1, RunState::Failed)
        }],
        ..fixtures::snapshot()
    }
}
