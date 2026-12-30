//! What GitHub has in the demo. All times count back from `now`.

mod activity;
mod changes;
pub(super) mod deeds;
mod deployments;
mod diffs;
mod failures;
mod plans;
mod prs;
mod pulls;
mod readiness;
pub(super) mod reviews;
mod runs;
mod saved;
mod talk;
mod workflows;
mod works;

use jiff::Timestamp;

pub(super) use activity::{activity, merged};
pub(super) use works::all as works;

use super::data::{ago, key};
use crate::domain::{
    ChangeSize, Content, HowBig, Job, Most, Owners, Person, PrId, Repo, RepoRight, Run, SeenCommit,
    Sha, Subject, ToTeam,
};
use crate::ports::{GitHubData, PortError};

const REPO: &str = "shop/billing-api";
const MAIN: &str = "main";
/// Another repo of the team, with another default branch.
const SHOP: &str = "shop/web-shop";
const TRUNK: &str = "trunk";
const PAGE: &str = "https://github.com/shop/billing-api";
/// GitHub's own app, which reports the jobs of GitHub Actions as checks.
const ACTIONS: u64 = 15368;

/// All of it, with what the user did there.
pub(super) struct Site {
    pub data: GitHubData,
    talks: talk::Talks,
    /// When it was made up.
    now: Timestamp,
}

pub(super) fn site(now: Timestamp) -> Site {
    let runs = runs::runs(now);
    let talks = talk::all(now);
    Site {
        data: GitHubData {
            me: Some(alex()),
            repos: vec![repo(REPO, MAIN, now), repo(SHOP, TRUNK, now)],
            prs: prs::prs(now, &runs, &talks),
            runs,
        },
        talks,
        now,
    }
}

/// What the user had already looked at.
pub(super) fn last_look(now: Timestamp) -> (PrId, SeenCommit) {
    let seen = SeenCommit {
        commit: changes::seen(),
        at: ago(now, 60 * 26),
    };
    (pr_id(changes::KNOWN), seen)
}

/// A file of a pull request, of which the demo has only the parts in the changes.
pub(super) fn file_at(
    data: &GitHubData,
    pr: &PrId,
    commit: &Sha,
    path: &str,
) -> Result<Vec<u8>, PortError> {
    let pr = find(data, pr).filter(|pr| pr.head == *commit);
    let text = pr.and_then(|pr| changes::text_of(pr, path));
    let missing = || PortError::Refused("The demo doesn't have this file.".into());
    text.map(String::into_bytes).ok_or_else(missing)
}

fn repo(id: &str, default_branch: &str, now: Timestamp) -> Repo {
    Repo {
        id: id.into(),
        default_branch: Some(default_branch.into()),
        right: RepoRight::Write,
        synced_at: Some(now),
        knows_prs: true,
        has_older_runs: false,
        quick_environments: Vec::new(),
    }
}

