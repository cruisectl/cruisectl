//! The made-up answers to `:hints`.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::ai::{Answer, Choice, Program};
use crate::ai::{ToReviewWithHints, hints_job, read_hints};
use crate::demo::programs;
use crate::domain::{Content, HintPlace, Subject};

#[tokio::test(start_paused = true)]
async fn each_pull_request_gets_a_hint_at_one_of_its_lines() {
    let ports = ports(now());
    let choice = Choice {
        program: Program::Claude,
        model: None,
        allowed: vec![Program::Claude],
        services: Vec::new(),
        variables: Vec::new(),
    };
    let (programs, cancel) = (programs(), CancellationToken::new());
    let mut count = 0;
    for pr in github(&ports).await.prs {
        let changes = ports.github.look(&Subject::Changes(pr.id.clone())).await;
        let Content::Changes(changes) = changes.expect("its changes") else {
            panic!("changes");
        };
        let texts = ports.github.pr_texts(&pr.id).await.expect("its texts");
        assert_eq!(texts.title, pr.title);
        let story = match &pr.story {
            Some(key) => Some(ports.jira.details(key, None).await.expect("its story")),
            None => None,
        };
        let about = ToReviewWithHints {
            title: &texts.title,
            text: &texts.body,
            story: story.as_ref(),
            perhaps_stories: &[],
            changes: &changes,
        };
        let Some(job) = hints_job(&about) else {
            continue;
        };

        let reply = programs.run(&choice, &job, &cancel);

        let Answer::Checked(value) = reply.await.expect("an answer").answer else {
            panic!("an answer in the form that was asked for");
        };
        let hints = read_hints(&value, &about).expect("hints");
        assert_eq!(hints.made_up, 0);
        assert!(hints.summary.contains("made this up"), "{}", hints.summary);
        let is_line = |place: &HintPlace| matches!(place, HintPlace::Line(..));
        assert!(
            hints.places.iter().any(|place| is_line(&place.at)),
            "{hints:?}"
        );
        count += 1;
    }
    assert!(count > 1, "{count}");
}
