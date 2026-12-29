//! New stories: from the first typed letter until Jira has them.
//!
//! The draft of a story is on disk before Jira gets it, and stays there until
//! Jira surely has the story. Jira would take the same story twice, so after a
//! lost answer nothing is sent again before a search has found nothing. A window
//! only sends a draft that the engine knows, with the text that it knows.

mod ai;
mod claim;
mod desk;
mod finish;
mod found;
mod guide;
mod keep;
mod known;
mod noticed;
mod send;
mod settle;

use std::sync::Arc;

use serde_json::Value;
use uuid::Uuid;

pub(super) use self::ai::{Wanted, are_all_local, stays_here};
use self::claim::Claimed;
pub(super) use self::claim::Typed;
pub(super) use self::desk::{DISK_LIMIT, on_disk};
pub use self::desk::{Desk, Entries};
use self::desk::{Entry, input};
pub(super) use self::found::{Left, end_aside, known, remove_texts, set_aside};
use super::Engine;
use super::core::CALL_LIMIT;
use super::state::State;
use super::sync::{Feed, fetch};
use super::text::{ACCOUNT_CHANGED, STOPPING, not_opened, one_line, try_again};
use super::trouble::Source;
use crate::domain::{
    Choice, FormKind, IssueGap, JiraAccount, KnownDraft, KnownText, StoryAnswer, StoryForm,
    StoryInput, StoryPage, StoryRequest, StoryService,
};
use crate::ports::{Jira, PortError};
use crate::story_draft::{Draft, DraftStage, Removal, Template};

// Which AI may read the issues of a repo.
pub(super) use self::ai::{
    issues_stay_here, leave_out_titles, may_read_all, projects_beside, unknown_issues_stay_here,
    why_no_issue,
};

pub(super) const NO_DRAFTS: &str = "Stories can't be written here.";
const GONE: &str = "This story isn't here any more. It was thrown away, or Jira has it. \
    Then it's in :backlog, or on the board in its sprint.";
const IS_SENT: &str = "This story is on its way to Jira, so it can't be changed now. Look at \
    it again in a moment.";
const CHANGED_ELSEWHERE: &str = "This story was changed in another window meanwhile, so it was \
    not thrown away. Look at it again first.";
const LOGIN_CHANGED: &str = "The login changed meanwhile.";

pub(super) type Account = Option<JiraAccount>;

/// Whether the user did something. What they type is saved again by itself.
pub(super) fn is_step(request: &StoryRequest) -> bool {
    !matches!(
        request,
        StoryRequest::Keep { .. } | StoryRequest::Shown { .. }
    )
}

/// Says to try again if the step of the user ended because of the disk.
pub(super) fn after_step(answer: StoryAnswer) -> StoryAnswer {
    match answer {
        StoryAnswer::NotSent { id, why } => StoryAnswer::NotSent {
            id,
            why: try_again(why),
        },
        StoryAnswer::Failed(why) => StoryAnswer::Failed(try_again(why)),
        answer => answer,
    }
}

impl Engine {
    /// Drafts are kept there from now on. Reads those from before.
    pub async fn keep_drafts(&self, desk: Desk) {
        let store = desk.store.clone();
        if self.set_desk(desk).is_err() {
            return;
        }
        let found = on_disk(move || {
            let drafts = store.all().map_err(|error| error.to_string())?;
            let finished = store.finished().map_err(|error| error.to_string());
            let texts = store.texts().map_err(|error| error.to_string());
            Ok((drafts, finished, texts))
        });
        let found = found.await.and_then(|found| found);
        let sent: Vec<(Uuid, Account)> = {
            let mut state = self.lock();
            match found {
                Ok((found, finished, texts)) => {
                    state.load_texts(texts);
                    state.new_stories.is_unread = finished.is_err();
                    match finished {
                        Ok(finished) => state.new_stories.finished = finished,
                        Err(why) => state.trouble.add(Source::Finished, [why]),
                    }
                    let unreadable = found.unreadable.iter().map(ToString::to_string);
                    state.trouble.add(Source::Drafts, unreadable);
                    let entry = |draft| Entry {
                        is_kept: true,
                        ..Entry::new(ai::after_a_crash(draft), None)
                    };
                    state.new_stories.open = found.drafts.into_iter().map(entry).collect();
                }
                Err(why) => {
                    state.new_stories.is_unread = true;
                    state.trouble.add(Source::Drafts, [why]);
                }
            }
            self.publish(&mut state);
            let drafts = state.new_stories.open.iter().map(|entry| &entry.draft);
            let sent = drafts.filter(|draft| draft.stage == DraftStage::Sent);
            sent.map(|draft| (draft.id, draft.account.clone()))
                .collect()
        };
        // First, since a text of an editor can belong to an edit.
        self.load_edits().await;
        self.load_posts().await;
        self.gather_texts().await;
        self.drop_sent_texts().await;
        for (id, account) in sent {
            self.seek(id, account);
        }
    }

