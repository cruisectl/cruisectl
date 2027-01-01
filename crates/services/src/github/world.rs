//! A GitHub with several repos, for tests.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use serde_json::{Value, json};

use super::fake::{API, Data, Fake, GitHubReply, Reply, Seen};
use super::made_up::{node, start};
use super::repos::Watched;
use crate::domain::{Cleanliness, Gap, ItemRef, Pr, PrId};
use crate::github::GitHubCloud;
use crate::ports::{GitHub, GitHubAsk, GitHubFetched, GitHubPart, RunId};

pub const SHOP: [&str; 5] = ["shop/pay", "shop/web", "shop/api", "shop/ops", "shop/docs"];

pub fn merged(number: u32) -> Value {
    let mut pr = node(number);
    pr["state"] = json!("MERGED");
    pr["mergedAt"] = json!(Timestamp::now().to_string());
    pr
}

/// The pull requests of each repo, and what GitHub says instead of the list.
#[derive(Default)]
pub struct Shop {
    pub prs: HashMap<String, Vec<Value>>,
    pub broken: HashMap<String, Reply>,
    /// What GitHub says about any single one.
    pub one: Option<Reply>,
    /// The same when it's read in full.
    pub whole: Option<Reply>,
    /// Somebody pushes once the first page of one was read in full.
    pub pushes_after_a_page: bool,
    /// How long each page of one in full takes.
    pub takes: Duration,
    /// What an old protection asks for, by branch.
    pub protected: HashMap<String, Value>,
    /// GitHub gives `null` for this one in the list.
    pub left_out: Option<u32>,
    /// Each page after this one fails.
    pub last_page: Option<usize>,
}

impl Shop {
    pub fn repo(variables: &Value) -> String {
        let name = |key: &str| variables[key].as_str().expect("a name").to_string();
        format!("{}/{}", name("owner"), name("name"))
    }

    pub fn list(&self, variables: &Value) -> Reply {
        let repo = Self::repo(variables);
        if let Some(reply) = self.broken.get(&repo) {
            return reply.clone();
        }
        let open = self.prs.get(&repo).into_iter().flatten();
        let open: Vec<_> = open.filter(|pr| pr["state"] == "OPEN").collect();
        let start = variables["after"]
            .as_str()
            .map_or(0, |at| at.parse().expect("a number"));
        let first = usize::try_from(variables["first"].as_u64().expect("a number")).expect("small");
        let end = open.len().min(start + first);
        if self.last_page.is_some_and(|last| start >= last * first) {
            return Reply::says(500, "Oops");
        }
        let is_left_out =
            |pr: &&&Value| Some(&pr["number"]) == self.left_out.map(Value::from).as_ref();
        let nodes: Vec<_> = open[start..end]
            .iter()
            .map(|pr| {
                Some(pr)
                    .filter(|pr| !is_left_out(pr))
                    .map(|pr| in_short(pr))
            })
            .collect();
        let errors = if nodes.iter().all(Option::is_some) {
            &[][..]
        } else {
            &[("FORBIDDEN", NODE_4)]
        };
        Reply::graph(
            &json!({"repository": {
                "viewerPermission": "WRITE",
                "defaultBranchRef": {"name": "main"},
                "pullRequests": {
                    "pageInfo": {"hasNextPage": end < open.len(), "endCursor": end.to_string()},
                    "nodes": nodes,
                },
            }}),
            errors,
        )
    }

    pub fn one(&self, variables: &Value) -> Reply {
        if let Some(reply) = &self.one {
            return reply.clone();
        }
        let mut prs = self.prs.get(&Self::repo(variables)).into_iter().flatten();
        let pr = prs.find(|pr| pr["number"] == variables["number"]);
        let pr = pr.map(in_short);
        let error = [("NOT_FOUND", "repository.pullRequest")];
        Reply::graph(
            &json!({"repository": {
                "viewerPermission": "WRITE",
                "defaultBranchRef": {"name": "main"},
                "pullRequest": pr,
            }}),
            if pr.is_some() { &[] } else { &error },
        )
    }

    /// One pull request in full.
    pub fn whole(&self, variables: &Value) -> Reply {
        if let Some(reply) = &self.whole {
            return reply.clone();
        }
        match self.in_full(variables) {
            Some(data) => Reply::graph(&data, &[]).after(self.takes),
            None => self.one(variables),
        }
    }

