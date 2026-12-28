//! Starting agents over the connection.

use super::*;
use crate::domain::fixtures::key;
use crate::domain::{AgentAnswer, AgentRequest};
use crate::terminal::Size;
use uuid::Uuid;

async fn told(client: &mut DuplexStream) -> (u64, AgentAnswer) {
    loop {
        match read(client).await.expect("should stay connected") {
            ToUi::Agent { ask, answer } => return (ask, *answer),
            ToUi::Bye => panic!("the engine stopped"),
            _ => {}
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_client_gets_an_answer_to_each_question_about_an_agent() {
    let setup = Setup::synced().await;
    let (mut client, _served) = setup.connect(1 << 20).await;
    setup.jira.stories.add_permits(1);
    let ask = |ask, request| ToEngine::Agent {
        ask,
        account: None,
        request: Box::new(request),
        size: Size {
            columns: 80,
            rows: 24,
        },
    };
    let look = |number, story| ask(number, AgentRequest::Look(key(story)));

    send(&mut client, look(1, "PAY-155")).await;
    let offer = match told(&mut client).await {
        (1, AgentAnswer::Offer(offer)) => offer,
        other => panic!("{other:?}"),
    };
    assert_eq!(offer.story, key("PAY-155"));
    assert!(!offer.repos.is_empty() && !offer.task.is_empty());

    send(&mut client, look(2, "PAY-9999")).await;
    let answer = told(&mut client).await;
    assert!(matches!(answer, (2, AgentAnswer::Failed(_))), "{answer:?}");

    send(&mut client, ask(3, AgentRequest::Resume(Uuid::nil()))).await;
    let why = "In the demo, no agent goes on with a conversation. Start a new one for the \
               story instead.";
    let answer = told(&mut client).await;
    assert_eq!(answer, (3, AgentAnswer::Failed(why.into())));
}
