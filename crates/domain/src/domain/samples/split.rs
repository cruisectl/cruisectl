//! How an AI would split a pull request.

use super::{at, pr_id, sha};
use crate::domain::{
    AboutPr, HintGap, KnownSplit, ProposedPart, ProposedSplit, SplitChange, SplitFile,
};

pub fn known_split() -> KnownSplit {
    let file = |path: &str, lines| SplitFile {
        path: path.into(),
        lines,
    };
    let part = |title: &str, files: &[usize], criteria: &[usize]| ProposedPart {
        title: title.into(),
        words: "Can go first, as nothing uses it yet.".into(),
        files: files.into(),
        criteria: criteria.into(),
    };
    AboutPr {
        pr: pr_id(),
        head: sha(),
        by: "Claude Code".into(),
        at: at(5),
        said: ProposedSplit {
            why: "The form can go before what it sends.".into(),
            parts: vec![
                part("Add the form", &[0, 1], &[0]),
                part("Send the card", &[1], &[]),
            ],
            files: vec![file("src/form.rs", 320), file("src/card.rs", 180)],
            generated: vec!["Cargo.lock".into()],
            criteria: vec!["Visa works".into(), "Cash works".into()],
            made_up: 1,
            gaps: vec![HintGap::Comments],
            by_ai: None,
        },
    }
}

/// The user has put both parts into another order.
pub fn changed_split() -> KnownSplit {
    let mut known = known_split();
    let mut parts = known.said.parts.clone();
    parts.reverse();
    known.said.by_ai = Some(known.said.parts);
    known.said.parts = parts;
    known
}

pub fn split_change() -> SplitChange {
    SplitChange {
        pr: pr_id(),
        head: sha(),
        seen: known_split().said.parts,
        parts: changed_split().said.parts,
    }
}
