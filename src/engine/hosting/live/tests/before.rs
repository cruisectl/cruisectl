//! What the user sees before an agent starts, and when none starts.

use std::time::Duration;

use tokio::time::timeout;

use super::stage::*;
use crate::agent::live::{HIDDEN_WORDS, NotOpened};
use crate::ai::Program;
use crate::ai::local::{LocalError, LocalModel, Warning};
use crate::config::Config;
use crate::domain::fixtures::{key, story};
use crate::domain::samples::account_on_github;
use crate::domain::work::{HandOver, WorkRequest};
use crate::domain::{
    AgentAnswer, AgentNote, AgentRepo, AgentRequest, AgentStart, Alone, BoardId, ByItself,
    JiraAccount, LocalNote, Price, RepoChecks, Reviewer,
};
use crate::engine::hosting::branches::UntoldInBranch;
use crate::engine::hosting::folders::NotOpen;
use crate::ports::AccountNow;
use crate::protocol::ActionOutcome;
use crate::secrets::{Hidden, Secret};
use crate::terminal::Colors;

fn failed(answer: AgentAnswer) -> String {
    match answer {
        AgentAnswer::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

pub fn other_account() -> JiraAccount {
    JiraAccount {
        site: "other.example.com".into(),
        email: "somebody@example.com".into(),
        board: BoardId::Jira(1),
    }
}

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn an_offer_has_the_repos_of_the_project_first_and_all_that_the_agent_is_told() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = "
[[repos]]
path = \"~/api\"
github = \"shop/api\"
agents = [\"copilot\", \"claude: opus\", \"opencode\"]

[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
jira_projects = [\"PAY\"]
branch = \"{key}\"

[[repos]]
path = \"~/folder\"
github = \"Shop/API\"
agents = [\"claude\", \"opencode\"]
"
    .into();

    let offer = stage.look().await;

    let names: Vec<_> = offer.repos.iter().map(|repo| &*repo.name).collect();
    assert_eq!(names, ["shop/billing-api", "shop/api"]);
    let billing = &offer.repos[0];
    assert_eq!(billing.branch, Ok(STORY.into()));
    let why = billing.why_not().expect("no agent is allowed");
    assert!(why.contains("allow no agent there"), "{why}");

    let api = &offer.repos[1];
    assert_eq!(api.why_not(), None);
    let who = format!(
        "shop/api {} <alex@example.com>",
        api.branch.as_ref().expect("a branch")
    );
    assert_eq!(api.commits_as, Ok(who));
    let agents: Vec<_> = api.agents.iter().map(|agent| &*agent.name).collect();
    assert_eq!(agents, ["Claude Code", "GitHub Copilot CLI", "OpenCode"]);
    assert_eq!(api.agents[0].model.as_deref(), Some("opus"));
    let why_not = |at: usize| api.agents[at].why_not.as_deref().expect("a reason");
    assert!(
        why_not(1).contains("Let it build the story by itself"),
        "{}",
        why_not(1)
    );
    assert!(why_not(2).contains("no single model"), "{}", why_not(2));

    assert_eq!(offer.story, key(STORY));
    assert!(offer.task.contains(&offer.title), "{}", offer.task);
    assert!(!offer.instructions.is_empty());
    assert_eq!(stage.fake.did(), [""; 0], "only the settings and Jira");
}

/// The repo of the story as the form gets it, with these settings for it.
async fn offered(settings: &str) -> AgentRepo {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") =
        format!("[[repos]]\npath = \"~/billing\"\ngithub = \"shop/billing-api\"\n{settings}\n");
    stage.look().await.repos.remove(0)
}

fn ids(repo: &AgentRepo) -> Vec<&str> {
    repo.agents.iter().map(|agent| &*agent.id).collect()
}

#[tokio::test]
async fn the_form_says_if_a_branch_from_earlier_lacks_something_or_nobody_knows() {
    let stage = Stage::new().await;
    assert_eq!(stage.look().await.repos[0].since_main, None);
    let told = "The branch lacks 1 newer commit of main.";
    stage.fake.now().since_main = Ok(Some(told.into()));
    assert_eq!(
        stage.look().await.repos[0].since_main.as_deref(),
        Some(told)
    );
    stage.fake.now().since_main = Err(failure("The disk is slow"));
    let repo = stage.look().await.repos.remove(0);
    let unknown = "Nobody could find out whether the branch lacks newer commits: The disk is slow.";
    assert_eq!(repo.since_main.as_deref(), Some(unknown));
    assert_eq!(repo.why_not(), None, "it can start all the same");
}

const TWO: &str = "agents = [\"opencode: anthropic/claude-x\", \"claude\"]\n";

#[tokio::test]
#[cfg(target_os = "macos")]
async fn the_form_begins_with_the_only_agent_that_can_start_on_macos() {
    let repo = offered(TWO).await;
    assert_eq!(ids(&repo), ["claude", "opencode"]);
    assert_eq!(repo.agents[0].why_not, None);
    let why = repo.agents[1].why_not.as_deref().expect("a reason");
    assert!(why.contains("only Claude Code can be"), "{why}");
}

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn the_form_begins_with_the_agent_that_the_settings_name() {
    let repo = offered(TWO).await;
    assert_eq!(ids(&repo), ["opencode", "claude"], "they name none");
    assert_eq!(repo.passed_over, None);

    let repo = offered(&format!("{TWO}agent = \"claude\"")).await;
    assert_eq!(ids(&repo), ["claude", "opencode"]);
    assert_eq!(repo.passed_over, None);
}

#[tokio::test]
async fn if_the_named_agent_can_not_start_the_form_says_why_another_one_is_first() {
    let copilot = "agents = [\"copilot\", \"claude\"]\nagent = \"copilot\"";
    let repo = offered(copilot).await;
    assert_eq!(ids(&repo), ["claude", "copilot"]);
    let why = repo.agents[1].why_not.as_deref().expect("a reason");
    let expected = format!(
        "Your settings name GitHub Copilot CLI for shop/billing-api, but it can't start there. \
         {why}"
    );
    assert_eq!(repo.passed_over, Some(expected));

    // Then the reason why nothing can start is enough.
    let nothing = offered(&format!(
        "{copilot}\npublic_story = true\nbranch = \"{{key}}..x\""
    ))
    .await;
    assert!(nothing.branch.is_err(), "{nothing:?}");
    assert_eq!(nothing.passed_over, None);
}

#[tokio::test]
async fn if_no_agent_can_start_the_form_says_why_the_named_one_can_not() {
    let repo = offered("agents = [\"opencode\", \"copilot\"]\nagent = \"copilot\"").await;
    assert_eq!(ids(&repo), ["copilot", "opencode"]);
    assert_eq!(repo.why_not(), repo.agents[0].why_not.as_deref());
    assert_eq!(repo.passed_over, None);
}

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn folders_of_a_repo_that_name_different_agents_change_nothing_and_the_form_says_so() {
    let more = "[[repos]]\npath = \"~/api\"\ngithub = \"shop/billing-api\"\n";
    let both = format!("{TWO}agent = \"claude\"\n\n{more}{TWO}agent = \"opencode\"");
    let repo = offered(&both).await;
    assert_eq!(ids(&repo), ["opencode", "claude"]);
    let why = "Your settings name several agents for shop/billing-api. Name the same \"agent\" in \
               all folders of it.";
    assert_eq!(repo.passed_over.as_deref(), Some(why));

    let nobody = both
        .replace("\"claude\"", "\"copilot\"")
        .replace(": anthropic/claude-x", "");
    let repo = offered(&nobody).await;
    assert!(repo.why_not().is_some(), "{repo:?}");
    assert_eq!(repo.passed_over, None);
}

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn open_code_starts_with_the_model_of_the_settings() {
    let stage = Stage::new().await;
    let with = |model: &str| of_repo("").replace("claude", &format!("opencode: {model}"));
    *stage.settings.lock().expect("no panic") = with("lmstudio/qwen3:8b");
    let offer = stage.look().await;
    let why = offer.repos[0].why_not().expect("its service is not known");
    assert!(why.contains("can't use lmstudio for agents"), "{why}");
    assert_eq!(stage.fake.did(), [""; 0]);

    *stage.settings.lock().expect("no panic") = with("anthropic/claude-x");
    stage.start().await;

    let choice = stage.fake.job().choice;
    assert_eq!(choice.program, Program::OpenCode);
    assert_eq!(choice.model.as_deref(), Some("anthropic/claude-x"));
}

#[tokio::test]
async fn an_agent_goes_on_after_a_limit_only_if_the_settings_say_so() {
    for (line, expected) in [("", false), ("continue_after_limit = true\n", true)] {
        let stage = Stage::new().await;
        *stage.settings.lock().expect("no panic") = format!("{line}{}", of_repo(""));
        stage.start().await;
        assert_eq!(stage.fake.job().continues_after_limit, expected);
    }
}

#[tokio::test]
async fn an_agent_that_not_every_folder_of_the_repo_allows_can_not_start() {
    let stage = Stage::new().await;
    let more = "\n[[repos]]\npath = \"~/api\"\ngithub = \"shop/billing-api\"\n";
    *stage.settings.lock().expect("no panic") = of_repo(more);

    let offer = stage.look().await;

    let why = offer.repos[0].why_not().expect("one folder says no");
    assert!(why.starts_with("Your settings don't allow claude"), "{why}");
    let start = AgentStart {
        model: None,
        ..yes_to(&offer)
    };
    assert_eq!(failed(stage.begin_with(start).await), why);
    assert_eq!(stage.fake.did(), [""; 0]);
}

#[tokio::test]
async fn without_a_repo_the_user_hears_what_to_add() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = "[[repos]]\npath = \"~/billing\"".into();
    let why = failed(stage.ask(AgentRequest::Look(key(STORY))).await);
    assert!(why.contains("Add one under [[repos]]"), "{why}");
}

#[tokio::test]
async fn no_agent_starts_for_an_issue() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    let on_github = AccountNow::Known(account_on_github());
    stage.engine.lock().note_service(&on_github);

    let why = "cruisectl can't start agents for issues yet.";
    let look = stage.ask(AgentRequest::Look(key(STORY))).await;
    assert_eq!(failed(look), why);
    assert_eq!(failed(stage.begin_with(start).await), why);
    assert_eq!(stage.fake.did(), [""; 0]);
}

/// The agent can start all the same, since not every one is there to commit. Its Git refuses to.
#[tokio::test]
async fn an_offer_says_why_nobody_knows_the_address_of_the_commits() {
    let stage = Stage::new().await;
    stage.fake.now().who_commits = Err(failure("Git has no name"));

    let offer = stage.look().await;

    assert_eq!(offer.repos[0].commits_as, Err("Git has no name.".into()));
    assert_eq!(offer.repos[0].why_not(), None);
}

/// The title of the story could have changed, and the name of the branch with it.
#[tokio::test]
async fn the_next_agent_goes_on_with_the_branch_of_the_last_one() {
    let stage = Stage::new().await;
    stage.fake.now().script = "true".into();
    let session = stage.start().await;
    stage.until_put_away(session).await;

    let usual = stage.seen().await.branch;
    stage.fake.now().before = Ok(Some("feat/PAY-155-old-title".into()));
    assert_eq!(stage.seen().await.branch, "feat/PAY-155-old-title");
    assert_ne!(usual, "feat/PAY-155-old-title");

    stage.fake.now().before = Err(failure("The disk is away"));
    let offer = stage.look().await;
    let why = offer.repos[0].why_not().expect("it isn't clear");
    assert!(
        why.ends_with("can't be looked at: The disk is away."),
        "{why}"
    );
}

#[tokio::test]
async fn the_branch_for_an_issue_names_its_repo_only_in_another_one() {
    let stage = Stage::new().await;
    let home = Some(stage.dir.path());
    let config = Config::parse(&of_repo("branch = \"{key}\""), home).expect("settings");
    let cases = [
        ("shop/billing-api#12", "12"),
        ("shop/web#12", "shop.web_12"),
    ];
    for (issue, expected) in cases {
        let (story, repo) = (story(issue), &config.repos[0]);
        let told = UntoldInBranch {
            title: false,
            key: None,
        };
        let branch = stage.engine.branch_for(None, None, &story, repo, told);
        assert_eq!(branch.await.name.as_deref(), Ok(expected), "{issue}");
    }
}

#[tokio::test]
async fn words_that_no_agent_can_get_make_no_folder() {
    let stage = Stage::new().await;
    let start = AgentStart {
        instructions: "x".repeat(300 * 1024),
        ..stage.seen().await
    };
    let why = failed(stage.begin_with(start).await);
    assert!(why.contains("too long for an agent"), "{why}");
    assert_eq!(stage.fake.did(), [""; 0]);
}

#[tokio::test]
async fn an_agent_starts_with_what_the_user_saw_and_wrote() {
    let stage = Stage::new().await;
    stage.fake.now().notes = vec!["Some files are missing.".into()];
    let start = AgentStart {
        instructions: "Only plan it.".into(),
        ..stage.seen().await
    };
    let (branch, task) = (start.branch.clone(), start.task.clone());

    let answer = stage.begin_with(start).await;

    let AgentAnswer::Started(id) = answer else {
        panic!("{answer:?}");
    };
    let is_noted = |x: &crate::domain::Session| !x.notes.is_empty();
    let session = stage.until_session(id, is_noted).await;
    assert_eq!((&session.story, &*session.repo), (&key(STORY), REPO));
    assert_eq!(session.notes, ["Some files are missing."]);
    assert_eq!(session.account, stage.account());
    let job = stage.fake.job();
    assert_eq!(job.choice.program, Program::Claude);
    assert!(!job.conversation.is_started);
    let text = job.brief.expect("a task").text().expect("short enough");
    let (before, after) = text.split_once("Only plan it.").expect("the words");
    assert!(!before.contains(&*task), "{before}");
    assert!(after.contains(&*task), "{after}");
    let opened = format!("open {REPO} {branch}");
    assert_eq!(stage.fake.did(), [opened, "login".into()]);
}

/// The form for the start doesn't know that it is one, so nobody was asked about it.
#[tokio::test]
async fn a_login_that_cruisectl_knows_is_hidden_from_an_agent_in_a_terminal() {
    let stage = Stage::new().await;
    let login = stage.look().await.title;
    let hidden = Hidden::default();
    hidden.add(vec![Secret::new(&login)]);
    stage.engine.hide_in_comments(hidden);
    let start = AgentStart {
        instructions: format!("Try it with {login} first."),
        ..stage.seen().await
    };
    assert!(!start.task.contains(&login), "{}", start.task);

    let answer = stage.begin_with(start).await;

    assert!(matches!(answer, AgentAnswer::Started(_)), "{answer:?}");
    let brief = stage.fake.job().brief.expect("a task");
    let text = brief.text().expect("short enough");
    assert!(!text.contains(&login), "{text}");
    assert!(text.contains("Try it with (hidden) first."), "{text}");
    assert!(text.contains("\"title\": \"(hidden)\""), "{text}");
    assert!(text.contains(HIDDEN_WORDS), "{text}");
}

/// The user would have agreed to something else.
#[tokio::test]
async fn nothing_starts_when_something_is_not_as_the_user_saw_it() {
    let stage = Stage::new().await;
    let seen = stage.seen().await;
    let other = [
        AgentStart {
            task: seen.task.replace('a', "b"),
            ..seen.clone()
        },
        AgentStart {
            branch: "main".into(),
            ..seen.clone()
        },
        AgentStart {
            model: Some("opus".into()),
            ..seen.clone()
        },
        AgentStart {
            repo: "shop/secret".into(),
            ..seen.clone()
        },
        AgentStart {
            agent: "sh".into(),
            ..seen.clone()
        },
    ];
    let now = Box::new(stage.look().await);
    for start in other {
        assert_eq!(
            stage.begin_with(start).await,
            AgentAnswer::Changed(now.clone())
        );
    }
    assert_eq!(stage.fake.did(), [""; 0]);
    assert!(matches!(
        stage.begin_with(seen).await,
        AgentAnswer::Started(_)
    ));
}

#[tokio::test]
async fn nothing_is_shown_or_started_for_another_account() {
    let stage = Stage::new().await;
    let start = Box::new(stage.seen().await);
    let other = Some(other_account());
    assert_ne!(stage.account(), other);
    for request in [
        AgentRequest::Look(key(STORY)),
        // A story that isn't on the board says nothing about the account.
        AgentRequest::Look(key("PAY-9999")),
        AgentRequest::Start(start),
    ] {
        let screen = (SIZE, Colors::default());
        let answer = stage.engine.agent(other.clone(), request, screen).await;
        let why = failed(answer);
        assert!(why.starts_with("The account changed"), "{why}");
    }
    assert_eq!(stage.fake.did(), [""; 0]);
}

/// The answer of Jira is about the story of the account before.
#[tokio::test]
async fn an_account_that_changes_while_jira_answers_gets_no_offer() {
    let stage = Stage::new().await;
    let changes = async {
        stage.engine.lock().whose.account = Some(other_account());
    };
    let (answer, ()) = tokio::join!(stage.ask(AgentRequest::Look(key(STORY))), changes);
    let why = failed(answer);
    assert!(why.starts_with("The account changed"), "{why}");
}

/// Opening the folder can take minutes.
#[tokio::test]
async fn an_account_that_changes_meanwhile_starts_nothing_and_leaves_nothing() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    let engine = stage.engine.clone();
    stage.fake.now().about_login = Some("Its login was renewed.".into());
    stage.fake.now().meanwhile = Some(Box::new(move || {
        engine.lock().whose.account = Some(other_account());
    }));

    let why = failed(stage.begin_with(start).await);

    assert!(why.starts_with("The account changed"), "{why}");
    assert!(why.ends_with("Its login was renewed."), "{why}");
    let did = stage.fake.did();
    assert_eq!(did[1..], ["login", "login back", "leave"]);
}

#[tokio::test]
async fn what_fails_on_the_way_leaves_nothing_behind() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    let opened = format!("open {REPO} {}", start.branch);

    stage.fake.now().opens = Err(failure("The disk is full").into());
    let why = failed(stage.begin_with(start.clone()).await);
    assert_eq!(why, "The disk is full.");
    assert_eq!(stage.fake.did(), [&*opened]);

    stage.fake.now().opens = Ok(());
    stage.fake.now().login_opens = Err(NotOpened::Failed("There is no login.".into()));
    let why = failed(stage.begin_with(start.clone()).await);
    assert_eq!(why, "There is no login.");
    assert_eq!(stage.fake.did()[1..], [&*opened, "login", "leave"]);

    stage.fake.now().login_opens = Ok(());
    stage.fake.now().program = "/missing/claude".into();
    let why = failed(stage.begin_with(start.clone()).await);
    assert!(why.contains("Could not find the program"), "{why}");
    let did = stage.fake.did();
    assert_eq!(did[4..], [&*opened, "login", "login back", "leave"]);

    stage.fake.now().program = "/bin/sh".into();
    let answer = stage.begin_with(start).await;
    assert!(matches!(answer, AgentAnswer::Started(_)), "{answer:?}");
}

/// Only the user can say that what the agent before has left may go out of the way.
#[tokio::test]
async fn the_user_is_asked_before_an_agent_gets_a_fresh_git_folder() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    let opened = format!("open {REPO} {}", start.branch);
    let (why, instead) = ("It has a commit.".to_string(), "Merge it.".to_string());
    let (told, by_hand) = (why.clone(), instead.clone());
    stage.fake.now().opens = Err(NotOpen::NeedsFresh { why, instead });

    let answer = stage.begin_with(start.clone()).await;

    let (why, instead) = (told.clone(), by_hand);
    assert_eq!(answer, AgentAnswer::NeedsFresh { why, instead });
    assert_eq!(stage.fake.did(), [&*opened]);

    stage.fake.now().opens = Ok(());
    let fresh = Some(told);
    let answer = stage.begin_with(AgentStart { fresh, ..start }).await;
    assert!(matches!(answer, AgentAnswer::Started(_)), "{answer:?}");
    let did = stage.fake.did();
    assert_eq!(did[1], format!("{opened} afresh: It has a commit."));
}

