//! One repo that changes: it takes what is pushed, opened and written, and shows that from
//! then on.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use super::GitHubCloud;
use super::fake::{Fake, GitHubReply, Reply, Seen};
use super::made_up::node;
use super::world::{ROLLUP, Shop, World, rollup, run};

pub const REPO: &str = "shop/pay";
pub const PULLS: &str = "/repos/shop/pay/pulls";
/// The next pull request.
pub const NUMBER: u32 = 8;

/// The private repo `shop/pay`, where every check passes at once.
pub struct Living {
    pub fake: Fake,
    pub shop: Arc<Mutex<Shop>>,
    pub commit_of: Arc<CommitOf>,
    pub cloud: Arc<GitHubCloud>,
}

/// The newest commit of a branch that was pushed.
pub type CommitOf = dyn Fn(&str) -> String + Send + Sync;

/// What somebody reads there.
#[derive(Debug)]
pub struct Shown {
    pub title: String,
    pub body: String,
    pub is_draft: bool,
    pub head: String,
}

impl Living {
    pub async fn new(commit_of: Arc<CommitOf>) -> Self {
        let World { fake, shop, cloud } = World::new(&[REPO], &[]).await;
        let (opens, lists, talks) = (shop.clone(), shop.clone(), shop.clone());
        let (reads, writes) = (shop.clone(), shop.clone());
        let newest = commit_of.clone();
        let about = json!({"repository": {
            "visibility": "PRIVATE",
            "defaultBranchRef": {"name": "main"},
            "pullRequests": {"nodes": [{"title": "feat: pay by card"}]},
            "pullRequestTemplates": [],
        }});
        fake.edit(|github| {
            let data = std::mem::take(github);
            *github = data
                .query("AboutRepo", Reply::graph(&about, &[]))
                .route("POST", PULLS, move |seen| {
                    let new = seen.json();
                    let branch = new["head"].as_str().expect("a branch");
                    let pr = opened(&new, &newest(branch));
                    let answer = listed(&pr);
                    in_shop(&opens, |prs| prs.push(pr));
                    Reply::json(201, &answer)
                })
                .route("GET", PULLS, move |_| {
                    let all = in_shop(&lists, |prs| prs.iter().map(listed).collect::<Value>());
                    Reply::json(200, &all)
                })
                .answers("PrTexts", move |_| {
                    let pr = in_shop(&talks, |prs| prs[0].clone());
                    let texts = json!({"title": pr["title"], "body": pr["body"]});
                    Reply::graph(&json!({"repository": {"pullRequest": texts}}), &[])
                })
                .answers("Description", move |_| {
                    let pr = in_shop(&reads, |prs| prs[0].clone());
                    let texts = json!({
                        "id": "PR_8",
                        "state": pr["state"],
                        "body": pr["body"],
                        "viewerCanUpdate": true,
                        "userContentEdits": edits(&pr),
                    });
                    Reply::graph(&json!({"repository": {"pullRequest": texts}}), &[])
                })
                .answers("Describe", move |asked| {
                    let pr = in_shop(&writes, |prs| {
                        let pr = &mut prs[0];
                        pr["body"] = asked["body"].clone();
                        let edits = pr["whole"]["edits"].as_u64().unwrap_or(1) + 1;
                        pr["whole"]["edits"] = json!(edits);
                        pr.clone()
                    });
                    let pr = json!({"body": pr["body"], "userContentEdits": edits(&pr)});
                    Reply::graph(&json!({"updatePullRequest": {"pullRequest": pr}}), &[])
                });
        });
        Self {
            fake,
            shop,
            commit_of,
            cloud: Arc::new(cloud),
        }
    }

    /// Shows the commits that were pushed since, as GitHub does a moment later.
    pub fn take_pushes(&self) {
        in_shop(&self.shop, |prs| {
            for pr in prs {
                let branch = pr["headRefName"].as_str().expect("a branch");
                let commit = (self.commit_of)(branch);
                point_to(pr, &commit);
            }
        });
    }

    /// All pull requests that were opened, as they are now.
    pub fn shown(&self) -> Vec<Shown> {
        let text = |value: &Value| value.as_str().expect("a text").to_string();
        let shown = |pr: &Value| Shown {
            title: text(&pr["title"]),
            body: text(&pr["body"]),
            is_draft: pr["isDraft"] == true,
            head: text(&pr["headRefOid"]),
        };
        in_shop(&self.shop, |prs| prs.iter().map(shown).collect())
    }

    /// All that was sent to change something, by its path or its name.
    pub fn changes(&self) -> Vec<String> {
        let changes = changes(&self.fake).into_iter();
        let name = |seen: crate::github::fake::Seen| match seen.url.path() {
            "/graphql" => seen.operation().expect("a name"),
            path => format!("{} {path}", seen.method),
        };
        changes.map(name).collect()
    }
}

pub fn in_shop<T>(shop: &Mutex<Shop>, change: impl FnOnce(&mut Vec<Value>) -> T) -> T {
    let mut shop = shop.lock().unwrap_or_else(PoisonError::into_inner);
    change(shop.prs.get_mut(REPO).expect("the repo"))
}

pub fn edits(pr: &Value) -> Value {
    json!({"totalCount": pr["whole"]["edits"].as_u64().unwrap_or(0), "nodes": []})
}

pub fn opened(new: &Value, commit: &str) -> Value {
    let mut pr = node(NUMBER);
    pr["title"] = new["title"].clone();
    pr["body"] = new["body"].clone();
    pr["isDraft"] = new["draft"].clone();
    pr["headRefName"] = new["head"].clone();
    pr["baseRefName"] = new["base"].clone();
    pr["author"] = json!({"__typename": "User", "login": "alex", "databaseId": 101});
    point_to(&mut pr, commit);
    let check = run("Test", "COMPLETED", Some("SUCCESS"));
    *pr.pointer_mut(ROLLUP).expect("a field") = rollup(1, &json!([check]));
    pr
}

pub fn point_to(pr: &mut Value, commit: &str) {
    pr["headRefOid"] = json!(commit);
    pr["commits"]["nodes"][0]["commit"]["oid"] = json!(commit);
}

pub fn listed(pr: &Value) -> Value {
    json!({
        "number": pr["number"],
        "state": "open",
        "created_at": "2026-12-24T10:00:05Z",
        "user": {"id": 101},
        "head": {"ref": pr["headRefName"]},
        "base": {"ref": pr["baseRefName"]},
    })
}

/// All that was sent to change something.
pub fn changes(fake: &Fake) -> Vec<Seen> {
    let is_change = |seen: &Seen| match seen.url.path() {
        "/graphql" => seen.json()["query"]
            .as_str()
            .is_some_and(|text| text.starts_with("mutation")),
        _ => seen.method != "GET",
    };
    let seen = fake.seen().into_iter();
    seen.filter(is_change).collect()
}
