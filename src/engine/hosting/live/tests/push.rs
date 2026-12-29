//! A push from a session whose agent has ended.

use uuid::Uuid;

use super::stage::*;
use crate::domain::samples::weak_changes;
use crate::domain::weakened::{WeakChange, Weakened};
use crate::domain::work::WorkRequest;
use crate::domain::{Actor, AgentAnswer, AgentRequest, PushOrder, Session, Sha, ToPush};
use crate::engine::hosting::folders::NotPushed;
use crate::protocol::ActionOutcome;

const BRANCH: &str = "feat/PAY-155";
const REASON: &str = "The test asked for the wrong total.";
/// How the note begins while nobody knows what became of a push.
const UNCLEAR: &str = "Nobody knows yet whether GitHub got 2 commits for feat/PAY-155";

const WEAK_IN_LOG: &str = "Pushed 2 commits. The branch weakens 2 checks.";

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
        is_again: false,
    }
}

fn weak_push() -> ToPush {
    ToPush {
        weakened: weak_changes(),
        ..clean_push()
    }
}

/// As after a lost answer.
fn again() -> ToPush {
    ToPush {
        is_again: true,
        ..weak_push()
    }
}

fn yes(session: Uuid, seen: &ToPush, reason: Option<&str>) -> PushOrder {
    PushOrder {
        session,
        commit: seen.commit.clone(),
        weakened: seen.weak_ids(),
        is_again: seen.is_again,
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

    /// What the log says about pushes, the newest first.
    fn log_of_pushes(&self) -> Vec<String> {
        let now = self.snapshot();
        let all = now.log.iter().filter(|entry| entry.what == "push claude");
        all.map(|entry| entry.result.clone()).collect()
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
    let part = "The branch weakens checks in tests/pay.rs, .github/workflows/ci.yml, 1 more. Your reason: ";
    assert!(last.contains(part), "{last}");
    assert!(last.ends_with(&format!("{REASON} It is fixed.")), "{last}");
    let now = stage.snapshot();
    assert!(now.log.iter().all(|entry| !entry.result.contains(REASON)));
    let mut log = now.log.iter();
    let entry = log.find(|entry| entry.what == "push claude");
    let result = &entry.expect("the log says it").result;
    assert_eq!(result, WEAK_IN_LOG);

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
    let part =
        "The branch weakens checks in tests/1.rs, tests/2.rs, tests/3.rs, 2 more. Your reason: ";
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
        (weak_push(), again()),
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
    let refused = failure("The remote didn't take the branch");
    stage.fake.now().pushes = Some(Err(NotPushed::Refused(refused)));

    let why = failed(stage.push(yes(id, &clean_push(), None)).await);

    assert_eq!(why, "The remote didn't take the branch.");
    let last = stage.notes(id).pop().expect("a note");
    assert_eq!(last, "The push failed: The remote didn't take the branch.");
    let now = stage.snapshot();
    assert!(now.log.iter().all(|entry| entry.what != "push claude"));

    stage.fake.now().pushes = Some(Ok(()));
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
    stage.fake.now().is_slow = true;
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
        stage.fake.now().is_slow = false;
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

/// GitHub can have the weakened checks then, and nobody could look up why that is fine.
#[tokio::test]
async fn the_reason_stays_if_the_answer_of_github_is_lost() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let cut = failure("Git was cut off");
    stage.fake.now().pushes = Some(Err(NotPushed::Unclear(cut)));

    let why = failed(stage.push(yes(id, &weak_push(), Some(REASON))).await);

    let expected =
        "Git was cut off. GitHub may have the commits all the same. Push again to find out.";
    assert_eq!(why, expected);
    let last = stage.notes(id).pop().expect("a note");
    assert!(last.starts_with(UNCLEAR), "{last}");
    assert!(last.ends_with(&format!("Your reason: {REASON}")), "{last}");
    let notes = stage.notes(id);
    assert!(
        !notes.iter().any(|note| note.starts_with("Push:")),
        "{notes:?}"
    );
    let unclear = "Nobody knows yet whether GitHub got 2 commits.";
    assert_eq!(stage.log_of_pushes(), [unclear]);

    // Still nobody knows.
    stage.look_at_push(id).await;
    assert_eq!(stage.notes(id).pop(), Some(last));

    let nothing = failure("GitHub has all commits already");
    stage.fake.now().to_push = Err(nothing);
    stage.fake.now().has_got = Ok(true);
    failed(stage.look_at_push(id).await);

    let notes = stage.notes(id);
    let last = notes.last().expect("a note");
    assert!(
        last.starts_with("Pushed 2 commits to feat/PAY-155 on "),
        "{last}"
    );
    assert!(last.ends_with(&format!("Your reason: {REASON}")), "{last}");
    assert!(
        !notes.iter().any(|note| note.starts_with(UNCLEAR)),
        "{notes:?}"
    );
    assert_eq!(stage.log_of_pushes(), [WEAK_IN_LOG, unclear]);
    failed(stage.look_at_push(id).await);
    assert_eq!(stage.log_of_pushes().len(), 2, "only once");
}

/// A push can take ten minutes, and the disk can be slow.
#[tokio::test]
async fn the_reason_is_on_disk_before_the_push_begins() {
    let mut stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    stage.engine.saved().await;
    let disk = stage.engine.lock().store.clone();
    disk.be_slow(std::time::Duration::from_millis(200));
    stage.fake.now().pushes = None;
    let push = stage.push(yes(id, &weak_push(), Some(REASON)));
    let begun = async {
        while stage.pushed().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };

    tokio::select! {
        answer = push => panic!("{answer:?}"),
        () = begun => {}
    }

    let saved = open_store(&stage.dir).load_sessions().expect("load").items;
    let saved = saved.iter().find(|saved| saved.id == id).expect("saved");
    let last = saved.notes.last().expect("a note");
    assert!(last.starts_with(UNCLEAR) && last.contains(REASON), "{last}");

    disk.be_slow(std::time::Duration::ZERO);
    stage.stop().await;
    stage.next_engine().await;
    stage.fake.now().pushes = Some(Ok(()));
    stage.fake.now().has_got = Ok(true);
    stage.look_at_push(id).await;
    let last = stage.notes(id).pop().expect("a note");
    assert!(
        last.starts_with("Pushed 2 commits to feat/PAY-155 on "),
        "{last}"
    );
    assert_eq!(stage.log_of_pushes(), [WEAK_IN_LOG]);
}

/// A push that sent nothing says nothing about the one before. That one can still have arrived.
#[tokio::test]
async fn the_reason_of_the_last_push_that_may_have_arrived_is_left() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let cut = NotPushed::Unclear(failure("Git was cut off"));
    let refused = NotPushed::Refused(failure("GitHub doesn't take it"));
    for (end, reason, left) in [
        (refused.clone(), "The first one", None),
        (cut.clone(), "The second one", Some("The second one")),
        (cut, "The third one", Some("The third one")),
        (refused, "The fourth one", Some("The third one")),
    ] {
        stage.fake.now().pushes = Some(Err(end));
        failed(stage.push(yes(id, &weak_push(), Some(reason))).await);

        let notes = stage.notes(id);
        let of_pushes = notes.iter().filter(|note| note.contains("Your reason: "));
        let of_pushes: Vec<_> = of_pushes.collect();
        assert_eq!(of_pushes.len(), left.iter().len(), "{notes:?}");
        let is_left = |note: &&String| left.is_some_and(|left| note.contains(left));
        assert!(of_pushes.iter().copied().all(|x| is_left(&x)), "{notes:?}");
    }
    let last = stage.notes(id).pop();
    let expected = "The push failed: GitHub doesn't take it.";
    assert_eq!(last.as_deref(), Some(expected));
}

/// Only so can it send the commits again that never arrived.
#[tokio::test]
async fn the_next_try_knows_which_pushes_have_no_answer() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let cut = NotPushed::Unclear(failure("Git was cut off"));
    stage.fake.now().pushes = Some(Err(cut));
    failed(stage.push(yes(id, &weak_push(), Some(REASON))).await);
    let new = ToPush {
        commit: Sha("2".repeat(40)),
        ..again()
    };
    stage.fake.now().to_push = Ok(new.clone());
    stage.fake.now().pushes = Some(Ok(()));

    let look = stage.look_at_push(id).await;
    stage.push(yes(id, &new, Some(REASON))).await;

    assert_eq!(look, AgentAnswer::ToPush(Box::new(new.clone())));
    let after = format!(" after {}", commit().0);
    let looks = stage.fake.did().into_iter();
    let looks: Vec<String> = looks.filter(|x| x.starts_with("look at push")).collect();
    let is_told = |what: &String| what.ends_with(&after);
    assert!(!is_told(&looks[0]), "{looks:?}");
    assert!(looks[1..].iter().all(is_told), "{looks:?}");
    let pushed = stage.pushed();
    let sent = format!("push {REPO} {BRANCH} {}{after}", new.commit.0);
    assert_eq!(pushed.last(), Some(&sent));
    stage.fake.now().to_push = Ok(clean_push());
    stage.look_at_push(id).await;
    let mut last = stage.fake.did().into_iter();
    let last = last.rfind(|what| what.starts_with("look at push"));
    assert!(!last.expect("a look").contains("after"), "that is settled");
}

