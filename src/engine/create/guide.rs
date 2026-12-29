//! The story in which an agent writes the guide that a repo lacks.

use uuid::Uuid;

use super::desk::Entry;
use super::{Account, Engine, begun, naming_fields, not_opened, page};
use crate::domain::repo_check::GuideStory;
use crate::domain::{StoryAnswer, StoryForm, StoryService};
use crate::engine::state::State;
use crate::ports::PortError;
use crate::story_draft::Draft;

impl Engine {
    /// The form of a new story, filled in. Nothing is on disk or in Jira before the user has
    /// changed or sent it.
    pub(super) async fn start_for_guide(
        &self,
        account: &Account,
        repo: &str,
    ) -> Result<StoryAnswer, String> {
        let story = GuideStory::of(repo);
        let kept = self.lock().draft_called(account, &story.title);
        if let Some(id) = kept {
            return self.open_story(account, id).await;
        }
        let form = self.form_for_guide(account, repo).await;
        let service = StoryService::of(account.as_ref());
        let (form, elsewhere) = form.map_err(|why| not_opened(service, &why))?;
        let (template, notes) = self.template(account, &form).await?;
        let mut draft = Draft::new(&form.project, &form.kind, &template);
        draft.title = template.with_prefix(&story.title);
        draft.text = story.text;
        draft.account.clone_from(account);
        let draft = naming_fields(&draft, &form);
        // Without the text of the template, another work type leaves this one as it is.
        let entry = begun(draft.clone(), &form, None);
        let notes = elsewhere.into_iter().chain(notes).collect();
        let page = page(&draft, form, notes, false);
        self.lock().new_stories.open.push(entry);
        Ok(StoryAnswer::Page(Box::new(page)))
    }

    /// Where stories are issues, this one belongs into the repo that it is about. If it can't be
    /// there, although the settings name this repo, the text says why.
    async fn form_for_guide(
        &self,
        account: &Account,
        repo: &str,
    ) -> Result<(StoryForm, Option<String>), PortError> {
        if StoryService::of(account.as_ref()) == StoryService::Jira {
            return Ok((self.form(account, None, None).await?, None));
        }
        let why = match self.form(account, Some(repo), None).await {
            Err(PortError::Refused(why)) => why,
            form => return Ok((form?, None)),
        };
        let form = self.form(account, None, None).await?;
        let mut repos = form.projects.iter();
        let is_named = repos.any(|one| one.eq_ignore_ascii_case(repo));
        // The form says it already if this repo is the first one.
        let is_new = is_named && !form.notes.contains(&why);
        Ok((form, is_new.then_some(why)))
    }
}

impl State {
    /// A draft that the user has written in. Its title can have a start from a template.
    fn draft_called(&self, account: &Account, title: &str) -> Option<Uuid> {
        let is_it = |entry: &&Entry| {
            let draft = &entry.draft;
            entry.is_kept && draft.account == *account && draft.title.trim_end().ends_with(title)
        };
        let found = self.new_stories.open.iter().find(is_it);
        found.map(|entry| entry.draft.id)
    }
}
