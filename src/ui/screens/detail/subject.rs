//! An item with everything that belongs to it.

use std::cmp::Reverse;

use jiff::Timestamp;

use super::tab::Tab;
use crate::domain::folder_changes::FolderOwner;
use crate::domain::work::{Phase, WorkId, WorkView};
use crate::domain::{
    Gap, ItemRef, NotedBranch, Person, Pr, PrId, PrState, Run, RunIndex, Session, Snapshot, Story,
    StoryKey, is_done, is_unstarted, newest_sessions,
};
use crate::ui::screens::words::{GITHUB, NOT_ALL_READ, not_connected};

/// Why no check of a pull request is known.
pub enum NoChecks {
    /// Nobody has read the runs of its repo.
    Unread,
    /// GitHub says so.
    NoneRan,
    /// There may be some, but they are not among the newest runs of its repo.
    NoneFound,
}

pub struct Subject<'a> {
    pub snapshot: &'a Snapshot,
    pub story: Option<&'a Story>,
    /// Open ones first, then the newest.
    pub prs: Vec<&'a Pr>,
    /// Oldest first; the last one is the newest as the domain sees it.
    pub sessions: Vec<&'a Session>,
    /// What agents do with it by themselves. Those that need the user come first, then the
    /// others that aren't over.
    pub works: Vec<&'a WorkView>,
    /// Only if it has no pull request.
    pub run: Option<&'a Run>,
    pub run_index: RunIndex<'a>,
}

impl<'a> Subject<'a> {
    /// `None` if the snapshot does not have the item.
    pub fn find(item: &ItemRef, s: &'a Snapshot) -> Option<Self> {
        match item {
            ItemRef::Story(key) => {
                let story = story_in(s, key)?;
                let mut prs: Vec<&Pr> = s
                    .prs
                    .iter()
                    .filter(|pr| pr.story.as_ref() == Some(key))
                    .collect();
                prs.sort_by_key(|pr| (!pr.is_open(), Reverse(pr.updated)));
                Some(Self::new(s, Some(story), prs, Some(key)))
            }
            ItemRef::Pr(id) => {
                let pr = s.prs.iter().find(|pr| pr.id == *id)?;
                let key = pr.story.as_ref();
                let story = key.and_then(|key| story_in(s, key));
                Some(Self::new(s, story, vec![pr], key))
            }
            ItemRef::Run(id) => {
                let run = s.runs.iter().find(|run| run.id == *id)?;
                let subject = Self::new(s, None, Vec::new(), None);
                Some(Self {
                    run: Some(run),
                    ..subject
                })
            }
            ItemRef::Work(id) => {
                let work = s.works.iter().flatten().find(|work| work.id == *id)?;
                let subject = Self::new(s, None, Vec::new(), None);
                Some(Self {
                    works: vec![work],
                    ..subject
                })
            }
        }
    }

    fn new(
        snapshot: &'a Snapshot,
        story: Option<&'a Story>,
        prs: Vec<&'a Pr>,
        key: Option<&StoryKey>,
    ) -> Self {
        let is_about = |work: &&WorkView| {
            let is_its = Some(&work.story) == key && snapshot.is_same_site(work.account.as_ref());
            is_its || prs.iter().any(|pr| Some(&pr.id) == work.pr.as_ref())
        };
        let works = snapshot.works.iter().flatten();
        let mut works: Vec<_> = works.filter(is_about).collect();
        works.sort_by_key(|work| {
            let is_over = work.phase.is_over();
            (is_over, !work.needs_user(), Reverse(work.since))
        });
        let sessions = snapshot.sessions.iter();
        let is_ours = |x: &&Session| Some(&x.story) == key && snapshot.is_of_site(x);
        let mut sessions: Vec<_> = sessions.filter(is_ours).collect();
        let newest = newest_sessions(snapshot).find(|x| Some(&x.story) == key);
        let newest = newest.map(|session| session.id);
        sessions.sort_by_key(|session| (Some(session.id) == newest, session.since));
        Self {
            snapshot,
            story,
            prs,
            sessions,
            works,
            run: None,
            run_index: RunIndex::new(snapshot),
        }
    }

