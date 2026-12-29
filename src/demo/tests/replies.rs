//! The made-up answers to `:answers`.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::ai::{Answer, Choice, Program};
use crate::demo::programs;
use crate::domain::replies::Proposed;
use crate::domain::{Content, Subject};
use crate::replies::{ToAnswer, read_replies, replies_question};

#[tokio::test(start_paused = true)]
async fn each_comment_that_waits_gets_an_answer() {
    let ports = ports(now());
    let choice = Choice {
        program: Program::Claude,
        model: None,
        allowed: vec![Program::Claude],
        services: Vec::new(),
        variables: Vec::new(),
    };
    let (programs, cancel) = (programs(), CancellationToken::new());
    let mut kinds = Vec::new();
    for pr in github(&ports).await.prs {
        let talk = ports.github.look(&Subject::Talk(pr.id.clone())).await;
        let Content::Talk(talk) = talk.expect("its comments") else {
            panic!("comments");
        };
        let about = ToAnswer {
            title: &pr.title,
            text: "",
            author: &pr.author,
            talk: &talk,
        };
        let Ok(question) = replies_question(&about) else {
            continue;
        };

        let reply = programs.run(&choice, &question.job, &cancel);

        let Answer::Checked(value) = reply.await.expect("an answer").answer else {
            panic!("an answer in the form that was asked for");
        };
        let replies = read_replies(&value, &question.asked).expect("answers");
        assert_eq!(replies.made_up, 0);
        for proposal in &replies.proposals {
            let (kind, words) = match &proposal.what {
                Proposed::Reply(words) => ("reply", words),
                Proposed::Change(words) => ("change", words),
                Proposed::Decide(words) => ("decide", words),
                Proposed::Nothing => panic!("nothing to see"),
            };
            assert!(words.contains("made this up"), "{words}");
            kinds.push(kind);
        }
    }
    assert!(kinds.contains(&"reply"), "{kinds:?}");
}
