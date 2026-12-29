//! Issues whose text comes from people outside the repo. An agent does what it reads, so it
//! gets such a text only after a yes of the user, which holds for exactly this text.

use serde::{Deserialize, Serialize};

use super::{Event, Hold, Need, Wish, Work};
use crate::domain::{AuthorStanding, Fingerprint, IssueAuthor, StoryDetails};

const NOBODY_KNOWS: &str = "GitHub didn't say who wrote this issue.";

/// What the user has to agree to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strangers {
    /// Who wrote the issue and who changed it, as one or two sentences.
    pub who: String,
    /// The text that the yes is for.
    pub story: Fingerprint,
}

impl Strangers {
    /// `None` for a story of Jira, and for an issue that only people of its repo have written.
    /// `me` is the ID of the user on GitHub.
    pub fn of(story: &StoryDetails, me: Option<&str>) -> Option<Self> {
        let (repo, _) = story.key.issue()?;
        let author = story.author.as_ref();
        if author.is_some_and(|author| is_known(author, me)) {
            return None;
        }
        Some(Self {
            who: author.map_or_else(|| NOBODY_KNOWS.into(), |author| author.told(repo)),
            story: Fingerprint::of_details(story),
        })
    }

    /// The text that the user has just agreed to, if this is their answer to the question.
    pub fn agreed(before: &Work, event: &Event, after: &Work) -> Option<Fingerprint> {
        let Some(Hold::Needs(Need::Strangers(asked))) = &before.hold else {
            return None;
        };
        let is_yes = *event == Event::User(Wish::Go) && after.hold != before.hold;
        is_yes.then(|| asked.story.clone())
    }
}

/// Whoever changes the text can write anything into it, whoever wrote it first.
fn is_known(author: &IssueAuthor, me: Option<&str>) -> bool {
    let is_of_repo = matches!(
        author.standing,
        AuthorStanding::You | AuthorStanding::OfRepo
    );
    let changed_by = author.changed_by.as_ref();
    is_of_repo && changed_by.is_some_and(|others| others.iter().all(|one| Some(&*one.id) == me))
}
