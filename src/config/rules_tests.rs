//! After how many new review comments an AI looks for rules without being asked.

use super::tests::{one, parse, problems, repo};
use crate::domain::rule::MOST_COMMENTS;

fn rules_after(rest: &str) -> Option<usize> {
    let config = parse(&repo(rest)).expect("should load");
    config.repos[0].rules_after
}

#[test]
fn nobody_looks_for_rules_without_a_setting() {
    assert_eq!(rules_after(""), None);
    assert_eq!(rules_after("agents = [\"claude\"]"), None);
    assert_eq!(rules_after("rules_after = 0"), None);
}

#[test]
fn the_number_of_comments_can_be_set() {
    assert_eq!(rules_after("rules_after = 20"), Some(20));
    let most = format!("rules_after = {MOST_COMMENTS}");
    assert_eq!(rules_after(&most), Some(MOST_COMMENTS));
}

#[test]
fn a_number_that_no_question_can_reach_is_a_mistake() {
    let message = "\"rules_after\" must be a whole number from 0 to 200.";
    for value in ["201", "-1", "2.5", "\"20\"", "true"] {
        let found = problems(&repo(&format!("rules_after = {value}")));
        assert_eq!(found, one(3, message), "{value}");
    }
}
