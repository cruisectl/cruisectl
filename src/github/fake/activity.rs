//! What people did in the repos of the small GitHub, for the questions of a report.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde_json::{Value, json};

use super::{Data, Reply};

/// GitHub gives at most so many at once.
const MOST: usize = 100;

/// A repo with what was done in it.
#[derive(Clone, Default)]
pub(crate) struct Repo {
    /// Those that the user has to do with.
    pub(crate) mine: Vec<Value>,
    pub(crate) merged: Vec<Value>,
    /// Commits on the default branch, the newest first.
    pub(crate) commits: Vec<Value>,
    pub(crate) deployments: Vec<Value>,
    /// The name of today, if it had another one before.
    pub(crate) renamed: Option<String>,
    /// Parts that GitHub refuses, as pairs of the name of the question and a path.
    pub(crate) refused: Vec<(&'static str, &'static str)>,
}

/// These repos, and all others don't exist.
pub(crate) fn with_repos(data: Data, repos: &[(&str, Repo)]) -> Data {
    let repos: BTreeMap<String, Repo> = repos
        .iter()
        .map(|(name, repo)| (name.to_string(), repo.clone()))
        .collect();
    let same = repos.clone();
    let merged = repos.clone();
    data.answers_text("DoneInPrs", move |asked, question| {
        in_prs(&repos, asked, question)
    })
    .answers_text("DoneInRepo", move |asked, question| {
        in_repo(&same, asked, question)
    })
    .answers_text("MergedPrs", move |asked, _| merged_prs(&merged, asked))
}

fn in_prs(repos: &BTreeMap<String, Repo>, asked: &Value, question: &str) -> Reply {
    let Some((name, repo)) = find(repos, asked) else {
        return nothing();
    };
    let search = asked["search"].as_str().expect("a search");
    assert!(search.contains("(involves:@me OR reviewed-by:@me)"));
    let mut prs = search_in(&repo.mine, &name, &asked["search"]);
    for pr in prs.iter_mut().filter(|pr| !pr.is_null()) {
        let me = &asked["me"];
        // The first one is about the comments in a review.
        cut(&mut pr["commits"], arguments(question, "commits", 0), me);
        cut(&mut pr["reviews"], arguments(question, "reviews", 0), me);
        cut(&mut pr["comments"], arguments(question, "comments", 1), me);
        let reviews = pr["reviews"].get_mut("nodes").and_then(Value::as_array_mut);
        for review in reviews.into_iter().flatten() {
            cut(
                &mut review["comments"],
                arguments(question, "comments", 0),
                me,
            );
        }
    }
    let mut data = json!({
        "viewer": {"id": "U_alex"},
        "repository": {"nameWithOwner": name},
        "prs": page(&prs, asked, "after"),
    });
    if asked["count_later"] == true {
        let later = search_in(&repo.mine, &name, &asked["later"]);
        data["later"] = json!({"issueCount": later.len()});
    }
    reply("DoneInPrs", repo, data)
}

fn merged_prs(repos: &BTreeMap<String, Repo>, asked: &Value) -> Reply {
    let Some((name, repo)) = find(repos, asked) else {
        return nothing();
    };
    let search = asked["search"].as_str().expect("a search");
    assert!(search.contains(" is:merged "), "{search}");
    let merged = search_in(&repo.merged, &name, &asked["search"]);
    let data = json!({
        "repository": {"nameWithOwner": name},
        "prs": page(&merged, asked, "after"),
    });
    reply("MergedPrs", repo, data)
}

fn in_repo(repos: &BTreeMap<String, Repo>, asked: &Value, question: &str) -> Reply {
    let Some((name, repo)) = find(repos, asked) else {
        return nothing();
    };
    assert_eq!(asked["me"], "U_alex", "GitHub knows no other ID here");
    let mut answer = json!({});
    let mut data = json!({});
    if asked["with_commits"] == true {
        let since = time(&asked["since"]);
        let is_of_me = question.contains("author: {id: $me}");
        let is_asked = |commit: &&Value| {
            commit.is_null()
                || time(&commit["authoredDate"]) >= since
                    && (!is_of_me || commit["author"]["user"]["login"] == "alex")
        };
        let commits: Vec<Value> = repo.commits.iter().filter(is_asked).cloned().collect();
        let commits = page(&commits, asked, "commits");
        answer["defaultBranchRef"] = json!({"target": {"commits": commits}});
    }
    if asked["with_merged"] == true {
        let merged = search_in(&repo.merged, &name, &asked["merges"]);
        data["merged"] = page(&merged, asked, "merged");
    }
    if asked["with_deployments"] == true {
        let is_new_first = question.contains("orderBy: {field: CREATED_AT, direction: DESC}");
        let mut all = repo.deployments.clone();
        sort(&mut all, is_new_first);
        for deployment in all.iter_mut().filter(|x| !x.is_null()) {
            let arguments = arguments(question, "statuses", 0);
            cut(&mut deployment["statuses"], arguments, &Value::Null);
        }
        answer["deployments"] = page(&all, asked, "deployments");
    }
    data["repository"] = answer;
    reply("DoneInRepo", repo, data)
}