    /// What was said about one, which the same field has. Whatever else that has, nobody
    /// asked for here.
    pub fn talk(&self, variables: &Value) -> Reply {
        let mut asked = variables.clone();
        asked["isFirst"] = json!(true);
        let asked_for = [
            "headRefOid",
            "author",
            "reviewRequests",
            "threads",
            "comments",
            "reviews",
        ];
        self.whole(&asked).changed(|answer| {
            let repo = &mut answer["data"]["repository"];
            if let Some(repo) = repo.as_object_mut() {
                repo.retain(|name, _| name == "pullRequest");
            }
            if let Some(pr) = repo["pullRequest"].as_object_mut() {
                pr.retain(|name, _| asked_for.contains(&&**name));
            }
        })
    }

    /// A page of each list that is asked for. The field `whole` of a pull request
    /// has what only this question reads.
    pub fn in_full(&self, variables: &Value) -> Option<Value> {
        let mut prs = self.prs.get(&Self::repo(variables)).into_iter().flatten();
        let pr = prs.find(|pr| pr["number"] == variables["number"])?;
        let commit = &pr["commits"]["nodes"][0]["commit"];
        let rollup = &commit["statusCheckRollup"];
        let all = &pr["whole"]["checks"];
        let checks = if all.is_array() {
            all
        } else {
            &rollup["contexts"]
        };
        let contexts = page(checks, variables, "checks");
        let mut answer = if variables["isFirst"] == true {
            pr.clone()
        } else {
            json!({})
        };
        let whole = answer.as_object_mut().expect("an object");
        whole.remove("commits");
        whole.remove("whole");
        let is_pushed = self.pushes_after_a_page && variables["isFirst"] != true;
        let head = if is_pushed {
            &json!("b2")
        } else {
            &pr["headRefOid"]
        };
        whole.insert("at".into(), head.clone());
        whole.insert(
            "newest".into(),
            json!({"nodes": [{"commit": {
                "oid": commit["oid"],
                "statusCheckRollup": contexts.map(|contexts| json!({
                    "state": rollup["state"],
                    "contexts": contexts,
                })),
                "checkSuites": page(&pr["whole"]["suites"], variables, "suites"),
            }}]}),
        );
        for name in ["threads", "comments", "reviews", "files"] {
            whole.insert(
                name.into(),
                json!(page(&pr["whole"][name], variables, name)),
            );
        }
        let others = pr["whole"]["othersOnBranch"].as_u64().unwrap_or_default();
        whole.insert(
            "headRef".into(),
            json!({"associatedPullRequests": {"totalCount": 1 + others}}),
        );
        let asked = pr["whole"]["asked"].as_array().cloned();
        whole.insert("asked".into(), json!({"nodes": asked.unwrap_or_default()}));
        if variables["signatures"] == true {
            let signed = pr["whole"]["signatures"].clone();
            whole.insert("signatures".into(), signed);
        }
        Some(json!({"repository": {
            "viewerPermission": "WRITE",
            "defaultBranchRef": {"name": "main"},
            "pullRequest": answer,
        }}))
    }

    /// The data of the answer about this one of `shop/pay` in full.
    pub fn answer_in_full(&self, number: u32) -> Value {
        let mut asked = json!({
            "owner": "shop", "name": "pay", "number": number, "first": 100, "isFirst": true,
        });
        for name in [
            "threads", "comments", "reviews", "files", "checks", "suites",
        ] {
            asked[format!("with_{name}")] = json!(true);
        }
        self.in_full(&asked).expect("a pull request")
    }

    pub fn protection(&self, variables: &Value) -> Reply {
        let branch = variables["branch"].as_str().expect("a branch");
        let branch = branch.strip_prefix("refs/heads/").expect("a full name");
        let rule = self.protected.get(branch);
        Reply::graph(
            &json!({"repository": {"ref": {"refUpdateRule": rule}}}),
            &[],
        )
    }
}

/// A pull request without what only the question for all of it reads.
fn in_short(pr: &Value) -> Value {
    let mut pr = pr.clone();
    if let Some(pr) = pr.as_object_mut() {
        pr.remove("whole");
    }
    pr
}

/// The page of a list that the variables ask for, or `None` if they don't. The list
/// is `null`, its nodes, or an object with a count of its own.
pub fn page(list: &Value, variables: &Value, name: &str) -> Option<Value> {
    if variables[format!("with_{name}")] != true {
        return None;
    }
    let nodes = list.as_array().or_else(|| list["nodes"].as_array());
    if nodes.is_none() && name == "checks" {
        return None;
    }
    let nodes = nodes.cloned().unwrap_or_default();
    let start = variables[name]
        .as_str()
        .map_or(0, |at| at.parse().expect("a number"));
    let first = usize::try_from(variables["first"].as_u64().expect("a number")).expect("small");
    let end = nodes.len().min(start + first);
    Some(json!({
        "totalCount": list["totalCount"].as_u64().unwrap_or(nodes.len() as u64),
        "pageInfo": {"hasNextPage": end < nodes.len(), "endCursor": end.to_string()},
        "nodes": nodes[start..end],
    }))
}

