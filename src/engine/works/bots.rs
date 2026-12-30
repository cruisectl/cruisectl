//! Which comments of AIs can hold the words of somebody else.
//!
//! In a public repo, everybody can get a bot to answer, and then the bot says what they want.
//! An agent takes the comment of an AI for something to fix or reject. So the user decides
//! first, unless it is an AI that they trust and it has answered nobody but colleagues.
//! That goes for the writer and for the reviewer: what one of them finds goes to the other.
//!
//! In every repo, people who may change it can also change the comment of an AI. An agent gets
//! what a person wants only if the user has picked it, so here too the user decides first.

use std::collections::HashMap;

use jiff::Timestamp;

use super::deeds::{github_failed, no_job};
use super::outside::{Failure, NoJob};
use super::people::{Below, Heard, People, as_seen, newest, shown};
use super::words::Words;
use crate::domain::work::{Answerer, Echo};
use crate::domain::{Person, RemarkHead, RemarkId, ThreadId, is_copilot, plain_login};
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

/// `named` are the AIs in the settings.
pub fn is_trusted(bot: &Person, named: &[String]) -> bool {
    let login = plain_login(&bot.name);
    is_copilot(&bot.name) || named.iter().any(|name| plain_login(name) == login)
}

/// GitHub leaves out the end that only the name of a bot has.
fn name_of(head: &RemarkHead) -> String {
    let name = &head.author.name;
    if head.is_bot && !name.ends_with("[bot]") {
        format!("{name}[bot]")
    } else {
        name.clone()
    }
}

fn thread_of(head: &RemarkHead) -> Option<&ThreadId> {
    head.thread.as_ref().map(|thread| &thread.id)
}