/// The next start finds the folder and has nothing to say about it.
#[tokio::test]
async fn what_was_new_about_the_folder_is_also_said_if_no_agent_starts() {
    let stage = Stage::new().await;
    let start = stage.seen().await;
    stage.fake.now().notes = vec!["The branch was on GitHub already.".into()];

    stage.fake.now().login_opens = Err(NotOpened::Failed("The disk is full.".into()));
    let why = failed(stage.begin_with(start.clone()).await);
    assert_eq!(why, "The disk is full. The branch was on GitHub already.");

    stage.fake.now().login_opens = Err(NotOpened::NeedsLogin {
        why: "There is no login.".into(),
        command: "claude auth login".into(),
    });
    let answer = stage.begin_with(start.clone()).await;
    let needs_login = AgentAnswer::NeedsLogin {
        why: "There is no login.".into(),
        command: "claude auth login".into(),
        notes: vec!["The branch was on GitHub already.".into()],
    };
    assert_eq!(answer, needs_login);

    stage.fake.now().login_opens = Ok(());
    stage.fake.now().program = "/missing/claude".into();
    let why = failed(stage.begin_with(start).await);
    assert!(why.contains("Could not find the program"), "{why}");
    assert!(why.ends_with(" The branch was on GitHub already."), "{why}");
}

