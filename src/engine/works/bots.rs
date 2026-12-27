//! Which comments of AIs can hold the words of a stranger.
//!
//! In a public repo, everybody can get a bot to answer, and then the bot says what they want.
//! An agent takes the comment of an AI for something to fix or reject. So the user decides
//! first, unless it is an AI that they trust and it has answered nobody but colleagues.

use jiff::Timestamp;

use super::deeds::{github_failed, no_job};
use super::outside::{Failure, NoJob};
use super::people::{Below, Heard, People, as_seen, newest};
use super::words::Words;
use crate::domain::work::{Answerer, Echo};
use crate::domain::{Person, RemarkHead, RemarkId, is_copilot, plain_login};
use crate::ports::{GitHub, PortError};

/// Who can read the repo, and so write below its pull requests.
#[derive(Clone, Default)]
pub(super) enum Readers {
    /// Nobody has asked, since no comment depends on it.
    #[default]
    NotAsked,
    Team,
    /// Also if GitHub doesn't tell.
    Everybody {
        /// The names of the AIs in the settings. The user trusts them.
        named: Vec<String>,
    },
}

/// Why nobody knows whose words count.
pub(super) enum NotKnown {
    GitHub(PortError),
    Settings(Failure),
}

impl From<PortError> for NotKnown {
    fn from(error: PortError) -> Self {
        Self::GitHub(error)
    }
}

impl NotKnown {
    pub fn into_failure(self) -> Failure {
        match self {
            Self::GitHub(error) => github_failed(&error),
            Self::Settings(failure) => failure,
        }
    }

    pub fn into_no_job(self) -> NoJob {
        match self {
            Self::GitHub(error) => no_job(&error),
            Self::Settings(failure) => failure.into(),
        }
    }
}

fn is_trusted(ai: &Person, named: &[String]) -> bool {
    let login = plain_login(&ai.name);
    is_copilot(&ai.name) || named.iter().any(|name| plain_login(name) == login)
}

impl<'a> Below<'a> {
    fn find(&self, comment: &RemarkId) -> Option<&'a RemarkHead> {
        self.heads.iter().find(|head| head.id == *comment)
    }

    /// What its author can have read in the thread when they wrote the text that it has now.
    /// A bot can also change an old comment once somebody has answered it.
    fn read_before(&self, comment: &RemarkHead) -> impl Iterator<Item = &'a RemarkHead> {
        let thread = comment.thread.as_ref().map(|thread| thread.id.clone());
        let (id, written) = (comment.id.clone(), newest(comment));
        self.heads.iter().filter(move |head| {
            let its = head.thread.as_ref().map(|thread| &thread.id);
            its.is_some() && its == thread.as_ref() && head.id != id && head.at <= written
        })
    }

    /// Whether it matters for one of these comments who can read the repo.
    fn depends_on_readers(&self, comments: &[RemarkId]) -> bool {
        let is_sure = |head: &RemarkHead| {
            if head.from_ai {
                is_trusted(&head.author, &[])
            } else {
                self.is_me(&head.author)
            }
        };
        let mut known = comments.iter().filter_map(|comment| self.find(comment));
        known.any(|comment| !is_sure(comment) || !self.read_before(comment).all(is_sure))
    }

    /// The people whose words the authors of these comments can have read.
    pub fn above(&self, comments: &[RemarkId]) -> impl Iterator<Item = &'a RemarkHead> {
        let known = comments.iter().filter_map(|comment| self.find(comment));
        let all = known.flat_map(|comment| self.read_before(comment));
        all.filter(|head| !head.from_ai)
    }

    pub fn echo(&self, comment: &RemarkId, people: &People) -> Echo {
        let Readers::Everybody { named } = &people.readers else {
            return Echo::default();
        };
        let Some(comment) = self.find(comment) else {
            return Echo::default();
        };
        let has_say = |head: &&RemarkHead| {
            if head.from_ai {
                is_trusted(&head.author, named)
            } else {
                matches!(people.who(&head.author), Answerer::User | Answerer::Writer)
            }
        };
        let name = |head: &RemarkHead| head.author.name.clone();
        let mut before = self.read_before(comment);
        Echo {
            bot: (!is_trusted(&comment.author, named)).then(|| name(comment)),
            stranger: before.find(|head| !has_say(head)).map(name),
        }
    }

    /// Whether the comment can hold the words of a stranger and the user hasn't read it with
    /// the text that it has now.
    pub fn is_unread_echo(
        &self,
        comment: &RemarkId,
        heard: Option<&Heard>,
        people: &People,
    ) -> bool {
        let Some(head) = self.find(comment) else {
            return false;
        };
        let has_decided = || heard.is_some_and(|heard| heard.comment == Some(as_seen(head)));
        self.echo(comment, people).is_possible()
            && !has_decided()
            && !self.has_answered(head, newest(head))
    }

    /// Whether the user has written something in the thread of this comment after that time.
    fn has_answered(&self, comment: &RemarkHead, after: Timestamp) -> bool {
        let thread = |head: &RemarkHead| head.thread.as_ref().map(|thread| thread.id.clone());
        let its = thread(comment);
        let mut mine = self.heads.iter().filter(|head| self.is_me(&head.author));
        its.is_some() && mine.any(|head| thread(head) == its && head.at > after)
    }
}

impl Words {
    /// Asks who can read the repo if it matters for these comments and isn't known yet.
    pub(super) async fn readers(
        &self,
        github: &dyn GitHub,
        repo: &str,
        below: &Below<'_>,
        comments: &[RemarkId],
        known: Readers,
    ) -> Result<Readers, NotKnown> {
        if !matches!(known, Readers::NotAsked) || !below.depends_on_readers(comments) {
            return Ok(known);
        }
        let is_public = match github.about_repo(repo).await {
            Ok(about) => about.is_public,
            Err(PortError::Refused(_)) => None,
            Err(error) => return Err(error.into()),
        };
        if is_public == Some(false) {
            return Ok(Readers::Team);
        }
        let named = self.sources.ai_reviewers().await;
        let named = named.map_err(NotKnown::Settings)?;
        Ok(Readers::Everybody { named })
    }
}
