//! What the first start can suggest. It only looks at files: no program is started, and
//! nothing is asked over the network.

use std::collections::HashSet;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use super::find::{Seen, repos_around, walk};
use super::{FoundRepo, SEARCH_DEPTH, name_in_settings};
use crate::ai::{Environment, Program};
use crate::config::Config;

/// Where people keep their code, in the home folder.
const USUAL: [&str; 7] = ["work", "src", "code", "projects", "dev", "git", "repos"];
const MOST_REPOS: usize = 50;
/// Somebody waits for it, and a disk in the network may never answer.
const LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq)]
pub struct Suggested {
    /// Those near the start first. None of them is in the settings.
    pub repos: Vec<SuggestedRepo>,
    /// Why there may be more repos.
    pub gap: Option<Gap>,
    /// `None` if the disk didn't answer in time.
    pub installed: Option<Installed>,
}

/// Its texts can hold anything that a folder can be called, so clean them for the screen.
#[derive(Debug, PartialEq, Eq)]
pub struct SuggestedRepo {
    pub path: PathBuf,
    /// The path with `~` for the home folder.
    pub folder: String,
    /// `owner/name`
    pub github: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    TooMany,
    TooSlow,
    /// Something can't be read, the settings can't hold its name, or the start is in a
    /// folder of Git that leads to no repo.
    Unread,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Installed {
    pub gh: bool,
    pub programs: Vec<Program>,
}

/// Looks for repos in the folder of the start and in the usual ones, and for programs.
pub fn suggest(
    started_in: Option<PathBuf>,
    home: Option<PathBuf>,
    settings: &Config,
    environment: Environment,
) -> Suggested {
    suggest_within(LIMIT, started_in, home, settings, environment)
}

fn suggest_within(
    limit: Duration,
    started_in: Option<PathBuf>,
    home: Option<PathBuf>,
    settings: &Config,
    environment: Environment,
) -> Suggested {
    let latest = Instant::now() + limit;
    let known = settings.repos.iter().map(|repo| repo.path.clone());
    let search = Search {
        started_in,
        home,
        known: known.collect(),
        host: settings.github.host.clone(),
        latest,
    };
    // Nothing can end a thread that hangs. It goes on without us then.
    let steps = in_thread(move |steps| search.run(steps));
    let installed = in_thread(move |answer| {
        let _ = answer.send(look_for_programs(&environment));
    });
    let (repos, gap) = collect(&steps, latest);
    Suggested {
        repos,
        gap,
        installed: next(&installed, latest),
    }
}

/// Without a thread, the answer never comes.
fn in_thread<T: Send + 'static>(work: impl FnOnce(&Sender<T>) + Send + 'static) -> Receiver<T> {
    let (sender, answers) = channel();
    let _ = thread::Builder::new().spawn(move || work(&sender));
    answers
}

/// `None` once the time is up, or if no more can come.
fn next<T>(answers: &Receiver<T>, latest: Instant) -> Option<T> {
    let left = latest.saturating_duration_since(Instant::now());
    answers.recv_timeout(left).ok()
}

fn look_for_programs(environment: &Environment) -> Installed {
    let is_there = |program: &Program| environment.find(program.command()).is_some();
    Installed {
        gh: environment.find("gh").is_some(),
        programs: Program::ALL.into_iter().filter(is_there).collect(),
    }
}

/// What the search tells while it goes on.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Repo(SuggestedRepo),
    End(Option<Gap>),
}

/// Keeps what was found until then, also if the search hangs.
fn collect(steps: &Receiver<Step>, latest: Instant) -> (Vec<SuggestedRepo>, Option<Gap>) {
    let mut repos = Vec::new();
    loop {
        match next(steps, latest) {
            Some(Step::Repo(repo)) => repos.push(repo),
            Some(Step::End(gap)) => return (repos, gap),
            None => return (repos, Some(Gap::TooSlow)),
        }
    }
}

struct Search {
    started_in: Option<PathBuf>,
    home: Option<PathBuf>,
    /// The repos of the settings.
    known: Vec<PathBuf>,
    /// Where GitHub is, as a company can have its own.
    host: String,
    latest: Instant,
}

