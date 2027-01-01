//! Who may change a repository.

use serde::Deserialize;

use super::answer::GitHubAnswer;
use super::error::Failed;
use super::reader::Reader;
use super::workflows::owner_and_name;
use crate::domain::Person;

#[derive(Deserialize)]
struct Answer {
    permission: String,
    user: Option<User>,
}

#[derive(Deserialize)]
struct User {
    id: u64,
}

/// An error says nothing about this person. GitHub doesn't tell everybody.
pub(super) async fn read(on: &Reader, repo: &str, person: &Person) -> Result<bool, Failed> {
    let (owner, name) = owner_and_name(repo)?;
    let parts = ["repos", owner, name, "collaborators", &person.name];
    let parts = [&parts[..], &["permission"]].concat();
    let answer = on.get::<Answer>(&parts, &[]).await?.into_inner();
    let (GitHubAnswer::Whole(answer) | GitHubAnswer::Part(answer, _)) = &*answer;
    // The login can belong to somebody else by now.
    let id = answer.user.as_ref().map(|user| user.id.to_string());
    if id.as_ref() != Some(&person.id) {
        let why = "GitHub knows this login as somebody else.";
        return Err(Failed::Refused(why.into()));
    }
    // GitHub shows the finer roles as one of these four.
    match answer.permission.as_str() {
        "admin" | "write" => Ok(true),
        "read" | "none" => Ok(false),
        _ => Err(Failed::Unreadable("a right that is new to us".into())),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::github::fake::{API, Data, Fake, GitHubReply, Reply};
    use crate::github::tests::start;
    use crate::github::{GitHubCloud, Watched};
    use crate::ports::{GitHub, PortError};

    const LENA: &str = "/repos/shop/pay/collaborators/lena/permission";

    async fn cloud() -> (Fake, GitHubCloud) {
        let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
        let (fake, client) = start(data).await;
        (fake, GitHubCloud::new(client, Watched::default()))
    }

    fn lena() -> Person {
        Person {
            id: "102".into(),
            name: "lena".into(),
        }
    }

    async fn may_lena_write(reply: Reply) -> Result<bool, PortError> {
        let (fake, cloud) = cloud().await;
        fake.on("GET", API, LENA, reply);
        cloud.may_write("shop/pay", &lena()).await
    }

    #[tokio::test(start_paused = true)]
    async fn only_whoever_may_push_counts_as_a_writer() {
        for (permission, expected) in [
            ("admin", true),
            ("write", true),
            ("read", false),
            ("none", false),
        ] {
            let answer = json!({"permission": permission, "user": {"id": 102, "login": "lena"}});
            let known = may_lena_write(Reply::json(200, &answer)).await;
            assert_eq!(known, Ok(expected), "{permission}");
        }
    }

    /// Nobody may take these for a no: the user would never hear of what a colleague said.
    #[tokio::test(start_paused = true)]
    async fn an_answer_that_does_not_tell_is_neither_yes_nor_no() {
        let of = |permission: &str, id: u64| json!({"permission": permission, "user": {"id": id}});
        for reply in [
            // Somebody has taken the login that Lena had.
            Reply::json(200, &of("read", 999)),
            Reply::json(200, &json!({"permission": "write", "user": null})),
            Reply::json(200, &of("custom", 102)),
            Reply::says(
                403,
                "Must have push access to view collaborator permission.",
            ),
            Reply::says(404, "Not Found"),
        ] {
            let known = may_lena_write(reply).await;
            assert!(matches!(known, Err(PortError::Refused(_))), "{known:?}");
        }
    }
}