impl<'a> Below<'a> {
    fn find(&self, comment: &RemarkId) -> Option<&'a RemarkHead> {
        self.heads.iter().find(|head| head.id == *comment)
    }

    /// The comment and those in which its author says the same.
    fn all_like(&self, comment: &RemarkId) -> impl Iterator<Item = &'a RemarkHead> {
        let (heads, same) = (self.heads.iter(), self.same);
        heads.filter(move |head| same.are(comment, &head.id))
    }

    /// What its author can have read in the thread when they wrote the text that it has now.
    /// A bot can also change an old comment once somebody has answered it.
    fn read_before(&self, comment: &'a RemarkHead) -> impl Iterator<Item = &'a RemarkHead> {
        let (thread, written) = (thread_of(comment), newest(comment));
        self.heads.iter().filter(move |head| {
            let is_beside = thread.is_some() && thread_of(head) == thread;
            is_beside && head.id != comment.id && head.at <= written
        })
    }

    /// What can stand behind these words. An AI also says the same again in a new thread.
    fn sources(&self, comment: &RemarkId) -> impl Iterator<Item = &'a RemarkHead> {
        self.all_like(comment).flat_map(|one| self.read_before(one))
    }

    /// Whether its author can have read newer comments that nobody has read here. They are
    /// the newest ones of the thread, so each comment that was read is older.
    fn can_repeat_unread(&self, comment: &RemarkId) -> bool {
        let mut all = self.all_like(comment);
        all.any(|one| {
            let has_unread = one.thread.as_ref().is_some_and(|thread| thread.unread > 0);
            let is_older =
                |head: &RemarkHead| thread_of(head) == thread_of(one) && head.at > newest(one);
            has_unread && one.edited.is_some() && !self.heads.iter().any(is_older)
        })
    }

    /// Whether it matters for one of these comments who can read the repo.
    fn depends_on_readers(&self, comments: &[RemarkId]) -> bool {
        let is_sure =
            |head: &RemarkHead| self.is_mine(head) || head.is_bot && is_trusted(&head.author, &[]);
        let mut known = comments.iter().filter_map(|comment| self.find(comment));
        known.any(|comment| {
            let id = &comment.id;
            !is_sure(comment) || !self.sources(id).all(is_sure) || self.can_repeat_unread(id)
        })
    }

    /// The people whose words can be in these comments. An AI can have the account of a
    /// person too.
    pub fn people_in(&self, comments: &[RemarkId]) -> impl Iterator<Item = &'a RemarkHead> {
        let known = comments.iter().filter_map(|comment| self.find(comment));
        let sources = comments.iter().flat_map(|comment| self.sources(comment));
        known.chain(sources).filter(|head| !head.is_bot)
    }

    pub fn echo(&self, comment: &RemarkId, people: &People) -> Echo {
        let editor = self.find(comment).and_then(|head| self.editor_of(head));
        let editor = editor.map(|editor| editor.name.clone());
        let Readers::Everybody { named } = &people.readers else {
            return Echo {
                editor,
                ..Echo::default()
            };
        };
        // The name of a bot says nothing about a person who is called the same.
        let has_say = |head: &RemarkHead, who| {
            who == Answerer::User
                || head.is_bot && is_trusted(&head.author, named)
                || !head.is_bot && who == Answerer::Writer
        };
        // Who has changed the comment itself is named apart from this.
        let bot = self.find(comment);
        let bot = bot.filter(|head| !has_say(head, people.who(&head.author)));
        // An answer of the user can be one, but then the words are of whoever has changed it.
        let stranger_in = |head: &RemarkHead| match &head.edited_by {
            Some(editor) if people.who_wrote(head) != people.who(&head.author) => {
                editor.name.clone()
            }
            _ => name_of(head),
        };
        let mut sources = self.sources(comment);
        let stranger = sources.find(|head| !has_say(head, people.who_wrote(*head)));
        Echo {
            bot: bot.map(name_of),
            stranger: stranger.map(stranger_in),
            editor,
        }
    }

    /// Who else than its author and the user has written the text that it has now.
    fn editor_of(&self, comment: &'a RemarkHead) -> Option<&'a Person> {
        let editor = comment.edited_by.as_ref();
        editor.filter(|editor| !self.is_me(editor))
    }

    /// Whether the comment can hold the words of somebody else and the user hasn't read it with
    /// the text that it has now.
    fn is_unread_echo(&self, comment: &RemarkId, heard: Option<&Heard>, people: &People) -> bool {
        let Some(head) = self.find(comment) else {
            return false;
        };
        let is_public = matches!(people.readers, Readers::Everybody { .. });
        let has_decided = || heard.is_some_and(|heard| heard.comment == Some(as_seen(head)));
        (self.echo(comment, people).is_possible() || is_public && self.can_repeat_unread(comment))
            && !has_decided()
            && !shown(head).is_some_and(|shown| self.has_answered(head, shown))
    }

    /// Those of these comments that no agent may get before the user has read them.
    pub fn unread_echoes(
        &self,
        comments: &[RemarkId],
        heard: &HashMap<RemarkId, Heard>,
        people: &People,
    ) -> Vec<RemarkId> {
        let is_one = |id: &&RemarkId| self.is_unread_echo(id, heard.get(*id), people);
        comments.iter().filter(is_one).cloned().collect()
    }

    /// Whether the user has written something in the thread of this comment after that time.
    fn has_answered(&self, comment: &RemarkHead, after: Timestamp) -> bool {
        let its = thread_of(comment);
        let mut mine = self.heads.iter().filter(|head| self.is_mine(head));
        its.is_some() && mine.any(|head| thread_of(head) == its && head.at > after)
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

    /// See [`Below::unread_echoes`]. Asks GitHub for all that this needs.
    pub(super) async fn unread_echoes(
        &self,
        github: &dyn GitHub,
        repo: &str,
        below: &Below<'_>,
        comments: &[RemarkId],
        heard: &HashMap<RemarkId, Heard>,
    ) -> Result<Vec<RemarkId>, NotKnown> {
        let readers = self.readers(github, repo, below, comments, Readers::NotAsked);
        let mut people = People::default();
        people.readers = readers.await?;
        // Otherwise, nobody else's rights matter.
        if matches!(people.readers, Readers::Everybody { .. }) {
            people = self.people(github, repo, below, comments, people).await?;
        }
        Ok(below.unread_echoes(comments, heard, &people))
    }
}