pub struct World {
    pub fake: Fake,
    pub shop: Arc<Mutex<Shop>>,
    pub cloud: GitHubCloud,
}

impl World {
    /// Every repo has these pull requests.
    pub async fn new(repos: &[&str], numbers: &[u32]) -> Self {
        Self::with(repos, numbers, false).await
    }

    pub async fn with(repos: &[&str], numbers: &[u32], notifications: bool) -> Self {
        let data = Data::default();
        let watched = Watched {
            teams: true,
            notifications,
            ..Watched::default()
        };
        Self::of(data, repos, numbers, watched).await
    }

    /// With a board of issues, and without a pull request.
    pub async fn with_issues(repos: &[&str]) -> Self {
        let watched = Watched {
            teams: true,
            issues: true,
            ..Watched::default()
        };
        Self::of(Data::default(), repos, &[], watched).await
    }

    /// With a token that has only the scope `repo`.
    pub async fn without_teams(repos: &[&str], numbers: &[u32]) -> Self {
        let data = Data::default().scopes("repo");
        Self::of(data, repos, numbers, Watched::default()).await
    }

    pub async fn of(mut data: Data, repos: &[&str], numbers: &[u32], watched: Watched) -> Self {
        let mut shop = Shop::default();
        for repo in repos {
            let prs = numbers.iter().copied().map(node).collect();
            shop.prs.insert((*repo).into(), prs);
            data.actions.open(&format!("/repos/{repo}"));
            data.put(&format!("/repos/{repo}/rules/branches/main"), json!([]));
        }
        let shop = Arc::new(Mutex::new(shop));
        let (lists, ones) = (shop.clone(), shop.clone());
        let (wholes, protections) = (shop.clone(), shop.clone());
        let talks = shop.clone();
        let data = data
            .person("ghp_made-up-by-alex", 101, "alex")
            .page("/notifications", json!([]))
            .answers("OpenPrs", move |asked| {
                lists.lock().expect("lock").list(asked)
            })
            .answers("OnePr", move |asked| ones.lock().expect("lock").one(asked))
            .answers("WholePr", move |asked| {
                wholes.lock().expect("lock").whole(asked)
            })
            .answers("Talk", move |asked| talks.lock().expect("lock").talk(asked))
            .answers("Protection", move |asked| {
                protections.lock().expect("lock").protection(asked)
            });
        let (fake, client) = start(data).await;
        let watched = Watched {
            repos: repos.iter().map(ToString::to_string).collect(),
            ..watched
        };
        let cloud = GitHubCloud::new(client, watched);
        Self { fake, shop, cloud }
    }

    /// GitHub gives its lists, but no pull request in full.
    pub fn gives_only_lists(&self) {
        self.edit(|shop| shop.whole = Some(Reply::says(500, "Oops")));
    }

    /// What GitHub says about any single one in full.
    pub fn answers_in_full(&self, reply: Reply) {
        self.edit(|shop| shop.whole = Some(reply));
    }

    /// What GitHub says about this one of `shop/pay` in full.
    pub fn answer_in_full(&self, number: u32) -> Value {
        self.edit(|shop| shop.answer_in_full(number))
    }

    pub fn takes_for_a_page(&self, takes: Duration) {
        self.edit(|shop| shop.takes = takes);
    }

    /// Somebody pushes while one is read in full.
    pub fn pushes_after_a_page(&self) {
        self.edit(|shop| shop.pushes_after_a_page = true);
    }

    /// What the rules of `shop/pay` ask for before a merge into `main`.
    pub fn rules(&self, rules: Value) {
        let path = "/repos/shop/pay/rules/branches/main";
        self.fake.edit(|github| github.put(path, rules));
    }

    /// What the older protection of its `main` asks for.
    pub fn protect(&self, rule: Value) {
        self.edit(|shop| shop.protected.insert("main".into(), rule));
    }

    pub fn edit<T>(&self, change: impl FnOnce(&mut Shop) -> T) -> T {
        change(&mut self.shop.lock().expect("lock"))
    }

    pub fn put(&self, repo: &str, pr: Value) {
        self.edit(|shop| {
            let prs = shop.prs.get_mut(repo).expect("a repo");
            prs.retain(|known| known["number"] != pr["number"]);
            prs.insert(0, pr);
        });
    }