/// The page is still open then, and it says to push again.
#[tokio::test]
async fn whoever_pushes_again_hears_that_the_push_before_has_arrived() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let cut = NotPushed::Unclear(failure("Git was cut off"));
    stage.fake.now().pushes = Some(Err(cut));
    let order = yes(id, &weak_push(), Some(REASON));
    failed(stage.push(order.clone()).await);
    stage.fake.now().to_push = Err(failure("GitHub has all commits already"));
    stage.fake.now().has_got = Ok(true);

    let other = PushOrder {
        commit: Sha("2".repeat(40)),
        ..order.clone()
    };
    let answer = stage.push(order.clone()).await;

    let pushed = AgentAnswer::Pushed {
        branch: BRANCH.into(),
        commits: 2,
    };
    assert_eq!(answer, pushed);
    assert_eq!(stage.pushed().len(), 1, "only the first time");
    let last = stage.notes(id).pop().expect("a note");
    assert!(last.starts_with("Pushed 2 commits"), "{last}");

    // Of another commit it says nothing.
    let nothing = "Nothing was pushed. GitHub has all commits already.";
    assert_eq!(failed(stage.push(order).await), nothing);
    stage.fake.now().to_push = Ok(weak_push());
    stage.fake.now().has_got = Ok(false);
    failed(stage.push(yes(id, &weak_push(), Some(REASON))).await);
    stage.fake.now().to_push = Err(failure("GitHub has all commits already"));
    stage.fake.now().has_got = Ok(true);
    assert_eq!(failed(stage.push(other).await), nothing);
}

