//! The messages about agents in terminals in the sample.

use super::*;
use crate::domain::RepoChecks;
use crate::domain::work::{SeenTests, TestsEnd};

/// Fails to compile when a variant is added. Then add it to the sample too.
fn check_that_the_sample_has_all_variants() {
    let _ = |request: AgentRequest, answer: AgentAnswer| {
        match request {
            AgentRequest::Look(_)
            | AgentRequest::Start(_)
            | AgentRequest::Resume(_)
            | AgentRequest::ResumeAfterSetup { .. }
            | AgentRequest::OpenWork(_)
            | AgentRequest::LookAtPush(_)
            | AgentRequest::Push(_)
            | AgentRequest::Allow(_) => {}
        }
        match answer {
            AgentAnswer::Offer(_)
            | AgentAnswer::Changed(_)
            | AgentAnswer::Started(_)
            | AgentAnswer::OpenWork(_)
            | AgentAnswer::ToPush(_)
            | AgentAnswer::Pushed { .. }
            | AgentAnswer::NeedsLogin { .. }
            | AgentAnswer::NeedsFresh { .. }
            | AgentAnswer::AsksFirst { .. }
            | AgentAnswer::NotPrepared { .. }
            | AgentAnswer::SetsUp { .. }
            | AgentAnswer::Failed(_) => {}
        }
    };
}

fn preparing() -> Preparing {
    Preparing {
        setup: Some("npm ci".into()),
        minutes: 15,
        files: vec![CopiedFile {
            path: ".env.test".into(),
            may_be_secret: true,
        }],
        tries_app: true,
    }
}

fn to_allow() -> RepoToAllow {
    RepoToAllow {
        repo: "shop/pay".into(),
        folders: vec!["~/pay".into()],
        agents: vec![AgentToAllow {
            id: "opencode".into(),
            name: "OpenCode".into(),
            model: Some("ollama/qwen3:8b".into()),
            why_not: Some("It isn't installed.".into()),
            loses: vec![LostStories {
                program: "Claude Code".into(),
                projects: vec!["PAY".into()],
            }],
            leaves_none: vec!["PAY".into()],
            takes_out: vec!["OPS".into()],
        }],
    }
}

fn offer() -> AgentOffer {
    let agent = |id: &str, model: Option<&str>, why_not: Option<&str>| AgentKind {
        id: id.into(),
        name: "Claude Code".into(),
        model: model.map(Into::into),
        why_not: why_not.map(Into::into),
        by_itself: match why_not {
            None => Ok(Alone {
                model: model.map(Into::into),
                reviewer: Reviewer {
                    id: "opencode".into(),
                    name: "OpenCode".into(),
                    model: Some("openai/gpt-5".into()),
                },
            }),
            Some(why) => Err(why.into()),
        },
    };
    let repo = |branch, agents, idea| AgentRepo {
        name: "shop/pay".into(),
        commits_as: match &branch {
            Ok(_) => Ok("Alex <alex@example.com>".into()),
            Err(why) => Err::<String, String>(String::clone(why)),
        },
        branch,
        agents,
        since_main: Some("The branch lacks 2 newer commits of main.".into()),
        passed_over: Some("Codex can't start there.".into()),
        why_first: Some("The title names shop/pay.".into()),
        has_tests: true,
        asks_copilot: true,
        checks: RepoChecks::Planned,
        prepare: preparing(),
        has_servers: true,
        idea: Some(idea),
    };
    AgentOffer {
        story: key(),
        title: "Pay by card".into(),
        repos: vec![
            repo(
                Ok("feat/PAY-1-pay-by-card".into()),
                vec![agent("claude", Some("opus"), None)],
                SetupIdea::Command(suggested()),
            ),
            repo(
                Err("That can't be a branch.".into()),
                vec![agent("copilot", None, Some("Not yet."))],
                SetupIdea::Unread("You're offline.".into()),
            ),
            repo(
                Err("That can't be a branch.".into()),
                Vec::new(),
                SetupIdea::Unfit {
                    file: ".devcontainer.json".into(),
                    why: "can't be read".into(),
                },
            ),
        ],
        instructions: "Build it.".into(),
        task: "# Rules".into(),
        by_itself: Some(ByItself {
            hours: 4,
            dollars: 20,
            million_tokens: 30,
        }),
        local: vec![LocalNote {
            agent: "opencode".into(),
            model: "ollama/qwen3:8b".into(),
            is_here: true,
            is_elsewhere: false,
            warning: Some("It keeps too little in mind.".into()),
            advice: Some("Choose another model.".into()),
        }],
        notes: [Price::Told, Price::TellsSome, Price::Untold]
            .map(|price| AgentNote {
                agent: "claude".into(),
                model: Some("opus".into()),
                receiver: Some("Anthropic".into()),
                price,
                goes_on: true,
                needs: Some("It needs a key.".into()),
            })
            .into(),
        to_allow: vec![to_allow()],
    }
}

