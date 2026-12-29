//! A change that an AI has written. It is kept like one of the user, but no part of it
//! goes to Jira before the user has seen in that window what it changes.

use uuid::Uuid;

use super::compare::changes;
use super::desk::{Agreed, EditEntry, Words};
use super::open::new_edit;
use super::{Account, Engine, page};
use crate::ai::{Improved, LONGEST_TO_IMPROVE};
use crate::domain::{IssueId, OpenStory, StoryAnswer, StoryInput, StoryKey, TEXT, TITLE};
use crate::story_draft::StoryEdit;

const SAVE_IT: &str = "Save this in Jira?";

/// What an AI made of a story.
pub(in crate::engine) struct ByAi {
    /// As the AI got it.
    pub story: OpenStory,
    pub improved: Improved,
    pub program: &'static str,
    /// What the user has to know about it.
    pub remarks: Vec<String>,
}

impl Engine {
    /// The story as it is now, if an AI may rewrite it.
    pub(in crate::engine) async fn story_to_improve(
        &self,
        account: &Account,
        key: &StoryKey,
        has_note: bool,
    ) -> Result<OpenStory, String> {
        let story = self.fresh_story(account, key).await;
        let story = story.map_err(|error| error.to_string())?;
        let key = &story.key;
        if self.has_change(&story.id, account) {
            return Err(format!(
                "{key} has a change that isn't in Jira yet. Edit it to save that or to throw it \
                 away, and then ask again."
            ));
        }
        if let Some(why) = story.locked.get(TEXT) {
            return Err(format!("The description of {key} can't be changed. {why}"));
        }
        let text = story.input().text;
        if text.trim().is_empty() && !has_note {
            return Err(format!(
                "{key} has no description yet. Say what it's about, such as :improve customers \
                 want to pay by card."
            ));
        }
        if text.chars().count() > LONGEST_TO_IMPROVE {
            return Err(format!(
                "The description of {key} is too long for this: an AI gets at most \
                 {LONGEST_TO_IMPROVE} characters."
            ));
        }
        Ok(story)
    }

    fn has_change(&self, story: &IssueId, account: &Account) -> bool {
        self.lock().edits.unsaved(story, account).is_some()
    }

    /// `None` if it changes nothing. The change is on disk before anybody is asked: it
    /// was paid for.
    pub(in crate::engine) async fn keep_improved(
        &self,
        client: Uuid,
        account: &Account,
        by_ai: ByAi,
    ) -> Option<StoryAnswer> {
        let ByAi {
            story,
            improved,
            program,
            remarks,
        } = by_ai;
        let is_title_locked = story.locked.contains_key(TITLE);
        let edit = new_edit(account, story);
        let title = if is_title_locked {
            edit.input.title.clone()
        } else {
            improved.title
        };
        let edit = StoryEdit {
            input: StoryInput {
                title,
                text: improved.text,
                ..edit.input
            },
            ai: Some(program.into()),
            ..edit
        };
        if !edit.is_changed() {
            return None;
        }
        // The user can have begun one of their own while the AI wrote.
        let is_second = self.has_change(&edit.story.id, account);
        let saved = self.save_edit(&edit).await;
        let mut entry = EditEntry::new(edit.clone(), Words::after(&saved));
        entry.ask(client, shown(&edit));
        self.change(|state| state.edits.open.push(entry));
        let second = is_second.then(|| {
            format!(
                "You have begun a change of {} meanwhile. It stays, whatever you say here.",
                edit.story.key
            )
        });
        let notes: Vec<String> = saved
            .err()
            .into_iter()
            .chain(second)
            .chain(remarks)
            .collect();
        Some(StoryAnswer::Improved {
            question: question(&edit, &notes),
            page: Box::new(page(&edit, notes)),
        })
    }
}

/// What the user has to see before this edit may go to Jira. `agreed` is what they
/// said yes to in their window.
pub(super) fn unseen_change(edit: &StoryEdit, agreed: &Agreed) -> Option<(Agreed, String)> {
    let is_seen = agreed.shown.as_deref() == Some(&edit.input);
    (edit.ai.is_some() && !is_seen).then(|| (shown(edit), question(edit, &[])))
}

fn shown(edit: &StoryEdit) -> Agreed {
    Agreed {
        shown: Some(Box::new(edit.input.clone())),
        ..Agreed::default()
    }
}

fn question(edit: &StoryEdit, notes: &[String]) -> String {
    let key = &edit.story.key;
    let who = edit.ai.as_deref().unwrap_or("An AI");
    let service = key.service();
    let what = service.says("This would change in Jira:");
    let first = format!("{who} has rewritten {key}. {what}");
    let notes = notes.iter().map(|note| format!("{note}\n"));
    let notes: String = notes.collect();
    format!(
        "{notes}{first}\n\n{}\n\n{}",
        changes(edit),
        service.says(SAVE_IT)
    )
}
