//! Comments and logged time, from the first typed letter until Jira has them.
//!
//! What was typed is on disk before Jira gets it. Jira would take the same
//! comment twice, so after a lost answer a look at the story comes first, and
//! only the user sends it again. No agent has a way to here.

mod check;
mod desk;
mod found;
mod keep;
mod notice;
mod send;
mod settle;

use uuid::Uuid;

pub use self::desk::Posts;
use self::desk::{PostEntry, new_draft};
use super::Engine;
use super::create::{Account, Left, end_aside, on_disk, set_aside};
use super::state::State;
use super::text::{SLOW_DISK, not_opened, try_again};
use super::trouble::Source;
use crate::domain::{
    KnownText, PostAnswer, PostForm, PostKind, PostPage, PostRequest, StoryKey, StoryService,
};
use crate::ports::{OpenPost, PortError};
use crate::story_draft::{EditedPost, PostDraft, PostState};

const NO_DRAFTS: &str = "Comments can't be written here.";
const GONE: &str = "This isn't here any more. Jira has it, or it was thrown away. Look at \
    the story.";
const IS_SENT: &str = "This is on its way to Jira. Try again in a moment.";
const STILL_UNCLEAR: &str = "Jira's answer got lost, and it's too early to say whether Jira has \
                             this. cruisectl goes on looking, and your text stays here.";
const MISSING: &str = "Jira doesn't show this, so it probably wasn't sent. You can send it again.";
const MAY_BE_THERE: &str = "Jira may have this already. Then it stays there.";
const ANSWERED_GONE: &str = "The comment that you answer was deleted in Jira. Yours can still go \
                             out, for the same people.";
const NO_READERS: &str = "The comment that you answer was deleted in Jira, and cruisectl doesn't \
                          know who saw it. Your text stays here. Write a new comment with it.";
const DELETED: &str = "This comment was deleted in Jira. Write a new one instead.";
const CHANGED_ELSEWHERE: &str = "This was changed in another window meanwhile, so it was \
    not thrown away. Look at it again first.";

/// The user threw it away, or the service has it.
fn gone(account: &Account) -> String {
    StoryService::of(account.as_ref()).says(GONE)
}

impl State {
    fn draft_of(&self, id: Uuid, account: &Account) -> Result<PostDraft, String> {
        self.posts.draft(id, account).ok_or_else(|| gone(account))
    }
}

/// Such as `Your comment on PAY-142`.
fn title_of(draft: &PostDraft) -> String {
    let what = match draft.kind {
        PostKind::Comment | PostKind::Edit(_) => "comment",
        PostKind::Reply(_) => "answer",
        PostKind::Time => "logged time",
    };
    format!("Your {what} on {}", draft.key)
}

impl Engine {
    /// Reads what is left from before.
    pub(super) async fn load_posts(&self) {
        let Some(desk) = self.desk() else {
            return;
        };
        let store = desk.posts.clone();
        let read = on_disk(move || store.all()).await;
        let (posts, problems) = read.unwrap_or_else(|why| (Vec::new(), vec![why]));
        self.change(|state| {
            state.trouble.add(Source::Posts, problems);
            state.posts.open = posts.into_iter().map(PostEntry::kept).collect();
        });
        self.gather_posts().await;
        self.seek_all_posts();
    }

    /// Does what the user wants with a comment or with logged time. `account` is
    /// whose data they saw.
    pub async fn post(&self, account: Account, request: PostRequest) -> PostAnswer {
        if self.desk().is_none() {
            return PostAnswer::Failed(NO_DRAFTS.into());
        }
        // What the user types is saved again by itself.
        let is_step = !matches!(request, PostRequest::Keep(_) | PostRequest::Shown { .. });
        let result = match request {
            PostRequest::Start { key, kind } => self.start_post(&account, &key, &kind).await,
            PostRequest::Open { id } => self.open_post(&account, id).await,
            PostRequest::Keep(typed) => Ok(self.keep_post(&account, &typed).await),
            PostRequest::Send { post, agreed } => Ok(self.send_post(&account, &post, agreed).await),
            PostRequest::Drop {
                id,
                seen,
                confirmed,
                texts,
            } => {
                self.drop_post(&account, id, &seen, (confirmed, &texts))
                    .await
            }
            PostRequest::Shown { id } => self.was_read(&account, id).await,
        };
        match result.unwrap_or_else(PostAnswer::Failed) {
            PostAnswer::NotSent { id, why } if is_step => PostAnswer::NotSent {
                id,
                why: try_again(why),
            },
            PostAnswer::Failed(why) if is_step => PostAnswer::Failed(try_again(why)),
            answer => answer,
        }
    }