impl Search {
    fn run(&self, steps: &Sender<Step>) {
        let gap = match self.search(steps) {
            ControlFlow::Break(gap) => Some(gap),
            ControlFlow::Continue(has_unread) => has_unread.then_some(Gap::Unread),
        };
        // Nobody listens any more if it took too long.
        let _ = steps.send(Step::End(gap));
    }

    /// Returns whether something was left out on the way.
    fn search(&self, steps: &Sender<Step>) -> ControlFlow<Gap, bool> {
        let home = self.home.as_deref().and_then(real);
        let mut seen: HashSet<_> = self.known.iter().filter_map(|path| real(path)).collect();
        // The start can be somewhere inside of a repo.
        let around = self.started_in.as_deref().map(repos_around);
        let (around, mut has_unread) = around.unwrap_or_default();
        let around = around.into_iter().map(|repo| (repo, 0));
        let mut count = 0;
        for (root, depth) in around.chain(self.roots(home.as_deref())) {
            walk(&root, depth, &self.host, &mut |step| {
                if Instant::now() >= self.latest {
                    return ControlFlow::Break(Gap::TooSlow);
                }
                let FoundRepo { path, github } = match step {
                    Seen::Folder => return ControlFlow::Continue(()),
                    Seen::Unread => {
                        has_unread = true;
                        return ControlFlow::Continue(());
                    }
                    Seen::Repo(repo) => repo,
                };
                let path = self.through_home(path, home.as_deref());
                let folder = name_in_settings(&path, self.home.as_deref());
                let (Some(real), Some(folder)) = (real(&path), folder) else {
                    has_unread = true;
                    return ControlFlow::Continue(());
                };
                // Some keep the whole home folder in Git. No agent should get that.
                let has_home = home.as_ref().is_some_and(|home| home.starts_with(&real));
                if has_home || !seen.insert(real) {
                    return ControlFlow::Continue(());
                }
                if count == MOST_REPOS {
                    return ControlFlow::Break(Gap::TooMany);
                }
                count += 1;
                let repo = SuggestedRepo {
                    path,
                    folder,
                    github,
                };
                let sent = steps.send(Step::Repo(repo));
                sent.map_or(ControlFlow::Break(Gap::TooSlow), ControlFlow::Continue)
            })?;
        }
        ControlFlow::Continue(has_unread)
    }

    /// The path as the user knows it, if the home folder is a link. The system gives the
    /// start without links.
    fn through_home(&self, path: PathBuf, real_home: Option<&Path>) -> PathBuf {
        let inside = real_home.and_then(|home| path.strip_prefix(home).ok());
        let home = self.home.as_ref();
        home.zip(inside)
            .map_or(path.clone(), |(home, inside)| home.join(inside))
    }

    /// Where to search and how deep. It looks at the usual folders only when it is their
    /// turn, as one on a disk that hangs would hold up the folder of the start.
    fn roots(&self, home: Option<&Path>) -> impl Iterator<Item = (PathBuf, usize)> {
        let mut roots = Vec::new();
        if let Some(start) = &self.started_in {
            // A whole home folder takes too long, and the usual ones in it come next.
            let start_is = real(start);
            let depth = match home {
                Some(home) if start_is.as_deref() == Some(home) => 1,
                Some(home) if start_is.is_some_and(|start| home.starts_with(start)) => 0,
                _ => SEARCH_DEPTH,
            };
            roots.push((start.clone(), depth));
        }
        let usual = self
            .home
            .iter()
            .flat_map(|home| USUAL.map(|name| home.join(name)));
        let usual = usual.filter(|folder| is_worth_a_look(folder));
        roots
            .into_iter()
            .chain(usual.map(|folder| (folder, SEARCH_DEPTH)))
    }
}

/// Not if it isn't there or is a file. A link to a disk that is missing is worth it, as the
/// search then says that it can't be read.
fn is_worth_a_look(folder: &Path) -> bool {
    let is_there = |error: io::Error| error.kind() != io::ErrorKind::NotFound;
    match folder.metadata() {
        Ok(metadata) => metadata.is_dir(),
        Err(_) => folder.symlink_metadata().map_or_else(is_there, |_| true),
    }
}

fn real(path: &Path) -> Option<PathBuf> {
    path.canonicalize().ok()
}

#[cfg(test)]
mod tests;
