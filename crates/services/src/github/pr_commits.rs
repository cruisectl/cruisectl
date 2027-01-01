//! The commits of a pull request, to tell what others have added to it.

use std::collections::HashMap;

use serde::Deserialize;

use super::error::Failed;
use super::reader::Reader;
use super::workflows::owner_and_name;
use crate::domain::numbers::{PrCommit, PrCommits};
use crate::domain::{PrId, Sha, plain_login};

/// GitHub never lists more, and doesn't say that there are more.
const MOST: usize = 250;

#[derive(Deserialize)]
struct Listed {
    sha: String,
    /// As Git has it.
    commit: InGit,
    /// `None` if nobody on GitHub has the email address of the commit.
    author: Option<Author>,
    parents: Vec<Parent>,
}

#[derive(Deserialize)]
struct InGit {
    author: Option<Named>,
    tree: Files,
}

#[derive(Deserialize)]
struct Named {
    name: Option<String>,
}

/// All files of a commit. The same files always have the same name.
#[derive(Deserialize)]
struct Files {
    sha: String,
}

#[derive(Deserialize)]
struct Author {
    login: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Parent {
    sha: String,
}

impl Listed {
    /// Also if an AI made it whose account the settings name.
    fn is_by_bot(&self, ai_reviewers: &[String]) -> bool {
        let Some(author) = &self.author else {
            // Workflows often write such a name, with an address that belongs to nobody.
            let name = self
                .commit
                .author
                .as_ref()
                .and_then(|it| it.name.as_deref());
            return name.is_some_and(|name| name.ends_with("[bot]"));
        };
        let login = author.login.as_deref().map(plain_login);
        let is_named = |login: String| ai_reviewers.iter().any(|name| plain_login(name) == login);
        author.kind.as_deref() == Some("Bot") || login.is_some_and(is_named)
    }
}

pub(super) async fn read(
    on: &Reader,
    pr: &PrId,
    ai_reviewers: &[String],
) -> Result<PrCommits, Failed> {
    let (owner, name) = owner_and_name(&pr.repo)?;
    let number = pr.number.to_string();
    let parts = ["repos", owner, name, "pulls", &number, "commits"];
    let (listed, missing) = on.pages::<Listed>(&parts, &[], MOST).await?.split();
    let is_all = missing.is_none() && listed.len() < MOST;
    let files: HashMap<String, String> = (listed.iter())
        .map(|listed| (listed.sha.clone(), listed.commit.tree.sha.clone()))
        .collect();
    let commits = listed.into_iter().map(|listed| PrCommit {
        is_by_bot: listed.is_by_bot(ai_reviewers),
        is_empty: matches!(&listed.parents[..], [parent]
            if files.get(&parent.sha) == Some(&listed.commit.tree.sha)),
        sha: Sha(listed.sha),
        parents: listed.parents.into_iter().map(|it| Sha(it.sha)).collect(),
    });
    Ok(PrCommits {
        commits: commits.collect(),
        is_all,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::domain::Sha;
    use crate::domain::numbers::PrCommit;
    use crate::github::fake::{API, Data, GitHubReply, Reply};
    use crate::github::tests::start;
    use crate::github::{GitHubCloud, Watched};
    use crate::ports::{GitHub, PortError};

    const COMMITS: &str = "/repos/shop/pay/pulls/7/commits";

    /// The settings name this account as an AI.
    const NAMED: &str = "acme-coder";

    async fn read_from(reply: Reply) -> Result<PrCommits, PortError> {
        let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
        let (fake, client) = start(data).await;
        fake.on("GET", API, COMMITS, reply);
        let pr = PrId {
            repo: "shop/pay".into(),
            number: 7,
        };
        let watched = Watched {
            ai_reviewers: vec![NAMED.into()],
            ..Watched::default()
        };
        GitHubCloud::new(client, watched).pr_commits(&pr).await
    }

    fn commit(sha: &str, parents: &[&str], author: &Value) -> Value {
        let parents: Vec<_> = parents.iter().map(|sha| json!({"sha": sha})).collect();
        json!({
            "sha": sha,
            "commit": {
                "message": "Round up",
                "author": {"name": "Lena"},
                "tree": {"sha": format!("files of {sha}")},
            },
            "author": author,
            "parents": parents,
        })
    }

    #[tokio::test(start_paused = true)]
    async fn each_commit_comes_with_its_parents_and_whether_a_bot_made_it() {
        let lena = json!({"login": "lena", "id": 102, "type": "User"});
        let bot = json!({"login": "renovate[bot]", "id": 103, "type": "Bot"});
        let answer = json!([
            commit("a1", &["00"], &lena),
            // Nobody on GitHub has this email address.
            commit("b2", &["a1", "c3"], &Value::Null),
            commit("d4", &["b2"], &bot),
        ]);

        let read = read_from(Reply::json(200, &answer)).await;

        let sha = |text: &str| Sha(text.into());
        let made = |name: &str, parents: &[&str], is_by_bot| PrCommit {
            sha: sha(name),
            parents: parents.iter().map(|name| sha(name)).collect(),
            is_by_bot,
            is_empty: false,
        };
        let commits = vec![
            made("a1", &["00"], false),
            made("b2", &["a1", "c3"], false),
            made("d4", &["b2"], true),
        ];
        let is_all = true;
        assert_eq!(read, Ok(PrCommits { commits, is_all }));
    }

    #[tokio::test(start_paused = true)]
    async fn a_commit_of_an_ai_of_the_settings_or_of_a_workflow_is_of_a_bot_too() {
        let account = |login: &str| json!({"login": login, "id": 104, "type": "User"});
        let named = |name: &str, author: &Value| {
            let mut commit = commit("a1", &["00"], author);
            commit["commit"]["author"] = json!({"name": name});
            commit
        };
        let mut without_name = commit("a1", &["00"], &Value::Null);
        without_name["commit"]["author"] = Value::Null;
        for (commit, is_by_bot) in [
            (named("Lena", &account("Acme-Coder")), true),
            (named("Lena", &account("lena")), false),
            (named("github-actions[bot]", &Value::Null), true),
            // GitHub knows better who that is.
            (named("lena[bot]", &account("lena")), false),
            (without_name, false),
        ] {
            let read = read_from(Reply::json(200, &json!([commit])))
                .await
                .expect("a list");
            assert_eq!(read.commits[0].is_by_bot, is_by_bot, "{commit}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_commit_with_the_files_of_its_only_parent_is_empty() {
        let with = |sha: &str, parents: &[&str], files: &str| {
            let mut commit = commit(sha, parents, &Value::Null);
            commit["commit"]["tree"]["sha"] = json!(files);
            commit
        };
        let answer = json!([
            with("a1", &["00"], "one"),
            with("b2", &["a1"], "one"),
            with("c3", &["b2"], "two"),
            with("d4", &["c3", "a1"], "two"),
            // The files that its parent has are unknown.
            with("e5", &["ff"], "two"),
        ]);

        let read = read_from(Reply::json(200, &answer)).await.expect("a list");

        let is_empty: Vec<bool> = read.commits.iter().map(|commit| commit.is_empty).collect();
        assert_eq!(is_empty, [false, true, false, false, false]);
    }

    /// GitHub stops there and doesn't say so.
    #[tokio::test(start_paused = true)]
    async fn a_list_that_is_as_long_as_github_makes_it_may_lack_some() {
        for (count, is_all) in [(249, true), (250, false)] {
            let commits = (0..count).map(|at| commit(&format!("{at:x}"), &["00"], &Value::Null));
            let answer = Value::Array(commits.collect());

            let read = read_from(Reply::json(200, &answer)).await.expect("a list");

            assert_eq!((read.commits.len(), read.is_all), (count, is_all));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_from_which_github_hides_something_is_not_all() {
        let answer = json!([commit("a1", &["00"], &Value::Null)]);
        let sso = "partial-results; organizations=21955855";
        let reply = Reply::json(200, &answer).header("X-GitHub-SSO", sso);

        let read = read_from(reply).await.expect("a list");

        assert_eq!((read.commits.len(), read.is_all), (1, false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_that_github_does_not_show_is_an_error() {
        let read = read_from(Reply::says(404, "Not Found")).await;

        assert!(matches!(read, Err(PortError::Refused(_))), "{read:?}");
    }
}