    pub fn run(&self, repo: &str, run: Value) {
        let repo = format!("/repos/{repo}");
        self.fake.edit(|github| github.actions.put(&repo, run));
    }

    pub fn breaks(&self, repo: &str, reply: Reply) {
        self.edit(|shop| shop.broken.insert(repo.into(), reply));
    }

    pub async fn fetch(&self, ask: &GitHubAsk) -> GitHubFetched {
        self.cloud.fetch(ask).await.expect("an answer")
    }

    /// What GitHub gives for every page of the list.
    pub fn gives(&self, repo: &str, nodes: &[Value], next: Option<&str>) {
        let data = json!({"repository": {
            "viewerPermission": "WRITE",
            "defaultBranchRef": {"name": "main"},
            "pullRequests": {
                "pageInfo": {"hasNextPage": next.is_some(), "endCursor": next},
                "nodes": nodes,
            },
        }});
        self.breaks(repo, Reply::graph(&data, &[]));
    }

    /// The questions with this name, by repo.
    pub fn asked(&self, name: &str) -> Vec<String> {
        self.variables(name).iter().map(Shop::repo).collect()
    }

    /// Whether these questions want to know which issues get closed.
    pub fn closes(&self, name: &str) -> Vec<bool> {
        let variables = self.variables(name).into_iter();
        let closes = variables.map(|x| x["closes"].as_bool().expect("yes or no"));
        closes.collect()
    }

    pub fn variables(&self, name: &str) -> Vec<Value> {
        let seen = self.fake.seen().into_iter();
        let seen = seen.filter(|seen| seen.url.path() == "/graphql");
        let seen = seen.filter(|seen| seen.operation().as_deref() == Some(name));
        seen.map(|seen| seen.json()["variables"].clone()).collect()
    }
}

pub fn whole() -> GitHubAsk {
    GitHubAsk {
        watched: true,
        whole: true,
        ..GitHubAsk::default()
    }
}

/// The question of a round after the first one.
pub fn next() -> GitHubAsk {
    GitHubAsk {
        whole: false,
        ..whole()
    }
}

pub fn id(repo: &str, number: u32) -> PrId {
    let repo = repo.into();
    PrId { repo, number }
}

pub fn ids(fetched: &GitHubFetched) -> Vec<String> {
    let data = fetched.data.iter();
    let prs = data.flat_map(|data| &data.prs);
    prs.map(|pr| pr.id.to_string()).collect()
}

pub fn prs_of(repo: &str) -> GitHubPart {
    GitHubPart::Prs(repo.into())
}

