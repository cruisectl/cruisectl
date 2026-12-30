//! What reviewers have said in pull requests that are merged by now, and the guide of the repo.
//! An AI finds rules in it.

use jiff::Timestamp;

use super::{REPO, ago, copilot, jonas, lena, pr_id};
use crate::domain::review::Said;
use crate::domain::rule::{CommentHand, CommentHands, CommentSource, CommentSourceId, KeptComment};
use crate::domain::{FilePlace, Person, PrId, RemarkId};

const DAY: i64 = 24 * 60;
/// Each with its pull request, how many days ago it was, and the file.
const COMMENTS: [(u32, i64, &str, &str); 8] = [
    (
        71,
        20,
        "src/retry.rs",
        "Seconds or milliseconds? Please put the unit into the name.",
    ),
    (
        71,
        20,
        "src/api/invoice.rs",
        "This `unwrap` ends the whole service if a customer has no address.",
    ),
    (
        74,
        15,
        "src/webhooks/send.rs",
        "`timeout` of what? The name should have the unit.",
    ),
    (
        74,
        14,
        "src/webhooks/send.rs",
        "Please return the error instead of `unwrap`.",
    ),
    (
        79,
        9,
        "src/export.rs",
        "No `unwrap` here, the file can be missing.",
    ),
    (79, 9, "src/export.rs", "The new column needs a heading."),
    (
        82,
        4,
        "src/limits.rs",
        "I read this as minutes. Can the unit be in the name?",
    ),
    (
        82,
        3,
        "src/limits.rs",
        "Two of our three limits have a test. Please add the third.",
    ),
];
const GUIDE: &str = "# Billing API

- Run all tests with `cargo test` before you commit
- Write a test for each bug that you fix
- Never log the number of a card
- Before a commit, run `cargo test`
";

/// The comments of each pull request.
pub fn comments(now: Timestamp) -> Vec<(PrId, Vec<KeptComment>)> {
    let mut all: Vec<(PrId, Vec<KeptComment>)> = Vec::new();
    for (nth, (number, days, path, words)) in COMMENTS.into_iter().enumerate() {
        let pr = pr_id(number);
        let hand = |who: Person, is_bot| CommentHand { who, is_bot };
        let author = match nth % 3 {
            0 => hand(lena(), false),
            1 => hand(jonas(), false),
            _ => hand(copilot(), true),
        };
        let comment = Said::of(words).map(|words| KeptComment {
            from: CommentSource {
                pr: pr.clone(),
                id: CommentSourceId::Remark(RemarkId(format!("PRRC_{number}{nth}"))),
            },
            words,
            place: Some(FilePlace {
                path: path.into(),
                line: Some(12),
            }),
            at: ago(now, days * DAY),
            is_rejected: false,
            hands: CommentHands::Known {
                author,
                others: Vec::new(),
            },
        });
        match all.last_mut() {
            Some((last, comments)) if *last == pr => comments.extend(comment),
            _ => all.push((pr, comment.into_iter().collect())),
        }
    }
    all
}

/// The names of the files with what they say. `None` for a repo without any.
pub fn guide(repo: &str) -> Option<(String, String)> {
    (repo == REPO).then(|| ("AGENTS.md".into(), GUIDE.into()))
}