/// Making the folder can take minutes, and then the user may not want it any more.
#[tokio::test]
async fn an_agent_that_leaves_the_settings_meanwhile_does_not_start() {
    let kept = of_repo("");
    for later in [
        kept.replace("\"claude\"", ""),
        kept.replace("claude", "claude: opus"),
        // Not every folder of the repo allows it any more.
        of_repo("\n[[repos]]\npath = \"~/api\"\ngithub = \"shop/billing-api\"\n"),
        String::new(),
        "repos = 1".into(),
    ] {
        let stage = Stage::new().await;
        let start = stage.seen().await;
        let before = stage.snapshot().sessions.clone();
        let settings = stage.settings.clone();
        stage.fake.now().meanwhile = Some(Box::new(move || {
            *settings.lock().expect("no panic") = later;
        }));

        failed(stage.begin_with(start).await);

        let did = stage.fake.did();
        assert_eq!(did[1..], ["login", "login back", "leave"]);
        assert_eq!(stage.snapshot().sessions, before);
    }
}

/// It would have it until its end.
#[tokio::test]
async fn an_agent_does_not_start_with_what_is_taken_out_meanwhile() {
    for index in 0..3 {
        let stage = Stage::new().await;
        let line = stage.give_all()[index];
        let start = stage.seen().await;
        stage.take_out_meanwhile(line);

        let why = failed(stage.begin_with(start).await);

        assert!(why.starts_with("Your settings changed, so"), "{line}{why}");
        let did = stage.fake.did();
        assert_eq!(did[1..], ["login", "login back", "leave"]);
        // Without it, one can start.
        match index {
            0 => {}
            1 => stage.fake.now().network.hosts.clear(),
            _ => stage.fake.now().tools.clear(),
        }
        stage.start().await;
    }
}