    pub fn tabs(&self) -> Vec<Tab> {
        let exists = |tab: &Tab| match tab {
            Tab::Agent => {
                self.story.is_some() || !self.sessions.is_empty() || !self.works.is_empty()
            }
            Tab::Changes if !self.folder_owners().is_empty() => true,
            _ if self.is_only_work() => false,
            Tab::Checks => true,
            Tab::Story => self.story.is_some(),
            Tab::Overview | Tab::Changes | Tab::Review => self.run.is_none(),
        };
        Tab::ALL.into_iter().filter(exists).collect()
    }

    /// Whose work folders may have changes that no pull request shows. A session that isn't the
    /// newest one of its repo worked in the same folder as that.
    pub fn folder_owners(&self) -> Vec<FolderOwner> {
        let works = |is_over: bool| {
            let works = self.works.iter();
            let works = works.filter(move |x| x.has_begun && x.phase.is_over() == is_over);
            works.map(|work| (&work.repo, FolderOwner::Work(work.id)))
        };
        let sessions = self.sessions.iter().rev();
        let sessions = sessions.map(|session| (&session.repo, FolderOwner::Session(session.id)));
        let mut found: Vec<_> = works(false).collect();
        for (repo, owner) in sessions.chain(works(true)) {
            let mut others = found.iter();
            if !others.any(|(other, _)| other.eq_ignore_ascii_case(repo)) {
                found.push((repo, owner));
            }
        }
        let owners = found.into_iter().map(|(_, owner)| owner);
        owners.filter(|owner| self.may_be_ahead(*owner)).collect()
    }

    /// Whether the folder can have something that the pull requests of its repo don't show. An
    /// open one gets all that its agent does. Once one is merged, only an agent that has gone on
    /// since can have more.
    fn may_be_ahead(&self, owner: FolderOwner) -> bool {
        if self.open_pr_beside(owner).is_some() {
            return false;
        }
        let merged = self.merged_beside(owner);
        merged.is_none_or(|at| self.is_at_work(owner) || self.has_gone_on_since(owner, at))
    }

    /// Whether whoever opens the changes sees these first. After a merge, they come for what was
    /// merged, unless the agent is at it again.
    pub fn comes_first(&self, owner: FolderOwner) -> bool {
        self.merged_beside(owner).is_none() || self.is_at_work(owner)
    }

    /// When the last pull request was merged. `None` if it wasn't, or if there is none.
    fn merged_beside(&self, owner: FolderOwner) -> Option<Timestamp> {
        let ended = self.prs_beside(owner).max_by_key(|pr| pr.state.ended());
        match ended?.state {
            PrState::Merged(at) => Some(at),
            PrState::Open | PrState::Closed(_) => None,
        }
    }

    /// Whether its agent has come to an end or to a question after that. A work that is over
    /// has no folder of its own any more.
    fn has_gone_on_since(&self, owner: FolderOwner, at: Timestamp) -> bool {
        match owner {
            FolderOwner::Work(id) => {
                let mut works = self.works.iter();
                works.any(|work| work.id == id && !work.phase.is_over() && work.since > at)
            }
            FolderOwner::Session(id) => {
                let mut sessions = self.sessions.iter();
                sessions.any(|session| session.id == id && session.since > at)
            }
        }
    }

