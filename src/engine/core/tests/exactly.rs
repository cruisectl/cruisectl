//! Moves that mean one status, not its column, and only from where the user saw the story.

use super::fake::{Reply, after, failing};
use super::*;
use crate::domain::Choice;
use crate::engine::call::Call;

/// In a column with another status, which comes first there.
fn release(from: &str) -> Action {
    Action::move_exactly(key("PAY-142"), status(from), status("Released"))
}

#[tokio::test(start_paused = true)]
async fn only_the_status_itself_will_do() {
    let t = synced_engine().await;

    let outcome = t.act(release("In Progress")).await;

    assert_eq!(outcome, done("Moved PAY-142 to Released."));
    assert_eq!(t.status("PAY-142"), "Released");
    let [Call::Move(sent)] = &t.fake.sent()[..] else {
        panic!("{:?}", t.fake.sent());
    };
    assert_eq!(sent.to, [status("Released").id]);

    assert!(matches!(t.undo().await, Done(_)));
    assert_eq!(t.status("PAY-142"), "In Progress");
}

/// The other status of the column isn't where it should be.
#[tokio::test(start_paused = true)]
async fn a_story_beside_it_in_the_column_still_moves() {
    let t = synced_engine().await;
    t.act(move_to("PAY-142", "Done")).await;

    t.act(release("Done")).await;

    assert_eq!(t.status("PAY-142"), "Released");
}

/// Also if the board has the news already and the user hasn't.
#[tokio::test(start_paused = true)]
async fn a_story_that_somebody_moved_meanwhile_stays() {
    for is_known in [false, true] {
        let t = synced_engine().await;
        t.moved_elsewhere("PAY-142", "In Progress", "To Do").await;
        if is_known {
            t.engine.sync().await;
            assert_eq!(t.status("PAY-142"), "To Do");
        }

        let outcome = t.act(release("In Progress")).await;

        let Failed(why) = outcome else {
            panic!("{outcome:?}");
        };
        assert!(why.contains("To Do"), "{why}");
        let stories = t.fake.stories().await;
        let story = stories.iter().find(|story| story.key == key("PAY-142"));
        assert_eq!(story.expect("there").status, status("To Do"), "{is_known}");
    }
}

/// It waits for the first one, which takes the story away from where the user saw it.
#[tokio::test(start_paused = true)]
async fn after_an_own_change_that_was_on_its_way_it_stays() {
    let t = synced_engine().await;
    t.fake.on_change(after(5));
    let first = t.start(move_to("PAY-142", "To Do")).await;
    t.fake.on_change(Reply::default());

    let outcome = t.act(release("In Progress")).await;

    assert!(matches!(outcome, Failed(_)), "{outcome:?}");
    assert_eq!(first.await.expect("act"), done("Moved PAY-142 to To Do."));
    assert_eq!(t.status("PAY-142"), "To Do");
}

#[tokio::test(start_paused = true)]
async fn the_answer_to_a_question_means_the_same_status() {
    let t = synced_engine().await;
    let ways = vec![Choice {
        via: "51".into(),
        label: "Approve".into(),
    }];
    t.fake.on_change(failing(PortError::Choose(ways)));
    let asked = t.act(release("In Progress")).await;
    assert!(matches!(asked, ActionOutcome::Choose { .. }), "{asked:?}");
    t.fake.on_change(Reply::default());

    let mut answer = release("In Progress");
    if let Action::MoveStory { via, .. } = &mut answer {
        *via = Some("51".into());
    }
    t.act(answer).await;

    assert_eq!(t.status("PAY-142"), "Released");
}

/// Whoever drags a card to a column doesn't expect that a colleague was faster.
#[tokio::test(start_paused = true)]
async fn only_an_exact_move_ends_well_if_somebody_else_made_it() {
    for (action, is_fine) in [
        (move_to("PAY-142", "Released"), false),
        (release("In Progress"), true),
    ] {
        let t = synced_engine().await;
        t.moved_elsewhere("PAY-142", "In Progress", "Released")
            .await;

        let outcome = t.act(action).await;

        assert_eq!(matches!(outcome, Done(_)), is_fine, "{outcome:?}");
        assert_eq!(t.status("PAY-142"), "Released");
    }
}
