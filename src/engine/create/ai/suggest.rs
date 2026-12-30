//! Looks for stories that the backlog lacks. Only their titles and a few words
//! come from here; the user picks, and then they are written like any note.

use std::collections::HashSet;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::compare::{Beside, Other};
use super::consent::{Chosen, Purpose};
use super::rules::projects_of;
use super::secrets::ShownSecrets;
use super::verdict::capital;
use super::{Account, AiDesk, Engine, NO_AI, STOPPED, in_background};
use crate::ai::{Answer, Backlog, Choice, Known, Whole, ideas_job, read_ideas};
use crate::domain::{
    AiIdea, AiIdeas, AiTarget, ChecksUnderWay, Likeness, Story, StoryAnswer, StoryKey, plain,
};
use crate::engine::text::STOPPING;

/// With fewer stories and no epic, an AI could only guess.
const FEWEST: usize = 5;
const EXAMPLES: usize = 2;
const TOO_LITTLE: &str = "There is too little here to suggest a story: no epic, and fewer than \
                          five stories. Say in a few words what you need, such as :ai pay by card.";
const TOO_FEW_TO_READ: &str = "Your settings let this AI program read too few of these stories to \
                               suggest one. Look at \"agents\" of your repos, or choose an epic.";
const EMPTY_EPIC: &str = "This epic has neither a title nor a text that an AI could go by. Say in a \
                          few words what you need, such as :ai pay by card.";
const NOTHING: &str = "The AI found nothing useful that is missing here.";
const NO_FORM: &str = "The AI didn't answer as asked. Try again.";

/// An AI that looks for stories now, or that checks some.
pub(in crate::engine) struct Look {
    pub id: Uuid,
    pub cancel: CancellationToken,
    pub kind: LookKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::engine) enum LookKind {
    Ideas,
    Check,
    /// Several checks. It has begun once the user has agreed to their number.
    Checks(Option<ChecksUnderWay>),
    Improve,
    Hints,
    Replies,
    Split,
    Rules,
    Report,
    Slides,
}

/// What a search needs before the AI gets anything.
struct Prepared {
    project: String,
    choice: Choice,
    creates: bool,
    rejected: Vec<String>,
}

/// A story or an epic as Jira has it now.
struct Read {
    text: Whole,
    /// Whose limits count for it.
    projects: Vec<String>,
}

enum Start {
    Go(Prepared),
    /// The user has to say yes first.
    Ask(StoryAnswer),
}

impl Engine {
    /// The user can stop it from the first moment.
    pub(super) async fn suggest(
        &self,
        account: &Account,
        id: Uuid,
        epic: Option<StoryKey>,
        agreed: Option<&AiTarget>,
    ) -> Result<StoryAnswer, String> {
        let cancel = self.begin_look(id, LookKind::Ideas)?;
        let found = self.look_for(account, epic, agreed, &cancel).await;
        self.end_look(id);
        if cancel.is_cancelled() {
            return Err(self.lock().new_stories.why_stopped().into());
        }
        found
    }

    pub(super) fn begin_look(&self, id: Uuid, kind: LookKind) -> Result<CancellationToken, String> {
        let mut state = self.lock();
        if state.new_stories.is_closing || state.stop.is_on {
            return Err(STOPPING.into());
        }
        state.new_stories.no_other_checks(kind)?;
        let cancel = CancellationToken::new();
        let look = Look {
            id,
            cancel: cancel.clone(),
            kind,
        };
        state.new_stories.looks.push(look);
        self.publish(&mut state);
        Ok(cancel)
    }

    pub(super) fn end_look(&self, id: Uuid) {
        self.change(|state| state.new_stories.looks.retain(|look| look.id != id));
    }

