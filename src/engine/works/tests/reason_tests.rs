//! Why an agent has rejected a comment, as the user can post it on GitHub.

use super::draft_tests::TITLE;
use super::fix_tests::remarked;
use super::review_tests::*;
use super::*;
use crate::clean::without_colors;
use crate::secrets::Secret;

const LOGIN: &str = "Hunter22";

/// A work whose agent has rejected a comment, and its pull request.
async fn rejected(is_public: bool) -> (Stage, WorkId, PrId) {
    let mut plan = remarked("Rounds down.");
    if is_public {
        (plan.is_public, plan.message) = (true, Some("Change by an agent".into()));
    }
    let (stage, id) = office_in(plan, [finds_nothing(), rejects(WHY), says("gone")]).await;
    stage.until_phase(id, Phase::Clean).await;
    let hidden = &stage.team.as_ref().expect("a team").hidden;
    hidden.add(vec![Secret::new(LOGIN)]);
    let pr = stage.work(id).pr.expect("a pull request");
    (stage, id, pr)
}

async fn reasons(stage: &Stage, pr: &PrId, reasons: &[&str]) -> Vec<Option<String>> {
    let reasons: Vec<String> = reasons.iter().map(ToString::to_string).collect();
    stage.works.for_others(pr, &reasons).await
}

fn all_of(texts: &[&str]) -> Vec<Option<String>> {
    texts.iter().map(|text| Some(text.to_string())).collect()
}

#[tokio::test(start_paused = true)]
async fn a_reason_tells_the_story_only_where_not_everybody_reads_it() {
    let about_story = format!("The story is \"{TITLE}\", so this stays.");
    let texts = [WHY, about_story.as_str()];

    let (stage, _, pr) = rejected(false).await;
    assert_eq!(reasons(&stage, &pr, &texts).await, all_of(&texts));

    let (stage, _, pr) = rejected(true).await;
    let shown = reasons(&stage, &pr, &texts).await;
    let without = "The story is \"the story\", so this stays.";
    assert_eq!(shown, all_of(&[WHY, without]));

    // In pieces, it can't be taken out, so nobody gets any of it.
    let pieces = ["- Pay\n- by\n- card"];
    assert_eq!(reasons(&stage, &pr, &pieces).await, [None]);
}

#[tokio::test(start_paused = true)]
async fn a_reason_never_names_a_login_or_a_folder_of_this_computer() {
    let (stage, _, pr) = rejected(false).await;
    let texts = [
        "The key Hunter22 is only for tests.",
        "It is **Hunter**22.",
        "I looked into /home/alex/billing/a.rs.",
    ];
    let shown = reasons(&stage, &pr, &texts).await;
    let shown = shown.iter().flatten();
    let shown = shown.cloned().collect::<Vec<_>>().join("\n");
    assert!(shown.contains("only for tests"), "{shown}");
    assert!(!shown.replace('*', "").contains(LOGIN), "{shown}");
    assert!(!shown.contains("alex"), "{shown}");
}

/// What the agent said is harmless, but our own way to write it would make the login whole.
#[tokio::test(start_paused = true)]
async fn a_reason_never_brings_the_login_of_an_agent_to_github() {
    const VALUE: &str = "xmade-up-value-0123456789";
    let (stage, _, pr) = rejected(false).await;
    stage.world.truth().plan.agents_login = Some(VALUE);
    let ways = [
        VALUE.to_string(),
        VALUE.replace('-', r"\-"),
        VALUE.replace("made", "**made**"),
        VALUE.replace("made", "&#109;ade"),
        VALUE.replace("made", "ma\u{200b}de"),
        // What is left of a code for a color.
        VALUE.replace("made", "ma\u{1b}[31mde\u{1b}[0m"),
        VALUE.replace("made", "ma[1;32mde"),
        VALUE.replace("-up", "-/home/alex/works/feat/pay-1/up"),
    ];
    for way in ways {
        let text = format!("The key {way} is only for tests.");
        let shown = reasons(&stage, &pr, &[&text, WHY]).await;
        let first = shown[0].clone().unwrap_or_default();
        let letters: String = without_colors(&first)
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        assert!(
            !letters.contains("xmadeupvalue0123456789"),
            "{way}: {first}"
        );
        assert_eq!(shown[1].as_deref(), Some(WHY));
    }
}

/// Then nobody can say whether one of them is in it.
#[tokio::test(start_paused = true)]
async fn no_reason_is_shown_while_nobody_knows_the_logins_of_agents() {
    let (stage, _, pr) = rejected(false).await;
    stage.world.truth().plan.hides_logins = true;
    assert_eq!(reasons(&stage, &pr, &[WHY]).await, [None]);
}

/// Nobody knows whether everybody can read it.
#[tokio::test(start_paused = true)]
async fn a_repo_that_nobody_could_look_at_counts_as_public() {
    let (stage, _, pr) = rejected(false).await;
    stage.world.truth().plan.hides_repo = true;
    let shown = reasons(&stage, &pr, &[WHY, TITLE]).await;
    assert_eq!(shown, all_of(&[WHY, "the story"]));
}

