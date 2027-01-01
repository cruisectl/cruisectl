//! How to split a pull request, with the logins for Jira and GitHub that the real engine uses.
//! Only the AI is made up.

use serde_json::json;

use super::consent::consent;
use super::hints::done;
use super::*;
use crate::domain::{
    AiTarget, Content, JiraAccount, KnownSplit, PrId, ProposedPart, Sha, SplitChange, StoryKey,
    Subject,
};
use crate::engine::account::tests::World as JiraLogin;
use crate::engine::core::tests::create::support::drafts;
use crate::engine::github_account::tests::World as GitHubLogin;
use crate::github::fake::{GitHubReply, Reply};
use crate::github::living::in_shop;
use crate::github::world::World as GitHubWorld;
use crate::ports::{Jira as _, Ports, not_connected};

const REPO: &str = "shop/pay";
const PULL: &str = "/repos/shop/pay/pulls/7";
const FILES: [&str; 2] = ["src/store.rs", "src/refresh.rs"];
const TITLE: &str = "PAY-1 Keep the new token";

/// What stays when the engine ends.
struct Computer {
    jira: JiraLogin,
    github: GitHubLogin,
    dir: TempDir,
    ai: Arc<FakeAi>,
}

impl Computer {
    async fn new() -> Self {
        let GitHubWorld { fake, shop, .. } = GitHubWorld::new(&[REPO], &[7]).await;
        in_shop(&shop, |prs| prs[0]["title"] = json!(TITLE));
        let file = |name: &str| {
            json!({
                "sha": "bbcd538c8e72b8c175046e27cc8f907076331401",
                "filename": name,
                "status": "modified",
                "additions": 1,
                "deletions": 1,
                "changes": 2,
                "patch": format!("@@ -1 +1 @@\n-old\n+new of {name}"),
            })
        };
        let pull = json!({"head": {"sha": "a1"}, "base": {"sha": "b00c"}, "changed_files": 2});
        let texts = json!({"title": TITLE, "body": "A restart keeps it."});
        let texts = json!({"repository": {"pullRequest": texts}});
        fake.edit(|github| {
            github.put(PULL, pull);
            github.put(&format!("{PULL}/files"), FILES.map(file).into());
            let data = std::mem::take(github);
            *github = data.query("PrTexts", Reply::graph(&texts, &[]));
        });
        let mut github = GitHubLogin::new();
        github.fake = Arc::new(fake);
        github.add("agents = [\"claude\"]\nmost_lines = 120");
        Self {
            jira: JiraLogin::new(),
            github,
            dir: TempDir::new().expect("temp dir"),
            ai: FakeAi::new(),
        }
    }

    async fn start(&self) -> Running {
        let jira = self.jira.account();
        let account = jira.current().account.known();
        let github = Arc::new(self.github.account());
        let ports = Ports {
            jira: Arc::new(jira),
            github: github.clone(),
            hands: github,
            ..not_connected()
        };
        let engine = Engine::new(ports, open_store(&self.dir), true);
        let desk = Desk::new(drafts(&self.dir), Some(self.github.settings()));
        let consents = self.dir.path().join("consents.json");
        engine
            .keep_drafts(desk.with_ai(self.ai.clone(), consents))
            .await;
        engine.sync().await;
        Running { engine, account }
    }
}

struct Running {
    engine: Engine,
    account: Option<JiraAccount>,
}

impl Running {
    async fn ask(&self, request: AiRequest) -> StoryAnswer {
        let (window, account) = (Uuid::new_v4(), self.account.clone());
        let request = StoryRequest::Ai(request);
        self.engine.story(window, account, request).await
    }

    async fn proposed(&self) -> Option<KnownSplit> {
        match *self
            .engine
            .look_at(Subject::Split(pr()))
            .await
            .expect("a split")
        {
            Content::Split(known) => known.map(|known| *known),
            other => panic!("a split, not {other:?}"),
        }
    }
}

fn pr() -> PrId {
    PrId {
        repo: REPO.into(),
        number: 7,
    }
}

fn split(agreed: Option<AiTarget>) -> AiRequest {
    AiRequest::Split {
        id: Uuid::from_u128(13),
        pr: pr(),
        head: Sha("a1".into()),
        agreed,
        gives_up: None,
    }
}

/// From the question to what the user made of it, which a restart keeps.
#[tokio::test]
async fn a_pull_request_is_split_as_the_user_likes_it() {
    let computer = Computer::new().await;
    let part = |title: &str, file: &str| json!({"title": title, "words": "It is on its own.", "files": [file], "criteria": []});
    let parts = [part("Keep it", FILES[0]), part("Use it", FILES[1])];
    let answer = json!({"why": "The store can go first.", "parts": parts});
    computer.ai.say(Ok(Answer::Checked(answer)));
    let window = computer.start().await;

    let (_, agreed) = consent(window.ask(split(None)).await);
    assert!(computer.ai.runs().is_empty());
    let looked = "Claude Code has looked at how to split shop/pay#7.";
    assert_eq!(window.ask(split(Some(agreed))).await, done(looked));

    let runs = computer.ai.runs();
    let [(Program::Claude, sent)] = &runs[..] else {
        panic!("one question, not {runs:?}");
    };
    assert_eq!(
        (&sent["title"], &sent["most_lines"]),
        (&json!(TITLE), &json!(120))
    );
    let story = window.engine.details(StoryKey("PAY-1".into()), None).await;
    assert_eq!(sent["story"]["title"], story.expect("the story").title);
    for file in FILES {
        let line = format!("new of {file}");
        assert!(sent["files"].to_string().contains(&line), "{sent}");
    }

    let known = window.proposed().await.expect("a split");
    let mut parts = known.said.parts.clone();
    parts.reverse();
    let change = SplitChange {
        pr: pr(),
        head: known.head,
        seen: known.said.parts,
        parts: parts.clone(),
    };
    let kept = window.ask(AiRequest::ChangeSplit(Box::new(change))).await;
    assert!(matches!(kept, StoryAnswer::Done(_)), "{kept:?}");
    window.engine.give_up_running();
    window.engine.save_rest(Duration::from_secs(10)).await;

    let window = computer.start().await;
    let titles = |parts: &[ProposedPart]| -> Vec<String> {
        parts.iter().map(|part| part.title.clone()).collect()
    };
    let known = window.proposed().await.expect("it was kept");
    assert_eq!(titles(&known.said.parts), ["Use it", "Keep it"]);
    assert_eq!(known.said.parts, parts);
    assert_eq!(computer.ai.runs().len(), 1);
    // Once for each start.
    assert_eq!((computer.jira.logins(), computer.github.logins()), (2, 2));
}