    async fn start_post(
        &self,
        account: &Account,
        key: &StoryKey,
        kind: &PostKind,
    ) -> Result<PostAnswer, String> {
        // A closed window can have left a text for it.
        self.gather_posts().await;
        let before = self.lock().posts.left(key, kind, account);
        if let Some(id) = before {
            return self.open_post(account, id).await;
        }
        let open = self.read_post(account, key, kind).await;
        let service = StoryService::of(account.as_ref());
        let open = open.map_err(|why| not_opened(service, &why))?;
        if open.is_gone {
            return Err(service.says(DELETED));
        }
        let draft = new_draft(account, key, kind, &open);
        let page = page(&draft, open.form.clone());
        let mut entry = PostEntry::new(draft);
        entry.form = Some(open.form);
        self.lock().posts.open.push(entry);
        Ok(PostAnswer::Page(Box::new(page)))
    }

    /// Goes on with one from before. The user's text is worth more than the
    /// newest answer of Jira.
    async fn open_post(&self, account: &Account, id: Uuid) -> Result<PostAnswer, String> {
        let service = StoryService::of(account.as_ref());
        if self.lock().posts.is_sending(id) {
            return Err(service.says(IS_SENT));
        }
        let left = self.lock().draft_of(id, account)?;
        if let Some(notice) = left.notice() {
            return Ok(PostAnswer::Careful(Box::new(notice.clone())));
        }
        let mut notes = Vec::new();
        match self.look_at_post(account, id).await {
            Some(found) if found.is_all => return Ok(found.into_answer()),
            Some(found) => notes.push(found.into_note()),
            None => {}
        }
        let draft = self.lock().draft_of(id, account)?;
        notes.extend(self.doubt(account, &draft));
        match &draft.state {
            PostState::Refused(why) => notes.push(why.clone()),
            PostState::Missing => notes.push(service.says(MISSING)),
            PostState::Writing | PostState::Sent | PostState::Arrived(_) => {}
        }
        let form = match self.reread_post(account, &draft).await {
            Ok(open) => self.with_news(account, id, open),
            Err(why) => {
                notes.push(format!(
                    "cruisectl couldn't ask {} about it: {why}",
                    service.name()
                ));
                PostForm {
                    audience: draft.audience.clone(),
                    knows_readers: draft.knows_readers,
                    ..PostForm::default()
                }
            }
        };
        notes.extend(form.notes);
        let draft = self.lock().draft_of(id, account)?;
        let found = self.found_post(&draft).await;
        Ok(PostAnswer::Page(Box::new(PostPage {
            is_kept: true,
            found,
            ..page(&draft, PostForm { notes, ..form })
        })))
    }

    /// Why it can be read and thrown away, but not sent.
    fn doubt(&self, account: &Account, draft: &PostDraft) -> Option<String> {
        if !draft.is_unclear() {
            return None;
        }
        let service = StoryService::of(account.as_ref());
        let state = self.lock();
        let trouble = state.posts.find(draft.id, account)?.trouble.as_ref();
        Some(trouble.map_or_else(
            || service.says(STILL_UNCLEAR),
            |why| {
                format!(
                    "cruisectl can't find out whether {} has this. {why} Look at the story in \
                     your browser. Your text stays here until you throw it away.",
                    service.name()
                )
            },
        ))
    }

    /// The user gets to see who reads it now. The comment stays as it was opened:
    /// only then is a change of somebody else noticed.
    fn with_news(&self, account: &Account, id: Uuid, open: OpenPost) -> PostForm {
        if let Some(entry) = self.lock().posts.find_mut(id, account) {
            entry.draft.audience.clone_from(&open.form.audience);
            entry.draft.knows_readers = true;
            entry.form = Some(open.form.clone());
        }
        open.form
    }

    pub(super) async fn read_post(
        &self,
        account: &Account,
        key: &StoryKey,
        kind: &PostKind,
    ) -> Result<OpenPost, PortError> {
        let (key, kind) = (key.clone(), kind.clone());
        self.ask_jira(account, async move |jira| jira.open_post(&key, &kind).await)
            .await
    }

