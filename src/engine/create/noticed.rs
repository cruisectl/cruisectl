//! Stories that are made of what agents noticed outside of their own.

use uuid::Uuid;

use super::desk::Entry;
use super::{Account, Engine, naming_fields, page};
use crate::domain::noticed::{Noticed, NoticedId, NoticedPutAway, NoticedStory, named};
use crate::domain::{IssueId, StoryAnswer, StoryKey};
use crate::engine::state::State;
use crate::story_draft::{Draft, NoticedPart};

const GONE: &str = "This note isn't in :noticed any more. It was put away, or it is a story now.";

impl Engine {
    /// The form of a new story with these notes above the template. Nothing is on disk or in
    /// Jira before the user has changed or sent it.
    pub(super) async fn start_from_noticed(
        &self,
        account: &Account,
        wanted: &[NoticedId],
    ) -> Result<StoryAnswer, String> {
        let begun = self.lock().draft_with(account, wanted);
        if let Some(id) = begun {
            return self.open_story(account, id).await;
        }
        let all = self.book().call(|store| store.noticed()).await;
        let all = all.map_err(|why| why.to_string())?.items;
        let find = |id: &NoticedId| all.iter().find(|note| note.id() == *id).cloned();
        let notes: Vec<Noticed> = wanted.iter().filter_map(find).collect();
        if let Some(why) = notes.iter().find_map(|note| of_other_site(note, account)) {
            return Err(why);
        }
        let story = NoticedStory::of(&notes).ok_or(GONE)?;
        let form = self.form(account, None, None).await;
        let form = form.map_err(|error| error.to_string())?;
        let (template, mut said) = self.template(&form).await?;
        let draft = Draft::of_noticed(&story, account.as_ref());
        let draft = draft.placed(&form.project, &form.kind, &template);
        let draft = naming_fields(&draft, &form);
        said.extend(too_many(story.left_out));
        let page = page(&draft, form, said);
        // Another window can have begun one meanwhile.
        let begun = {
            let mut state = self.lock();
            let begun = state.draft_with(account, wanted);
            if begun.is_none() {
                let entry = Entry::new(draft, Some(template.text));
                state.new_stories.open.push(entry);
            }
            begun
        };
        match begun {
            Some(id) => self.open_story(account, id).await,
            None => Ok(page),
        }
    }

    /// Links a new story to those in which agents noticed what it is about, and takes the
    /// notes off the list. Both can happen twice. Returns those that it is linked to.
    pub(super) async fn finish_noticed(
        &self,
        account: &Account,
        draft: &Draft,
        id: &IssueId,
        lacks: &mut Vec<String>,
    ) -> Vec<StoryKey> {
        let Some(NoticedPart { notes, stories }) = draft.noticed.clone() else {
            return Vec::new();
        };
        let mut linked = Vec::new();
        for story in stories {
            let (id, to) = (id.clone(), story.clone());
            let call = self.ask_jira(account, async move |jira| jira.relate(&id, &to).await);
            match call.await {
                Ok(()) => linked.push(story),
                Err(why) => {
                    let story = named(std::slice::from_ref(&story));
                    lacks.push(format!("It isn't linked to {story}: {why}"));
                }
            }
        }
        let which = if notes.len() == 1 {
            "Its note is"
        } else {
            "Its notes are"
        };
        let away = NoticedPutAway {
            noticed: notes,
            gaps: Vec::new(),
        };
        if let Err(why) = self.put_noticed_away(away).await {
            lacks.push(format!("{which} still in :noticed: {why}"));
        }
        linked
    }
}

impl State {
    /// The draft that the user has begun with one of these notes.
    fn draft_with(&self, account: &Account, notes: &[NoticedId]) -> Option<Uuid> {
        let has = |draft: &Draft| {
            let part = draft.noticed.as_ref();
            draft.account == *account
                && part.is_some_and(|part| part.notes.iter().any(|note| notes.contains(note)))
        };
        let mut open = self.new_stories.open.iter().map(|entry| &entry.draft);
        open.find(|draft| has(draft)).map(|draft| draft.id)
    }
}

/// Why this account can't have a story of the note: there, its key is another story or none.
fn of_other_site(note: &Noticed, account: &Account) -> Option<String> {
    let here = account
        .as_ref()
        .map(|account| account.site.to_ascii_lowercase());
    if note.from.site == here {
        return None;
    }
    let there = note.from.site.as_deref();
    let there = there.map_or_else(|| "another Jira".into(), crate::clean::clean);
    Some(format!(
        "The agent noticed this while it worked on a story of {there}, and you aren't logged in \
         there now. Log in there first, or write the story with :new on another screen."
    ))
}

fn too_many(left_out: usize) -> Option<String> {
    match left_out {
        0 => None,
        1 => Some("1 more note doesn't fit into this story, so it stays in :noticed.".into()),
        count => Some(format!(
            "{count} more notes don't fit into this story, so they stay in :noticed."
        )),
    }
}

/// What becomes of the notes of this draft.
pub(super) fn notice(draft: &Draft) -> Option<String> {
    let NoticedPart { notes, stories } = draft.noticed.as_ref()?;
    let notes = if notes.len() == 1 {
        "the note goes"
    } else {
        "the notes go"
    };
    Some(format!(
        "Once Jira has this story, it is linked to {}, and {notes} from :noticed.",
        named(stories)
    ))
}