pub fn to_engine() -> Vec<ToEngine> {
    check_that_the_sample_has_all_variants();
    let start = AgentStart {
        story: key(),
        repo: "shop/pay".into(),
        agent: "claude".into(),
        model: Some("opus".into()),
        branch: "feat/PAY-1-pay-by-card".into(),
        instructions: "Build it.".into(),
        task: "# Rules".into(),
        prepare: preparing(),
        setup: Some(SetupAnswer::Never),
        fresh: Some("The agent before has a commit.".into()),
        without_sandbox: Some("This agent runs without a sandbox.".into()),
    };
    let requests = [
        AgentRequest::Look(key()),
        AgentRequest::Start(Box::new(start)),
        AgentRequest::Resume(Uuid::nil()),
        AgentRequest::ResumeAfterSetup {
            session: Uuid::nil(),
            minutes: 15,
        },
        AgentRequest::OpenWork(Uuid::nil()),
        AgentRequest::LookAtPush(Uuid::nil()),
        AgentRequest::Push(Box::new(push_order())),
        AgentRequest::Allow(Box::new(AgentYes {
            story: key(),
            seen: to_allow(),
            agent: "opencode".into(),
            model: Some("ollama/qwen3:8b".into()),
        })),
    ];
    let ask = |request| ToEngine::Agent {
        ask: 1,
        account: Some(account()),
        request: Box::new(request),
        size: Size {
            columns: 80,
            rows: 24,
        },
    };
    requests.map(ask).into()
}

pub fn to_ui() -> Vec<ToUi> {
    let answers = [
        AgentAnswer::Offer(Box::new(offer())),
        AgentAnswer::Changed(Box::new(offer())),
        AgentAnswer::Started(Uuid::nil()),
        AgentAnswer::OpenWork(OpenWork {
            files: 2,
            commits: 1,
            has_more: true,
            has_repos: true,
        }),
        AgentAnswer::ToPush(Box::new(to_push())),
        AgentAnswer::Pushed {
            branch: "feat/PAY-1-pay-by-card".into(),
            commits: 21,
        },
        AgentAnswer::NeedsLogin {
            why: "There is no login.".into(),
            command: "claude auth login".into(),
            notes: vec!["The branch was there already.".into()],
        },
        AgentAnswer::NeedsFresh {
            why: "The agent before has a commit.".into(),
            instead: "Merge it.".into(),
        },
        AgentAnswer::AsksFirst {
            warning: "This agent runs without a sandbox.".into(),
        },
        AgentAnswer::NotPrepared {
            run: Box::new(SeenTests {
                command: Some("npm ci".into()),
                is_setup: true,
                how: TestsEnd::Code(1),
                output: "1 failed".into(),
                failed_at: Some(0),
                blocked: vec!["example.com".into()],
                is_memory_open: true,
                at: at(2),
            }),
            lost: Some("All changes in a.rs are gone.".into()),
            notes: vec!["The branch was there already.".into()],
        },
        AgentAnswer::SetsUp { minutes: 15 },
        AgentAnswer::Failed("Not now.".into()),
    ];
    let tell = |answer| ToUi::Agent {
        ask: 1,
        answer: Box::new(answer),
    };
    answers.map(tell).into()
}