    /// Does what the user wants with a new story. `account` is whose data they saw.
    pub async fn new_story(&self, account: Account, request: StoryRequest) -> StoryAnswer {
        if self.desk().is_none() {
            return StoryAnswer::Failed(NO_DRAFTS.into());
        }
        let is_step = is_step(&request);
        let is_noticed = matches!(request, StoryRequest::FromNoticed { .. });
        if is_noticed && self.lock().service() == StoryService::GitHub {
            return StoryAnswer::Failed(IssueGap::Create.why().into());
        }
        let result = match request {
            StoryRequest::Start { sprint } => self.start_story(&account, sprint).await,
            StoryRequest::FromNoticed { noticed } => {
                self.start_from_noticed(&account, &noticed).await
            }
            StoryRequest::ForGuide { repo } => self.start_for_guide(&account, &repo).await,
            StoryRequest::Kind {
                id,
                typing,
                input,
                kind,
            } => {
                let typed = Typed {
                    input: &input,
                    typing: &typing,
                };
                self.change_kind(&account, id, typed, &kind).await
            }
            StoryRequest::Open { id } => self.open_story(&account, id).await,
            StoryRequest::Keep { id, typing, input } => {
                let typed = Typed {
                    input: &input,
                    typing: &typing,
                };
                Ok(self.keep(&account, id, typed).await)
            }
            StoryRequest::Send {
                id,
                typing,
                input,
                agreed,
                confirmed,
            } => {
                let typed = Typed {
                    input: &input,
                    typing: &typing,
                };
                let asked = send::Asked { agreed, confirmed };
                Ok(self.send_story(&account, id, typed, asked).await)
            }
            StoryRequest::LookAgain { id } => self.look_again(&account, id).await,
            StoryRequest::CreateAnyway { id, confirmed } => {
                Ok(self.create_anyway(&account, id, confirmed).await)
            }
            StoryRequest::Drop {
                id,
                seen,
                known,
                texts,
            } => {
                let known = (known, &*texts);
                self.drop_story(&account, id, seen, known).await
            }
            StoryRequest::Edit { .. } | StoryRequest::Shown { .. } => Err(NO_DRAFTS.into()),
            StoryRequest::Ai(request) => self.ask_ai(&account, request).await,
            StoryRequest::SayReady {
                key,
                is_ready,
                seen,
            } => self.say_ready(&account, &key, is_ready, seen).await,
        };
        let answer = result.unwrap_or_else(StoryAnswer::Failed);
        if is_step { after_step(answer) } else { answer }
    }

    async fn start_story(
        &self,
        account: &Account,
        sprint: Option<u64>,
    ) -> Result<StoryAnswer, String> {
        let form = self.form(account, None, None).await;
        let form = form.map_err(|why| not_opened(StoryService::of(account.as_ref()), &why))?;
        let (template, notes) = self.template(account, &form).await?;
        let mut draft = Draft::new(&form.project, &form.kind, &template);
        draft.sprint = sprint;
        draft.account.clone_from(account);
        let draft = naming_fields(&draft, &form);
        let entry = begun(draft.clone(), &form, Some(template.text));
        let page = page(&draft, form, notes, false);
        self.lock().new_stories.open.push(entry);
        Ok(StoryAnswer::Page(Box::new(page)))
    }