/// On a Mac, it would reach all servers there until its end.
#[tokio::test]
async fn an_agent_does_not_start_with_a_localhost_that_is_closed_meanwhile() {
    let stage = Stage::new().await;
    let line = "localhost_on_macos = true\n";
    *stage.settings.lock().expect("no panic") = of_repo(line);
    stage.fake.now().network.open_localhost = true;
    let start = stage.seen().await;
    stage.take_out_meanwhile(line);

    let why = failed(stage.begin_with(start).await);

    assert!(why.starts_with("Your settings changed, so"), "{why}");
}

/// The form can have been open for an hour.
#[tokio::test]
async fn whoever_has_not_seen_that_localhost_is_open_sees_the_form_again() {
    for shares_localhost in [true, false] {
        let stage = Stage::new().await;
        stage.fake.share_localhost(shares_localhost);
        let start = stage.seen().await;
        *stage.settings.lock().expect("no panic") = of_repo("localhost_on_macos = true\n");
        stage.fake.now().network.open_localhost = true;

        let answer = stage.begin_with(start).await;

        if !shares_localhost {
            assert!(matches!(answer, AgentAnswer::Started(_)), "{answer:?}");
            continue;
        }
        let AgentAnswer::Changed(offer) = answer else {
            panic!("{answer:?}");
        };
        let told = offer.repos[0].opened.clone().expect("a warning");
        assert!(told.starts_with("Others in your network"), "{told}");
        assert!(told.contains("all servers on your Mac"), "{told}");
        let answer = stage.begin_with(yes_to(&offer)).await;
        let AgentAnswer::Started(session) = answer else {
            panic!("{answer:?}");
        };
        let now = stage.snapshot();
        let notes = now.sessions.iter().find(|one| one.id == session);
        assert!(!notes.expect("it runs").notes.contains(&told), "said twice");
    }
}

