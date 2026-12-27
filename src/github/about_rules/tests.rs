use serde_json::{Value, json};

use super::*;
use crate::github::fake::{API, Data, Fake, Reply};
use crate::github::rules::NO_PROTECTION;
use crate::github::tests::start;
use crate::github::{GitHubCloud, Watched};
use crate::ports::{GitHub, PortError};

const RULES: &str = "/repos/shop/pay/rules/branches/main";
const PLAN: &str = "Upgrade to GitHub Pro or make this repository public to enable this feature.";

/// A branch whose rulesets and older protection say this.
async fn world(rulesets: Value, old: Value) -> (Fake, GitHubCloud) {
    branch(rulesets, json!({ "refUpdateRule": old })).await
}

async fn branch(rulesets: Value, branch: Value) -> (Fake, GitHubCloud) {
    let answer = json!({"repository": {"ref": branch}});
    let data = Data::default()
        .person("ghp_made-up-by-alex", 101, "alex")
        .page(RULES, rulesets)
        .answers("Protection", move |_| Reply::graph(&answer, &[]));
    let (fake, client) = start(data).await;
    (fake, GitHubCloud::new(client, Watched::default()))
}

async fn read(rulesets: Value, old: Value) -> BranchRules {
    let (_fake, cloud) = world(rulesets, old).await;
    let rules = cloud.branch_rules("shop/pay", "main").await;
    rules.expect("rules")
}

fn rule(kind: &str) -> Value {
    json!([{"type": kind, "parameters": {}}])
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

/// It asks for nothing and even allows to overwrite the branch.
fn empty_protection() -> Value {
    json!({
        "requiredStatusCheckContexts": null,
        "requiresCodeOwnerReviews": false,
        "requiresConversationResolution": false,
        "requiresLinearHistory": false,
        "requiresSignatures": false,
        "allowsForcePushes": true,
        "requiredApprovingReviewCount": null,
    })
}

fn protection(name: &str, value: Value) -> Value {
    let mut rule = empty_protection();
    rule[name] = value;
    rule
}

#[tokio::test(start_paused = true)]
async fn a_branch_without_rules_is_not_protected() {
    let expected = BranchRules {
        branch: "main".into(),
        required: Vec::new(),
        has_other_checks: false,
        is_protected: false,
    };
    assert_eq!(read(json!([]), Value::Null).await, expected);
    assert_eq!(read(json!([]), empty_protection()).await, expected);
}

#[tokio::test(start_paused = true)]
async fn rulesets_and_old_protection_both_count() {
    let old = protection("requiredStatusCheckContexts", json!(["lint", null]));
    let rules = read(json!([checks(&[("build", None)])]), old.clone()).await;
    assert_eq!(rules.required, ["build", "lint"]);
    assert!(rules.is_protected);

    for (rulesets, old) in [
        (json!([checks(&[("build", None)])]), Value::Null),
        (json!([]), old),
        (json!([]), protection("allowsForcePushes", json!(false))),
        (
            json!([]),
            protection("requiredApprovingReviewCount", json!(1)),
        ),
    ] {
        let shown = format!("{rulesets} {old}");
        assert!(read(rulesets, old).await.is_protected, "{shown}");
    }
}

/// The two kinds can name the same check, and one of them can also name its app.
#[tokio::test(start_paused = true)]
async fn required_checks_are_named_once() {
    let rulesets = json!([checks(&[
        ("build", Some(15368)),
        ("test", None),
        ("build", None)
    ])]);
    let old = protection("requiredStatusCheckContexts", json!(["test", "build"]));
    assert_eq!(read(rulesets, old).await.required, ["build", "test"]);
}

#[tokio::test(start_paused = true)]
async fn a_rule_we_do_not_know_still_protects() {
    for kind in ["something_new", "workflows"] {
        let rules = read(rule(kind), Value::Null).await;
        assert!(rules.is_protected, "{kind}");
        assert!(rules.has_other_checks, "{kind}");
        assert!(rules.required.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn only_what_keeps_people_from_pushing_protects() {
    for kind in ["pull_request", "non_fast_forward", "update", "merge_queue"] {
        let rules = read(rule(kind), Value::Null).await;
        assert!(rules.is_protected, "{kind}");
        assert!(!rules.has_other_checks, "{kind}");
    }
    for kind in NO_PROTECTION {
        let rules = read(rule(kind), Value::Null).await;
        assert!(!rules.is_protected, "{kind}");
        assert!(!rules.has_other_checks, "{kind}");
    }
}

/// Nobody forgot a rule there: GitHub doesn't offer any.
#[tokio::test(start_paused = true)]
async fn a_plan_without_rules_is_not_unprotected() {
    let read = async |old| {
        let (fake, cloud) = world(json!([]), old).await;
        let refusal = Reply::says(403, PLAN);
        fake.on("GET", API, RULES, refusal);
        cloud.branch_rules("shop/pay", "main").await
    };
    let Err(PortError::Refused(why)) = read(Value::Null).await else {
        panic!("it says something about the branch");
    };
    assert!(
        why.starts_with("GitHub offers no rules for the branches"),
        "{why}"
    );
    assert!(why.ends_with(PLAN), "{why}");

    // A rule that is there counts whatever the plan says.
    let old = protection("requiredStatusCheckContexts", json!(["lint"]));
    let rules = read(old).await.expect("rules");
    assert_eq!(rules.required, ["lint"]);
}

#[tokio::test(start_paused = true)]
async fn a_branch_that_github_does_not_have_is_no_unprotected_one() {
    let (_fake, cloud) = branch(json!([]), Value::Null).await;
    let rules = cloud.branch_rules("shop/pay", "main").await;
    let why = "GitHub has no branch \"main\" in this repo.";
    assert_eq!(rules, Err(PortError::Refused(why.into())));
}

#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_an_error() {
    let (first, no_rulesets) = world(json!([]), Value::Null).await;
    first.on("GET", API, RULES, Reply::says(500, "Oops"));
    let (second, no_protection) = world(json!([]), Value::Null).await;
    second.edit(|github| github.fail_after("Protection", 0));
    for cloud in [no_rulesets, no_protection] {
        let rules = cloud.branch_rules("shop/pay", "main").await;
        let why = rules.expect_err("not read").to_string();
        assert!(why.contains("error 500"), "{why}");
    }
}

/// It must never change anything on GitHub.
#[tokio::test(start_paused = true)]
async fn reading_the_rules_changes_nothing() {
    let (fake, cloud) = world(json!([]), Value::Null).await;
    cloud.branch_rules("shop/pay", "main").await.expect("rules");
    let asked = fake.seen();
    assert!(!asked.is_empty());
    for request in asked {
        let is_query = request.method == "POST" && request.url.path().ends_with("/graphql");
        assert!(
            request.method == "GET" || is_query,
            "{} {}",
            request.method,
            request.url
        );
    }
}