    async fn look_for(
        &self,
        account: &Account,
        epic: Option<StoryKey>,
        agreed: Option<&AiTarget>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let preparing = self.prepare(account, ai, epic.as_ref(), agreed);
        let prepared = match unless_stopped(cancel, preparing).await? {
            Start::Go(prepared) => prepared,
            Start::Ask(question) => return Ok(question),
        };
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        let read = async {
            // The board has no epics, so also its title comes from Jira itself.
            match &epic {
                Some(key) => Ok::<_, String>(Some(self.whole(account, key).await?)),
                None => Ok(None),
            }
        };
        let read = unless_stopped(cancel, read).await?;
        // It can have waited for long: the epic and the settings may be others by now.
        let projects = read.as_ref().map(|epic| epic.projects.clone());
        let choosing = self.choose_for_ideas(account, ai, &prepared.project, projects, agreed);
        let prepared = match unless_stopped(cancel, choosing).await? {
            (Chosen::Go { choice, .. }, _) => Prepared { choice, ..prepared },
            (Chosen::Ask(first), _) => return Ok(needs_yes(first)),
        };
        let read = read.map(|epic| epic.text);
        let looking = self.find_ideas(account, ai, (epic.as_ref(), read), &prepared, cancel);
        let ideas = looking.await?;
        if ideas.is_empty() {
            return Ok(StoryAnswer::Done(NOTHING.into()));
        }
        let unread = self.lock().unread_lists();
        let remark = unread.map(|lists| {
            let lists = capital(&lists);
            format!("{lists}, so one of these may exist already.")
        });
        Ok(StoryAnswer::Ideas(AiIdeas {
            epic,
            ideas,
            creates: prepared.creates,
            remark,
        }))
    }

    async fn prepare(
        &self,
        account: &Account,
        ai: &AiDesk,
        epic: Option<&StoryKey>,
        agreed: Option<&AiTarget>,
    ) -> Result<Start, String> {
        if epic.is_none() && self.lock().board.stories.len() < FEWEST {
            return Err(TOO_LITTLE.into());
        }
        let form = self.form(account, None, None).await;
        let project = form.map_err(|error| error.to_string())?.project;
        let epic = epic.map(|key| projects_of(key, key));
        let choosing = self.choose_for_ideas(account, ai, &project, epic, agreed);
        let (choice, creates) = match choosing.await? {
            (Chosen::Go { choice, .. }, creates) => (choice, creates),
            (Chosen::Ask(first), _) => return Ok(Start::Ask(needs_yes(first))),
        };
        Ok(Start::Go(Prepared {
            rejected: ai.rejected(account, &project).await,
            creates,
            project,
            choice,
        }))
    }

    /// Which AI looks for new stories of this project, and whether a finished one goes to Jira
    /// without a question. The limits of the projects of the epic count too.
    async fn choose_for_ideas(
        &self,
        account: &Account,
        ai: &AiDesk,
        project: &str,
        epic: Option<Vec<String>>,
        agreed: Option<&AiTarget>,
    ) -> Result<(Chosen, bool), String> {
        let desk = self.desk().ok_or(NO_AI)?;
        let rules = desk.rules_for_ideas(project, epic.unwrap_or_default());
        let rules = rules.await?;
        // The question hides them.
        let none = ShownSecrets::default();
        let purpose = (project, Purpose::Write);
        let chosen = ai.choose(account, purpose, &rules, agreed, &none).await?;
        Ok((chosen, rules.creates))
    }

    async fn find_ideas(
        &self,
        account: &Account,
        ai: &AiDesk,
        (epic, read): (Option<&StoryKey>, Option<Whole>),
        prepared: &Prepared,
        cancel: &CancellationToken,
    ) -> Result<Vec<AiIdea>, String> {
        let rejected = prepared.rejected.clone();
        let reading = self.backlog(account, (epic, read), prepared);
        let backlog = unless_stopped(cancel, reading).await?;
        // Its examples come from Jira, which can take a while too.
        self.check_same_login(account)?;
        let job = ideas_job(&backlog);
        let reply = ai.programs.run(&prepared.choice, &job, cancel).await;
        let reply = reply.map_err(|error| error.to_string())?;
        let Answer::Checked(value) = reply.answer else {
            return Err(NO_FORM.into());
        };
        let (others, mut keys) = {
            let state = self.lock();
            let keys = state.board.stories.iter().map(|story| story.key.0.clone());
            let keys: HashSet<String> = keys.collect();
            (state.others(Uuid::nil(), account), keys)
        };
        keys.extend(epic.map(|epic| epic.0.clone()));
        let project = prepared.project.clone();
        in_background(move || {
            let ideas = read_ideas(&value, &project, |key| keys.contains(key));
            let ideas = ideas.map_err(|error| error.to_string())?.into_iter();
            let ideas = ideas.filter(|idea| is_wanted(idea, &rejected));
            Ok(ideas.map(|idea| compared(idea, &others)).collect())
        })
        .await?
    }

