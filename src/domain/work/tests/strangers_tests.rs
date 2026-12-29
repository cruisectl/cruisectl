//! What people from outside have written gets to an agent only after a yes of the user.

use super::support::*;
use crate::domain::fixtures::key;
use crate::domain::work::*;
use crate::domain::{AuthorStanding, IssueAuthor, Person, StoryDetails, samples};

const ME: Option<&str> = Some("7");

fn person(id: &str) -> Person {
    Person {
        id: id.into(),
        name: format!("sam{id}"),
    }
}

fn issue(author: Option<IssueAuthor>) -> StoryDetails {
    StoryDetails {
        key: key("shop/web#12"),
        author,
        ..samples::details()
    }
}

fn by(standing: AuthorStanding, changed_by: Option<&[&str]>) -> Option<IssueAuthor> {
    Some(IssueAuthor {
        person: Some(person("1")),
        standing,
        changed_by: changed_by.map(|all| all.iter().map(|id| person(id)).collect()),
    })
}

fn asked() -> Strangers {
    let author = by(AuthorStanding::Outside, Some(&[]));
    Strangers::of(&issue(author), ME).expect("somebody from outside")
}

#[test]
fn an_issue_that_only_people_of_the_repo_wrote_needs_no_yes() {
    for standing in [AuthorStanding::You, AuthorStanding::OfRepo] {
        for changed_by in [&[][..], &["7"]] {
            let author = by(standing, Some(changed_by));
            assert_eq!(Strangers::of(&issue(author), ME), None);
        }
    }
    let story = StoryDetails {
        key: key("PAY-1"),
        ..issue(None)
    };
    assert_eq!(Strangers::of(&story, ME), None, "Jira knows its people");
}

/// What nobody knows is no reason to trust it.
#[test]
fn every_other_issue_needs_a_yes() {
    use AuthorStanding::{App, Gone, OfRepo, Outside, Unclear, You};
    let mut authors = vec![None];
    for standing in [Outside, App, Gone, Unclear] {
        authors.push(by(standing, Some(&[])));
    }
    for standing in [You, OfRepo] {
        authors.push(by(standing, None));
        authors.push(by(standing, Some(&["7", "8"])));
    }
    for author in authors {
        let asked = Strangers::of(&issue(author.clone()), ME);
        assert!(asked.is_some(), "{author:?}");
    }
    // Nobody knows which of them is the user.
    let changed = by(You, Some(&["7"]));
    assert!(Strangers::of(&issue(changed), None).is_some());
}

#[test]
fn the_question_says_who_wrote_it() {
    let question = Hold::Needs(Need::Strangers(asked())).to_string();
    assert!(question.starts_with("Written by sam1. GitHub lists them as somebody from outside"));
    assert!(question.contains("read the issue yourself first"));

    let unknown = Strangers::of(&issue(None), ME).expect("nobody knows");
    assert_eq!(unknown.who, "GitHub didn't say who wrote this issue.");
}

/// No agent has begun, so that is no failed try.
#[test]
fn the_step_comes_again_after_the_yes() {
    for step in [Step::Readiness, Step::Plan, Step::Build] {
        let work = until(queued(), step);
        let held = send(&work, &ends(&work, StepEnd::Strangers(asked()))).work;
        assert_eq!(need(&held), &Need::Strangers(asked()));
        assert_eq!((held.step.clone(), held.counts), (None, work.counts));

        let go = Event::User(Wish::Go);
        let after = send(&held, &go).work;

        assert_eq!(
            (after.phase, after.hold.clone()),
            (Phase::Doing(step), None)
        );
        assert_eq!(Strangers::agreed(&held, &go, &after), Some(asked().story));
    }
}

#[test]
fn only_going_on_is_a_yes() {
    let work = until(queued(), Step::Plan);
    let held = send(&work, &ends(&work, StepEnd::Strangers(asked()))).work;
    for wish in [
        Wish::Pause,
        Wish::SendBack("Use the mock".into()),
        Wish::Drop,
    ] {
        let event = Event::User(wish);
        let after = send(&held, &event).work;
        assert_eq!(Strangers::agreed(&held, &event, &after), None, "{event:?}");
    }

    let other = send(&work, &ends(&work, StepEnd::Login("claude /login".into()))).work;
    let go = Event::User(Wish::Go);
    let after = send(&other, &go).work;
    assert_eq!(Strangers::agreed(&other, &go, &after), None);
}
