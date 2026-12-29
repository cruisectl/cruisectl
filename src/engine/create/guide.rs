//! The story in which an agent writes the guide that a repo lacks.

use uuid::Uuid;

use super::desk::Entry;
use super::{Account, Engine, naming_fields, not_opened, page};
use crate::domain::repo_check::GuideStory;
use crate::domain::{Snapshot, Story, StoryAnswer, StoryKey, StoryService, is_done};
use crate::engine::state::State;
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
        let begun = self.lock().draft_called(account, &story.title);
        if let Some(id) = begun {
            return self.open_story(account, id).await;
        }
        let form = self.form(account, None, None).await;
        let form = form.map_err(|why| not_opened(StoryService::of(account.as_ref()), &why))?;
        let (template, mut notes) = self.template(&form).await?;
        let there = open_story_called(&self.updates().borrow(), &story.title);
        notes.extend(there.map(|key| {
            format!("{key} on your board is about this guide too. You may not need another story.")
        }));
        let mut draft = Draft::new(&form.project, &form.kind, &template);
        draft.title = template.with_prefix(&story.title);
        draft.text = story.text;
        draft.account.clone_from(account);
        let draft = naming_fields(&draft, &form);
        let page = page(&draft, form, notes, false);
        // Without the text of the template, another work type leaves this one as it is.
        let entry = Entry::new(draft, None);
        self.lock().new_stories.open.push(entry);
        Ok(StoryAnswer::Page(Box::new(page)))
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

fn open_story_called(board: &Snapshot, title: &str) -> Option<StoryKey> {
    let is_it = |story: &&Story| story.title.trim_end().ends_with(title) && !is_done(board, story);
    let found = board.stories.iter().find(is_it);
    found.map(|story| story.key.clone())
}
