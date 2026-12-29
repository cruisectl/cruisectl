//! The made-up answers to `:hints` and `:split`.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::ai::{Answer, Choice, Program};
use crate::ai::{ToReviewWithHints, ToSplit, hints_job, read_hints, read_split, split_job};
use crate::demo::programs;
use crate::domain::{Content, HintPlace, Subject};

#[tokio::test(start_paused = true)]
async fn each_pull_request_gets_a_hint_at_one_of_its_lines_and_a_split() {
    let ports = ports(now());
    let choice = Choice {
        program: Program::Claude,
        model: None,
        allowed: vec![Program::Claude],
        services: Vec::new(),
        variables: Vec::new(),
    };
    let (programs, cancel) = (programs(), CancellationToken::new());
    let (mut count, mut splits) = (0, 0);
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

        let about = ToSplit {
            change: about,
            most_lines: None,
        };
        let job = split_job(&about).expect("a question about the same lines");
        let reply = programs.run(&choice, &job, &cancel);
        let Answer::Checked(value) = reply.await.expect("an answer").answer else {
            panic!("an answer in the form that was asked for");
        };
        let split = read_split(&value, &about).expect("a proposal");
        assert_eq!(split.made_up, 0);
        assert!(split.why.contains("made this up"), "{}", split.why);
        let left = (split.files_left(), split.criteria_left());
        assert!(left.0.is_empty() && left.1.is_empty(), "{left:?}");
        splits += usize::from(!split.is_one_whole());
    }
    assert!(count > 1 && splits > 0, "{count}, {splits}");
}