/// The next push would take its place, and the reason for it would be gone.
#[tokio::test]
async fn nothing_is_pushed_while_nobody_can_tell_whether_the_last_push_has_arrived() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let cut = NotPushed::Unclear(failure("Git was cut off"));
    stage.fake.now().pushes = Some(Err(cut));
    failed(stage.push(yes(id, &weak_push(), Some(REASON))).await);
    stage.fake.now().pushes = Some(Ok(()));
    stage.fake.now().has_got = Err(failure("Git hung"));

    let look = failed(stage.look_at_push(id).await);
    let push = failed(stage.push(yes(id, &weak_push(), Some("Another"))).await);

    let why = "cruisectl can't find out whether GitHub got the commits of the last push: Git hung.";
    assert_eq!(look, why);
    assert_eq!(push, format!("Nothing was pushed. {why}"));
    assert_eq!(stage.pushed().len(), 1);
    let last = stage.notes(id).pop().expect("a note");
    assert!(last.starts_with(UNCLEAR), "{last}");
    assert!(last.ends_with(&format!("Your reason: {REASON}")), "{last}");
}

/// GitHub is only asked about the branch of this folder.
#[tokio::test]
async fn a_look_settles_nothing_of_other_folders() {
    let mut stage = Stage::new().await;
    let here = stage.done(weak_push()).await;
    let cut = NotPushed::Unclear(failure("Git was cut off"));
    stage.fake.now().pushes = Some(Err(cut));
    failed(stage.push(yes(here, &weak_push(), Some(REASON))).await);
    stage.stop().await;
    let mut saved = open_store(&stage.dir).load_sessions().expect("load").items;
    let elsewhere = Uuid::from_u128(7);
    saved.push(crate::store::SavedSession {
        id: elsewhere,
        folder: "/works/other".into(),
        ..saved[0].clone()
    });
    stage.save(&saved);
    stage.next_engine().await;
    stage.fake.now().has_got = Ok(true);

    stage.look_at_push(here).await;

    let last = stage.notes(here).pop().expect("a note");
    assert!(last.starts_with("Pushed 2 commits"), "{last}");
    let last = stage.notes(elsewhere).pop().expect("a note");
    assert!(last.starts_with(UNCLEAR), "{last}");
}