    /// What the AI sees. Names of people are no part of it.
    async fn backlog(
        &self,
        account: &Account,
        (epic, read): (Option<&StoryKey>, Option<Whole>),
        prepared: &Prepared,
    ) -> Result<Backlog, String> {
        let is_own = |project: &str| project.eq_ignore_ascii_case(&prepared.project);
        let project_of = |story: &Story| story.key.project().unwrap_or_default().to_string();
        let projects: HashSet<String> = {
            let state = self.lock();
            let projects = state.board.stories.iter().map(project_of);
            projects.filter(|project| !is_own(project)).collect()
        };
        let desk = self.desk().ok_or(NO_AI)?;
        let readable = desk.readable(&prepared.choice, projects).await?;
        let may_read = |story: &&Story| {
            let project = project_of(story);
            is_own(&project) || readable.contains(&project)
        };
        let (stories, others, examples) = {
            let state = self.lock();
            let all = state.board.stories.iter().filter(may_read);
            let is_in = |story: &&Story| epic.is_some() && story.epic.as_ref() == epic;
            let (stories, others): (Vec<&Story>, Vec<&Story>) = all.partition(is_in);
            let list = if stories.is_empty() {
                &others
            } else {
                &stories
            };
            let whole = list.iter().filter(|story| story.sub_task_of.is_none());
            let examples = whole.take(EXAMPLES).map(|story| story.key.clone());
            let examples: Vec<_> = examples.collect();
            let known = |list: &[&Story]| list.iter().map(|story| known(story)).collect::<Vec<_>>();
            (known(&stories), known(&others), examples)
        };
        if epic.is_none() && stories.len() + others.len() < FEWEST {
            return Err(TOO_FEW_TO_READ.into());
        }
        let is_blank = |text: &str| text.trim().is_empty();
        if read
            .as_ref()
            .is_some_and(|epic| is_blank(&epic.title) && is_blank(&epic.text))
        {
            return Err(EMPTY_EPIC.into());
        }
        let mut shown = Vec::new();
        for key in examples {
            // They only show the style, so it works without them.
            let Ok(example) = self.whole(account, &key).await else {
                continue;
            };
            let others = example.projects.into_iter().filter(|one| !is_own(one));
            let others: HashSet<String> = others.collect();
            let wanted = others.len();
            if desk.readable(&prepared.choice, others).await?.len() == wanted {
                shown.push(example.text);
            }
        }
        Ok(Backlog {
            epic: read,
            stories,
            others,
            examples: shown,
            rejected: prepared.rejected.clone(),
        })
    }

    async fn whole(&self, account: &Account, key: &StoryKey) -> Result<Read, String> {
        let asked = key.clone();
        let details = self.ask_jira(account, async move |jira| jira.details(&asked, None).await);
        let details = details.await.map_err(|error| error.to_string())?;
        Ok(Read {
            projects: projects_of(key, &details.key),
            text: Whole {
                text: plain(&details.description),
                title: details.title,
            },
        })
    }
}

/// Only for work that can be left at any point.
pub(super) async fn unless_stopped<T, E: From<&'static str>>(
    cancel: &CancellationToken,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(STOPPED.into()),
        done = work => done,
    }
}

fn known(story: &Story) -> Known {
    Known {
        key: story.key.clone(),
        title: story.title.clone(),
        status: story.status.name.clone(),
    }
}

fn is_wanted(idea: &AiIdea, rejected: &[String]) -> bool {
    let mut rejected = rejected.iter();
    !rejected.any(|title| Likeness::of(title, &idea.title).is_same())
}

/// We compare the titles, since an AI may miss a story or hide it.
fn compared(idea: AiIdea, others: &[Other]) -> AiIdea {
    let Beside { same, close } = Beside::of(&idea.title, others);
    let similar = same.or(close).map(|other| other.plain());
    AiIdea { similar, ..idea }
}
