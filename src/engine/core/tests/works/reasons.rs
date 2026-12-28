//! What the user can post of the reasons of an agent.

use std::collections::HashMap;

use super::*;
use crate::domain::fixtures::pr;
use crate::domain::{
    Answered, Content, OwnAnswer, Pr, PrId, RemarkId, Repo, RepoRight, Subject, Talk, Thread,
    samples,
};
use crate::engine::hosting::Here;
use crate::engine::works::{AnswerChange, Answers as _};
use crate::ports::{GitHubData, GitHubFetched};

fn own(why: &str, by_agent: bool) -> OwnAnswer {
    OwnAnswer {
        answer: Answered::Rejected(why.into()),
        at: Timestamp::UNIX_EPOCH,
        edited: None,
        by_agent,
    }
}

/// One comment of an AI for each of these answers.
fn talk(names: &[&str]) -> Talk {
    let contents = samples::contents();
    let mut talks = contents.into_iter().filter_map(|content| match content {
        Content::Talk(talk) => Some(talk),
        _ => None,
    });
    let talk = talks.next().expect("a talk");
    let threads = names.iter().map(|name| {
        let mut thread: Thread = talk.threads[0].clone();
        thread.remarks.truncate(1);
        let remark = &mut thread.remarks[0];
        remark.id = RemarkId((*name).into());
        (remark.from_ai, remark.edited, remark.answer) = (true, None, None);
        thread
    });
    Talk {
        threads: threads.collect(),
        for_others: Vec::new(),
        ..talk
    }
}

/// The list with this pull request.
fn listed(id: &PrId) -> GitHubFetched {
    GitHubFetched {
        data: Some(GitHubData {
            me: None,
            prs: vec![Pr {
                id: id.clone(),
                ..pr(1)
            }],
            repos: vec![Repo {
                id: REPO.into(),
                default_branch: Some("main".into()),
                right: RepoRight::Write,
                synced_at: None,
                knows_prs: true,
                has_older_runs: false,
                quick_environments: Vec::new(),
            }],
            runs: Vec::new(),
        }),
        missing: Vec::new(),
        cut: Vec::new(),
        gone: Vec::new(),
        problems: Vec::new(),
    }
}

async fn look(office: &Office, pr: &PrId) -> Talk {
    let at = Subject::Talk(pr.clone());
    match *office.t.engine.look_at(at).await.expect("a talk") {
        Content::Talk(talk) => talk,
        _ => panic!("no talk"),
    }
}

#[tokio::test(start_paused = true)]
async fn only_harmless_reasons_of_an_agent_come_with_the_comments() {
    let office = Office::open(Plan::default()).await;
    office.begin().await;
    let id = office
        .until_phase(Phase::Clean)
        .await
        .pr
        .expect("a pull request");
    let answers = HashMap::from([
        ("fine", own("Nobody pays in yen.", true)),
        ("private", own("It is a secret.", true)),
        ("mine", own("I like it.", false)),
        (
            "seen",
            OwnAnswer {
                answer: Answered::Seen,
                ..own("", true)
            },
        ),
    ]);
    let names: Vec<&str> = answers.keys().copied().collect();
    office.t.fake.tell_talk(Ok(talk(&names)));
    let changes = answers.iter().map(|(name, own)| AnswerChange {
        remark: RemarkId((*name).into()),
        was: None,
        now: Some(own.clone()),
    });
    office.t.fake.tell_github(listed(&id));
    office.t.engine.sync().await;
    let here = Here::new(&office.t.engine);
    let saved = here.change(&id, changes.collect()).await;
    assert_eq!(saved, Ok(()));

    let seen = look(&office, &id).await;

    let expected = [(RemarkId("fine".into()), "NOBODY PAYS IN YEN.".to_string())];
    assert_eq!(seen.for_others, expected);
    let texts = seen.threads.iter().map(|thread| &thread.remarks[0].answer);
    assert!(texts.into_iter().all(Option::is_some), "{seen:?}");
}
