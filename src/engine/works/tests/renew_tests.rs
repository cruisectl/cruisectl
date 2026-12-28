//! What an agent has written below the headings of the template is written anew after a repair,
//! as long as nobody else has changed anything there.

use serde_json::{Value, json};

use super::review_tests::*;
use super::reword_tests::*;
use super::*;

const OLD: &str = "Three tests, all pass.";
const NEW: &str = "Five tests, all pass.";
const TEMPLATE: &str = "## What\n\n## Test plan\n\n- [ ] Tried\n";

fn with_template() -> Plan {
    Plan {
        template: Some(TEMPLATE.into()),
        ..plan()
    }
}

/// The agent changes something and says this about the whole change.
fn writes(adds: &'static str, count: u8, sections: &Value) -> Turn {
    let fixed = |number| json!({ "number": number, "how": "fixed", "reason": null });
    let answers: Vec<Value> = (1..=count).map(fixed).collect();
    let summary = format!("It adds {adds}.");
    Turn {
        adds,
        ..Turn::answers(json!({
            "cannot": null,
            "answers": answers,
            "pull_request": { "title": "Take cards", "summary": summary, "sections": sections },
        }))
    }
}

fn section(heading: &str, text: &str) -> Value {
    json!({ "heading": heading, "text": text })
}

/// A story whose first review finds something. `repair` is what the agent says after that.
async fn repaired(plan: Plan, repair: &Value) -> (Stage, WorkId) {
    let first = json!([
        section("What", "It takes cards."),
        section("Test plan", OLD)
    ]);
    let turns = [
        Turn::plans(),
        writes("+form", 0, &first),
        finds_one(),
        writes("+yen", 1, repair),
        says("gone"),
    ];
    let stage = Stage::with_team(plan, settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, id)
}

fn seen_by_reviewer(stage: &Stage, job: usize) -> String {
    let text = &jobs(stage)[job].data["pull_request"]["description"];
    text.as_str().expect("a description").into()
}

#[tokio::test(start_paused = true)]
async fn a_repair_renews_the_words_below_the_headings() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_step(id, Step::Fix).await;
    let before = body(&stage);
    assert!(before.contains(OLD) && !before.contains(NEW), "{before}");
    stage.until_phase(id, Phase::Clean).await;

    let after = body(&stage);
    assert!(!after.contains(OLD), "{after}");
    let start = format!("## What\n\nIt takes cards.\n\n## Test plan\n\n{NEW}\n\n- [ ] Tried\n");
    assert!(after.starts_with(&start), "{after}");
    assert!(after.contains("It adds +yen."), "{after}");
}

/// Otherwise it would find fault with words that are about to go.
#[tokio::test(start_paused = true)]
async fn the_reviewer_reads_the_renewed_words() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_phase(id, Phase::Clean).await;
    let texts = [2, 4].map(|job| seen_by_reviewer(&stage, job));
    assert!(texts[0].contains(OLD) && !texts[0].contains(NEW));
    assert!(!texts[1].contains(OLD) && texts[1].contains(NEW));
    assert!(texts[1].contains("It adds +yen."), "{}", texts[1]);
}

#[tokio::test(start_paused = true)]
async fn words_that_a_person_has_changed_stay() {
    for (from, to) in [(OLD, "I tried it."), ("- [ ]", "- [x]")] {
        let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
        stage.until_step(id, Step::Fix).await;
        {
            let mut truth = stage.world.truth();
            let pr = &mut truth.prs[0];
            pr.body = pr.body.replace(from, to);
            pr.is_edited = true;
        }
        let around = |body: &str| body.split("---").next().map(String::from);
        let mine = around(&body(&stage));
        stage.until_phase(id, Phase::Clean).await;

        let after = body(&stage);
        assert!(after.contains(to) && !after.contains(NEW), "{after}");
        assert_eq!(around(&after), mine);
        // Our own part goes on.
        assert!(after.contains("It adds +yen."), "{after}");
        assert!(!seen_by_reviewer(&stage, 4).contains(NEW));
    }
}

/// Then it is the same text again, and nobody has to be asked.
#[tokio::test(start_paused = true)]
async fn an_agent_without_new_words_changes_none() {
    for repair in [json!([]), json!([section("Elsewhere", NEW)])] {
        let (stage, id) = repaired(with_template(), &repair).await;
        stage.until_phase(id, Phase::Clean).await;
        let after = body(&stage);
        assert!(after.contains(OLD) && !after.contains(NEW), "{after}");
        assert!(after.contains("It takes cards."), "{after}");
    }
}

