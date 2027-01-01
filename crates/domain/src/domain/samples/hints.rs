//! What an AI told a reviewer, with every variant.

use uuid::Uuid;

use super::{at, pr_id, sha};
use crate::domain::{
    CriterionHint, HintGap, HintLine, HintPlace, IsThere, KnownHints, LeftOut, LineRemark, Near,
    NoLines, ReviewHints, RiskyPlace, Side, StoryKey,
};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(IsThere, HintPlace, HintGap, NoLines) = |is_there, place, gap, no_lines| {
    match is_there {
        IsThere::Yes | IsThere::No | IsThere::Unsure => {}
    }
    match place {
        HintPlace::Texts | HintPlace::File(_) | HintPlace::Line(..) | HintPlace::UnknownLine(_) => {
        }
    }
    match gap {
        HintGap::File { .. }
        | HintGap::PartOfFile { .. }
        | HintGap::MoreFiles
        | HintGap::TitleOfPr
        | HintGap::TextOfPr
        | HintGap::Story(_)
        | HintGap::Comments
        | HintGap::Attachments
        | HintGap::PerhapsStories(_) => {}
    }
    match no_lines {
        NoLines::Private
        | NoLines::TooLarge
        | NoLines::Binary
        | NoLines::Unread
        | NoLines::NoRoom => {}
    }
};

/// With the line of a place, and one that was put away. The first versions saved neither.
pub fn hints_with_lines() -> KnownHints {
    let mut known = known_hints();
    let places = &mut known.said.places;
    places.truncate(2);
    places[0].line = Some(Box::new(remark()));
    places[1].is_away = true;
    known
}

pub fn known_hints() -> KnownHints {
    KnownHints {
        pr: pr_id(),
        head: sha(),
        by: "Claude Code".into(),
        at: at(5),
        said: ReviewHints {
            summary: "Shops can take cards.".into(),
            criteria: criteria(),
            places: places(),
            made_up: 1,
            gaps: gaps(),
        },
    }
}

fn path() -> String {
    "src/card.rs".into()
}

fn criteria() -> Vec<CriterionHint> {
    let with = |is_there, path| CriterionHint {
        criterion: "Visa works".into(),
        is_there,
        path,
        words: Some("The form takes it.".into()),
    };
    let silent = CriterionHint {
        words: None,
        ..with(IsThere::Unsure, None)
    };
    vec![
        with(IsThere::Yes, Some(path())),
        with(IsThere::No, None),
        silent,
    ]
}

fn remark() -> LineRemark {
    LineRemark {
        id: Uuid::nil(),
        path: path(),
        side: Side::New,
        line: 7,
        from: None,
        code: "pay(card);".into(),
        near: Some(Near {
            before: Some("fn pay() {".into()),
            after: None,
            is_alone: true,
        }),
        file: None,
        written_at: None,
        body: String::new(),
    }
}

fn places() -> Vec<RiskyPlace> {
    let line = |side| HintPlace::Line(path(), HintLine { side, number: 7 });
    let all = [
        line(Side::New),
        line(Side::Old),
        HintPlace::File(path()),
        HintPlace::UnknownLine(path()),
        HintPlace::Texts,
    ];
    let place = |at| RiskyPlace {
        line: None,
        is_away: false,
        at,
        words: "A second click pays twice.".into(),
    };
    all.map(place).into()
}

fn gaps() -> Vec<HintGap> {
    let file = |why| HintGap::File { path: path(), why };
    vec![
        file(NoLines::Private),
        file(NoLines::TooLarge),
        file(NoLines::Binary),
        file(NoLines::Unread),
        file(NoLines::NoRoom),
        HintGap::PartOfFile { path: path() },
        HintGap::MoreFiles,
        HintGap::TitleOfPr,
        HintGap::TextOfPr,
        HintGap::Story(LeftOut::Description),
        HintGap::Comments,
        HintGap::Attachments,
        HintGap::PerhapsStories(vec![StoryKey("OPS-12".into())]),
    ]
}
