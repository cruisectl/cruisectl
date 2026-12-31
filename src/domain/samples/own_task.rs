//! A task that belongs to no story.

use crate::domain::own_task::OwnTask;

pub const TITLE: &str = "Put the two sums together";
pub const TEXT: &str = "Both files add up the lines.\n\nKeep the one in src/sum.rs.";

pub fn criteria() -> Vec<String> {
    vec![
        "Only one of them is left".into(),
        "It behaves as before".into(),
    ]
}

pub fn own_task() -> OwnTask {
    OwnTask::of(TITLE, TEXT, &criteria()).expect("a task")
}
