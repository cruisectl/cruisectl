use std::future::{pending, ready};
use std::sync::mpsc::channel;

use super::*;

#[tokio::test]
async fn an_answer_counts_as_long_as_the_keyring_is_there() {
    assert_eq!(unless(pending(), || 7).await, Ok(7));
}

#[tokio::test]
async fn nobody_waits_for_a_keyring_that_has_ended() {
    let (_window, answered) = channel::<()>();

    let answer = unless(ready(()), move || answered.recv().is_ok()).await;

    assert_eq!(answer, Err(Ended));
}

/// Then the caller knows that it was no window, and can ask the next keyring.
#[tokio::test]
async fn a_question_that_fails_with_the_keyring_still_says_why() {
    let (keyring, answered) = channel();
    let end = async move { keyring.send("no answer").expect("a question") };
    let question = move || {
        let answer = answered.recv();
        thread::sleep(Duration::from_millis(50));
        answer
    };

    let answer = unless(end, question).await;

    assert_eq!(answer, Ok(Ok("no answer")));
}