    fn prs_beside(&self, owner: FolderOwner) -> impl Iterator<Item = &'a Pr> {
        let repo = self.folder_name(owner).map(|(repo, _)| repo);
        let prs = self.prs.iter().copied();
        prs.filter(move |pr| repo.is_some_and(|repo| pr.id.repo.eq_ignore_ascii_case(repo)))
    }

    /// The pull request that shows the changes of this work folder.
    pub fn open_pr_beside(&self, owner: FolderOwner) -> Option<&'a Pr> {
        self.prs_beside(owner).find(|pr| pr.is_open())
    }

    /// Whether both work in the same folder, as far as anybody can tell from here.
    pub fn share_folder(&self, one: FolderOwner, other: FolderOwner) -> bool {
        let repo = |owner| self.folder_name(owner).map(|(repo, _)| repo);
        let repos = repo(one).zip(repo(other));
        repos.is_some_and(|(one, other)| one.eq_ignore_ascii_case(other))
    }

    /// Whether the agent in this work folder goes on.
    pub fn is_at_work(&self, owner: FolderOwner) -> bool {
        match owner {
            FolderOwner::Work(id) => {
                let mut works = self.works.iter();
                works.any(|work| work.id == id && work.is_under_way())
            }
            FolderOwner::Session(id) => {
                let mut sessions = self.sessions.iter();
                sessions.any(|session| session.id == id && session.state.is_under_way())
            }
        }
    }

    /// Why no pull request shows the changes of this work folder.
    pub fn no_pr_beside(&self, owner: FolderOwner) -> String {
        let is_it = |work: &&&WorkView| FolderOwner::Work(work.id) == owner;
        let work = self.works.iter().find(is_it);
        let ended = self.prs_beside(owner).max_by_key(|pr| pr.state.ended());
        match (ended, work) {
            (Some(pr), _) => {
                let how = match pr.state {
                    PrState::Merged(_) => "merged",
                    _ => "closed",
                };
                format!("Pull request #{} is {how}.", pr.id.number)
            }
            (None, Some(work)) if work.phase == Phase::Merged => "This work is merged.".into(),
            (None, Some(WorkView { pr: Some(pr), .. })) => {
                format!("Pull request #{} isn't here yet.", pr.number)
            }
            (None, _) if !self.prs.is_empty() && self.knows_prs() => {
                "This repo has no pull request yet.".into()
            }
            (None, _) => self.no_prs(),
        }
    }

    /// The repo of a work folder and its branch, if that is known. Not safe to show.
    pub fn folder_name(&self, owner: FolderOwner) -> Option<(&'a str, Option<&'a str>)> {
        match owner {
            FolderOwner::Work(id) => {
                let work = self.works.iter().find(|work| work.id == id)?;
                Some((&work.repo, Some(&work.branch)))
            }
            FolderOwner::Session(id) => {
                let session = self.sessions.iter().find(|session| session.id == id)?;
                Some((&session.repo, None))
            }
        }
    }

    /// Whether this can be the branch of that folder. An agent in a terminal can have changed
    /// it, so its name has to say which story it is for.
    pub fn has_branch(&self, owner: FolderOwner, branch: &NotedBranch) -> bool {
        let Some((repo, known)) = self.folder_name(owner) else {
            return false;
        };
        let its = NotedBranch::new(repo, known.unwrap_or(branch.branch()));
        let is_named = || {
            let mut sessions = self.sessions.iter();
            let session = sessions.find(|x| FolderOwner::Session(x.id) == owner);
            session.is_some_and(|session| session.story.is_named_in(branch.branch(), repo))
        };
        its == *branch && (known.is_some() || is_named())
    }

    /// Whether neither the story nor the pull request of a work is here.
    fn is_only_work(&self) -> bool {
        self.story.is_none() && self.prs.is_empty() && self.run.is_none()
    }

    /// Whether the engine has told what agents do by themselves. A demo has nothing of that.
    pub fn knows_works(&self) -> bool {
        self.snapshot.works.is_some() || self.snapshot.demo
    }

    /// The only session whose state counts.
    pub fn newest_session(&self) -> Option<&'a Session> {
        self.sessions.last().copied()
    }

    pub fn is_agent_working(&self) -> bool {
        let session = self.newest_session();
        session.is_some_and(|session| session.state.is_under_way())
            || self.works.iter().any(|work| work.is_under_way())
    }

    pub fn is_me(&self, person: &Person) -> bool {
        self.snapshot.is_me(person)
    }

    /// Whether the story is in the last column of the board.
    pub fn is_done(&self) -> bool {
        self.story
            .is_some_and(|story| is_done(self.snapshot, story))
    }

    pub fn is_unstarted(&self) -> bool {
        let story = self.story;
        story.is_some_and(|story| is_unstarted(self.snapshot, story)) && self.prs.is_empty()
    }

    /// Whether a pull request that isn't here is nowhere.
    pub fn knows_prs(&self) -> bool {
        self.were_all_repos_read() && !self.snapshot.is_cut
    }

    /// Without a repo, only the login tells an answer of GitHub from none.
    fn were_all_repos_read(&self) -> bool {
        let repos = &self.snapshot.repos;
        let has_answered = !repos.is_empty() || self.snapshot.github_me.is_some();
        has_answered && repos.iter().all(|repo| repo.knows_prs)
    }

    /// What to say without a pull request.
    pub fn no_prs(&self) -> String {
        if self.knows_prs() {
            return "No pull request yet.".into();
        }
        let otherwise = if self.were_all_repos_read() {
            "Some data is too large to show, so a pull request can be missing."
        } else {
            NOT_ALL_READ
        };
        not_connected(self.snapshot, GITHUB).unwrap_or_else(|| otherwise.into())
    }

    /// The runs of a pull request: those that count, and those that newer ones
    /// have replaced. The newest come first.
    pub fn runs_of(&self, pr: &Pr) -> (Vec<&'a Run>, Vec<&'a Run>) {
        let (mut current, mut replaced) = self.run_index.sorted_runs_of(pr);
        for runs in [&mut current, &mut replaced] {
            runs.sort_by_key(|run| Reverse((run.at, run.id)));
        }
        (current, replaced)
    }

    /// Whether GitHub has told what runs there are for a pull request. Otherwise it
    /// may have some although we know none.
    pub fn knows_runs_of(&self, pr: &Pr) -> bool {
        let mut repos = self.snapshot.repos.iter();
        let repo = repos.find(|repo| repo.id == pr.id.repo);
        repo.is_some_and(|repo| repo.synced_at.is_some())
    }

    /// What to say if there is neither a run nor another check.
    pub fn no_checks(&self, pr: &Pr) -> NoChecks {
        if !self.knows_runs_of(pr) {
            NoChecks::Unread
        } else if pr.clean.gaps().contains(&Gap::NoCheckRan) {
            NoChecks::NoneRan
        } else {
            NoChecks::NoneFound
        }
    }
}