    /// Takes the template of the new work type or repo, but never over a text that the
    /// user wrote.
    async fn change_kind(
        &self,
        account: &Account,
        id: Uuid,
        typed: Typed<'_>,
        kind: &str,
    ) -> Result<StoryAnswer, String> {
        let project = &typed.input.project;
        let before = {
            let mut state = self.lock();
            let entry = state.entry_of(account, id, typed);
            let moved = entry.map(|entry| {
                let is_moved = moves_to(&entry.draft, project)?;
                Ok::<_, String>(is_moved.then(|| entry.draft.project.clone()))
            });
            moved.transpose()?.flatten()
        };
        // The other repo may not have this type.
        let asks = before.is_none().then_some(kind);
        let form = self.form(account, Some(project), asks).await;
        let mut form = form.map_err(|error| error.to_string())?;
        let mut said = Vec::new();
        if before.is_some() && form.kind != kind {
            // All types of a repo have the same fields.
            if form.kinds.iter().any(|one| one == kind) {
                form.kind = kind.into();
            } else {
                said.push(lacks_type(&form, kind));
            }
        }
        let (template, notes) = self.template(account, &form).await?;
        // Until it is sure that the draft may move, it stays where it was: a copy of it is
        // looked for there.
        let there = StoryInput {
            project: before.as_ref().unwrap_or(project).clone(),
            ..typed.input.clone()
        };
        let there = Typed {
            input: &there,
            ..typed
        };
        let claim = match self.claim(account, id, there).await {
            Claimed::Draft(claim) => claim,
            Claimed::Created(why) => return Err(why),
        };
        let id = claim.id;
        if claim.moved.is_some() {
            let saved = self.save_draft(account, id, |draft| there.in_draft(draft));
            let _ = saved.await.map_err(|(_, why)| why)?;
        }
        let mut state = self.lock();
        let entry = state
            .new_stories
            .find(id, account.as_ref())
            .ok_or_else(|| says(account, GONE))?;
        if entry.draft.stage == DraftStage::Sent {
            return Err(says(account, IS_SENT));
        }
        // It can have been sent since, or it is another one now.
        let is_moved = moves_to(&entry.draft, project)? || before.is_some();
        // Values that the new work type doesn't take stay, for the way back.
        let mut draft = naming_fields(&typed.in_draft(&entry.draft), &form);
        if is_moved {
            draft.fields.retain(|id, who| {
                let stays = is_offered(&form, id, who);
                if !stays {
                    said.push(lacks_person(&form, id, who, &entry.people));
                }
                stays
            });
        }
        entry.people = people(&form);
        entry.is_public = Some(form.is_public);
        if draft.kind != form.kind {
            // The user has something of their own in mind.
            draft = draft.left_by_ai(None);
            draft.kind.clone_from(&form.kind);
        }
        let text = &typed.input.text;
        let old = entry.template.as_ref();
        // What an agent noticed stands above the template, and stays.
        let own = old.and_then(|old| text.strip_suffix(old.as_str()));
        let own = own.filter(|own| own.is_empty() || draft.noticed.is_some());
        if own.is_some() || text.trim().is_empty() {
            draft.text = format!("{}{}", own.unwrap_or_default(), template.text);
            draft.sections.clone_from(&template.sections);
            entry.template = Some(template.text);
        }
        if draft.title.trim().is_empty() {
            draft.title = template.title_prefix;
        }
        // Another window that knows the version of before hasn't seen this.
        if !draft.has_content_of(&entry.draft) {
            draft.version = typed.typing.now;
        }
        entry.draft = draft.clone();
        let notes = claim.moved.into_iter().chain(said).chain(notes);
        let page = page(&draft, form, notes.collect(), entry.is_kept);
        Ok(StoryAnswer::Page(Box::new(page)))
    }

