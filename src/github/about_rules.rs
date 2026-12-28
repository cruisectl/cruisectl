//! What a branch asks for, for somebody who wants to know what a repo lacks.
//!
//! The merge asks GitHub by itself, in `rules.rs`: it needs less, and nothing that only this
//! page wants may stop it.

#[cfg(test)]
mod tests;

use serde::Deserialize;
use serde_json::json;

use super::answer::{GitHubAnswer, Missing};
use super::error::{Failed, unreadable};
use super::prs::Answer;
use super::reader::Reader;
use super::rules::{self, ABOUT_NO_CHECK, Rules, Rulesets};
use super::workflows::owner_and_name;
use crate::domain::in_quotes;
use crate::domain::repo_check::{BranchRules, OtherChecks};

/// Rules that nobody can keep who pushes directly: something has to pass or to happen first.
const STOPS_PUSHES: [&str; 11] = [
    "code_coverage",
    "code_quality",
    "code_scanning",
    "license_compliance_scanning",
    "lock_branch",
    "merge_queue",
    "pull_request",
    "required_deployments",
    "required_status_checks",
    "update",
    "workflows",
];

const STOPS_OVERWRITING: [&str; 3] = ["lock_branch", "non_fast_forward", "update"];

/// Those that wait for something which isn't named among the required checks.
const OTHER_CHECKS: [&str; 6] = [
    "code_coverage",
    "code_quality",
    "code_scanning",
    "license_compliance_scanning",
    "required_deployments",
    "workflows",
];

/// Those that wait for nothing, besides [`ABOUT_NO_CHECK`].
const NO_OTHER_CHECKS: [&str; 4] = [
    "pull_request",
    "required_linear_history",
    "required_signatures",
    "required_status_checks",
];

/// What the older protection holds this login to. Somebody whom it leaves out, such as an
/// admin, sees nothing of it here.
const HELD: &str = "query HeldTo($owner: String!, $name: String!, $branch: String!) {
  repository(owner: $owner, name: $name) {
    ref(qualifiedName: $branch) { refUpdateRule {
      requiredStatusCheckContexts allowsForcePushes requiredApprovingReviewCount
    } }
  }
}";