/// In the way of the first text: what is on GitHub can't be taken back.
#[tokio::test(start_paused = true)]
async fn renewed_words_tell_nothing_private() {
    const VALUE: &str = "xmade-up-value-0123456789";
    for words in [
        VALUE.to_string(),
        VALUE.replace("made", "**made**"),
        VALUE.replace("made", "&#109;ade"),
        VALUE.replace("made", "ma\u{200b}de"),
        "Pay by card works.".into(),
        "Pay **by** ca<b></b>rd works.".into(),
        // Together with the heading below it.
        "Pay by".into(),
    ] {
        let plan = Plan {
            is_public: true,
            agents_login: Some(VALUE),
            message: Some("Take cards".into()),
            template: Some("## What\n\n## Test plan\n\n## Card\n".into()),
            ..plan()
        };
        let (stage, id) = repaired(plan, &json!([section("Test plan", &words)])).await;
        stage.until_phase(id, Phase::Clean).await;
        let after = body(&stage);
        let letters = after.chars().filter(|c| c.is_alphanumeric());
        let letters: String = letters.flat_map(char::to_lowercase).collect();
        for private in ["xmadeupvalue0123456789", "paybycard"] {
            assert!(!letters.contains(private), "{words}: {after}");
        }
        assert!(after.contains("It takes cards."), "{after}");
    }
}

/// Without the template, nobody knows where the words belong.
#[tokio::test(start_paused = true)]
async fn words_stay_if_the_template_is_gone() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_step(id, Step::Fix).await;
    stage.world.truth().plan.template = None;
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(after.contains(OLD) && !after.contains(NEW), "{after}");
    assert!(after.contains("It adds +yen."), "{after}");
}

/// Nobody has kept what we wrote there, so it could be from a person.
#[tokio::test(start_paused = true)]
async fn works_from_before_keep_their_words() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_step(id, Step::Fix).await;
    {
        let mut store = stage.store.lock().expect("the store");
        let notes = store.notes(NoteKind::Proof, id).expect("notes").items;
        let mut note = notes.into_iter().find(|note| note.id == "pr-text");
        let mut note = note.take().expect("what was written");
        let kept = note.json.as_object_mut().expect("an object");
        assert!(kept.remove("around").is_some());
        store
            .save_notes(NoteKind::Proof, id, &[note])
            .expect("save");
    }
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(after.contains(OLD) && !after.contains(NEW), "{after}");
    assert!(after.contains("It adds +yen."), "{after}");
}

/// The answer to the first text got lost. The next one still knows what is there.
#[tokio::test(start_paused = true)]
async fn words_are_renewed_after_a_lost_answer() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_step(id, Step::Open).await;
    stage.world.truth().plan.loses_answer = true;
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(after.contains(NEW) && !after.contains(OLD), "{after}");
    assert_eq!(after.matches("cruisectl:start").count(), 1);
}

/// Nothing but these words can be wrong too.
#[tokio::test(start_paused = true)]
async fn only_the_words_below_a_heading_can_be_written_anew() {
    let sections = |plan: &str| {
        json!([
            section("What", "It takes cards."),
            section("Test plan", plan)
        ])
    };
    let again = |plan: &str| Turn {
        adds: "",
        ..writes("+form", 1, &sections(plan))
    };
    for (words, reviews) in [(NEW, 2), (OLD, 1)] {
        let finding = json!([super::fix_tests::about_words("Not three")]);
        let turns = [
            Turn::plans(),
            writes("+form", 0, &sections(OLD)),
            review("met", &finding, &json!([])),
            again(words),
            says("gone"),
        ];
        let stage = Stage::with_team(with_template(), settings(), Some(Team::new(turns)));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");
        rests(&stage, id).await;
        assert_eq!(count(&stage, id, Step::Review), reviews, "{words}");
        assert!(body(&stage).contains(words), "{}", body(&stage));
    }
}

/// Nothing of ours is about to arrive then.
#[tokio::test(start_paused = true)]
async fn the_reviewer_reads_our_part_as_a_person_has_changed_it() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_step(id, Step::Fix).await;
    edit_ours(&stage);
    rests(&stage, id).await;
    let text = seen_by_reviewer(&stage, 4);
    assert!(text.contains("Mine. The tests passed"), "{text}");
    assert!(text.contains(OLD) && !text.contains(NEW), "{text}");
}