/// What a search finds, in the order that it asks for.
fn search_in(all: &[Value], name: &str, search: &Value) -> Vec<Value> {
    let search = search.as_str().expect("a search");
    assert!(search.contains("is:pr "), "{search}");
    // Only today's name finds something.
    if !search.contains(&format!("repo:{name} ")) {
        return Vec::new();
    }
    let word = |start: &str| search.split(' ').find_map(|word| word.strip_prefix(start));
    let limit = |start: &str| word(start).map(|at| at.parse::<Timestamp>().expect("a time"));
    let (since, by) = (limit("updated:>="), limit("created:<="));
    let after = limit("created:>");
    let merged = word("merged:").map(|range| {
        let (start, end) = range.split_once("..").expect("a range");
        let at = |at: &str| at.parse::<Timestamp>().expect("a time");
        // GitHub knows no parts of a second.
        at(start)..=at(end)
    });
    let is_found = |pr: &&Value| {
        // GitHub gives `null` for something that it doesn't want to show.
        pr.is_null() && after.is_none()
            || !pr.is_null()
                && since.is_none_or(|since| time(&pr["updatedAt"]) >= since)
                && by.is_none_or(|by| time(&pr["createdAt"]) <= by)
                && after.is_none_or(|after| time(&pr["createdAt"]) > after)
                && merged
                    .as_ref()
                    .is_none_or(|merged| merged.contains(&time(&pr["mergedAt"])))
    };
    let mut found: Vec<Value> = all.iter().filter(is_found).cloned().collect();
    sort(&mut found, search.contains("sort:created-desc"));
    found
}

fn sort(all: &mut [Value], is_new_first: bool) {
    // Nobody knows when something hidden was made, so here it is the newest.
    let at = |of: &Value| {
        (
            of.is_null(),
            (!of.is_null()).then(|| time(&of["createdAt"])),
        )
    };
    all.sort_by(|one, other| {
        let order = at(one).cmp(&at(other));
        if is_new_first { order.reverse() } else { order }
    });
}

/// What a question asks of a list, such as `last: 50, author: $me`.
fn arguments<'a>(question: &'a str, list: &str, place: usize) -> &'a str {
    let rest = question.split(&format!(" {list}(")).nth(place + 1);
    let arguments = rest.and_then(|rest| rest.split(')').next());
    arguments.expect("a list in the question")
}

/// Leaves what was asked for. The oldest come first, as on GitHub.
fn cut(list: &mut Value, arguments: &str, me: &Value) {
    let Some(nodes) = list.get_mut("nodes").and_then(Value::as_array_mut) else {
        return;
    };
    let count = nodes.len();
    if arguments.contains("author: $me") {
        nodes.retain(|node| node.is_null() || node["author"]["login"] == *me);
    }
    let others = count - nodes.len();
    let number = |name: &str| {
        let (_, rest) = arguments.split_once(name)?;
        rest.split(',').next()?.trim().parse::<usize>().ok()
    };
    if let Some(last) = number("last:") {
        nodes.drain(..nodes.len().saturating_sub(last));
    }
    if let Some(first) = number("first:") {
        nodes.truncate(first);
    }
    let total = list["totalCount"].as_u64().expect("a number");
    list["totalCount"] = json!(total - others as u64);
}

/// The repo that was asked for, with its name of today.
fn find<'a>(repos: &'a BTreeMap<String, Repo>, asked: &Value) -> Option<(String, &'a Repo)> {
    let text = |name: &str| asked[name].as_str().expect("a text");
    let name = format!("{}/{}", text("owner"), text("name"));
    let is_it =
        |(known, repo): &(&String, &Repo)| **known == name || repo.renamed.as_ref() == Some(&name);
    let (known, repo) = repos.iter().find(is_it)?;
    Some((repo.renamed.clone().unwrap_or_else(|| known.clone()), repo))
}

fn nothing() -> Reply {
    Reply::graph(&json!({"repository": null}), &[("NOT_FOUND", "repository")])
}

fn reply(question: &str, repo: &Repo, mut data: Value) -> Reply {
    let refused = repo.refused.iter().filter(|(of, _)| *of == question);
    let refused: Vec<_> = refused.map(|(_, path)| ("FORBIDDEN", *path)).collect();
    for (_, path) in &refused {
        let path = format!("/{}", path.replace('.', "/"));
        if let Some(part) = data.pointer_mut(&path) {
            *part = Value::Null;
        }
    }
    Reply::graph(&data, &refused)
}

/// The cursors are the places in the list.
fn page(all: &[Value], asked: &Value, cursor: &str) -> Value {
    let first = asked["first"].as_u64().expect("a number");
    let first = usize::try_from(first).expect("a number");
    assert!((1..=MOST).contains(&first), "GitHub gives {MOST} at most");
    let start = asked[cursor]
        .as_str()
        .map_or(0, |at| at.parse().expect("a place"));
    let end = all.len().min(start + first);
    json!({
        "totalCount": all.len(),
        "pageInfo": {"hasNextPage": end < all.len(), "endCursor": end.to_string()},
        "nodes": all[start.min(end)..end],
    })
}

fn time(of: &Value) -> Timestamp {
    of.as_str().and_then(|at| at.parse().ok()).expect("a time")
}
