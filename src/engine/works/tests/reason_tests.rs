//! Why an agent has rejected a comment, as the user can post it on GitHub.

use super::draft_tests::TITLE;
use super::fix_tests::remarked;
use super::review_tests::*;
use super::*;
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
