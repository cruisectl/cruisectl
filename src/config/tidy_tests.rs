//! The settings for tidying up, which the user sets for each repo.

use super::tests::{one, parse, problems, repo};
use super::*;
use crate::domain::tidy_up::{TidyEvery, TidyTopic, TidyTopics, TidyUps};

const VALUES: &str = "\"tidy\" must be \"daily\", \"weekly\", \"monthly\" or \"off\".";

fn tidy_ups(rest: &str) -> Option<TidyUps> {
    let config = parse(&repo(rest)).expect("should load");
    config.repos[0].tidy_ups.clone()
}

fn topics(rest: &str) -> Vec<String> {
    let set = tidy_ups(&format!("tidy = \"weekly\"\n{rest}")).expect("is on");
    let all = set.topics.all().iter();
    all.map(|topic| topic.as_str().to_string()).collect()
}

fn warnings(rest: &str) -> Vec<String> {
    parse(&repo(rest)).expect("should load").warnings
}

#[test]
fn tidying_up_is_off_without_a_setting() {
    assert_eq!(tidy_ups(""), None);
    assert_eq!(tidy_ups("agents = [\"claude\"]"), None);
}

#[test]
fn how_often_an_agent_tidies_up_can_be_set() {
    for (value, every) in [
        ("daily", TidyEvery::Daily),
        ("weekly", TidyEvery::Weekly),
        ("monthly", TidyEvery::Monthly),
    ] {
        let expected = TidyUps {
            every,
            topics: TidyTopics::default(),
        };
        let line = format!("tidy = \"{value}\"");
        assert_eq!(tidy_ups(&line), Some(expected), "{value}");
    }
}

#[test]
fn tidying_up_can_be_switched_off_and_keeps_its_topics() {
    let off = "tidy = \"off\"\ntidy_topics = [\"old names\"]";
    assert_eq!(tidy_ups(off), None);
    assert_eq!(warnings(off), [""; 0]);
}

#[test]
fn each_repo_has_its_own_setting_for_tidying_up() {
    let other = "[[repos]]\npath = \"~/work/billing-api\"\n";
    let text = format!("{}{other}", repo("tidy = \"monthly\""));
    let config = parse(&text).expect("should load");
    let is_on: Vec<_> = config.repos.iter().map(|x| x.tidy_ups.is_some()).collect();
    assert_eq!(is_on, [true, false]);
}

#[test]
fn another_value_for_tidying_up_is_refused() {
    for wrong in ["\"Weekly\"", "\"hourly\"", "\"\"", "true", "7"] {
        let line = format!("test = \"make\"\ntidy = {wrong}");
        assert_eq!(problems(&repo(&line)), one(4, VALUES), "{wrong}");
    }
}

#[test]
fn the_topics_for_tidying_up_are_in_the_words_of_the_user() {
    let own = "tidy_topics = [\" old  names \", \"dead code\", \"Old names\"]";
    assert_eq!(topics(own), ["old names", "dead code"]);
}

#[test]
fn a_wrong_topic_for_tidying_up_is_shown_with_its_line() {
    let most = "é".repeat(TidyTopic::MOST);
    let set = format!("tidy = \"weekly\"\ntidy_topics = [\n\"{most}\",\n\" \",\n\"{most}x\",\n]");
    let expected = [
        (
            6,
            "A topic for tidying up is empty. Say what to look for.".to_string(),
        ),
        (
            7,
            "A topic for tidying up has at most 200 characters. Make it shorter.".to_string(),
        ),
    ];
    assert_eq!(problems(&repo(&set)), expected);
}

#[test]
fn topics_for_tidying_up_have_to_be_a_list_of_texts() {
    let message = "\"tidy_topics\" must be a list of texts, like [\"a\", \"b\"].";
    for wrong in ["\"old names\"", "[7]"] {
        let set = format!("tidy = \"weekly\"\ntidy_topics = {wrong}");
        assert_eq!(problems(&repo(&set)), one(4, message), "{wrong}");
    }
}

/// It could mean "nothing at all" or "whatever you like", so it isn't taken for either.
#[test]
fn an_empty_list_of_topics_is_refused() {
    let message = "\"tidy_topics\" has no topic. Add one, or remove the line for the usual ones.";
    let set = "tidy = \"weekly\"\ntidy_topics = []";
    assert_eq!(problems(&repo(set)), one(4, message));
}

/// Only a warning: whoever takes out the line with `tidy` wants it to stop, and with a
/// mistake in the file, the settings from before would go on.
#[test]
fn topics_alone_switch_nothing_on_and_say_so() {
    let alone = "test = \"make\"\ntidy_topics = [\"old names\"]";
    assert_eq!(tidy_ups(alone), None);
    let expected = "\"tidy_topics\" on line 4 does nothing without \"tidy\". \
        Add tidy = \"weekly\", or remove the line.";
    assert_eq!(warnings(alone), [expected]);
    assert_eq!(warnings("tidy = \"weekly\""), [""; 0]);
}

#[test]
fn a_topic_is_checked_even_while_tidying_up_is_off() {
    let message = "A topic for tidying up is empty. Say what to look for.";
    for off in ["", "tidy = \"off\""] {
        let set = format!("{off}\ntidy_topics = [\"\"]");
        assert_eq!(problems(&repo(&set)), one(4, message), "{off}");
    }
}
