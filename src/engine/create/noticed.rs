//! Stories that are made of what agents noticed outside of their own.

use uuid::Uuid;

use super::desk::Entry;
use super::{Account, Engine, naming_fields, page};
use crate::domain::noticed::{
    Noticed, NoticedId, NoticedPart, NoticedPutAway, NoticedStory, named,
};
use crate::domain::{IssueId, StoryAnswer, StoryKey, StoryService};
use crate::engine::state::State;
use crate::ports::PortError;
use crate::story_draft::Draft;

const GONE: &str = "This note isn't in :noticed any more. It was put away, or it is a story now.";

impl Engine {
    /// The form of a new story with these notes above the template. Nothing is on disk or in
    /// Jira before the user has changed or sent it.
    pub(super) async fn start_from_noticed(
        &self,
        account: &Account,
        wanted: &[NoticedId],
    ) -> Result<StoryAnswer, String> {
        let all = self.book().call(|store| store.noticed()).await;
        let begun = self.lock().draft_with(account, wanted, &[]);
        if let Some(id) = begun {
            // Those that were put away meanwhile are nowhere any more.
            let is_there = |id: &&NoticedId| {
                let all = all.as_ref().map(|all| &all.items);
                all.map_or(true, |all| all.iter().any(|note| note.id() == **id))
            };
            let there: Vec<_> = wanted.iter().filter(is_there).copied().collect();
            return self.open_noticed(account, id, &there).await;
        }
        let all = all.map_err(|why| why.to_string())?.items;
        let find = |id: &NoticedId| all.iter().find(|note| note.id() == *id).cloned();
        let notes: Vec<Noticed> = wanted.iter().filter_map(find).collect();
        if let Some(why) = notes.iter().find_map(|note| of_other_site(note, account)) {
            return Err(why);
        }
        let story = NoticedStory::of(&notes).ok_or(GONE)?;
        let form = self.form(account, None, None).await;
        let form = form.map_err(|error| error.to_string())?;
        let (template, mut said) = self.template(account, &form).await?;
        let draft = Draft::of_noticed(&story, account.as_ref());
        let draft = draft.placed(&form.project, &form.kind, &template);
        let draft = naming_fields(&draft, &form);
        said.extend(too_many(story.left_out));
        let page = page(&draft, form, said, false);
        let there: Vec<_> = notes.iter().map(Noticed::id).collect();
        // Another window can have begun one meanwhile.
        let begun = {
            let mut state = self.lock();
            let begun = state.draft_with(account, wanted, &story.part.notes);
            if begun.is_none() {
                let entry = Entry::new(draft, Some(template.text));
                state.new_stories.open.push(entry);
            }
            begun
        };
        match begun {
            Some(id) => self.open_noticed(account, id, &there).await,
            None => Ok(StoryAnswer::Page(Box::new(page))),
        }
    }

    /// Opens this draft for a row with these notes, and says how many of them it lacks.
    async fn open_noticed(
        &self,
        account: &Account,
        id: Uuid,
        row: &[NoticedId],
    ) -> Result<StoryAnswer, String> {
        let mut answer = self.open_story(account, id).await?;
        if let StoryAnswer::Page(page) = &mut answer {
            let part = page.noticed.as_ref();
            let has = |id: &NoticedId| part.is_some_and(|part| part.notes.contains(id));
            let lacks = row.iter().filter(|id| !has(id)).count();
            page.notes.extend(not_in_draft(lacks));
        }
        Ok(answer)
    }