#[tokio::test]
async fn the_same_servers_written_in_another_way_stop_no_agent() {
    let of = |servers: &str| of_repo(&format!("package_servers = [{servers}]\n"));
    for later in [
        "\"pypi.org\", \"registry.npmjs.org\"",
        "\"registry.npmjs.org\", \"pypi.org\", \"pypi.org\"",
    ] {
        let stage = Stage::new().await;
        *stage.settings.lock().expect("no panic") = of("\"registry.npmjs.org\", \"pypi.org\"");
        stage.fake.now().network.hosts = vec!["registry.npmjs.org".into(), "pypi.org".into()];
        let (settings, later) = (stage.settings.clone(), of(later));
        stage.fake.now().meanwhile = Some(Box::new(move || {
            *settings.lock().expect("no panic") = later;
        }));
        stage.start().await;
    }
}

/// The user has to know which one it is.
#[tokio::test]
async fn a_folder_with_programs_that_goes_away_meanwhile_is_named() {
    let stage = Stage::new().await;
    stage.give_all();
    let start = stage.seen().await;
    let tools = stage.dir.path().join("tools");
    stage.fake.now().meanwhile = Some(Box::new(move || {
        std::fs::remove_dir(tools).expect("it is there");
    }));

    let why = failed(stage.begin_with(start).await);

    assert!(why.contains("/tools is missing. Install its"), "{why}");
    assert!(why.ends_with("in your settings."), "{why}");
}

