//! The works with what this computer has for them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::answers::Here;
use super::checks::RepoChecks;
use super::finished::FinishedLooks;
use super::folders::{Beside, GitFolders};
use super::live::{Live, NewSetup, SaveSetup, SaveYes, Yes};
use super::sources::Now;
use super::{Host, ReadSettings};
use crate::agent::{Runner, not_alone};
use crate::config::edit::{allow_agent, save_setup};
use crate::config::{Config, explain};
use crate::engine::Engine;
use crate::engine::works::{Clock, FolderHands, Outside, Pictures, RealClock, ReasonTurn, Words};
use crate::paths::Paths;
use crate::ports::FewHands;
use crate::secrets::Hidden;

impl Host {
    /// Nothing begins by itself: only the works go on that the user has started.
    /// `hidden` has the logins that nobody else may read.
    pub fn of_computer(engine: &Engine, paths: &Paths, hidden: Hidden) -> Self {
        let runner = Arc::new(Runner::new(&paths.data_dir, environment()));
        let (file, flags) = (paths.config_file.clone(), paths.profile.flags());
        let settings = settings_in(file, flags);
        let folders = GitFolders::new(&paths.data_dir, runner.clone(), settings.clone());
        let parts = Parts {
            runner,
            folders,
            settings,
            hidden,
            clock: Arc::new(RealClock),
        };
        let host = Self::put_together(engine, &paths.data_dir, parts);
        let host = host.saving_setups(saver_of(paths.config_file.clone()));
        host.saving_yes(yes_saver_of(paths.config_file.clone()))
    }

    /// Everything that the works use, one part connected to the other.
    fn put_together(engine: &Engine, data_dir: &Path, parts: Parts) -> Self {
        let Parts {
            runner,
            folders,
            settings,
            hidden,
            clock,
        } = parts;
        let folders = Arc::new(Beside::new(folders));
        let live = Live::new(folders.clone(), runner.clone(), data_dir);
        let checks = RepoChecks::new(folders.clone());
        let (aside, merges) = (folders.clone(), folders.clone());
        let (finished, changed) = (folders.clone(), folders.clone());
        let guides = folders.clone();
        let folders: Arc<dyn FolderHands> = folders;
        let book = Arc::new(engine.book());
        let ports = engine.ports();
        let script = Words {
            sources: Arc::new(Now::new(engine, settings.clone())),
            folders: folders.clone(),
            book: book.clone(),
            github: ports.github.clone(),
            answers: Arc::new(Here::new(engine)),
            clock: clock.clone(),
            hidden,
            reasons: ReasonTurn::default(),
        };
        let seen_clock = clock.clone();
        let outside = Outside {
            runner: runner.clone(),
            folders,
            github: ports.github.clone(),
            hands: Arc::new(FewHands::new(ports.hands.clone())),
            clock,
            script: Arc::new(script),
            book,
            pictures: Arc::new(Pictures::new(data_dir)),
        };
        let host = Self::new(outside, runner, settings);
        let host = host.with_live(live).with_checks(checks).with_aside(aside);
        host.with_guides(guides)
            .with_merges(merges)
            .with_finished(FinishedLooks::new(finished, seen_clock))
            .with_changed(changed)
    }
}

/// What depends on the computer.
struct Parts {
    /// One for all steps, since it knows the logins that they had.
    runner: Arc<Runner>,
    folders: GitFolders,
    settings: ReadSettings,
    hidden: Hidden,
    clock: Arc<dyn Clock>,
}

fn saver_of(file: PathBuf) -> SaveSetup {
    Arc::new(move |new: &NewSetup| {
        let home = std::env::home_dir();
        let seen = new.instead_of.as_deref();
        let saved = save_setup(&file, home.as_deref(), &new.folder, seen, &new.command);
        saved.map_err(|error| error.to_string())
    })
}

fn yes_saver_of(file: PathBuf) -> SaveYes {
    Arc::new(move |yes: &Yes, is_still: &dyn Fn(&Config) -> bool| {
        let home = std::env::home_dir();
        let folders = yes.folders_from(home.as_deref());
        let allowed = allow_agent(&file, home.as_deref(), &folders, &yes.agent, is_still);
        allowed.map_err(|error| error.to_string())
    })
}

/// If settings are gone that were there once, the usual ones must not count: those of the
/// user can be stricter.
pub(in crate::engine) fn settings_in(file: PathBuf, flags: String) -> ReadSettings {
    let were_there = AtomicBool::default();
    Arc::new(move |are_there| match Config::load_if_there(&file) {
        Ok(Some(config)) => {
            were_there.store(true, Ordering::Relaxed);
            Ok(Config {
                not_alone: not_alone(cfg!(target_os = "macos")),
                ..config
            })
        }
        Ok(None) if are_there || were_there.load(Ordering::Relaxed) => {
            let file = file.display();
            Err(format!(
                "{file} is gone. Put it back, or run: cruisectl setup{flags}"
            ))
        }
        Ok(None) => Ok(Config::default()),
        Err(problems) => {
            were_there.store(true, Ordering::Relaxed);
            Err(explain(&file, &problems, &flags))
        }
    })
}

/// What isn't text is nothing that an agent needs.
fn environment() -> Vec<(String, String)> {
    let all = std::env::vars_os();
    all.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

#[cfg(test)]
mod finished_way;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod whole_way;