    /// The same for a draft. If the comment that it answers is gone, only the
    /// draft still knows for whom it is.
    pub(super) async fn reread_post(
        &self,
        account: &Account,
        draft: &PostDraft,
    ) -> Result<OpenPost, String> {
        let open = self.read_post(account, &draft.key, &draft.kind).await;
        let open = open.map_err(|error| error.to_string())?;
        if !open.is_gone {
            return Ok(open);
        }
        let service = StoryService::of(account.as_ref());
        if !draft.knows_readers {
            return Err(service.says(NO_READERS));
        }
        let notes = [service.says(ANSWERED_GONE)]
            .into_iter()
            .chain(open.form.notes);
        Ok(OpenPost {
            form: PostForm {
                audience: draft.audience.clone(),
                notes: notes.collect(),
                ..open.form
            },
            ..open
        })
    }

    /// `seen` are the versions that the window knows. The user knows of the `texts`
    /// that go too, and that Jira may have it if `confirmed`.
    async fn drop_post(
        &self,
        account: &Account,
        id: Uuid,
        seen: &[Uuid],
        (confirmed, texts): (bool, &[KnownText]),
    ) -> Result<PostAnswer, String> {
        let turn = {
            let turn = self.lock().posts.turn(id, account);
            turn.ok_or_else(|| gone(account))?
        };
        let _turn = turn.lock_owned().await;
        let (draft, is_known) = {
            let state = self.lock();
            let entry = state.posts.find(id, account);
            let is_known = entry.is_some_and(|entry| entry.is_known_to(seen));
            (state.draft_of(id, account)?, is_known)
        };
        if !is_known {
            return Err(CHANGED_ELSEWHERE.into());
        }
        // An editor can save a text at this very moment.
        let aside = loop {
            let left = self.left_for_post(&draft).await;
            let is_unclear = !draft.tries.is_empty() && !confirmed;
            if is_unclear || !left.is_known(texts) {
                return Ok(would_lose(account, &draft, (seen, is_unclear), &left));
            }
            if let Some(aside) = set_aside(self.post_files(), left.all()).await? {
                break aside;
            }
        };
        let removed = self.remove_post(id).await;
        end_aside(self.post_files(), aside, removed.is_ok()).await;
        removed?;
        Ok(PostAnswer::Done(String::new()))
    }

    pub(super) async fn save_post(&self, draft: &PostDraft) -> Result<(), String> {
        let desk = self.desk().ok_or(NO_DRAFTS)?;
        let (store, draft) = (desk.posts.clone(), self.lock().posts.for_disk(draft));
        let saved = on_disk(move || store.save(&draft)).await;
        saved.unwrap_or_else(|_| Err(SLOW_DISK.into()))
    }

    /// The caller has its turn.
    pub(super) async fn remove_post(&self, id: Uuid) -> Result<(), String> {
        let desk = self.desk().ok_or(NO_DRAFTS)?;
        let (store, rest) = (desk.posts.clone(), self.lock().posts.rest_of(id));
        let removed = on_disk(move || match rest {
            Some(rest) => store.save(&rest),
            None => store.remove(id),
        });
        let removed = removed.await.and_then(|removed| removed);
        self.change(|state| {
            if removed.is_ok() {
                state.posts.remove(id);
            } else {
                // A disk that hangs can still do it later.
                state.posts.not_on_disk(id);
            }
        });
        removed
    }
}

/// Names all that would go with this draft.
fn would_lose(
    account: &Account,
    draft: &PostDraft,
    (seen, is_unclear): (&[Uuid], bool),
    left: &Left<EditedPost>,
) -> PostAnswer {
    let name = title_of(draft);
    let doubt = is_unclear.then(|| StoryService::of(account.as_ref()).says(MAY_BE_THERE));
    let lines = doubt.into_iter().chain(left.told(|_| name.clone()));
    let lines: Vec<String> = lines.collect();
    let yes = PostRequest::Drop {
        id: draft.id,
        seen: seen.into(),
        confirmed: true,
        texts: left.lost(),
    };
    PostAnswer::WouldLose {
        question: format!("{}\nThrow it away?", lines.join("\n")),
        yes: Box::new(yes),
    }
}

fn page(draft: &PostDraft, form: PostForm) -> PostPage {
    PostPage {
        id: draft.id,
        key: draft.key.clone(),
        kind: draft.kind.clone(),
        version: draft.version,
        form,
        input: draft.input.clone(),
        is_kept: false,
        may_be_there: draft.may_be_there(),
        found: None,
    }
}