#[tokio::test]
async fn an_offer_says_who_can_work_by_itself_and_how_far() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = "
[loop]
hours = 2
dollars = 5
million_tokens = 6

[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"claude\", \"copilot\", \"opencode: anthropic/claude-sonnet-5\"]
test = \"just test\"
copilot_review = \"lite\"
plan_checks = false

[[repos]]
path = \"~/api\"
github = \"shop/api\"
agents = [\"claude: opus\", \"opencode\"]
"
    .into();

    let offer = stage.look().await;

    let limits = ByItself {
        hours: 2,
        dollars: 5,
        million_tokens: 6,
    };
    assert_eq!(offer.by_itself, Some(limits));
    let has_tests: Vec<_> = offer.repos.iter().map(|repo| repo.has_tests).collect();
    assert_eq!(has_tests, [true, false]);
    let copilot: Vec<_> = offer.repos.iter().map(|repo| repo.asks_copilot).collect();
    assert_eq!(copilot, [true, false]);
    let checks: Vec<_> = offer.repos.iter().map(|repo| repo.checks).collect();
    assert_eq!(checks, [RepoChecks::LeftOut, RepoChecks::Planned]);
    let of = |repo: &str, agent: &str| {
        let repo = offer.repo(repo).expect("a repo");
        repo.agent(agent).expect("an agent").by_itself.clone()
    };
    let reviewer = |id: &str, name: &str, model: Option<&str>| Reviewer {
        id: id.into(),
        name: name.into(),
        model: model.map(Into::into),
    };
    let model = Some("anthropic/claude-sonnet-5");
    let claude = Alone {
        model: None,
        reviewer: reviewer("opencode", "OpenCode", model),
    };
    assert_eq!(of("shop/billing-api", "claude"), Ok(claude));
    let opencode = Alone {
        model: model.map(Into::into),
        reviewer: reviewer("claude", "Claude Code", None),
    };
    assert_eq!(of("shop/billing-api", "opencode"), Ok(opencode));
    let copilot = Alone {
        model: None,
        reviewer: reviewer("claude", "Claude Code", None),
    };
    assert_eq!(of("shop/billing-api", "copilot"), Ok(copilot));
    // The other one has no model, so the same one looks at it again.
    let same = Alone {
        model: Some("opus".into()),
        reviewer: reviewer("claude", "Claude Code", Some("opus")),
    };
    assert_eq!(of("shop/api", "claude"), Ok(same));
    let why = of("shop/api", "opencode").expect_err("it has no model");
    assert!(why.contains("no single model"), "{why}");
}

/// Otherwise the user would hear of it only after they have handed the story over.
#[tokio::test]
async fn an_offer_says_if_nobody_can_review() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"claude\", \"opencode\"]
reviewer = \"opencode\"
"
    .into();
    let offer = stage.look().await;
    let agent = offer.repos[0].agent("claude").expect("an agent");
    let why = agent.by_itself.clone().expect_err("nobody can review");
    assert!(why.contains("no single model of opencode"), "{why}");
    assert_eq!(agent.why_not, None, "in a terminal, the user looks");
}

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn codex_can_start_in_a_terminal_and_by_itself() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"codex: gpt-6-sol\", \"claude\"]
"
    .into();
    let offer = stage.look().await;
    let codex = &offer.repos[0].agents[0];
    assert_eq!((&*codex.id, &*codex.name), ("codex", "Codex"));
    assert_eq!(codex.why_not, None);
    assert_eq!(codex.model.as_deref(), Some("gpt-6-sol"));
    let reviewer = codex.by_itself.as_ref().expect("it can");
    assert_eq!(reviewer.reviewer.id, "claude");
}

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn antigravity_can_start_in_a_terminal_and_by_itself() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"agy: gemini-4-neon-high\", \"claude\"]
"
    .into();
    let offer = stage.look().await;
    let agy = offer.repos[0].agent("agy").expect("it is allowed");
    assert_eq!(agy.name, "Antigravity CLI");
    assert_eq!(agy.why_not, None);
    assert_eq!(agy.model.as_deref(), Some("gemini-4-neon-high"));
    let reviewer = agy.by_itself.as_ref().expect("it can");
    assert_eq!(reviewer.reviewer.id, "claude");
}

