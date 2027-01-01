use serde_json::{Value, json};

use super::*;
use crate::github::fake::{API, Data, Fake, GitHubReply, Reply};
use crate::github::rules::ABOUT_NO_CHECK;
use crate::github::tests::start;
use crate::github::{GitHubCloud, Watched};
use crate::ports::{GitHub, PortError};

const RULES: &str = "/repos/shop/pay/rules/branches/main";
const BRANCH: &str = "/repos/shop/pay/branches/main";
const PLAN: &str = "Upgrade to GitHub Pro or make this repository public to enable this feature.";
const NOT_ALL: &str = "\"main\" has a protection on GitHub that your login can't see in full.";

/// What GitHub says about a branch.
struct Branch {
    rulesets: Value,
    shown: Value,
    /// What the older protection holds the login to.
    held: Value,
}

impl Branch {
    fn with(rulesets: Value) -> Self {
        let is_protected = rulesets != json!([]);
        Self {
            rulesets,
            shown: shown(is_protected, false, &[]),
            held: Value::Null,
        }
    }

    /// Only with the older protection, which asks for these checks.
    fn older(contexts: &[&str], held: Value) -> Self {
        Self {
            rulesets: json!([]),
            shown: shown(true, true, contexts),
            held,
        }
    }

    async fn start(self) -> (Fake, GitHubCloud) {
        let answer = json!({"repository": {"ref": {"refUpdateRule": self.held}}});
        let data = Data::default()
            .person("ghp_made-up-by-alex", 101, "alex")
            .page(RULES, self.rulesets)
            .page(BRANCH, self.shown)
            .answers("HeldTo", move |_| Reply::graph(&answer, &[]));
        let (fake, client) = start(data).await;
        (fake, GitHubCloud::new(client, Watched::default()))
    }

    async fn ask(self) -> Result<BranchRules, PortError> {
        let (_fake, cloud) = self.start().await;
        cloud.branch_rules("shop/pay", "main").await
    }

    async fn read(self) -> BranchRules {
        self.ask().await.expect("rules")
    }
}

fn shown(is_protected: bool, has_older: bool, contexts: &[&str]) -> Value {
    json!({
        "name": "main",
        "protected": is_protected,
        "protection": {
            "enabled": has_older,
            "required_status_checks": {
                "enforcement_level": if contexts.is_empty() { "off" } else { "non_admins" },
                "contexts": contexts,
                "checks": [],
            },
        },
    })
}

fn rule(kind: &str) -> Value {
    json!({"type": kind, "parameters": {}})
}

fn checks(names: &[(&str, Option<u64>)]) -> Value {
    let checks = names.iter().map(|(name, app)| match app {
        Some(app) => json!({"context": name, "integration_id": app}),
        None => json!({"context": name}),
    });
    let checks: Vec<Value> = checks.collect();
    json!({
        "type": "required_status_checks",
        "parameters": {"required_status_checks": checks},
    })
}

fn of_kind(kind: &str) -> Value {
    if kind == "required_status_checks" {
        checks(&[("build", None)])
    } else {
        rule(kind)
    }
}

fn held(checks: &Value, allows_force_pushes: bool, reviews: Option<i64>) -> Value {
    json!({
        "requiredStatusCheckContexts": checks,
        "allowsForcePushes": allows_force_pushes,
        "requiredApprovingReviewCount": reviews,
    })
}

fn stops(rules: &BranchRules) -> [Option<bool>; 2] {
    [rules.stops_pushes, rules.stops_overwriting]
}

