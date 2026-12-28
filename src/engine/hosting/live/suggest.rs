//! The setup that a repo suggests: whether the form has to show one, and what the user said to
//! it. A yes writes the command into the settings, and only what is there ever runs. So another
//! command of the repo needs another yes. What the command itself calls doesn't: a script of the
//! repo can change without a question, as with a setup that the user wrote.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::timeout;

use crate::config::edit::SetupSaved;
use crate::config::{Config, RepoConfig};
use crate::domain::{SetupAnswer, SetupIdea, StoryKey};
use crate::engine::Engine;
use crate::engine::create::on_disk;
use crate::engine::hosting::Host;
use crate::engine::hosting::requests::repo_for;
use crate::ports::{GitHub, PortError};
use crate::store::SavedSetupAnswer;

/// The user waits for the form.
const PATIENCE: Duration = Duration::from_secs(4);

const SLOW: &str = "GitHub didn't answer in time.";
/// For the user, behind why nothing has started.
pub(in crate::engine::hosting) const SAVED: &str = "Your settings have the setup of the repo now, \
     and it runs for all of its stories. If you don't want that, take it out there.";
const NOT_REMEMBERED: &str = "The database can't be written, so your settings stay as they were \
     and nothing has started. Try again in a moment.";
const CANNOT_SAVE: &str = "The setup can't be saved in your settings here. Add it there yourself.";
const OTHER_SETTINGS: &str =
    "Your settings changed, so no agent has started. Look at the story again first.";

/// A yes, for the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::engine) struct NewSetup {
    /// Of the repo, as the settings have it.
    pub folder: PathBuf,
    /// What the user saw there.
    pub instead_of: Option<String>,
    pub command: String,
}

/// Writes it into the settings. The error is for the user.
pub(in crate::engine) type SaveSetup =
    Arc<dyn Fn(&NewSetup) -> Result<SetupSaved, String> + Send + Sync>;

impl Engine {
    /// Asks GitHub about all of these repos that have no setup of the user, at the same time.
    /// Each idea comes with the place of its repo in the list.
    pub(super) async fn setup_ideas(
        &self,
        host: &Host,
        story: &StoryKey,
        repos: &[String],
    ) -> Vec<(usize, SetupIdea)> {
        // Without them, the offer has said so already.
        let Ok((config, _)) = host.settings.read(false).await else {
            return Vec::new();
        };
        let answers = self.setup_answers().await;
        let mut looks = JoinSet::new();
        for (at, name) in repos.iter().cloned().enumerate() {
            let Some(of) = repo_for(&config, &name, story) else {
                continue;
            };
            let answer = answers.iter().find(|answer| answer.is_about(&name));
            if !asks(of, answer) {
                continue;
            }
            let github = self.ports().github.clone();
            let now = of.prepare.setup.clone();
            looks.spawn(async move { (at, idea_for(&*github, &name, now.as_deref()).await) });
        }
        let found = looks.join_all().await.into_iter();
        found.filter_map(|(at, idea)| Some((at, idea?))).collect()
    }

    /// Without those that can't be read, since then the suggestion just comes again.
    async fn setup_answers(&self) -> Vec<SavedSetupAnswer> {
        let store = self.lock().store.shared();
        let load = move || {
            let store = store.lock().unwrap_or_else(PoisonError::into_inner);
            store.load().map(|loaded| loaded.items)
        };
        match on_disk(load).await {
            Ok(Ok(answers)) => answers,
            Ok(Err(error)) => {
                tracing::warn!("could not load the answers about setups: {error}");
                Vec::new()
            }
            Err(why) => {
                tracing::warn!("could not load the answers about setups: {why}");
                Vec::new()
            }
        }
    }

    /// The last step before the setup runs or the story is handed over, so that a start that is
    /// refused for another reason changes no settings. After an error, nothing may start.
    /// Returns whether the settings have the setup of the answer now.
    pub(in crate::engine::hosting) async fn take_setup_answer(
        &self,
        host: &Host,
        (repo, story): (&str, &StoryKey),
        answer: Option<&SetupAnswer>,
    ) -> Result<bool, String> {
        let (setup, instead_of) = match answer {
            None => return Ok(false),
            Some(SetupAnswer::Never) => {
                // If it gets lost, the suggestion just comes again.
                let _ = self.remember_setup(SavedSetupAnswer::new(repo, None)).await;
                return Ok(false);
            }
            Some(SetupAnswer::Use { setup, instead_of }) => (setup, instead_of),
        };
        // Nobody can have agreed to what they couldn't see.
        if !setup.can_be_shown() {
            return Err(OTHER_SETTINGS.into());
        }
        let (config, _) = host.settings.read(true).await?;
        let new = NewSetup {
            folder: folder_of(&config, repo, story)?,
            instead_of: instead_of.clone(),
            command: setup.command.clone(),
        };
        let save = host.save_setup.clone().ok_or(CANNOT_SAVE)?;
        let answers = self.setup_answers().await;
        let last = answers.iter().find(|answer| answer.is_about(repo));
        let taken = SavedSetupAnswer::new(repo, Some(setup.command.clone()));
        // Whatever ends this in between: either command in the settings is known as one of the
        // repo. Otherwise it would pass for one of the user, and nobody would tell them about a
        // new one.
        let both = taken.clone().after(last, instead_of.as_deref());
        if !self.remember_setup(both).await {
            return Err(NOT_REMEMBERED.into());
        }
        match on_disk(move || save(&new)).await?? {
            SetupSaved::Yes => {
                self.remember_setup(taken).await;
                Ok(true)
            }
            SetupSaved::Changed => Err(OTHER_SETTINGS.into()),
        }
    }

    /// Whether that worked.
    async fn remember_setup(&self, answer: SavedSetupAnswer) -> bool {
        let store = self.lock().store.shared();
        let save = move || {
            let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
            store.save_setup_answer(&answer)
        };
        let why = match on_disk(save).await {
            Ok(Ok(())) => return true,
            Ok(Err(error)) => error.to_string(),
            Err(why) => why,
        };
        tracing::warn!("could not save an answer about a setup: {why}");
        false
    }
}

fn folder_of(config: &Config, repo: &str, story: &StoryKey) -> Result<PathBuf, String> {
    let of = repo_for(config, repo, story);
    of.map(|of| of.path.clone())
        .ok_or_else(|| OTHER_SETTINGS.into())
}

/// Whether a suggestion could be news. What the user has written into the settings counts,
/// unless it is what they took over from the repo.
fn asks(repo: &RepoConfig, answer: Option<&SavedSetupAnswer>) -> bool {
    match &repo.prepare.setup {
        None => answer.is_none_or(|answer| answer.taken.is_some()),
        Some(now) => answer.is_some_and(|answer| answer.took_over(now)),
    }
}

async fn idea_for(github: &dyn GitHub, repo: &str, now: Option<&str>) -> Option<SetupIdea> {
    let idea = match timeout(PATIENCE, github.repo_root(repo)).await {
        Ok(Ok(root)) => SetupIdea::of(&root),
        // Without a login, GitHub was never asked for anything.
        Ok(Err(PortError::NotConnected { .. })) => None,
        Ok(Err(error)) => Some(SetupIdea::Unread(error.to_string())),
        Err(_) => Some(SetupIdea::Unread(SLOW.into())),
    };
    // What they have taken over is no news.
    idea.filter(|idea| match idea {
        SetupIdea::Command(setup) => Some(&*setup.command) != now,
        SetupIdea::Unfit { .. } | SetupIdea::Unread(_) => true,
    })
}