/// Two copies of one repo, of which the second is the one for the project of the story.
fn two_folders() -> String {
    "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"claude\"]
jira_projects = [\"OPS\"]
branch = \"first/{key}\"
test = \"just first\"

[[repos]]
path = \"~/second\"
github = \"Shop/Billing-API\"
agents = [\"claude\"]
jira_projects = [\"pay\"]
branch = \"second/{key}\"
"
    .into()
}

#[tokio::test]
async fn what_the_form_offers_for_a_repo_with_two_folders_can_be_handed_over() {
    let mut stage = Stage::new().await;
    std::fs::create_dir_all(stage.dir.path().join("second")).expect("folder");
    *stage.settings.lock().expect("no panic") = two_folders();
    stage.run().await;

    let offer = stage.look().await;
    let [repo] = &offer.repos[..] else {
        panic!("one repo: {offer:?}");
    };
    assert_eq!(repo.branch.as_deref(), Ok("second/PAY-155"));
    assert!(!repo.has_tests, "that is the other folder");

    let refused = stage.hand_over("first/PAY-155").await;
    assert!(matches!(refused, ActionOutcome::Failed(_)), "{refused:?}");
    let taken = stage.hand_over("second/PAY-155").await;
    assert_eq!(
        taken,
        ActionOutcome::Done("PAY-155 is handed to claude.".into())
    );
    stage.stop().await;
}

/// What the first folder gives is not for this story.
#[tokio::test]
async fn what_an_agent_gets_comes_from_the_folder_for_its_story() {
    let stage = Stage::new().await;
    std::fs::create_dir_all(stage.dir.path().join("second")).expect("folder");
    *stage.settings.lock().expect("no panic") =
        format!("{}package_servers = [\"pypi.org\"]\n", two_folders());
    stage.fake.now().network.hosts = vec!["pypi.org".into()];
    stage.start().await;
}

/// Under another name, it would be linked a second time.
#[tokio::test]
async fn all_works_of_a_repo_have_one_name_for_it() {
    let mut stage = Stage::new().await;
    std::fs::create_dir_all(stage.dir.path().join("second")).expect("folder");
    *stage.settings.lock().expect("no panic") = two_folders();
    stage.run().await;
    stage.look().await;
    // The settings can have had the other name when the user looked at the form.
    let order = HandOver {
        repo: "Shop/Billing-API".into(),
        ..stage.handing_over("second/PAY-155")
    };
    stage.engine.work(WorkRequest::Start(Box::new(order))).await;
    let works = stage.snapshot().works.clone().expect("works");
    let names: Vec<_> = works.iter().map(|work| work.repo.clone()).collect();
    stage.stop().await;
    assert_eq!(names, ["shop/billing-api"]);
}

/// Its settings are unknown then, and those of the other folder aren't meant for the story.
#[tokio::test]
async fn nothing_starts_while_the_folder_for_the_story_is_missing() {
    let mut stage = Stage::new().await;
    std::fs::create_dir_all(stage.dir.path().join("other")).expect("folder");
    let other = "[[repos]]\npath = \"~/other\"\ngithub = \"shop/other\"\n";
    *stage.settings.lock().expect("no panic") = format!("{other}{}", two_folders());
    stage.run().await;

    let offer = stage.look().await;
    let [repo, _] = &offer.repos[..] else {
        panic!("two repos: {offer:?}");
    };
    let why = "The folder ~/second of Shop/Billing-API is missing. Connect its disk, or correct \
         the path in your settings.";
    assert_eq!(repo.branch, Err(why.into()));
    assert!(repo.has_tests, "nobody can say that there are none");
    let [agent] = &repo.agents[..] else {
        panic!("one agent: {repo:?}");
    };
    assert_eq!(agent.why_not.as_deref(), Some(why));
    assert_eq!(agent.by_itself, Err(why.into()));
    let refused = stage.hand_over("first/PAY-155").await;
    assert_eq!(refused, ActionOutcome::Failed(why.into()));
    stage.stop().await;
}

const LOCAL: &str = "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"opencode: ollama/small\", \"claude: ollama/small\"]

[[repos]]
path = \"~/api\"
github = \"shop/api\"
agents = [\"opencode: ollama/away\", \"claude\"]
";

/// Before each start, Ollama is asked again. So this only informs.
#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn an_offer_says_what_is_known_about_models_on_this_computer() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = LOCAL.into();
    let small = LocalModel {
        name: "small".into(),
        has_tools: true,
        most_tokens: None,
        tokens: Some(4_096),
        own_tokens: None,
        tokens_now: None,
        parameters: None,
    };
    let away = LocalError::Elsewhere {
        name: "away".into(),
        host: "https://ollama.com".into(),
    };
    let models = [("small", Ok(small.clone())), ("away", Err(away.clone()))];
    stage.fake.now().models = models.map(|(name, about)| (name.into(), about)).into();

    let offer = stage.look().await;

    let note = |model: &str, is_here, about: Warning| LocalNote {
        agent: "opencode".into(),
        model: model.into(),
        is_here,
        is_elsewhere: !is_here,
        warning: Some(about.what),
        advice: about.advice,
    };
    let small = note("ollama/small", true, small.warning().expect("it is weak"));
    assert!(small.advice.is_some());
    let away = note("ollama/away", false, away.to_string().into());
    assert_eq!(offer.local.len(), 2);
    assert_eq!(offer.local("opencode", Some("ollama/small")), Some(&small));
    assert_eq!(offer.local("opencode", Some("ollama/away")), Some(&away));
    // Claude Code never uses Ollama, whatever its model is called.
    assert_eq!(offer.local("claude", Some("ollama/small")), None);
    for repo in &offer.repos {
        assert_eq!(repo.agent("opencode").expect("it is there").why_not, None);
    }

    // Also if the user has to look at it again.
    let changed = AgentStart {
        branch: "main".into(),
        ..yes_to(&offer)
    };
    let AgentAnswer::Changed(now) = stage.begin_with(changed).await else {
        panic!("it has to be shown again");
    };
    assert_eq!(now.local.len(), 2);
}

/// Then nobody knows where the model runs.
#[tokio::test]
async fn the_form_does_not_wait_long_for_ollama() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = LOCAL.into();

    let offer = timeout(Duration::from_secs(20), stage.look()).await;

    let offer = offer.expect("it opens");
    assert_eq!(offer.local.len(), 2);
    for note in &offer.local {
        assert!(!note.is_here && !note.is_elsewhere);
        assert_eq!(note.warning, Some(LocalError::Slow.to_string()));
    }
}

const DIFFERENT: &str = "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
agents = [\"codex\", \"opencode: openai/gpt-5\", \"claude: opus\"]
reviewer = \"claude\"
";

#[tokio::test]
#[cfg_attr(
    target_os = "macos",
    ignore = "only Claude Code works in a terminal there"
)]
async fn what_an_agent_can_not_do_is_said_before_the_start() {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = DIFFERENT.into();
    stage.fake.now().lacks_login = Some(Program::Codex);

    let offer = stage.look().await;

    let note = |agent: &str, model: Option<&str>, price, goes_on, needs: Option<&str>| AgentNote {
        agent: agent.into(),
        model: model.map(Into::into),
        receiver: Some(
            if agent == "claude" {
                "Anthropic"
            } else {
                "OpenAI"
            }
            .into(),
        ),
        price,
        goes_on,
        needs: needs.map(Into::into),
    };
    let wanted = [
        note("claude", Some("opus"), Price::Told, true, None),
        note(
            "codex",
            None,
            Price::Untold,
            false,
            Some("Codex needs a key."),
        ),
        note(
            "opencode",
            Some("openai/gpt-5"),
            Price::TellsSome,
            false,
            None,
        ),
    ];
    assert_eq!(offer.notes, wanted, "each once, also the one that reviews");
    for agent in offer.repos.iter().flat_map(|repo| &repo.agents) {
        assert!(offer.note(&agent.id, agent.model.as_deref()).is_some());
    }

    // Also if the user has to look at it again.
    let changed = AgentStart {
        branch: "main".into(),
        ..yes_to(&offer)
    };
    let AgentAnswer::Changed(now) = stage.begin_with(changed).await else {
        panic!("it has to be shown again");
    };
    assert_eq!(now.notes, wanted);
}

#[tokio::test]
async fn an_agent_gets_no_title_of_a_linked_story_that_it_may_not_read() {
    let ops = |agent: &str| {
        format!(
            "\n[[repos]]\npath = \"~/api\"\njira_projects = [\"OPS\"]\nagents = [\"{agent}\"]\n"
        )
    };
    for (agent, is_told) in [("claude", true), ("codex", false)] {
        let stage = Stage::new().await;
        *stage.settings.lock().expect("no panic") = of_repo(&ops(agent));
        stage.fake.now().link = Some(("OPS-7", "Rotate the keys"));

        let offer = stage.look().await;
        stage.begin_with(yes_to(&offer)).await;

        let brief = stage.fake.job().brief.expect("a task");
        for text in [offer.task, brief.text().expect("short enough")] {
            assert!(text.contains("OPS-7"), "{text}");
            assert_eq!(text.contains("Rotate the keys"), is_told, "{text}");
            let gap = "the title of 1 linked story";
            assert_eq!(text.contains(gap), !is_told, "{text}");
        }
    }
}

/// The text is the same for all of them.
#[tokio::test]
async fn a_title_that_an_agent_of_another_repo_may_not_read_is_left_out_for_all() {
    let rest = |agent: &str| {
        format!(
            "\n[[repos]]\npath = \"~/folder\"\ngithub = \"shop/app\"\nagents = [\"{agent}\"]\n\
             \n[[repos]]\npath = \"~/api\"\njira_projects = [\"OPS\"]\nagents = [\"claude\"]\n"
        )
    };
    for (agent, is_told) in [("claude", true), ("codex", false)] {
        let stage = Stage::new().await;
        *stage.settings.lock().expect("no panic") = of_repo(&rest(agent));
        stage.fake.now().link = Some(("OPS-7", "Rotate the keys"));

        let offer = stage.look().await;

        assert_eq!(offer.repos.len(), 2);
        let text = offer.task;
        assert_eq!(text.contains("Rotate the keys"), is_told, "{text}");
    }
}

/// It would keep the title until its end.
#[tokio::test]
async fn an_agent_does_not_start_with_a_title_that_is_forbidden_meanwhile() {
    let stage = Stage::new().await;
    let ops = "\n[[repos]]\npath = \"~/api\"\njira_projects = [\"OPS\"]\nagents = [\"claude\"]\n";
    *stage.settings.lock().expect("no panic") = of_repo(ops);
    stage.fake.now().link = Some(("OPS-7", "Rotate the keys"));
    let start = stage.seen().await;
    stage.take_out_meanwhile("jira_projects = [\"OPS\"]\n");

    let why = failed(stage.begin_with(start).await);

    assert!(why.starts_with("Your settings changed, so"), "{why}");
    assert_eq!(stage.fake.did()[1..], ["login", "login back", "leave"]);
}
