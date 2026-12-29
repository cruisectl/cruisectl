//! Writes comments on an issue, and changes those of the user.
//!
//! GitHub keeps no mark of ours with a comment. After a lost answer, only its text and
//! its time can tell whether it is there.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::one::{LIMIT, NO_KEY, NO_TIME, blocks, no_comments, parts};
use super::reason;
use crate::clean::{clean, clean_draft};
use crate::domain::{Person, PostForm, PostKind, RichComment, StoryKey};
use crate::github::answer::{GitHubAnswer, Missing};
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::prs::{About, Account, Answer, denied, person};
use crate::github::reader::{Hands, Reader};
use crate::ports::{
    CHANGE_LIMIT, CommentEdit, LostPost, NewComment, NewPost, NotPosted, OpenPost, OpenedComment,
    Posted,
};

/// Nobody finds a name in a longer list, and each hundred costs a request.
const MOST_PEOPLE: usize = 500;
/// For so long, what was read right before a change counts as true.
pub(super) const FRESH: Duration = Duration::from_secs(3);
/// For what is read before a change. The engine waits for 20 seconds, and after that nobody
/// would know that nothing was sent.
pub(super) const READ: Duration = Duration::from_secs(8);
/// An answer that waited longer than this since the start isn't sent any more.
pub(super) const SEND: Duration = Duration::from_secs(14);
const _: () = assert!(READ.as_secs() + FRESH.as_secs() <= SEND.as_secs());
/// With the second that GitHub wants between two changes.
const _: () = assert!(SEND.as_secs() + 1 < CHANGE_LIMIT.as_secs());
const _: () = assert!(LIMIT.as_secs() < CHANGE_LIMIT.as_secs());
/// GitHub names whole seconds only, and its time and ours are compared over the network.
const SLACK: SignedDuration = SignedDuration::from_secs(5);
const LINK: &str = "In answer to [this comment](";

const TELLS: &str = "GitHub sends a message to everybody whose @name is in the text, also if you \
                     didn't pick them.";
const NO_THREADS: &str = "GitHub has no answers below a comment. Yours starts with a link to this \
                          one.";
const FIRST_PEOPLE: &str = "There are more people than this list has. Type @ and the name of \
                            others.";
const NOT_YOURS: &str = "You can only edit your own comments.";
const GONE: &str = "This comment was deleted on GitHub.";
const ELSEWHERE: &str = "This comment isn't on this issue any more. Look at it again.";
const LOSES: &str = "This comment has tabs or hidden characters that would get lost here. Edit it \
                     in your browser instead.";
const NO_ID: &str = "GitHub can't have a comment with this number, so nothing was asked.";
const NOT_ALL: &str = "GitHub didn't give all comments since then.";
const NO_CLOCK: &str = "GitHub didn't say what time it is, so its comments can't be compared.";
const SET_BACK: &str = "The clock of this computer was set back since then, so the comments of GitHub \
                        can't be compared.";

const PLACE: &str = "query WriteHere(
  $owner: String!, $name: String!, $number: Int!, $after: String
) {
  repository(owner: $owner, name: $name) {
    viewerPermission
    isArchived
    issue(number: $number) { locked }
    mentionableUsers(first: 100, after: $after) {
      pageInfo { hasNextPage endCursor }
      nodes { __typename login databaseId }
    }
  }
}";

const LAST_COMMENTS: &str = "query LastWords($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      comments(last: 100) {
        totalCount
        nodes { createdAt body viewerDidAuthor }
      }
    }
  }
}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    #[serde(flatten)]
    about: About,
    is_archived: bool,
    issue: Option<Lock>,
    mentionable_users: Option<People>,
}

