//! A push from a session whose agent has ended.

use uuid::Uuid;

use super::stage::*;
use crate::domain::samples::weak_changes;
use crate::domain::weakened::{WeakChange, Weakened};
use crate::domain::work::WorkRequest;
use crate::domain::{Actor, AgentAnswer, AgentRequest, PushOrder, Session, Sha, ToPush};
use crate::protocol::ActionOutcome;

const BRANCH: &str = "feat/PAY-155";
const REASON: &str = "The test asked for the wrong total.";

fn clean_push() -> ToPush {
    ToPush {
        repo: REPO.into(),
        branch: BRANCH.into(),
        commit: commit(),
        titles: vec!["feat: round it".into(), "feat: add it".into()],
        commits: 2,
        files: 0,
        weakened: Vec::new(),
        folder: "/works/billing".into(),
    }
}

fn weak_push() -> ToPush {
    ToPush {
        weakened: weak_changes(),
        ..clean_push()
    }
}

fn yes(session: Uuid, seen: &ToPush, reason: Option<&str>) -> PushOrder {
    PushOrder {
        session,
        commit: seen.commit.clone(),
        weakened: seen.weak_ids(),
        reason: reason.map(Into::into),
    }
}

fn failed(answer: AgentAnswer) -> String {
    match answer {
        AgentAnswer::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

impl Stage {
    /// An agent that has ended, and what a push of its branch would send.
    async fn done(&self, sends: ToPush) -> Uuid {
        let id = self.start().await;
        self.engine.terminals().stop(id).expect("runs");
        self.until_put_away(id).await;
        let mut now = self.fake.now();
        now.before = Ok(Some(BRANCH.into()));
        now.to_push = Ok(sends);
        id
    }

    /// The last note comes a moment before the branch is free.
    async fn ask_about_push(&self, request: AgentRequest) -> AgentAnswer {
        loop {
            let answer = self.ask(request.clone()).await;
            match &answer {
                AgentAnswer::Failed(why) if why.starts_with("Another agent still works") => {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
                _ => return answer,
            }
        }
    }

    async fn look_at_push(&self, id: Uuid) -> AgentAnswer {
        self.ask_about_push(AgentRequest::LookAtPush(id)).await
    }

    async fn push(&self, order: PushOrder) -> AgentAnswer {
        self.ask_about_push(AgentRequest::Push(Box::new(order)))
            .await
    }

    fn pushed(&self) -> Vec<String> {
        let did = self.fake.did().into_iter();
        did.filter(|what| what.starts_with("push ")).collect()
    }

    fn notes(&self, id: Uuid) -> Vec<String> {
        let now = self.snapshot();
        let found = now.sessions.iter().find(|session| session.id == id);
        found.expect("a session").notes.clone()
    }
}

#[tokio::test]
async fn a_look_says_what_a_push_would_send() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let before = stage.notes(id);

    let answer = stage.look_at_push(id).await;

    assert_eq!(answer, AgentAnswer::ToPush(Box::new(weak_push())));
    assert_eq!(stage.pushed(), [""; 0]);
    assert_eq!(stage.notes(id), before, "nothing has happened");
}

#[tokio::test]
async fn after_the_yes_the_branch_is_pushed_and_the_session_and_the_log_say_so() {
    let stage = Stage::new().await;
    let id = stage.done(clean_push()).await;

    let answer = stage.push(yes(id, &clean_push(), None)).await;

    let pushed = AgentAnswer::Pushed {
        branch: BRANCH.into(),
        commits: 2,
    };
    assert_eq!(answer, pushed);
    let sent = format!("push {REPO} {BRANCH} {}", commit().0);
    assert_eq!(stage.pushed(), [sent]);
    let notes = stage.notes(id);
    let last = notes.last().expect("a note");
    let start = format!("Pushed 2 commits to {BRANCH} on ");
    assert!(last.starts_with(&start), "{last}");
    let now = stage.snapshot();
    let entry = now.log.iter().find(|entry| entry.what == "push claude");
    let entry = entry.expect("the log says it");
    assert_eq!(entry.actor, Actor::Me);
    assert_eq!(entry.target.as_deref(), Some(STORY));
    assert_eq!(entry.result, "Pushed 2 commits.");
}

/// So that somebody can look it up later.
#[tokio::test]
async fn weakened_checks_need_a_reason_which_stays_at_the_session() {
    let mut stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let long = "a".repeat(PushOrder::LONGEST_REASON + 1);
    for reason in [None, Some(""), Some(" \n\u{200b} "), Some(&*long)] {
        let why = failed(stage.push(yes(id, &weak_push(), reason)).await);
        assert!(why.starts_with("Nothing was pushed."), "{why}");
    }
    assert_eq!(stage.pushed(), [""; 0]);

    let two_lines = format!(" {REASON}\nIt\u{202e} is fixed. ");
    let order = yes(id, &weak_push(), Some(&two_lines));
    assert!(!format!("{order:?}").contains("wrong total"), "{order:?}");
    let answer = stage.push(order).await;

    assert!(matches!(answer, AgentAnswer::Pushed { .. }), "{answer:?}");
    let last = stage.notes(id).pop().expect("a note");
    let part = "It weakens checks in tests/pay.rs, .github/workflows/ci.yml, 1 more. Your reason: ";
    assert!(last.contains(part), "{last}");
    assert!(last.ends_with(&format!("{REASON} It is fixed.")), "{last}");
    let now = stage.snapshot();
    assert!(now.log.iter().all(|entry| !entry.result.contains(REASON)));
    let mut log = now.log.iter();
    let entry = log.find(|entry| entry.what == "push claude");
    let result = &entry.expect("the log says it").result;
    assert_eq!(result, "Pushed 2 commits, with 2 weakened checks.");

    stage.stop().await;
    stage.next_engine().await;
    assert_eq!(stage.notes(id).pop(), Some(last));
}

/// The page has shown all of them.
#[tokio::test]
async fn the_note_names_three_files_and_counts_the_rest() {
    let stage = Stage::new().await;
    let one = weak_changes().into_iter().find_map(|change| match change {
        WeakChange::Check(weak) => Some(weak),
        WeakChange::Controls(_) => None,
    });
    let one = one.expect("a weak check");
    let in_file = |number: usize| {
        WeakChange::Check(Weakened {
            path: format!("tests/{number}.rs"),
            ..one.clone()
        })
    };
    let sends = ToPush {
        weakened: (1..=5).map(in_file).collect(),
        ..clean_push()
    };
    let id = stage.done(sends.clone()).await;

    stage.push(yes(id, &sends, Some(REASON))).await;

    let last = stage.notes(id).pop().expect("a note");
    let part = "It weakens checks in tests/1.rs, tests/2.rs, tests/3.rs, 2 more. Your reason: ";
    assert!(last.contains(part), "{last}");
}

/// The user has said yes to something else.
#[tokio::test]
async fn if_there_is_something_else_to_push_by_now_the_user_is_asked_again() {
    let other_commit = ToPush {
        commit: Sha("2".repeat(40)),
        ..weak_push()
    };
    let one_less = ToPush {
        weakened: weak_changes().split_off(1),
        ..weak_push()
    };
    for (seen, now) in [
        (weak_push(), other_commit),
        (weak_push(), one_less.clone()),
        (one_less, weak_push()),
        (clean_push(), weak_push()),
        (weak_push(), clean_push()),
    ] {
        let stage = Stage::new().await;
        let id = stage.done(now.clone()).await;

        let answer = stage.push(yes(id, &seen, Some(REASON))).await;

        assert_eq!(answer, AgentAnswer::ToPush(Box::new(now)));
        assert_eq!(stage.pushed(), [""; 0]);
    }
}

#[tokio::test]
async fn nothing_is_pushed_if_the_look_fails() {
    let stage = Stage::new().await;
    let id = stage.done(clean_push()).await;
    stage.fake.now().to_push = Err(failure("The changes can't be read"));

    let look = failed(stage.look_at_push(id).await);
    let push = failed(stage.push(yes(id, &clean_push(), None)).await);

    assert_eq!(look, "The changes can't be read.");
    assert_eq!(push, "Nothing was pushed. The changes can't be read.");
    assert_eq!(stage.pushed(), [""; 0]);
}

/// The window can be closed by then.
#[tokio::test]
async fn a_push_that_fails_is_said_at_the_session_until_the_next_try() {
    let stage = Stage::new().await;
    let id = stage.done(clean_push()).await;
    stage.fake.now().pushes = Err(failure("The remote didn't take the branch"));

    let why = failed(stage.push(yes(id, &clean_push(), None)).await);

    assert_eq!(why, "The remote didn't take the branch.");
    let last = stage.notes(id).pop().expect("a note");
    assert_eq!(last, "The push failed: The remote didn't take the branch.");
    let now = stage.snapshot();
    assert!(now.log.iter().all(|entry| entry.what != "push claude"));

    stage.fake.now().pushes = Ok(());
    stage.push(yes(id, &clean_push(), None)).await;
    let notes = stage.notes(id);
    assert!(
        notes.iter().all(|note| !note.contains("failed")),
        "{notes:?}"
    );
}

/// Each step can take minutes.
#[tokio::test]
async fn the_session_shows_which_step_runs_and_nobody_else_gets_the_branch() {
    let mut stage = Stage::new().await;
    stage.run().await;
    let id = stage.done(clean_push()).await;
    stage.look_at_push(id).await;
    let seen = stage.seen().await;
    stage.fake.now().looks_slowly = true;
    let step = "Push: cruisectl gets the newest commits from GitHub, since ";
    let says_it = |session: &Session| session.notes.iter().any(|note| note.starts_with(step));
    let meanwhile = async {
        stage.until_session(id, says_it).await;
        assert!(
            stage.snapshot().is_at_work,
            "a window says so before a stop"
        );
        let second = stage.ask(AgentRequest::LookAtPush(id)).await;
        let agent = stage.begin_with(seen).await;
        let resumed = stage.ask(AgentRequest::Resume(id)).await;
        let work = stage.hand_over(BRANCH).await;
        stage.fake.now().looks_slowly = false;
        stage.fake.go_on.notify_one();
        (second, agent, resumed, work)
    };

    let push = stage.push(yes(id, &clean_push(), None));
    let (answer, (second, agent, resumed, work)) = tokio::join!(push, meanwhile);

    assert!(matches!(answer, AgentAnswer::Pushed { .. }), "{answer:?}");
    for answer in [second, agent, resumed] {
        let why = failed(answer);
        let busy = "Something else that you have asked for is still under way on PAY-155";
        assert!(why.starts_with(busy), "{why}");
    }
    assert!(matches!(work, ActionOutcome::Failed(_)), "{work:?}");
    let notes = stage.notes(id);
    assert!(
        notes.iter().all(|note| !note.starts_with("Push:")),
        "{notes:?}"
    );
    stage.stop().await;
}

#[tokio::test]
async fn only_an_agent_that_has_ended_is_pushed_for() {
    let stage = Stage::new().await;
    let id = stage.start().await;
    stage.fake.now().to_push = Ok(clean_push());

    let why = failed(stage.ask(AgentRequest::LookAtPush(id)).await);
    assert_eq!(why, "The agent still works. Stop it first, then push.");
    let order = yes(id, &clean_push(), None);
    let push = AgentRequest::Push(Box::new(order));
    assert_eq!(failed(stage.ask(push).await), why);
    let unknown = failed(stage.ask(AgentRequest::LookAtPush(Uuid::nil())).await);
    assert!(unknown.contains("isn't there any more"), "{unknown}");
    assert_eq!(stage.pushed(), [""; 0]);

    stage.engine.terminals().stop(id).expect("runs");
    stage.until_put_away(id).await;
    let gone = failed(stage.look_at_push(id).await);
    assert!(gone.starts_with("Its work folder is gone"), "{gone}");
}

/// Its own steps push that branch.
#[tokio::test]
async fn a_branch_of_an_agent_that_works_by_itself_is_not_pushed() {
    let mut stage = Stage::new().await;
    stage.run().await;
    let id = stage.done(clean_push()).await;
    stage.look_at_push(id).await;
    let outcome = stage.hand_over(BRANCH).await;
    assert!(matches!(outcome, ActionOutcome::Done(_)), "{outcome:?}");

    let why = failed(stage.ask(AgentRequest::LookAtPush(id)).await);

    assert!(why.contains("PAY-155"), "{why}");
    assert_eq!(stage.pushed(), [""; 0]);
    let work = stage.snapshot().works.clone().expect("loaded")[0].clone();
    let request = WorkRequest::Tell {
        work: work.id,
        seen: work.since,
        what: crate::domain::work::UserWish::Drop,
    };
    stage.engine.work(request).await;
    stage.stop().await;
}
