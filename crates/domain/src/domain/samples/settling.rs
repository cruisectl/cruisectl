//! What a work can ask the user to settle, with every variant.

use super::contents::about_trial;
use super::works::lost_file;
use super::{refused_notes, sha};
use crate::domain::RemarkId;
use crate::domain::proof::CriterionId;
use crate::domain::review::{
    About, AiFinding, Decision, Described, FindingPlace, FindingState, LeftOut, PlaceFound, Reply,
    Said, Weight,
};
use crate::domain::weakened::{
    ChangedLine, ControlFile, ControlFileNamer, Controls, LinePart, WeakChange, WeakKind, Weakened,
};
use crate::domain::work::{
    Answerer, AskedChange, AskedLoss, AskedPoint, Dispute, Echo, FindingId, LossNow, LostChange,
    LostPlace, LostSeal, LostWhat, Open, PersonsAnswer, PersonsAnswers, PointTrial, SeenFinding,
    SeenReview, Unsettled, WeakId,
};

/// With each kind of change, and each thing that a reviewer can say about a point.
pub fn to_settle() -> Vec<Unsettled> {
    let _: fn(Unsettled, WeakChange) = |what, change| {
        match what {
            Unsettled::Weakened(_)
            | Unsettled::Disputed(_)
            | Unsettled::WrongWords(_)
            | Unsettled::Left(_)
            | Unsettled::Lost(_)
            | Unsettled::Notes(_) => {}
        }
        match change {
            WeakChange::Check(_) | WeakChange::Controls(_) => {}
        }
    };
    let id = |id: &str| WeakId(id.into());
    let part = |skipped| LinePart {
        skipped,
        text: "run: just test".into(),
    };
    let check = WeakChange::Check(Weakened {
        id: id("w1"),
        kind: WeakKind::TestGone,
        path: "tests/pay.rs".into(),
        line: Some(3),
        is_old_line: false,
        was: "fn it_pays()".into(),
        now: "fn pays()".into(),
        words: "The test \"it_pays\" is gone.".into(),
    });
    let file = |named_by| ControlFile {
        path: ".github/workflows/ci.yml".into(),
        old_path: Some(".github/workflows/test.yml".into()),
        named_by,
        words: vec!["This file is new.".into()],
        lines: vec![ChangedLine {
            is_new: true,
            number: 7,
            below: Some(vec![part(0)]),
            parts: vec![part(2)],
        }],
        hidden_old: 1,
        hidden_new: 2,
    };
    let namers = [
        None,
        Some(ControlFileNamer::File(".github/style.py".into())),
        Some(ControlFileNamer::TestCommand),
    ];
    let controls = WeakChange::Controls(Controls {
        id: id("w2"),
        files: namers.map(file).into(),
        more: 1,
    });
    let known = [check, controls].map(|change| AskedChange {
        id: change.id().clone(),
        change: Some(change),
    });
    let lost = AskedChange {
        id: id("w3"),
        change: None,
    };
    let weakened = Unsettled::Weakened(known.into_iter().chain([lost]).collect());
    let descriptions = [
        None,
        Some(Described::Fits),
        Some(Described::Differs),
        Some(Described::Unsure),
    ];
    let dispute = |description| Dispute {
        by: Some("opencode".into()),
        points: asked_points(),
        description,
        checked: vec!["The form".into()],
        left_out: LeftOut {
            high: 1,
            low: 2,
            needless: 1,
            checked: 3,
        },
    };
    let words = Unsettled::WrongWords(dispute(None));
    let disputes = descriptions.map(|description| Unsettled::Disputed(dispute(description)));
    let all = [weakened].into_iter().chain(disputes);
    let asked = [Unsettled::Notes(refused_notes()), Unsettled::Lost(losses())];
    let left = Unsettled::Left(dispute(None));
    all.chain([words]).chain(asked).chain([left]).collect()
}

pub fn lost_change(what: LostWhat) -> LostChange {
    LostChange {
        file: lost_file(),
        seal: LostSeal("s1".into()),
        what,
        places: vec![LostPlace {
            line: 4,
            was_in_conflict: true,
            missing: vec!["  tax(2);".into()],
            still_there: vec!["  tax(1);".into()],
        }],
        more: 2,
        elsewhere: vec![("src/tax.rs".into(), 9)],
        is_gone: what == LostWhat::Content,
    }
}