/// What a click on the subject shows. It knows only what is in `site`.
pub(super) fn look(at: &Subject, site: &Site) -> Result<Content, PortError> {
    let data = &site.data;
    let content = match at {
        Subject::Changes(pr) => {
            find(data, pr).and_then(|pr| Some(Content::Changes(changes::of(pr)?)))
        }
        Subject::Since { pr, from, to } => {
            let pr = find(data, pr).filter(|pr| pr.head == *to);
            pr.map(|pr| Content::Since(changes::since(pr, from)))
        }
        Subject::Talk(pr) => find(data, pr).map(|pr| Content::Talk(talk::of(pr, &site.talks))),
        Subject::MergePlan(pr) => find(data, pr).map(|pr| Content::MergePlan(plans::merge(pr))),
        Subject::NewPr { repo, branch } => {
            is_ours(repo).then(|| Content::NewPr(plans::new_pr(branch, &data.prs)))
        }
        Subject::Failure { repo, run, attempt } => {
            let run = find_run(data, repo, *run).filter(|run| run.attempt == *attempt);
            run.map(|run| Content::Failure(failures::of(run)))
        }
        Subject::Log {
            repo,
            run,
            job,
            step,
        } => {
            let run = find_run(data, repo, *run);
            let mut jobs = run.into_iter().flat_map(Run::known_jobs);
            let job = jobs.find(|known| known.id == *job);
            let has_step = |job: &&Job| {
                step.is_none_or(|number| job.steps.iter().any(|step| step.number == number))
            };
            let job = job.filter(has_step);
            job.map(|job| Content::Log(failures::log(job)))
        }
        Subject::Workflows { repo } => workflows::all(repo).map(Content::Workflows),
        Subject::Inputs { repo, workflow, .. } => {
            workflows::inputs(repo, *workflow).map(Content::Inputs)
        }
        Subject::Deployments { repo, run } => {
            let run = find_run(data, repo, *run);
            run.map(|run| Content::Deployments(deployments::of(run)))
        }
        Subject::ToTeam(pr) => {
            let owners = Owners {
                names: vec!["@shop/payments".into()],
                unread: None,
            };
            find(data, pr).map(|pr| {
                let size = changes::of(pr).map_or(HowBig::Unread, |changes| {
                    let size = ChangeSize::of(&changes);
                    HowBig::Known {
                        size,
                        most: Most::Unread,
                    }
                });
                Content::ToTeam(Box::new(ToTeam {
                    owners,
                    size,
                    work: works::about(&pr.id, data),
                }))
            })
        }
        Subject::Work(work) => {
            let page = works::page_of(*work, site.now);
            page.map(|page| Content::Work(Box::new(page)))
        }
        Subject::Proofs(work) => works::proofs_of(*work, data).map(Content::Proofs),
        Subject::Proof(work, criterion) => {
            works::proof_of(*work, criterion, data).map(Content::Proof)
        }
        Subject::PutAside => Some(Content::PutAside(saved::all(site.now))),
        Subject::OnlyAside(id) => {
            let only = saved::only_in(id, site.now);
            only.map(|only| Content::OnlyAside(Box::new(only)))
        }
        // Most work folders have none.
        Subject::HalfMerge(at) => {
            let folder = works::merge_at(at, site.now);
            Some(Content::HalfMerge(folder.map(Box::new)))
        }
        Subject::ToReview { .. }
        | Subject::Hints(_)
        | Subject::Replies(_)
        | Subject::Split(_)
        | Subject::Rules(_)
        | Subject::Noticed
        | Subject::Numbers(_)
        | Subject::Report(_)
        | Subject::Slides(_) => None,
        Subject::FolderChanges(of) => {
            let changes = changes::of_folder(*of);
            changes.map(|changes| Content::FolderChanges(Some(Box::new(changes))))
        }
        Subject::Repo(repo) => {
            let page = readiness::page_of(repo, site.now);
            page.map(|page| Content::Repo(Box::new(page)))
        }
        Subject::Repos => Some(Content::Repos([REPO, SHOP].map(String::from).into())),
    };
    content.ok_or_else(|| PortError::Refused("The demo doesn't have this.".into()))
}

pub(super) fn find<'a>(data: &'a GitHubData, id: &PrId) -> Option<&'a crate::domain::Pr> {
    data.prs.iter().find(|pr| pr.id == *id)
}

fn find_run<'a>(data: &'a GitHubData, repo: &str, id: u64) -> Option<&'a Run> {
    let mut runs = data.runs.iter();
    runs.find(|run| run.repo == repo && run.id == id)
}

fn is_ours(repo: &str) -> bool {
    repo == REPO
}

fn pr_id(number: u32) -> PrId {
    PrId {
        repo: REPO.into(),
        number,
    }
}

/// GitHub knows the team by other IDs than Jira.
fn person(login: &str, name: &str) -> Person {
    Person {
        id: format!("github-{login}"),
        name: name.into(),
    }
}

pub(super) fn alex() -> Person {
    person("alex", "Alex")
}

fn lena() -> Person {
    person("lena", "Lena")
}

fn jonas() -> Person {
    person("jonas", "Jonas")
}

fn copilot() -> Person {
    person("copilot", "Copilot")
}