/// One of them was resumed as the other, in the same folder.
#[tokio::test]
async fn a_look_also_settles_the_push_of_an_older_session_there() {
    let stage = Stage::new().await;
    let old = stage.done(weak_push()).await;
    let cut = failure("Git was cut off");
    stage.fake.now().pushes = Some(Err(NotPushed::Unclear(cut)));
    failed(stage.push(yes(old, &weak_push(), Some(REASON))).await);
    let new = stage.done(clean_push()).await;
    stage.fake.now().has_got = Ok(true);

    let answer = stage.look_at_push(new).await;

    assert!(matches!(answer, AgentAnswer::ToPush(_)), "{answer:?}");
    let last = stage.notes(old).pop().expect("a note");
    assert!(
        last.starts_with("Pushed 2 commits to feat/PAY-155 on "),
        "{last}"
    );
}

/// What the user wrote for the new one is at neither of them.
#[tokio::test]
async fn the_push_of_an_older_session_does_not_count_as_the_one_of_a_newer() {
    let stage = Stage::new().await;
    let old = stage.done(weak_push()).await;
    let cut = failure("Git was cut off");
    stage.fake.now().pushes = Some(Err(NotPushed::Unclear(cut)));
    failed(stage.push(yes(old, &weak_push(), Some(REASON))).await);
    let new = stage.done(weak_push()).await;
    stage.fake.now().to_push = Err(failure("GitHub has all commits already"));
    stage.fake.now().has_got = Ok(true);

    let why = failed(stage.push(yes(new, &weak_push(), Some("Another"))).await);

    let nothing = "Nothing was pushed. GitHub has all commits already.";
    assert_eq!(why, nothing);
}

/// They are on the branch now, or the look had failed.
#[tokio::test]
async fn an_old_note_that_commits_are_missing_goes_with_the_look() {
    let stage = Stage::new().await;
    stage.fake.now().takes_over = Err(failure("One of its programs still runs"));
    let id = stage.done(clean_push()).await;
    let says_it = || {
        let notes = stage.notes(id);
        notes
            .iter()
            .any(|note| note.starts_with("Its commits could not be taken over"))
    };
    assert!(says_it());
    stage.fake.now().to_push = Err(failure("The changes can't be read"));
    failed(stage.look_at_push(id).await);
    assert!(says_it(), "nobody knows");

    stage.fake.now().to_push = Ok(clean_push());
    stage.look_at_push(id).await;

    assert!(!says_it(), "{:?}", stage.notes(id));
}

/// The user would find neither the push nor their reason after the next start.
#[tokio::test]
async fn nothing_is_pushed_if_the_reason_can_not_be_saved() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    let cut = NotPushed::Unclear(failure("Git was cut off"));
    stage.fake.now().pushes = Some(Err(cut));
    failed(stage.push(yes(id, &weak_push(), Some("The first"))).await);
    stage.engine.saved().await;
    let full = "CREATE TRIGGER full BEFORE INSERT ON session
        BEGIN SELECT RAISE(FAIL, 'full'); END";
    let database = stage.dir.path().join("data.db");
    let conn = rusqlite::Connection::open(database).expect("open");
    conn.execute_batch(full).expect("block");

    let why = failed(stage.push(yes(id, &weak_push(), Some(REASON))).await);

    assert!(
        why.starts_with("Nothing was pushed. cruisectl can't save"),
        "{why}"
    );
    assert_eq!(stage.pushed().len(), 1, "only the first");
    let notes = stage.notes(id);
    let is_first = |note: &String| note.ends_with("Your reason: The first");
    assert!(notes.iter().any(is_first), "{notes:?}");
    assert!(!notes.iter().any(|note| note.contains(REASON)), "{notes:?}");
}

/// Nothing is saved any more by then.
#[tokio::test]
async fn an_engine_that_ends_pushes_nothing() {
    let stage = Stage::new().await;
    let id = stage.done(weak_push()).await;
    stage.look_at_push(id).await;
    stage.engine.saved().await;
    stage.engine.lock().stop.is_on = true;

    let order = Box::new(yes(id, &weak_push(), Some(REASON)));
    let why = failed(stage.ask(AgentRequest::Push(order)).await);

    assert!(why.starts_with("Nothing was pushed."), "{why}");
    assert_eq!(stage.pushed(), [""; 0]);
}