    async fn open_story(&self, account: &Account, id: Uuid) -> Result<StoryAnswer, String> {
        let (draft, is_kept) = {
            let mut state = self.lock();
            let entry = state
                .new_stories
                .find(id, account.as_ref())
                .ok_or_else(|| says(account, GONE))?;
            if entry.is_sending || entry.draft.stage == DraftStage::Sent {
                return Err(says(account, IS_SENT));
            }
            if entry.ai.is_some() {
                return Err(ai::STILL_WRITES.into());
            }
            (entry.draft.clone(), entry.is_kept)
        };
        let place = (!draft.is_unplaced()).then_some((&*draft.project, &*draft.kind));
        let (project, kind) = place.unzip();
        // The user's text is worth more than the form.
        let (draft, form, notes) = match self.form(account, project, kind).await {
            Ok(form) => {
                let (draft, notes) = self.with_form(account, &draft, &form).await?;
                (draft, form, notes)
            }
            Err(error) => {
                let service = StoryService::of(account.as_ref()).name();
                let note = format!("cruisectl doesn't know what {service} wants for it: {error}");
                let form = StoryForm {
                    projects: self.projects(account).await,
                    ..form_without_jira(&draft)
                };
                (draft, form, vec![note])
            }
        };
        let doubt = draft.doubt.clone();
        let refused = match &draft.stage {
            DraftStage::Refused(why) => Some(why.clone()),
            _ => None,
        };
        let found = self.found_text(&draft).await;
        let ai = ai::notes(&draft);
        let notes = refused.into_iter().chain(doubt).chain(ai).chain(notes);
        let page = page(&draft, form, notes.collect(), is_kept);
        Ok(StoryAnswer::Page(Box::new(StoryPage { found, ..page })))
    }

    /// The draft now that it is open. A note that nobody could place gets its
    /// project and its template.
    async fn with_form(
        &self,
        account: &Account,
        draft: &Draft,
        form: &StoryForm,
    ) -> Result<(Draft, Vec<String>), String> {
        let (template, notes) = if draft.is_unplaced() {
            let (template, notes) = self.template(account, form).await?;
            (Some(template), notes)
        } else {
            (None, Vec::new())
        };
        let mut state = self.lock();
        let Some(entry) = state.new_stories.find(draft.id, account.as_ref()) else {
            return Ok((draft.clone(), notes));
        };
        if let Some(template) = template.filter(|_| entry.ai.is_none() && entry.draft.is_unplaced())
        {
            entry.draft = entry.draft.placed(&form.project, &form.kind, &template);
        }
        entry.draft = naming_fields(&entry.draft, form);
        entry.is_public = Some(form.is_public);
        entry.people = people(form);
        Ok((entry.draft.clone(), notes))
    }

    /// `seen` are the versions that a window with the form knows, and `known` is what
    /// the user has read about it and about texts of their editor.
    async fn drop_story(
        &self,
        account: &Account,
        id: Uuid,
        seen: Option<Vec<Uuid>>,
        known: (Option<KnownDraft>, &[KnownText]),
    ) -> Result<StoryAnswer, String> {
        let turn = {
            let mut state = self.lock();
            let entry = state
                .new_stories
                .find(id, account.as_ref())
                .ok_or_else(|| says(account, GONE))?;
            if entry.is_sending {
                return Err(says(account, IS_SENT));
            }
            if entry.ai.is_some() {
                return Err(ai::STILL_WRITES.into());
            }
            entry.turn.clone()
        };
        let _turn = turn.lock().await;
        if let Err(late) = self.settle_late(account, id).await {
            return Err(self.lock().note_unwritten(id, account, late).into());
        }
        loop {
            let dropped = self.try_drop(account, id, seen.as_deref(), known).await;
            if let Some(answer) = dropped? {
                return Ok(answer);
            }
        }
    }

