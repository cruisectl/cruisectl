//! Gives a new story what Jira doesn't take with it, and ends its draft.

use std::time::Duration;

use tokio::time::sleep;
use uuid::Uuid;

use super::super::sync::Round;
use super::super::text::one_line;
use super::desk::{LAG, on_disk};
use super::known::unsaved;
use super::{Account, Engine};
use crate::domain::noticed::named;
use crate::domain::{Created, IssueId, StoryAnswer, StoryKey, StoryService};
use crate::ports::{Moving, PortError, SprintMove};
use crate::story_draft::{Draft, Finished, OnlyLinks, Removal};

/// Boards and lists need a moment until they know a new story.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(6),
];

impl Engine {
    /// Gives the story what Jira doesn't take with it. `is_found` means that this
    /// may have happened already. The draft goes last: as long as it's there, a
    /// crash loses nothing.
    pub(super) async fn finish_story(
        &self,
        account: &Account,
        draft: &Draft,
        mark: Uuid,
        created: Created,
        is_found: bool,
    ) -> StoryAnswer {
        let (id, key) = (created.id.clone(), created.key.clone());
        self.lock().recent.note([id.clone()]);
        let left = draft.only_links.clone().filter(|left| left.mark == mark);
        let is_noted = left.is_some();
        let left = match left {
            Some(left) => left,
            None => OnlyLinks {
                mark,
                lacks: self.add_plan(account, draft, &created, is_found).await,
            },
        };
        let noted = if is_noted || draft.noticed.is_none() {
            draft.clone()
        } else {
            self.note_only_links(account, draft, &left).await
        };
        let (draft, mut lacks) = (&noted, left.lacks);
        let Some(linked) = self.finish_noticed(account, draft, &id, &mut lacks).await else {
            // With its draft, the next look finds the story and does the rest.
            return partly(&key, &lacks);
        };
        let kept = self.story_is_there(account, draft, mark, &key).await;
        lacks.extend(kept);
        let result = if lacks.is_empty() {
            "ok"
        } else {
            "created, but not all of it"
        };
        self.log_story_as(draft, &key.0, result);
        self.check_jira().await;
        if lacks.is_empty() {
            return StoryAnswer::Done(if linked.is_empty() {
                format!("Created {key}.")
            } else {
                format!("Created {key} and linked it to {}.", named(&linked))
            });
        }
        partly(&key, &lacks)
    }

    /// Sets the estimate and the sprint that the user planned. Returns what the story
    /// lacks of the draft.
    async fn add_plan(
        &self,
        account: &Account,
        draft: &Draft,
        created: &Created,
        is_found: bool,
    ) -> Vec<String> {
        let Created {
            id,
            key,
            left_out,
            has_estimate,
        } = created;
        let mut lacks = Vec::new();
        if !left_out.is_empty() {
            lacks.extend(left_behind(account, draft, left_out));
        }
        // Only for a found story, somebody may know better by now.
        let there = if is_found && self.check_jira().await == Round::Worked {
            let state = self.lock();
            let story = state.board.stories.iter().find(|story| story.key == *key);
            story.map(|story| (story.points, story.sprint))
        } else {
            None
        };
        let (points, sprint) = there.unwrap_or_default();
        if let Some(estimate) = draft.estimate.filter(|_| !has_estimate && points.is_none())
            && let Err(why) = self.estimate(account, id, estimate).await
        {
            lacks.push(format!("The estimate wasn't saved: {why}"));
        }
        if let Some(target) = draft.sprint.filter(|_| sprint.is_none())
            && let Err(why) = self.plan(account, id, key, target).await
        {
            let name = self.lock().board.list_name(Some(target));
            lacks.push(format!("It isn't in {name}: {why}"));
        }
        lacks
    }

    async fn estimate(&self, account: &Account, id: &IssueId, points: f32) -> Result<(), String> {
        patiently(|| {
            let id = id.clone();
            let call = self.ask_jira(account, async move |jira| jira.estimate(&id, points).await);
            async {
                call.await.map_err(|error| match error {
                    PortError::NotYet(why) => Failed::Perhaps(why),
                    error => Failed::of(&error),
                })
            }
        })
        .await
    }

    /// Puts the new story at the end of the sprint, like any other one.
    async fn plan(
        &self,
        account: &Account,
        id: &IssueId,
        key: &StoryKey,
        sprint: u64,
    ) -> Result<(), String> {
        let change = SprintMove {
            stories: vec![Moving {
                id: id.clone(),
                key: key.clone(),
                expected: None,
            }],
            to: Some(sprint),
        };
        patiently(|| {
            let change = change.clone();
            let call = self.ask_jira(account, async move |jira| {
                let planned = jira.set_sprint(&change).await;
                planned.map_err(|failed| failed.error)
            });
            async {
                match call.await {
                    Ok(refused) => match refused.into_iter().next() {
                        Some(refusal) => Err(Failed::Perhaps(refusal.why)),
                        None => Ok(()),
                    },
                    // Jira may only not know the story yet, and nothing was
                    // changed.
                    Err(PortError::NotYet(why) | PortError::Refused(why)) => {
                        Err(Failed::Perhaps(why))
                    }
                    Err(error) => Err(Failed::of(&error)),
                }
            }
        })
        .await
    }

