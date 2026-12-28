//! The setup that a repo suggests: whether the form has to show one, and what the user said to
//! it. A yes writes the command into the settings, and only what is there ever runs. So nothing
//! that the repo changes later can run without another yes.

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

    /// Before anything else of a start. After an error, nothing may start.
    pub(in crate::engine::hosting) async fn take_setup_answer(
        &self,
        host: &Host,
        (repo, story): (&str, &StoryKey),
        answer: Option<&SetupAnswer>,
    ) -> Result<(), String> {
        let (setup, instead_of) = match answer {
            None => return Ok(()),
            Some(SetupAnswer::Never) => {
                self.remember_setup(SavedSetupAnswer::new(repo, None)).await;
                return Ok(());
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
        // Before the settings have it: after a crash in between, the suggestion just comes
        // again. The other way round, the command would pass for one of the user, and nobody
        // would tell them about a new one.
        let taken = Some(setup.command.clone());
        self.remember_setup(SavedSetupAnswer::new(repo, taken))
            .await;
        match on_disk(move || save(&new)).await?? {
            SetupSaved::Yes => Ok(()),
            SetupSaved::Changed => Err(OTHER_SETTINGS.into()),
        }
    }

    /// If that doesn't work, nothing runs that shouldn't: only what is in the settings counts.
    async fn remember_setup(&self, answer: SavedSetupAnswer) {
        let store = self.lock().store.shared();
        let save = move || {
            let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
            store.save_setup_answer(&answer)
        };
        match on_disk(save).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("could not save an answer about a setup: {error}"),
            Err(why) => tracing::warn!("could not save an answer about a setup: {why}"),
        }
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
    let taken = answer.map(|answer| &answer.taken);
    match &repo.prepare.setup {
        None => taken != Some(&None),
        now => taken == Some(now),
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
    match (&idea, now) {
        (_, None) => idea,
        // The user has a setup that works, so only another command is news.
        (Some(SetupIdea::Command(setup)), Some(now)) if setup.command != now => idea,
        _ => None,
    }
}