/// Somebody waits for the comments.
#[tokio::test(start_paused = true)]
async fn a_silent_github_holds_nobody_up_for_long() {
    let (stage, _, pr) = rejected(false).await;
    stage.world.truth().plan.is_silent_about_repo = true;
    let began = Instant::now();
    assert_eq!(reasons(&stage, &pr, &[WHY]).await, [None]);
    let took = began.elapsed();
    assert!(took < Duration::from_secs(10), "{took:?}");
}

/// With a long story it takes a while, and the same thread answers all windows.
#[test]
fn the_engine_goes_on_while_the_reasons_are_written() {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_all().start_paused(true);
    let runtime = runtime.max_blocking_threads(1).build().expect("a runtime");
    runtime.block_on(async {
        let (stage, _, pr) = rejected(true).await;
        let turn = &stage.team.as_ref().expect("a team").reasons;
        let first = turn.take().await;
        let mut shown = Box::pin(reasons(&stage, &pr, &[WHY]));
        until_it_waits(turn, &mut shown).await;
        // The only thread for slow things is busy.
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let busy = tokio::task::spawn_blocking(move || wait.recv());
        drop(first);
        for _ in 0..1_000 {
            tokio::select! {
                biased;
                early = &mut shown => panic!("it held up the engine: {early:?}"),
                () = tokio::task::yield_now() => {}
            }
        }
        go_on.send(()).expect("it waits");
        busy.await.expect("it ends").expect("a word");
        assert_eq!(shown.await, all_of(&[WHY]));
    });
}

/// One that takes too long can't be stopped at once, and the window asks again and again.
#[tokio::test(start_paused = true)]
async fn reasons_are_never_written_twice_at_once() {
    let (stage, _, pr) = rejected(true).await;
    let turn = &stage.team.as_ref().expect("a team").reasons;
    let first = turn.take().await;
    assert_eq!(reasons(&stage, &pr, &[WHY]).await, [None]);
    drop(first);
    assert_eq!(reasons(&stage, &pr, &[WHY]).await, all_of(&[WHY]));
}

#[tokio::test(start_paused = true)]
async fn without_the_work_nobody_knows_what_is_private() {
    let (mut stage, _, pr) = rejected(false).await;
    let other = PrId {
        number: pr.number + 1,
        ..pr.clone()
    };
    assert_eq!(reasons(&stage, &other, &[WHY]).await, [None]);

    // Two could know different stories.
    let id = Uuid::from_u128(7);
    stage.damage(&format!(
        "INSERT INTO works SELECT '{id}', story, repo, branch, \
         json_set(work, '$.id', '{id}'), beside FROM works"
    ));
    stage.restart().await;
    assert_eq!(stage.works.states().len(), 2);
    assert_eq!(reasons(&stage, &pr, &[WHY]).await, [None]);
}

/// The agent of a work from an older version, for example.
#[tokio::test(start_paused = true)]
async fn an_unknown_story_is_not_called_harmless() {
    let (mut stage, _, pr) = rejected(true).await;
    stage.damage("UPDATE works SET beside = json_remove(beside, '$.told')");
    stage.restart().await;
    assert_eq!(reasons(&stage, &pr, &[WHY]).await, [None]);
}

/// Looks until the reasons wait for their turn. They read on other threads first, and the paused
/// clock doesn't wait for those.
async fn until_it_waits(
    turn: &ReasonTurn,
    shown: &mut (impl Future<Output = Vec<Option<String>>> + Unpin),
) {
    let before = turn.users();
    for _ in 0..2_000 {
        tokio::select! {
            biased;
            early = &mut *shown => panic!("it has not waited: {early:?}"),
            () = sleep(Duration::from_millis(1)) => {}
        }
        if turn.users() > before {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("it never waits");
}

/// Its thread goes on with the reason that it is at, also if nobody waits any more.
#[test]
fn a_look_that_was_given_up_keeps_its_turn_until_it_has_ended() {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_all().start_paused(true);
    let runtime = runtime.max_blocking_threads(1).build().expect("a runtime");
    runtime.block_on(async {
        let (stage, _, pr) = rejected(true).await;
        let turn = &stage.team.as_ref().expect("a team").reasons;
        let first = turn.take().await;
        let mut shown = Box::pin(reasons(&stage, &pr, &[WHY]));
        until_it_waits(turn, &mut shown).await;
        // The only thread for slow things is busy.
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let busy = tokio::task::spawn_blocking(move || wait.recv());
        drop(first);
        for _ in 0..100 {
            tokio::select! {
                biased;
                early = &mut shown => panic!("it held up the engine: {early:?}"),
                () = tokio::task::yield_now() => {}
            }
        }
        drop(shown);
        let mut next = Box::pin(turn.take());
        for _ in 0..100 {
            tokio::select! {
                biased;
                _ = &mut next => panic!("two at once"),
                () = tokio::task::yield_now() => {}
            }
        }
        go_on.send(()).expect("it waits");
        busy.await.expect("it ends").expect("a word");
        drop(next.await);
    });
}
