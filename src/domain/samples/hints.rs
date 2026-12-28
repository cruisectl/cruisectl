//! What an AI told a reviewer, with every variant.

use super::{at, pr_id, sha};
use crate::domain::*;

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

pub fn known_hints() -> KnownHints {
    KnownHints {
        pr: pr_id(),
        head: sha(),
        by: "Claude Code".into(),
        at: at(5),
        hints: ReviewHints {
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