#[derive(Debug, Deserialize)]
struct WithRef {
    #[serde(rename = "ref")]
    branch: Option<HeldBranch>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeldBranch {
    ref_update_rule: Option<Held>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Held {
    required_status_check_contexts: Option<Vec<Option<String>>>,
    allows_force_pushes: bool,
    /// `None` without a need for a pull request. With 0, there is one, but nobody has to
    /// approve it.
    required_approving_review_count: Option<i64>,
}

/// The branch as everybody sees it who may read the repo.
#[derive(Clone, Debug, Deserialize)]
struct Shown {
    /// By rules of either kind.
    protected: bool,
    protection: Older,
}

/// The older protection. This has no more of it than its checks.
#[derive(Clone, Debug, Deserialize)]
struct Older {
    enabled: bool,
    required_status_checks: Option<OlderChecks>,
}

#[derive(Clone, Debug, Deserialize)]
struct OlderChecks {
    contexts: Vec<String>,
}

/// What the rulesets say, and the older protection adds to.
struct Told {
    rules: Rules,
    stops_pushes: Option<bool>,
    stops_overwriting: Option<bool>,
    others: OtherChecks,
}

/// Never says that a rule is missing if GitHub couldn't have it, has no such branch, or shows
/// this login only a part.
pub(super) async fn read(on: &Reader, repo: &str, branch: &str) -> Result<BranchRules, Failed> {
    let (owner, name) = owner_and_name(repo)?;
    let shown = shown(on, [owner, name], branch).await?;
    let Rulesets { rules, not_in_plan } = rules::rulesets(on, repo, branch).await?;
    let older = shown.protection;
    if let Some(words) = not_in_plan.filter(|_| !shown.protected && !older.enabled) {
        let why = format!("GitHub offers no rules for the branches of this repo. It says: {words}");
        return Err(Failed::Refused(why));
    }
    if shown.protected && !older.enabled && rules.is_empty() {
        return Err(not_all(branch));
    }
    let mut told = told_by(rules)?;
    if older.enabled {
        let held = held(on, [owner, name], branch).await?;
        told.add_older(older, held).ok_or_else(|| not_all(branch))?;
    }
    let mut required: Vec<String> = Vec::new();
    for check in told.rules.required {
        if !required.contains(&check.name) {
            required.push(check.name);
        }
    }
    Ok(BranchRules {
        branch: branch.into(),
        required,
        others: told.others,
        stops_pushes: told.stops_pushes,
        stops_overwriting: told.stops_overwriting,
    })
}

fn not_all(branch: &str) -> Failed {
    Failed::Refused(format!(
        "{} has a protection on GitHub that your login can't see in full.",
        in_quotes(branch)
    ))
}

async fn shown(on: &Reader, [owner, name]: [&str; 2], branch: &str) -> Result<Shown, Failed> {
    let parts = ["repos", owner, name, "branches", branch];
    let found = match on.get::<Shown>(&parts, &[]).await {
        Err(Failed::NotFound) => {
            let branch = in_quotes(branch);
            let why = format!(
                "GitHub has no branch {branch} in this repo, or your login may not see the repo."
            );
            return Err(Failed::Refused(why));
        }
        found => found?.into_inner(),
    };
    match &*found {
        GitHubAnswer::Whole(shown) => Ok(shown.clone()),
        GitHubAnswer::Part(..) => Err(unreadable()),
    }
}

async fn held(on: &Reader, [owner, name]: [&str; 2], branch: &str) -> Result<Option<Held>, Failed> {
    let branch = format!("refs/heads/{branch}");
    let variables = json!({"owner": owner, "name": name, "branch": branch});
    let found = on.ask::<Answer<WithRef>>(HELD, variables).await?;
    let (answer, missing) = found.split();
    if let Some(missing) = missing {
        let denied = match missing {
            Missing::Denied { parts, .. } => parts.into_iter().next(),
            Missing::Items => None,
        };
        return Err(denied.map_or_else(unreadable, |denied| denied.why));
    }
    let branch = answer.repository.branch;
    Ok(branch.and_then(|branch| branch.ref_update_rule))
}

fn told_by(rulesets: Vec<rules::Raw>) -> Result<Told, Failed> {
    let mut told = Told {
        rules: Rules::default(),
        stops_pushes: Some(false),
        stops_overwriting: Some(false),
        others: OtherChecks::No,
    };
    for raw in rulesets {
        let kind = raw.kind.clone();
        let is_one_of = |kinds: &[&str]| kinds.contains(&&*kind);
        let is_known =
            is_one_of(&ABOUT_NO_CHECK) || is_one_of(&NO_OTHER_CHECKS) || is_one_of(&OTHER_CHECKS);
        // Somebody who needs a pull request may be kept from overwriting too, but no list of
        // GitHub says so.
        let stops_pushes = is_one_of(&STOPS_PUSHES);
        let unknown = (!is_known).then_some(None);
        told.stops_pushes = both(told.stops_pushes, unknown.unwrap_or(Some(stops_pushes)));
        let overwriting = match unknown {
            Some(unknown) => unknown,
            None if is_one_of(&STOPS_OVERWRITING) => Some(true),
            None if stops_pushes => None,
            None => Some(false),
        };
        told.stops_overwriting = both(told.stops_overwriting, overwriting);
        if is_one_of(&OTHER_CHECKS) {
            told.others = OtherChecks::Yes;
        } else if !is_known && told.others == OtherChecks::No {
            told.others = OtherChecks::Unknown(kind.clone());
        }
        told.rules.add(raw)?;
    }
    Ok(told)
}

/// One rule that stops it is enough, and one that nobody knows may do so.
fn both(one: Option<bool>, other: Option<bool>) -> Option<bool> {
    match (one, other) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

impl Told {
    /// It can also keep all but some people from pushing, which GitHub shows nobody here.
    /// `None` if it doesn't say which checks it asks for.
    fn add_older(&mut self, older: Older, held: Option<Held>) -> Option<()> {
        let mut names = older.required_status_checks?.contexts;
        let (mut pushes, mut overwriting) = (None, None);
        if let Some(held) = held {
            let more = held.required_status_check_contexts.into_iter().flatten();
            let more: Vec<String> = more.flatten().collect();
            let needs_pr = held.required_approving_review_count.is_some();
            // Without any of it, this login may only be left out.
            if needs_pr || !more.is_empty() || !held.allows_force_pushes {
                overwriting = Some(!held.allows_force_pushes);
            }
            if needs_pr {
                pushes = Some(true);
            }
            names.extend(more);
        }
        if !names.is_empty() {
            pushes = Some(true);
        }
        self.stops_pushes = both(self.stops_pushes, pushes);
        self.stops_overwriting = both(self.stops_overwriting, overwriting);
        for name in names {
            self.rules.wants(name, None);
        }
        Some(())
    }
}