fn losses() -> Vec<AskedLoss> {
    let all = [
        LostWhat::Lines,
        LostWhat::Deletion,
        LostWhat::LineEnds,
        LostWhat::Kind,
        LostWhat::Content,
        LostWhat::TooLong,
        LostWhat::Besides,
    ];
    let lacks = all.map(|what| LossNow::Lacks(lost_change(what)));
    let unread = LossNow::Unread("the disk takes too long".into());
    let all = lacks
        .into_iter()
        .chain([LossNow::Nothing, LossNow::Agreed, unread]);
    all.map(|now| AskedLoss {
        file: lost_file(),
        now,
        reason: Some("It is meant so.".into()),
    })
    .collect()
}

/// With every state that a finding can have.
pub fn seen_review() -> SeenReview {
    let findings = asked_points().into_iter().filter_map(|asked| {
        Some(SeenFinding {
            finding: asked.finding?,
            criterion: asked.criterion,
        })
    });
    SeenReview {
        by: Some("codex".into()),
        commit: Some(sha().short()),
        is_old: true,
        findings: findings.collect(),
        description: Some(Described::Unsure),
        left_out: LeftOut {
            high: 1,
            low: 2,
            needless: 1,
            checked: 3,
        },
        has_lost_parts: true,
    }
}

fn asked_points() -> Vec<AskedPoint> {
    let said = |text: &str| Said::of(text).expect("words");
    let reason = || said("Nobody pays in yen");
    let rejected = |reply| FindingState::Rejected {
        reason: reason(),
        reply,
    };
    let states = [
        FindingState::Open,
        FindingState::Fixed(sha()),
        rejected(Reply::NotYet),
        rejected(Reply::No),
        rejected(Reply::Agrees),
        FindingState::Gone { fixed: Some(sha()) },
    ];
    let abouts = [
        About::Code,
        About::NotDone,
        About::NotDescribed,
        About::NotNeeded,
    ];
    let places = [
        PlaceFound::Yes,
        PlaceFound::NoFile,
        PlaceFound::NoLine,
        PlaceFound::Unread,
    ];
    let decisions = [
        None,
        Some(Decision::Wants),
        Some(Decision::Rejects(reason())),
    ];
    let points = (1..).zip(states).map(|(number, state): (usize, _)| {
        let id = FindingId(format!("f{number}"));
        AskedPoint {
            point: Open::Finding(id.clone()),
            finding: Some(AiFinding {
                id,
                about: abouts[number % 4],
                criterion: Some(CriterionId::of("Yen are fine")),
                place: Some(FindingPlace {
                    path: "src/pay.rs".into(),
                    line: Some(12),
                    found: places[number % 4],
                }),
                words: said("It forgets yen"),
                weight: [Weight::High, Weight::Low][number % 2],
                state,
                decision: decisions[number % 3].clone(),
                seen: sha(),
                more: Some(said("Yen are in the story")),
            }),
            criterion: Some("Yen are fine".into()),
            reason: Some("Nobody pays in yen".into()),
            trial: (number == 1).then(asked_trial),
            is_answer_lost: false,
            answers: PersonsAnswers::default(),
            echo: Echo::default(),
        }
    });
    let all = [
        Answerer::User,
        Answerer::Writer,
        Answerer::Reader,
        Answerer::Unknown,
    ];
    let answers = all.into_iter().map(|who| PersonsAnswer {
        name: "lena".into(),
        is_yours: who == Answerer::User,
        editor: (who == Answerer::Unknown).then(|| "sam".into()),
        who,
        text: "Leave it".into(),
    });
    let lost = AskedPoint {
        point: Open::Remark(RemarkId("IC_1".into())),
        finding: None,
        criterion: None,
        reason: None,
        trial: None,
        is_answer_lost: true,
        answers: PersonsAnswers {
            shown: answers.collect(),
            more: 2,
            more_with_say: 1,
            unread: 3,
        },
        echo: Echo {
            bot: Some("helper[bot]".into()),
            stranger: Some("mallory".into()),
            editor: Some("lena".into()),
        },
    };
    points.chain([lost]).collect()
}

fn asked_trial() -> PointTrial {
    PointTrial {
        by: Some("opencode".into()),
        steps: vec!["Open /pay".into()],
        output: Some("0 yen".into()),
        has_picture: true,
        checked: vec!["Paid in yen".into()],
        about: Some(about_trial()),
    }
}