    /// `None` if an editor has saved a text at this moment. The caller has the turn.
    async fn try_drop(
        &self,
        account: &Account,
        id: Uuid,
        seen: Option<&[Uuid]>,
        (known, texts): (Option<KnownDraft>, &[KnownText]),
    ) -> Result<Option<StoryAnswer>, String> {
        let draft = {
            let mut state = self.lock();
            let entry = state
                .new_stories
                .find(id, account.as_ref())
                .ok_or_else(|| says(account, GONE))?;
            if let Some(seen) = seen {
                if entry.draft.stage == DraftStage::Sent {
                    return Err(says(account, IS_SENT));
                }
                if !seen.contains(&entry.draft.version) {
                    return Err(CHANGED_ELSEWHERE.into());
                }
            }
            (entry.draft.clone(), entry.is_kept)
        };
        let (draft, is_kept) = draft;
        let left = self.left_for_draft(&draft).await;
        let lost = found::Lost {
            draft: &draft,
            left: &left,
            has_form: seen.is_some(),
        };
        if let Some(question) = lost.question(known, texts) {
            let yes = StoryRequest::Drop {
                id,
                seen: seen.map(<[Uuid]>::to_vec),
                known: Some(found::known_draft(&draft)),
                texts: left.lost(),
            };
            let yes = Box::new(yes);
            return Ok(Some(StoryAnswer::WouldLose { question, yes }));
        }
        let draft = is_kept.then_some(draft);
        let Some(aside) = self.set_aside(left.all()).await? else {
            return Ok(None);
        };
        let removed = self.remove_draft(id, draft, &[]).await;
        self.end_aside(aside, removed == Ok(true)).await;
        if removed? {
            return Ok(Some(StoryAnswer::Done(String::new())));
        }
        Err(CHANGED_ELSEWHERE.into())
    }

    /// Returns whether it is gone. If somebody else changed it, that one stays.
    /// `draft` is what the disk has, and `texts` are files of the editor that nobody
    /// needs without it. The caller has its turn.
    async fn remove_draft(
        &self,
        id: Uuid,
        draft: Option<Draft>,
        texts: &[KnownText],
    ) -> Result<bool, String> {
        let mut kept = None;
        if let Some(draft) = draft {
            let removed = self.remove_from_disk(&draft).await?;
            if let Removal::Kept { kept: ours, other } =
                removed.map_err(|error| error.to_string())?
            {
                kept = ours.or(other);
            }
        }
        let is_gone = kept.is_none();
        self.change(|state| {
            state.new_stories.remove(id);
            state.take_draft(kept.map(|draft| *draft));
        });
        if is_gone {
            self.remove_texts(texts).await;
        }
        Ok(is_gone)
    }

    async fn template(
        &self,
        account: &Account,
        form: &StoryForm,
    ) -> Result<(Template, Vec<String>), String> {
        let desk = self.desk().ok_or(NO_DRAFTS)?;
        let found = desk.template(&form.project, &form.kind, form.text.clone());
        let (mut template, notes) = found.await?;
        if StoryService::of(account.as_ref()) == StoryService::GitHub {
            // Issues have none.
            template.epic = None;
        }
        Ok((template, notes))
    }

    /// Where a draft can go if the form of its own repo didn't come.
    async fn projects(&self, account: &Account) -> Vec<String> {
        let all = self.ask_jira(account, async |jira| jira.projects().await);
        all.await.unwrap_or_default()
    }

    async fn form(
        &self,
        account: &Account,
        project: Option<&str>,
        kind: Option<&str>,
    ) -> Result<StoryForm, PortError> {
        let (project, kind) = (project.map(String::from), kind.map(String::from));
        self.ask_jira(account, async move |jira| {
            jira.form(project.as_deref(), kind.as_deref()).await
        })
        .await
    }

    /// Calls Jira with the login of this account, or not at all.
    pub(super) async fn ask_jira<T, F>(
        &self,
        account: &Account,
        call: impl FnOnce(Arc<dyn Jira>) -> F,
    ) -> Result<T, PortError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, PortError>> + Send + 'static,
    {
        let turns = self.sources().turns(Feed::Jira);
        let (jira, login) = {
            let mut state = self.lock();
            let jira = self.jira_now(&mut state);
            if state.whose.account != *account {
                let why = StoryService::of(account.as_ref()).says(ACCOUNT_CHANGED);
                return Err(PortError::NotSent(why));
            }
            if state.stop.is_on {
                return Err(PortError::NotSent(STOPPING.into()));
            }
            (jira, *self.logins().borrow())
        };
        if let Some(why) = turns.closed() {
            return Err(why);
        }
        let service = StoryService::of(account.as_ref()).name();
        let answer = tokio::select! {
            biased;
            () = self.until_other_login(login) => Err(PortError::NoAnswer(LOGIN_CHANGED.into())),
            () = self.wait_for_stop() => Err(PortError::NoAnswer(STOPPING.into())),
            answer = fetch(CALL_LIMIT, service, call(jira)) => answer,
        };
        self.lock().heard(&answer);
        if let Err(why) = &answer
            && why.closes_service()
            && self.take_jira(login, Err(why.clone()))
        {
            turns.close(why.clone());
        }
        answer
    }
}

