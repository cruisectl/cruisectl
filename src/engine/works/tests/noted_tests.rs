//! Notes of the user on lines, which go to the agent together.

use serde_json::json;

use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::samples::{noted, sha};

#[tokio::test(start_paused = true)]
async fn notes_reach_the_agent_as_data_beside_the_text() {
    let turns = [finds_nothing(), Turn::builds("+name"), finds_nothing()];
    let (stage, id) = office(turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let mut note = noted();
    note.note.body = format!("Rename it, not {TOKEN}.\u{1b}[31m");
    let wish = Wish::SendNotes {
        text: "Also for Visa".into(),
        notes: vec![note],
    };
    stage.wish(id, wish).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    let fix = fix(&stage);
    let expected = json!([{
        "text": format!("Rename it, not {TOKEN}.[31m"),
        "file": "src/card.rs",
        "from_line": 1,
        "line": 3,
        "code": "pay();",
        "commit": sha().0,
        "may_not_fit": true,
    }]);
    assert_eq!(fix.data["line_comments"], expected);
    assert_eq!(fix.data["orders"], json!(["Also for Visa"]));
    assert!(!fix.instructions.contains("Rename it"));
    // It was carried out and pushed, and nobody gets it again.
    let work = stage.work(id);
    assert_eq!((work.open, work.carried_out), (vec![], vec![]));
    // Nothing of it is on GitHub.
    let truth = format!("{:?}", stage.world.truth().remote);
    assert!(!truth.contains("Rename it"), "{truth}");
}
