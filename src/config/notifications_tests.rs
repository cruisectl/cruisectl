use super::*;
use crate::domain::Kind;

const KINDS: [(&str, Kind); 6] = [
    ("needs_me", Kind::NeedsMe),
    ("finished", Kind::Finished),
    ("failed", Kind::Failed),
    ("reviews", Kind::Review),
    ("comments", Kind::Comment),
    ("pipelines", Kind::Pipeline),
];

fn wanted(text: &str) -> Vec<Kind> {
    let config = Config::parse(text, None).expect("valid");
    let all = KINDS.map(|(_, kind)| kind).into_iter();
    all.filter(|kind| config.notifications.wants(*kind))
        .collect()
}

fn problem(text: &str) -> (usize, String) {
    let problems = Config::parse(text, None).expect_err("a mistake");
    let [problem] = &problems[..] else {
        panic!("{problems:?}");
    };
    (problem.line, problem.message.clone())
}

#[test]
fn the_user_hears_of_everything_or_of_nothing() {
    let all = KINDS.map(|(_, kind)| kind);
    for text in ["", "notifications = true", "[notifications]"] {
        assert_eq!(wanted(text), all, "{text}");
    }
    assert_eq!(wanted("notifications = false"), []);
}

#[test]
fn each_kind_can_be_turned_off_on_its_own() {
    for (name, kind) in KINDS {
        let left = wanted(&format!("[notifications]\n{name} = false"));
        let others: Vec<_> = KINDS.map(|(_, kind)| kind).into();
        let others: Vec<_> = others.into_iter().filter(|other| *other != kind).collect();
        assert_eq!(left, others, "{name}");
    }
}

#[test]
fn a_mistake_in_the_notifications_is_explained() {
    let either = "\"notifications\" must be true or false, or a table like [notifications].";
    assert_eq!(problem("\nnotifications = 1"), (2, either.into()));
    assert_eq!(
        problem("[notifications]\nreviews = \"off\""),
        (2, "\"reviews\" must be true or false.".into())
    );
    assert_eq!(
        problem("[notifications]\nreview = false"),
        (
            2,
            "\"review\" is not a setting. Did you mean \"reviews\"?".into()
        )
    );
}

/// The table takes the place of a line that stood above them.
#[test]
fn a_setting_below_a_table_it_does_not_belong_to_is_explained() {
    for name in ["mouse", "leave_terminal", "continue_after_limit"] {
        let expected =
            format!("\"{name}\" belongs to no table. Move it above the first line like [this].");
        let found = problem(&format!(
            "[notifications]\ncomments = false\n{name} = false"
        ));
        assert_eq!(found, (3, expected));
    }
    let below_another = problem("[loop]\nagents = 1\nnotifications = false");
    let expected =
        "\"notifications\" belongs to no table. Move it above the first line like [this].";
    assert_eq!(below_another, (3, expected.into()));
}