/// One of our own texts about Jira, for the service that this account belongs to.
fn says(account: &Account, text: &'static str) -> String {
    StoryService::of(account.as_ref()).says(text)
}

/// Remembers how Jira calls the fields, for those that another work type lacks.
fn naming_fields(draft: &Draft, form: &StoryForm) -> Draft {
    let new = form.fields.iter().map(|x| (x.id.clone(), x.name.clone()));
    let mut draft = draft.clone();
    draft.names.extend(new);
    draft
}

fn page(draft: &Draft, form: StoryForm, notes: Vec<String>, is_kept: bool) -> StoryPage {
    StoryPage {
        id: draft.id,
        version: draft.version,
        form,
        input: input(draft),
        notes: notes.into_iter().chain(noticed::notice(draft)).collect(),
        found: None,
        edit: None,
        is_kept,
        noticed: draft.noticed.clone(),
    }
}

/// Whether the user wants the draft in another project, or why it can't go there.
fn moves_to(draft: &Draft, project: &str) -> Result<bool, String> {
    if draft.project == project {
        return Ok(false);
    }
    if draft.has_open_try() {
        Err(stays(&draft.project))
    } else {
        Ok(true)
    }
}

fn lacks_type(form: &StoryForm, kind: &str) -> String {
    let (project, kind) = (one_line(&form.project), one_line(kind));
    let now = one_line(&form.kind);
    format!("{project} has no type {kind}, so the type is {now} now.")
}

/// A story that begins with this form.
fn begun(draft: Draft, form: &StoryForm, template: Option<String>) -> Entry {
    Entry {
        is_public: Some(form.is_public),
        people: people(form),
        ..Entry::new(draft, template)
    }
}

/// Everybody who can be picked in this form.
fn people(form: &StoryForm) -> Vec<Choice> {
    let people = form.fields.iter().filter_map(|field| match &field.kind {
        FormKind::Person(people) => Some(people),
        _ => None,
    });
    people.flatten().cloned().collect()
}

/// `known` has the names of the project before.
fn lacks_person(form: &StoryForm, id: &str, who: &Value, known: &[Choice]) -> String {
    let project = one_line(&form.project);
    let field = form.fields.iter().find(|field| field.id == id);
    let field = one_line(field.map_or(id, |field| &field.name));
    let name = known.iter().find(|one| who["accountId"] == one.via);
    let name = name.map_or("Whoever was picked".into(), |one| one_line(&one.label));
    format!("{field}: {name} isn't in the list of {project}, so nobody is picked now.")
}

/// Whether somebody who was picked in another repo can be picked in this one too.
fn is_offered(form: &StoryForm, id: &str, value: &Value) -> bool {
    let field = form.fields.iter().find(|field| field.id == id);
    let Some(FormKind::Person(people)) = field.map(|field| &field.kind) else {
        return true;
    };
    people.iter().any(|one| value["accountId"] == one.via)
}

/// A search for the story of an earlier try only looks there.
fn stays(project: &str) -> String {
    let project = one_line(project);
    format!("An earlier try may have created this story in {project}, so it stays there.")
}

/// Enough to go on writing.
fn form_without_jira(draft: &Draft) -> StoryForm {
    StoryForm {
        project: draft.project.clone(),
        projects: Vec::new(),
        kinds: vec![draft.kind.clone()],
        kind: draft.kind.clone(),
        fields: Vec::new(),
        cannot: Vec::new(),
        text: None,
        has_estimate: draft.estimate.is_some(),
        is_public: false,
        notes: Vec::new(),
    }
}
