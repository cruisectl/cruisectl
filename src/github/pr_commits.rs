//! The commits of a pull request, to tell what others have added to it.

use serde::Deserialize;

use super::error::Failed;
use super::reader::Reader;
use super::workflows::owner_and_name;
use crate::domain::numbers::{PrCommit, PrCommits};
use crate::domain::{PrId, Sha};

/// GitHub never lists more, and doesn't say that there are more.
const MOST: usize = 250;

#[derive(Deserialize)]
struct Listed {
    sha: String,
    /// `None` if nobody on GitHub has the email address of the commit.
    author: Option<Author>,
    parents: Vec<Parent>,
}

#[derive(Deserialize)]
struct Author {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Parent {
    sha: String,
}

pub(super) async fn read(on: &Reader, pr: &PrId) -> Result<PrCommits, Failed> {
    let (owner, name) = owner_and_name(&pr.repo)?;
    let number = pr.number.to_string();
    let parts = ["repos", owner, name, "pulls", &number, "commits"];
    let (listed, missing) = on.pages::<Listed>(&parts, &[], MOST).await?.split();
    let is_all = missing.is_none() && listed.len() < MOST;
    let commits = listed.into_iter().map(|listed| PrCommit {
        sha: Sha(listed.sha),
        parents: listed.parents.into_iter().map(|it| Sha(it.sha)).collect(),
        is_by_bot: (listed.author).is_some_and(|author| author.kind.as_deref() == Some("Bot")),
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
    use crate::github::fake::{API, Data, Reply};
    use crate::github::tests::start;
    use crate::github::{GitHubCloud, Watched};
    use crate::ports::{GitHub, PortError};

    const COMMITS: &str = "/repos/shop/pay/pulls/7/commits";

    async fn read_from(reply: Reply) -> Result<PrCommits, PortError> {
        let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
        let (fake, client) = start(data).await;
        fake.on("GET", API, COMMITS, reply);
        let pr = PrId {
            repo: "shop/pay".into(),
            number: 7,
        };
        GitHubCloud::new(client, Watched::default())
            .pr_commits(&pr)
            .await
    }

    fn commit(sha: &str, parents: &[&str], author: &Value) -> Value {
        let parents: Vec<_> = parents.iter().map(|sha| json!({"sha": sha})).collect();
        json!({
            "sha": sha,
            "commit": {"message": "Round up", "author": {"name": "Lena"}},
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
        };
        let commits = vec![
            made("a1", &["00"], false),
            made("b2", &["a1", "c3"], false),
            made("d4", &["b2"], true),
        ];
        let is_all = true;
        assert_eq!(read, Ok(PrCommits { commits, is_all }));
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