fn refused(result: Result<BranchRules, PortError>) -> String {
    match result {
        Err(PortError::Refused(why)) => why,
        other => panic!("it says something about the branch: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_branch_without_rules_is_not_protected() {
    let expected = BranchRules {
        branch: "main".into(),
        required: Vec::new(),
        others: OtherChecks::No,
        stops_pushes: Some(false),
        stops_overwriting: Some(false),
    };
    assert_eq!(Branch::with(json!([])).read().await, expected);
}

#[tokio::test(start_paused = true)]
async fn rulesets_and_old_protection_both_count() {
    let rules = Branch {
        rulesets: json!([checks(&[("build", None)])]),
        ..Branch::older(&["lint"], held(&json!(["test", null]), false, None))
    };
    let rules = rules.read().await;
    assert_eq!(rules.required, ["build", "lint", "test"]);
    assert_eq!(stops(&rules), [Some(true); 2]);
}

/// The two kinds can name the same check, and one of them can also name its app.
#[tokio::test(start_paused = true)]
async fn required_checks_are_named_once() {
    let same = [("build", Some(15368)), ("test", None), ("build", None)];
    let rules = Branch {
        rulesets: json!([checks(&same)]),
        ..Branch::older(&["test"], held(&json!(["test", "build"]), false, None))
    };
    assert_eq!(rules.read().await.required, ["build", "test"]);
}

#[tokio::test(start_paused = true)]
async fn each_kind_of_rule_stops_what_it_is_for() {
    for (kind, expected) in [
        ("pull_request", [Some(true), None]),
        ("required_status_checks", [Some(true), None]),
        ("merge_queue", [Some(true), None]),
        ("workflows", [Some(true), None]),
        ("non_fast_forward", [Some(false), Some(true)]),
        ("update", [Some(true); 2]),
        ("lock_branch", [Some(true); 2]),
    ] {
        let rules = Branch::with(json!([of_kind(kind)])).read().await;
        assert_eq!(stops(&rules), expected, "{kind}");
    }
    let usual = json!([
        rule("pull_request"),
        rule("non_fast_forward"),
        rule("deletion")
    ]);
    assert_eq!(stops(&Branch::with(usual).read().await), [Some(true); 2]);

    let others = ABOUT_NO_CHECK.into_iter().filter(|kind| {
        let stops = ["lock_branch", "merge_queue", "non_fast_forward", "update"];
        !stops.contains(kind)
    });
    for kind in others.chain(["required_linear_history", "required_signatures"]) {
        let rules = Branch::with(json!([rule(kind)])).read().await;
        assert_eq!(stops(&rules), [Some(false); 2], "{kind}");
        assert_eq!(rules.others, OtherChecks::No, "{kind}");
    }
}

/// It may protect the branch and wait for something, so nothing is missing for sure.
#[tokio::test(start_paused = true)]
async fn a_rule_we_do_not_know_may_do_anything() {
    let unknown = OtherChecks::Unknown("something_new".into());
    let rules = Branch::with(json!([rule("something_new")])).read().await;
    assert_eq!((stops(&rules), &rules.others), ([None; 2], &unknown));

    // What is known besides it still counts.
    let both = json!([rule("update"), rule("something_new"), rule("deletion")]);
    let rules = Branch::with(both).read().await;
    assert_eq!((stops(&rules), &rules.others), ([Some(true); 2], &unknown));
}

#[tokio::test(start_paused = true)]
async fn only_what_waits_for_something_is_another_check() {
    for kind in OTHER_CHECKS {
        for rules in [
            json!([rule(kind)]),
            json!([rule(kind), rule("something_new")]),
            json!([rule("something_new"), rule(kind)]),
        ] {
            let rules = Branch::with(rules).read().await;
            assert_eq!(rules.others, OtherChecks::Yes, "{kind}");
        }
    }
    for kind in ["pull_request", "merge_queue", "required_status_checks"] {
        let rules = Branch::with(json!([of_kind(kind)])).read().await;
        assert_eq!(rules.others, OtherChecks::No, "{kind}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_older_protection_stops_what_it_holds_the_login_to() {
    for (checks, allows, reviews, expected) in [
        (Value::Null, false, Some(1), [Some(true); 2]),
        // A pull request is needed, but nobody has to approve it.
        (Value::Null, true, Some(0), [Some(true), Some(false)]),
        (Value::Null, false, None, [None, Some(true)]),
        (json!(["lint"]), true, None, [Some(true), Some(false)]),
    ] {
        let shown = format!("{checks} {allows} {reviews:?}");
        let rules = Branch::older(&[], held(&checks, allows, reviews));
        assert_eq!(stops(&rules.read().await), expected, "{shown}");
    }
}

/// Such as an admin, whom the older protection can leave out.
#[tokio::test(start_paused = true)]
async fn a_login_that_is_left_out_does_not_see_an_open_branch() {
    for held in [Value::Null, held(&Value::Null, true, None)] {
        let rules = Branch::older(&[], held.clone()).read().await;
        assert_eq!(stops(&rules), [None; 2], "{held}");
        assert!(rules.required.is_empty());

        let rules = Branch::older(&["lint"], held.clone()).read().await;
        assert_eq!(rules.required, ["lint"]);
        assert_eq!(stops(&rules), [Some(true), None], "{held}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_protection_that_can_not_be_seen_is_an_error() {
    let hidden = Branch {
        shown: shown(true, false, &[]),
        ..Branch::with(json!([]))
    };
    assert_eq!(refused(hidden.ask().await), NOT_ALL);

    // GitHub says nothing about its checks.
    let mut without_checks = Branch::older(&[], held(&Value::Null, false, Some(1)));
    without_checks.shown["protection"] = json!({"enabled": true});
    assert_eq!(refused(without_checks.ask().await), NOT_ALL);
}

/// Nobody forgot a rule there: GitHub doesn't offer any.
#[tokio::test(start_paused = true)]
async fn a_plan_without_rules_is_not_unprotected() {
    let ask = async |branch: Branch| {
        let (fake, cloud) = branch.start().await;
        fake.on("GET", API, RULES, Reply::says(403, PLAN));
        cloud.branch_rules("shop/pay", "main").await
    };
    let why = refused(ask(Branch::with(json!([]))).await);
    let start = "GitHub offers no rules for the branches";
    assert!(why.starts_with(start) && why.ends_with(PLAN), "{why}");

    // A rule that is there counts whatever the plan says.
    let older = Branch::older(&["lint"], held(&Value::Null, false, Some(1)));
    let rules = ask(older).await.expect("rules");
    assert_eq!(rules.required, ["lint"]);
    let hidden = Branch {
        shown: shown(true, false, &[]),
        ..Branch::with(json!([]))
    };
    assert_eq!(refused(ask(hidden).await), NOT_ALL);
}

#[tokio::test(start_paused = true)]
async fn a_branch_that_github_does_not_have_is_no_unprotected_one() {
    let (fake, cloud) = Branch::with(json!([])).start().await;
    fake.on("GET", API, BRANCH, Reply::says(404, "Branch not found"));
    let why = refused(cloud.branch_rules("shop/pay", "main").await);
    assert!(why.starts_with("GitHub has no branch \"main\""), "{why}");
}

#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_an_error() {
    let older = || Branch::older(&["lint"], held(&Value::Null, false, Some(1)));
    for path in [RULES, BRANCH] {
        let (fake, cloud) = older().start().await;
        fake.on("GET", API, path, Reply::says(500, "Oops"));
        let rules = cloud.branch_rules("shop/pay", "main").await;
        let why = rules.expect_err("not read").to_string();
        assert!(why.contains("error 500"), "{path}: {why}");
    }
    let (fake, cloud) = older().start().await;
    fake.edit(|github| github.fail_after("HeldTo", 0));
    let rules = cloud.branch_rules("shop/pay", "main").await;
    let why = rules.expect_err("not read").to_string();
    assert!(why.contains("error 500"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_part_that_github_refuses_is_an_error() {
    for (rule, path) in [
        (
            held(&Value::Null, false, None),
            "requiredApprovingReviewCount",
        ),
        (Value::Null, "allowsForcePushes"),
    ] {
        let answer = json!({"repository": {"ref": {"refUpdateRule": rule}}});
        let path = format!("repository.ref.refUpdateRule.{path}");
        let (fake, cloud) = Branch::older(&["lint"], Value::Null).start().await;
        fake.edit(|github| {
            let refuses = move |_: &Value| Reply::graph(&answer, &[("FORBIDDEN", &path)]);
            *github = std::mem::take(github).answers("HeldTo", refuses);
        });
        let rules = cloud.branch_rules("shop/pay", "main").await;
        assert!(rules.is_err(), "{rules:?}");
    }
}

/// It must never change anything on GitHub.
#[tokio::test(start_paused = true)]
async fn reading_the_rules_changes_nothing() {
    let older = Branch::older(&["lint"], held(&Value::Null, false, Some(1)));
    let (fake, cloud) = older.start().await;
    cloud.branch_rules("shop/pay", "main").await.expect("rules");
    let asked = fake.seen();
    assert!(asked.iter().any(|request| request.method == "POST"));
    for request in asked {
        let body = String::from_utf8_lossy(&request.body);
        let is_question = request.method == "POST" && body.contains("\"query\":\"query ");
        assert!(
            request.method == "GET" || is_question,
            "{} {body}",
            request.method
        );
    }
}