    /// Links a new story to those in which agents noticed what it is about, and takes the
    /// notes off the list. Both can happen twice. Returns those that it is linked to, or
    /// `None` if the rest has to wait: then the notes stay, and the draft has to stay too.
    pub(super) async fn finish_noticed(
        &self,
        account: &Account,
        draft: &Draft,
        id: &IssueId,
        lacks: &mut Vec<String>,
    ) -> Option<Vec<StoryKey>> {
        let Some(NoticedPart { notes, stories }) = draft.noticed.clone() else {
            return Some(Vec::new());
        };
        let mut linked = Vec::new();
        for (at, story) in stories.iter().enumerate() {
            let name = named(std::slice::from_ref(story));
            match self.link(account, id, story).await {
                Ok(()) => linked.push(story.clone()),
                Err(Unlinked::Surely(why)) => {
                    lacks.push(format!("It isn't linked to {name}: {why}"));
                }
                Err(Unlinked::Perhaps(why)) => {
                    lacks.push(format!(
                        "It's unclear whether it is linked to {name}: {why}"
                    ));
                }
                Err(Unlinked::Waits) => {
                    let names = named(&stories[at..]);
                    lacks.push(format!(
                        "It isn't linked to {names} yet. cruisectl does that once it can."
                    ));
                    return None;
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
        Some(linked)
    }

    /// Jira keeps the same link only once, so it is sent again if the first answer got lost.
    async fn link(&self, account: &Account, id: &IssueId, to: &StoryKey) -> Result<(), Unlinked> {
        let mut is_lost = false;
        loop {
            let (id, to) = (id.clone(), to.clone());
            let call = self.ask_jira(account, async move |jira| jira.relate(&id, &to).await);
            let Err(why) = call.await else {
                return Ok(());
            };
            if self.has_to_wait(account, &why) {
                return Err(Unlinked::Waits);
            }
            let was_lost = is_lost;
            is_lost |= matches!(why, PortError::NoAnswer(_) | PortError::Other(_));
            if was_lost || !is_lost {
                let why = why.to_string();
                return Err(if is_lost {
                    Unlinked::Perhaps(why)
                } else {
                    Unlinked::Surely(why)
                });
            }
        }
    }

    /// Whether nothing can be sent for this account now, whatever it is.
    fn has_to_wait(&self, account: &Account, why: &PortError) -> bool {
        let state = self.lock();
        let is_cut_off = matches!(why, PortError::Offline | PortError::NotConnected { .. });
        state.stop.is_on || state.whose.account != *account || is_cut_off || why.closes_service()
    }
}

/// Why a new story isn't linked to another one.
enum Unlinked {
    Surely(String),
    /// An answer got lost.
    Perhaps(String),
    /// It can still be done later.
    Waits,
}

impl State {
    /// The draft that the user has written about one of these notes, or a form that has
    /// exactly the notes of `fresh`: nobody has written in that one, but two windows can show
    /// it. Another such form is out of date, or it has less than the user wants now.
    fn draft_with(
        &self,
        account: &Account,
        notes: &[NoticedId],
        fresh: &[NoticedId],
    ) -> Option<Uuid> {
        let has = |entry: &&Entry| {
            let is_it = |part: &NoticedPart| {
                if entry.is_kept {
                    part.notes.iter().any(|note| notes.contains(note))
                } else {
                    part.notes == fresh
                }
            };
            entry.draft.account == *account && entry.draft.noticed.as_ref().is_some_and(is_it)
        };
        let found = self.new_stories.open.iter().find(has);
        found.map(|entry| entry.draft.id)
    }
}

/// Why this account can't have a story of the note: there, its key is another story or none.
/// A work without a story belongs to no Jira, so nothing speaks against its notes.
fn of_other_site(note: &Noticed, account: &Account) -> Option<String> {
    let here = account
        .as_ref()
        .map(|account| account.site.to_ascii_lowercase());
    if note.from.site == here || note.from.story.own_task().is_some() {
        return None;
    }
    let there = note.from.site.as_deref().unwrap_or("another Jira");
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

fn not_in_draft(lacks: usize) -> Option<String> {
    match lacks {
        0 => None,
        1 => Some("1 more note of this row isn't in this draft, so it stays in :noticed.".into()),
        count => Some(format!(
            "{count} more notes of this row aren't in this draft, so they stay in :noticed."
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
    let linked = if stories.is_empty() {
        String::new()
    } else {
        format!(" it is linked to {}, and", named(stories))
    };
    let service = StoryService::of(draft.account.as_ref()).name();
    Some(format!(
        "Once {service} has this story,{linked} {notes} from :noticed."
    ))
}