fn story_in<'a>(s: &'a Snapshot, key: &StoryKey) -> Option<&'a Story> {
    s.stories.iter().find(|story| story.key == *key)
}

/// The item whose view shows this one too: runs belong to a pull request, and
/// pull requests to a story.
pub fn home(item: &ItemRef, s: &Snapshot) -> ItemRef {
    let pr = match item {
        ItemRef::Work(id) => return home_of_work(*id, s),
        ItemRef::Story(_) => None,
        ItemRef::Pr(id) => Some(id.clone()),
        ItemRef::Run(id) => pr_of_run(*id, s),
    };
    let Some(id) = pr else {
        return item.clone();
    };
    let pr = s.prs.iter().find(|pr| pr.id == id);
    let key = pr.and_then(|pr| pr.story.as_ref());
    match key.filter(|key| story_in(s, key).is_some()) {
        Some(key) => ItemRef::Story(key.clone()),
        None => ItemRef::Pr(id),
    }
}

/// Its story, or else its pull request. If neither is here, it's the work.
fn home_of_work(id: WorkId, s: &Snapshot) -> ItemRef {
    let work = s.works.iter().flatten().find(|work| work.id == id);
    let story = work.filter(|work| s.is_same_site(work.account.as_ref()));
    let story = story.and_then(|work| story_in(s, &work.story));
    if let Some(story) = story {
        return ItemRef::Story(story.key.clone());
    }
    let pr = work.and_then(|work| work.pr.as_ref());
    match pr.filter(|id| s.prs.iter().any(|pr| pr.id == **id)) {
        Some(pr) => home(&ItemRef::Pr(pr.clone()), s),
        None => ItemRef::Work(id),
    }
}

pub fn pr_of_run(id: u64, s: &Snapshot) -> Option<PrId> {
    let index = RunIndex::new(s);
    let owns = |pr: &&Pr| index.runs_of(pr).any(|run| run.id == id);
    s.prs.iter().find(owns).map(|pr| pr.id.clone())
}