    /// The draft has done its duty. Returns what to say if some of it is left.
    async fn story_is_there(
        &self,
        account: &Account,
        draft: &Draft,
        mark: Uuid,
        key: &StoryKey,
    ) -> Option<String> {
        let desk = self.desk()?;
        let (store, on_screen) = (desk.store.clone(), draft.clone());
        let finished = Finished::new(draft, mark, key.clone(), desk.store.now());
        // First, so that no window can take the draft for a new one.
        self.lock().new_stories.finished.push(finished.clone());
        let removed = on_disk(move || {
            let remembered = store.remember(&finished).map_err(|error| unsaved(&error));
            (remembered, store.created(&on_screen, mark))
        })
        .await;
        let (remembered, removed) = match removed {
            Ok((remembered, removed)) => (remembered, Ok(removed)),
            Err(why) => (Err(why.clone()), Err(why)),
        };
        if let Err(why) = remembered {
            self.show_unsaved_list(&why);
        }
        let (kept, problem) = match removed {
            Ok(Ok(Removal::Gone)) => ([None, None], None),
            Ok(Ok(Removal::Kept { kept, other })) => {
                let text = "What was typed since is a draft of its own now.";
                ([kept, other], Some(text.to_string()))
            }
            Ok(Err(error)) => ([None, None], Some(error.to_string())),
            Err(why) => ([None, None], Some(why)),
        };
        self.change(|state| {
            if state.whose.account == *account {
                state.new_stories.arrive(draft, key.clone());
            } else {
                state.new_stories.end(draft.id);
            }
            for draft in kept {
                state.take_draft(draft.map(|draft| *draft));
            }
        });
        // Something may have been in an editor all the time.
        self.gather_texts().await;
        let engine = self.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = sleep(LAG) => engine.change(|state| state.new_stories.forget_old()),
                () = engine.wait_for_stop() => {}
            }
        });
        problem
    }
}

fn partly(key: &StoryKey, lacks: &[String]) -> StoryAnswer {
    let lacks = one_line(&lacks.join(" "));
    StoryAnswer::Failed(format!("{key} was created, but not all of it. {lacks}"))
}

/// Why something wasn't added to a new story.
enum Failed {
    /// It may work in a moment.
    Perhaps(String),
    /// To try again would not help, or could undo what someone else did since.
    Surely(String),
}

impl Failed {
    fn of(error: &PortError) -> Self {
        Self::Surely(match error {
            PortError::NoAnswer(_) | PortError::Other(_) => {
                format!("{error} It's unclear whether this worked.")
            }
            _ => error.to_string(),
        })
    }
}

/// Tries this until it works, or until Jira had enough time.
async fn patiently<F>(attempt: impl Fn() -> F) -> Result<(), String>
where
    F: Future<Output = Result<(), Failed>>,
{
    let mut pauses = PAUSES.into_iter();
    loop {
        match attempt().await {
            Ok(()) => return Ok(()),
            Err(Failed::Surely(why)) => return Err(why),
            Err(Failed::Perhaps(why)) => match pauses.next() {
                Some(pause) => sleep(pause).await,
                None => return Err(why),
            },
        }
    }
}

/// What to say about the fields that the story didn't get.
fn left_behind(account: &Account, draft: &Draft, ids: &[String]) -> Vec<String> {
    if StoryService::of(account.as_ref()) == StoryService::Jira {
        let names = names_of(draft, ids);
        return vec![format!(
            "{} has no {names}, so that stayed behind.",
            draft.kind
        )];
    }
    let (project, fields): (Vec<_>, Vec<_>) = ids.iter().cloned().partition(|id| id == "project");
    let project = (!project.is_empty()).then(|| {
        "It isn't on your Project: your login can't change that, or GitHub didn't do it. Add it \
         on GitHub."
            .to_string()
    });
    let fields = (!fields.is_empty()).then(|| {
        let names = names_of(draft, &fields);
        format!("GitHub didn't take this: {names}. Your login may not be allowed to set it.")
    });
    fields.into_iter().chain(project).collect()
}

/// What stayed behind, by the names that the form showed for it.
fn names_of(draft: &Draft, ids: &[String]) -> String {
    let name = |id: &String| match (draft.names.get(id), id.as_str()) {
        (Some(name), _) => name.clone(),
        (None, "labels") => "labels".into(),
        (None, "parent") => "epic".into(),
        (None, "type") => "type".into(),
        (None, _) => "field for one of the values".into(),
    };
    ids.iter().map(name).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::account_on_github;
    use crate::story_draft::Template;

    #[test]
    fn an_issue_that_is_not_on_its_project_says_so() {
        let draft = Draft::new("shop/pay", "Bug", &Template::default());
        let ids = ["project", "type"].map(String::from);
        let account = Some(account_on_github());

        let said = left_behind(&account, &draft, &ids);

        let [fields, project] = &said[..] else {
            panic!("{said:?}");
        };
        assert!(
            fields.starts_with("GitHub didn't take this: type."),
            "{fields}"
        );
        assert!(project.starts_with("It isn't on your Project"), "{project}");
        assert_eq!(left_behind(&account, &draft, &ids[..1]).len(), 1);
    }
}