#[derive(Deserialize)]
struct Lock {
    locked: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct People {
    page_info: Next,
    nodes: Vec<Option<Account>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Next {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Asked {
    issue: Option<Thread>,
}

#[derive(Deserialize)]
struct Thread {
    comments: Option<Last>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Last {
    total_count: usize,
    nodes: Vec<Option<Said>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    created_at: Timestamp,
    body: String,
    viewer_did_author: bool,
}

/// A comment as GitHub gives it by its number.
#[derive(Clone, Deserialize)]
struct Comment {
    body: Option<String>,
    html_url: String,
    issue_url: String,
    created_at: Timestamp,
    user: Option<User>,
}

#[derive(Clone, Deserialize)]
struct User {
    id: u64,
    login: String,
}

impl Comment {
    fn body(&self) -> &str {
        self.body.as_deref().unwrap_or_default()
    }

    fn must_be_own(&self, me: &Person) -> Result<(), Failed> {
        let is_own = |user: &User| user.id.to_string() == me.id;
        if self.user.as_ref().is_some_and(is_own) {
            return Ok(());
        }
        Err(Failed::Refused(NOT_YOURS.into()))
    }

    fn shown(&self, id: &str) -> RichComment {
        let author = self.user.as_ref().map(|user| Person {
            id: user.id.to_string(),
            name: clean(&user.login),
        });
        RichComment {
            id: id.into(),
            author: author.unwrap_or_else(|| person(None)),
            at: self.created_at,
            text: blocks(self.body()),
            audience: None,
        }
    }

    fn opened(&self) -> Result<OpenedComment, Failed> {
        let text = clean_draft(self.body());
        if text != self.body().replace("\r\n", "\n") {
            return Err(Failed::Refused(LOSES.into()));
        }
        Ok(OpenedComment {
            text: text.trim_end().into(),
            body: Value::from(self.body()),
        })
    }
}

pub(super) async fn open(on: &Reader, key: &StoryKey, kind: &PostKind) -> Result<OpenPost, Failed> {
    if *kind == PostKind::Time {
        return Err(Failed::Refused(NO_TIME.into()));
    }
    let on = on.until(Instant::now() + LIMIT);
    // Before the people: a long list of them may take all the time that is left.
    let other = match kind {
        PostKind::Reply(id) | PostKind::Edit(id) => one(&on, key, id).await?.map(|it| (id, it)),
        PostKind::Comment | PostKind::Time => None,
    };
    let (people, mut notes) = people(&on, key).await?;
    let mut open = OpenPost::default();
    match (kind, &other) {
        (PostKind::Edit(_), Some((_, comment))) => {
            comment.must_be_own(on.me())?;
            open.opened = Some(comment.opened()?);
        }
        (PostKind::Edit(_), None) => return Err(Failed::Refused(GONE.into())),
        (PostKind::Reply(_), Some((id, comment))) => {
            open.form.answered = Some(comment.shown(id));
            notes.insert(0, NO_THREADS.into());
        }
        (PostKind::Reply(_), None) => open.is_gone = true,
        (PostKind::Comment | PostKind::Time, _) => {}
    }
    open.form = PostForm {
        // Everybody who sees an issue sees its comments.
        audience: None,
        knows_readers: true,
        people,
        notes,
        ..open.form
    };
    Ok(open)
}

/// Whom GitHub tells about their name in a comment, and what to say about that. The error
/// says why nobody can comment, or not this user.
async fn people(on: &Reader, key: &StoryKey) -> Result<(Vec<Person>, Vec<String>), Failed> {
    let (owner, name, number) = place(key)?;
    let (mut people, mut notes) = (Vec::new(), vec![TELLS.into()]);
    let mut after: Option<String> = None;
    loop {
        let variables = json!({"owner": owner, "name": name, "number": number, "after": after});
        let asked = on.ask::<Answer<Place>>(PLACE, variables).await;
        let (place, missing) = match asked {
            Ok(found) => found.split(),
            Err(why) if after.is_some() => {
                notes.push(lacks_people(&why.to_string()));
                break;
            }
            Err(why) => return Err(why),
        };
        let place = place.repository;
        if after.is_none() {
            let Some(issue) = &place.issue else {
                return Err(no_issue(missing.as_ref()));
            };
            let right = place.about.right();
            if let Some(why) = no_comments(right, place.is_archived, issue.locked) {
                return Err(Failed::Refused(why.into()));
            }
        }
        let why = reason(missing.as_ref(), "repository.mentionableUsers");
        let Some(page) = place.mentionable_users else {
            notes.push(lacks_people(&why.unwrap_or_default()));
            break;
        };
        if why.is_some() || page.nodes.iter().any(Option::is_none) {
            notes.push(lacks_people(&why.unwrap_or_default()));
        }
        let named = page.nodes.iter().flatten();
        people.extend(named.map(|account| person(Some(account))));
        let next = page
            .page_info
            .end_cursor
            .filter(|_| page.page_info.has_next_page);
        if next.is_none() || next == after {
            break;
        }
        if people.len() >= MOST_PEOPLE {
            notes.push(FIRST_PEOPLE.into());
            break;
        }
        after = next;
    }
    notes.dedup();
    Ok((people, notes))
}

fn lacks_people(why: &str) -> String {
    let text = format!("GitHub didn't give all people who can be mentioned. {why}");
    text.trim_end().into()
}

pub(super) async fn post(hands: &Hands<'_>, post: &NewPost) -> Result<Posted, NotPosted> {
    match post {
        NewPost::Comment(new) => add(hands, new).await,
        NewPost::Edit(edit) => change(hands, edit).await,
        NewPost::Time(_) => Err(not_sent(Failed::NotSent(NO_TIME.into()))),
    }
}

/// GitHub itself refuses a comment on a locked issue.
async fn add(hands: &Hands<'_>, new: &NewComment) -> Result<Posted, NotPosted> {
    // The user was told that only some see it, and here everybody would.
    if new.audience.is_some() {
        return Err(NotPosted::Audience(None));
    }
    let (owner, name, number) = place(&new.key).map_err(not_sent)?;
    let start = Instant::now();
    let on = hands.reader().until(start + READ);
    let answered = match &new.answers {
        Some(id) => one(&on, &new.key, id).await,
        None => Ok(None),
    };
    let answered = answered.map_err(not_sent)?;
    let link = answered.zip(new.answers.as_deref());
    let link = link.map(|(comment, id)| link_to(&comment.html_url, id));
    let link = link.transpose().map_err(not_sent)?.unwrap_or_default();
    let number = number.to_string();
    let at = ["repos", owner, name, "issues", &number, "comments"];
    let body = json!({"body": format!("{link}{}", new.text)});
    let sent = hands.send_until(start + SEND, Method::POST, &at, &body);
    let sent = sent.await;
    made(sent.map_err(of_change)?.body)
}

/// Changes the comment, if it is still as the user opened it.
async fn change(hands: &Hands<'_>, edit: &CommentEdit) -> Result<Posted, NotPosted> {
    if edit.audience.is_some() {
        return Err(NotPosted::Audience(None));
    }
    let (owner, name, _) = place(&edit.key).map_err(not_sent)?;
    let on = hands.reader().until(Instant::now() + READ);
    let now = one(&on, &edit.key, &edit.comment).await;
    let latest = Instant::now() + FRESH;
    let now = now.map_err(not_sent)?;
    let now = now.ok_or_else(|| not_sent(Failed::Refused(GONE.into())))?;
    now.must_be_own(on.me()).map_err(not_sent)?;
    if edit.opened != now.body() {
        return Err(NotPosted::Changed(now.opened().map_err(not_sent)?));
    }
    let at = ["repos", owner, name, "issues", "comments", &edit.comment];
    let body = json!({"body": edit.text});
    let sent = hands.send_until(latest, Method::PATCH, &at, &body).await;
    made(sent.map_err(of_change)?.body)
}

fn made(answer: Option<Value>) -> Result<Posted, NotPosted> {
    if answer.is_some_and(|comment| comment["id"].is_u64()) {
        return Ok(Posted::AsSaid);
    }
    let text = "GitHub didn't say what became of this.";
    Err(of_change(Failed::NoAnswer(text.into())).into())
}

/// Something that went wrong before the change.
fn not_sent(failed: Failed) -> NotPosted {
    of_change(failed.before_change()).into()
}

/// Never sends anything.
pub(super) async fn find(on: &Reader, lost: &LostPost) -> Result<Option<Posted>, Failed> {
    let on = &on.until(Instant::now() + LIMIT);
    let is_there = match &lost.kind {
        PostKind::Time => return Err(Failed::Refused(NO_TIME.into())),
        PostKind::Edit(id) => {
            let now = one(on, &lost.key, id).await?;
            now.is_some_and(|now| text(now.body()) == text(&lost.text))
        }
        PostKind::Comment | PostKind::Reply(_) => is_among_last(on, lost).await?,
    };
    let posted = if lost.audience.is_none() {
        Posted::AsSaid
    } else {
        Posted::OtherReaders {
            now: None,
            comment: None,
        }
    };
    Ok(is_there.then_some(posted))
}

async fn is_among_last(on: &Reader, lost: &LostPost) -> Result<bool, Failed> {
    let (owner, name, number) = place(&lost.key)?;
    let variables = json!({"owner": owner, "name": name, "number": number});
    let asked = on.ask::<Answer<Asked>>(LAST_COMMENTS, variables).await?;
    let (answer, missing) = asked.split();
    let Some(issue) = answer.repository.issue else {
        return Err(no_issue(missing.as_ref()));
    };
    let why = reason(missing.as_ref(), "repository.issue.comments");
    let not_all = || {
        let why = why.as_deref().unwrap_or_default();
        Failed::Refused(format!("{NOT_ALL} {why}").trim_end().into())
    };
    let last = issue.comments.ok_or_else(not_all)?;
    let since = by_github(on, lost.since).await?;
    let is_own = |said: &&Said| said.viewer_did_author && said.created_at >= since;
    let own: Vec<_> = last.nodes.iter().flatten().filter(is_own).collect();
    let has = |link: Option<&str>| own.iter().any(|said| is_same(&said.body, &lost.text, link));
    let is_there = match &lost.kind {
        PostKind::Reply(id) if has(Some(id)) => true,
        // It went out without a link only if the other comment was gone.
        PostKind::Reply(id) => has(None) && one(on, &lost.key, id).await?.is_none(),
        _ => has(None),
    };
    if is_there {
        return Ok(true);
    }
    // GitHub may have others that are as new, or hide one of these.
    let has_older = || last.nodes.iter().flatten().any(|x| x.created_at < since);
    let is_whole = last.nodes.len() >= last.total_count || has_older();
    let has_gap = last.nodes.iter().any(Option::is_none);
    if !is_whole || has_gap || why.is_some() {
        return Err(not_all());
    }
    Ok(false)
}

/// When this was by the clock of GitHub, or a little before.
pub(super) async fn by_github(on: &Reader, ours: Timestamp) -> Result<Timestamp, Failed> {
    let now = on.now().await;
    let now = now.ok_or_else(|| Failed::Refused(NO_CLOCK.into()))?;
    let passed = Timestamp::now().duration_since(ours);
    if passed.is_negative() {
        return Err(Failed::Refused(SET_BACK.into()));
    }
    let then = now.checked_sub(passed).and_then(|at| at.checked_sub(SLACK));
    then.map_err(|_| unreadable())
}

/// Whether these are the words that were sent, below a link to the comment `link` if there
/// is one.
fn is_same(body: &str, sent: &str, link: Option<&str>) -> bool {
    let (body, sent) = (text(body), text(sent));
    match link {
        Some(id) => below_link(&body, id) == Some(&*sent),
        None => body == sent,
    }
}

/// The first line of an answer. Its text is the same for all, so that the answer can be
/// found again without the comment it is about.
fn link_to(url: &str, id: &str) -> Result<String, Failed> {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_.~:/#?=&%".contains(c);
    let is_it = url.starts_with("https://") && url.ends_with(&format!("#issuecomment-{id}"));
    if is_it && url.chars().all(is_plain) {
        return Ok(format!("{LINK}{url}):\n\n"));
    }
    Err(unreadable())
}

fn below_link<'a>(body: &'a str, id: &str) -> Option<&'a str> {
    let (line, rest) = body.split_once("\n\n")?;
    let is_link = line.starts_with(LINK) && line.ends_with(&format!("#issuecomment-{id}):"));
    is_link.then(|| rest.trim())
}

/// GitHub can change how lines end, and what is around the text.
pub(super) fn text(body: &str) -> String {
    body.replace("\r\n", "\n").trim().to_string()
}

/// `None` if it was deleted, or if the user may not see it any more.
async fn one(on: &Reader, key: &StoryKey, id: &str) -> Result<Option<Comment>, Failed> {
    let (owner, name, number) = place(key)?;
    // It becomes a part of the address.
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err(Failed::Refused(NO_ID.into()));
    }
    let at = ["repos", owner, name, "issues", "comments", id];
    let comment = match on.get::<Comment>(&at, &[]).await {
        Ok(found) => match &*found.into_inner() {
            GitHubAnswer::Whole(comment) | GitHubAnswer::Part(comment, _) => comment.clone(),
        },
        Err(Failed::NotFound) => return Ok(None),
        Err(why) => return Err(why),
    };
    if !comment.issue_url.ends_with(&format!("/issues/{number}")) {
        return Err(Failed::Refused(ELSEWHERE.into()));
    }
    Ok(Some(comment))
}

pub(super) fn place(key: &StoryKey) -> Result<(&str, &str, u32), Failed> {
    parts(key).ok_or_else(|| Failed::Refused(NO_KEY.into()))
}

pub(super) fn no_issue(missing: Option<&Missing>) -> Failed {
    let why = denied(missing, "repository.issue").into_iter().next();
    why.map_or_else(unreadable, |denied| denied.why.clone())
}

#[cfg(test)]
mod tests;