pub async fn after(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

pub fn news(repo: &str, minute: u32) -> Value {
    json!({
        "updated_at": format!("2026-12-24T{:02}:{:02}:00Z", minute / 60, minute % 60),
        "repository": {"full_name": repo},
        "subject": {"type": "PullRequest"},
    })
}

pub const NODE_4: &str = "repository.pullRequests.nodes.3.mergeStateStatus";

/// How many lists were read about a minute after the first round, when this came
/// after that inbox.
pub async fn lists_after(inbox: Value, new: Value) -> usize {
    let numbers: Vec<u32> = (1..=95).collect();
    let world = World::with(&SHOP[..3], &numbers, true).await;
    world.fake.edit(|data| data.put("/notifications", inbox));
    world.fetch(&whole()).await;
    world.fake.edit(|data| data.put("/notifications", new));
    after(65).await;
    world.fetch(&next()).await;
    // Each of them has ten pages.
    world.asked("OpenPrs").len() / 10 - 3
}

/// The checks as GitHub gives them.
pub fn rollup(total: usize, nodes: &Value) -> Value {
    let state = summary(nodes);
    json!({"state": state, "contexts": {"totalCount": total, "nodes": nodes}})
}

pub const ROLLUP: &str = "/commits/nodes/0/commit/statusCheckRollup";

pub fn run(name: &str, status: &str, conclusion: Option<&str>) -> Value {
    json!({
        "__typename": "CheckRun",
        "databaseId": 55,
        "name": name,
        "status": status,
        "conclusion": conclusion,
        "startedAt": "2026-12-23T10:00:00Z",
        "detailsUrl": "https://github.com/shop/pay/actions/runs/9/job/55",
        "checkSuite": {
            "app": {"databaseId": 15368},
            "workflowRun": {
                "databaseId": 9,
                "runAttempt": 1,
                "event": "pull_request",
                "workflow": {"databaseId": 3, "name": "CI"},
            },
        },
    })
}

pub fn runs_of(repo: &str) -> GitHubPart {
    GitHubPart::Runs(repo.into())
}

pub fn named(repo: &str, id: u64) -> RunId {
    let repo = repo.into();
    RunId { repo, id }
}

/// With this run in front of the user, which the engine then asks for by name.
pub fn on_screen(repo: &str, id: u64) -> GitHubAsk {
    GitHubAsk {
        on_screen: Some(ItemRef::Run(id)),
        runs: vec![named(repo, id)],
        ..next()
    }
}

pub fn run_ids(fetched: &GitHubFetched) -> Vec<u64> {
    let data = fetched.data.iter();
    data.flat_map(|data| &data.runs).map(|run| run.id).collect()
}

impl World {
    /// How often this was asked for, below the actions of a repo.
    pub fn asked_actions(&self, repo: &str, below: &str) -> usize {
        let path = format!("/repos/{repo}/actions/{below}");
        let seen = self.fake.seen().into_iter();
        let seen = seen.filter(|seen| seen.url.path() == path);
        seen.filter(|seen| !seen.url.query().is_some_and(|x| x.contains("status=")))
            .count()
    }

    pub fn asked_waiting(&self) -> usize {
        let seen = self.fake.seen().into_iter();
        let query = |seen: &Seen| seen.url.query().unwrap_or_default().to_string();
        seen.filter(|seen| query(seen).contains("status=waiting"))
            .count()
    }

    pub fn breaks_runs(&self, repo: &str, reply: Reply) {
        let path = format!("/repos/{repo}/actions/runs");
        self.fake.on("GET", API, &path, reply);
    }
}

/// How GitHub sums up all checks of a commit. Of several runs of a check, only the newest
/// one counts for it.
pub fn summary(checks: &Value) -> &'static str {
    let all = || checks.as_array().into_iter().flatten();
    let source = |check: &Value| {
        let run = &check["checkSuite"]["workflowRun"];
        (
            check["name"].clone(),
            run["workflow"].clone(),
            run["event"].clone(),
        )
    };
    let is_replaced = |old: &Value| {
        let is_newer = |new: &Value| {
            let times = new["startedAt"].as_str().zip(old["completedAt"].as_str());
            times.is_some_and(|(start, end)| start >= end) && source(new) == source(old)
        };
        all().any(is_newer)
    };
    let is = |field: &str, value: &str| {
        let mut counted = all().filter(|check| !is_replaced(check));
        counted.any(|check| check[field] == value)
    };
    if is("conclusion", "FAILURE") || is("state", "FAILURE") {
        "FAILURE"
    } else if is("status", "IN_PROGRESS") || is("status", "QUEUED") || is("state", "PENDING") {
        "PENDING"
    } else {
        "SUCCESS"
    }
}

pub const PAY: &str = "shop/pay";

/// A finished check of the workflow `CI`.
pub fn check(name: &str, conclusion: &str) -> Value {
    run(name, "COMPLETED", Some(conclusion))
}

/// The usual pull request with these checks and nothing against it.
pub fn with_checks(checks: &[Value]) -> Value {
    let mut pr = node(7);
    let listed = &checks[..checks.len().min(100)];
    let mut listed = rollup(checks.len(), &json!(listed));
    listed["state"] = json!(summary(&json!(checks)));
    *pr.pointer_mut(ROLLUP).expect("a field") = listed;
    pr["whole"] = json!({"checks": checks});
    pr
}

pub fn fine() -> Value {
    with_checks(&[check("Test", "SUCCESS")])
}

/// The same with these lists, which only the question about one pull request reads.
pub fn with(lists: &Value) -> Value {
    let mut pr = fine();
    pr["whole"] = lists.clone();
    pr["whole"]["checks"] = Value::Null;
    pr
}

pub async fn world(pr: Value) -> World {
    let world = World::new(&[PAY], &[]).await;
    world.put(PAY, pr);
    world
}

/// The only pull request of an answer.
pub fn only(fetched: GitHubFetched) -> Pr {
    let mut prs = fetched.data.expect("data").prs;
    assert_eq!(prs.len(), 1);
    prs.remove(0)
}

pub fn is_clean(pr: &Pr) -> bool {
    pr.clean == Cleanliness::Clean(pr.head.clone())
}

/// What nobody knows, if nothing is wrong.
pub fn unproven(pr: &Pr) -> &[Gap] {
    match &pr.clean {
        Cleanliness::Unknown(gaps) => gaps,
        other => panic!("{other:?}"),
    }
}
