//! What an agent has written below the headings of the template is written anew after a repair,
//! as long as nobody else has changed anything there.

use serde_json::{Value, json};

use super::draft_tests::IS_AROUND;
use super::review_tests::*;
use super::reword_tests::*;
use super::*;

const OLD: &str = "Three tests, all pass.";
const NEW: &str = "Five tests, all pass.";
/// What our part says if somebody has changed the words around it.
const IS_OLD: &str = "can be about an older commit";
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

/// Somebody changes the description.
fn edit(stage: &Stage, from: &str, to: &str) {
    let mut truth = stage.world.truth();
    let id = truth.prs[0].id.clone();
    truth.edit(&id, from, to);
}

/// What our agent wrote first for the template.
fn first_words(plan: &str) -> Value {
    json!([
        section("What", "It takes cards."),
        section("Test plan", plan)
    ])
}

/// A story whose first review finds only wrong words, and what the agent writes then.
async fn reworded(plan: Plan, again: &Value, last: Turn) -> (Stage, WorkId) {
    let turns = [
        Turn::plans(),
        writes("+form", 0, &first_words(OLD)),
        review(
            "met",
            &json!([super::fix_tests::about_words("Not three")]),
            &json!([]),
        ),
        Turn {
            adds: "",
            ..writes("+form", 1, again)
        },
        last,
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

fn with_summary() -> Plan {
    Plan {
        template: Some("## Summary\n\n## Test plan\n".into()),
        ..plan()
    }
}

#[tokio::test(start_paused = true)]
async fn a_repair_renews_the_summary_too() {
    let (stage, id) = repaired(with_summary(), &json!([])).await;
    stage.until_step(id, Step::Fix).await;
    let before = body(&stage);
    let start = format!("## Summary\n\nIt adds +form.\n\n## Test plan\n\n{OLD}\n");
    assert!(before.starts_with(&start), "{before}");
    stage.until_phase(id, Phase::Clean).await;

    let after = body(&stage);
    let start = format!("## Summary\n\nIt adds +yen.\n\n## Test plan\n\n{OLD}\n");
    assert!(after.starts_with(&start), "{after}");
    // Whoever reviews it next reads the same.
    for text in [after, seen_by_reviewer(&stage, 4)] {
        assert_eq!(text.matches("It adds").count(), 1, "{text}");
        assert!(text.contains(IS_AROUND), "{text}");
    }
}

/// Works from before have such words, and some agents write them all the same.
#[tokio::test(start_paused = true)]
async fn a_new_summary_comes_before_older_words_for_its_heading() {
    let first = json!([
        section("Summary", "It takes only cards."),
        section("Test plan", OLD)
    ]);
    let turns = [
        Turn::plans(),
        writes("+form", 0, &first),
        finds_one(),
        writes("+yen", 1, &json!([])),
        says("gone"),
    ];
    let stage = Stage::with_team(with_summary(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    let start = format!("## Summary\n\nIt adds +yen.\n\n## Test plan\n\n{OLD}\n");
    assert!(after.starts_with(&start), "{after}");
    assert!(!after.contains("only cards"), "{after}");
}

/// An agent that says nothing about it has changed nothing about it.
#[tokio::test(start_paused = true)]
async fn an_empty_summary_keeps_the_one_from_before() {
    let mut last = writes("+yen", 1, &json!([section("Test plan", NEW)]));
    let answer = last.answer.as_mut().expect("an answer");
    answer["pull_request"]["summary"] = json!(" ");
    let turns = [
        Turn::plans(),
        writes("+form", 0, &first_words(OLD)),
        finds_one(),
        last,
        says("gone"),
    ];
    let stage = Stage::with_team(with_summary(), settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    let start = format!("## Summary\n\nIt adds +form.\n\n## Test plan\n\n{NEW}\n");
    assert!(after.starts_with(&start), "{after}");
}

/// The other new words may not stand there, since they tell something private together with the
/// heading below them. So the old text stays, and the summary has to go elsewhere.
#[tokio::test(start_paused = true)]
async fn a_summary_beside_refused_words_stands_in_our_part() {
    let plan = Plan {
        is_public: true,
        message: Some("Take cards".into()),
        template: Some("## Summary\n\n## Test plan\n\n## Card\n".into()),
        ..plan()
    };
    let (stage, id) = repaired(plan, &json!([section("Test plan", "Pay by")])).await;
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(
        after.starts_with("## Summary\n\nIt adds +form.\n"),
        "{after}"
    );
    let below = after.find("### What the agent says").expect("our part");
    assert!(after[below..].contains("It adds +yen."), "{after}");
}

/// Then it can't go where the template asks for it, but nobody should miss it.
#[tokio::test(start_paused = true)]
async fn a_summary_that_has_no_place_above_stands_in_our_part() {
    let (stage, id) = repaired(with_summary(), &json!([])).await;
    stage.until_step(id, Step::Fix).await;
    edit(&stage, OLD, "I tried it by hand.");
    stage.until_phase(id, Phase::Clean).await;

    let after = body(&stage);
    let start = "## Summary\n\nIt adds +form.\n\n## Test plan\n\nI tried it by hand.\n";
    assert!(after.starts_with(start), "{after}");
    let below = after.find("### What the agent says").expect("our part");
    assert!(after[below..].contains("It adds +yen."), "{after}");
    assert!(after.contains(IS_OLD), "{after}");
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
        edit(&stage, from, to);
        let around = |body: &str| body.split("---").next().map(String::from);
        let mine = around(&body(&stage));
        stage.until_phase(id, Phase::Clean).await;

        let after = body(&stage);
        assert!(after.contains(to) && !after.contains(NEW), "{after}");
        assert_eq!(around(&after), mine);
        // Our own part goes on.
        assert!(after.contains("It adds +yen."), "{after}");
        let seen = seen_by_reviewer(&stage, 4);
        assert!(!seen.contains(NEW));
        // Whoever reads it learns that the agent has newer words.
        for text in [after, seen] {
            assert_eq!(text.matches(IS_OLD).count(), 1, "{text}");
        }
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
        assert!(!after.contains(IS_OLD), "{after}");
    }
}

/// They are what the agent would write now.
#[tokio::test(start_paused = true)]
async fn a_tick_alone_makes_no_words_old() {
    let (stage, id) = repaired(with_template(), &json!([])).await;
    stage.until_step(id, Step::Fix).await;
    edit(&stage, "- [ ]", "- [x]");
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(
        after.contains(OLD) && after.contains("It adds +yen."),
        "{after}"
    );
    assert!(!after.contains(IS_OLD), "{after}");
}

/// Then there is nothing outside of our part that could be old.
#[tokio::test(start_paused = true)]
async fn nothing_is_old_where_nothing_stands() {
    let (stage, id) = repaired(with_template(), &json!([section("Test plan", NEW)])).await;
    stage.until_step(id, Step::Fix).await;
    {
        let mut truth = stage.world.truth();
        let pr = &mut truth.prs[0];
        let start = pr.body.find("<!-- cruisectl:start").expect("our part");
        pr.body.drain(..start);
        pr.is_edited = true;
    }
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(after.starts_with("<!-- cruisectl:start"), "{after}");
    assert!(
        after.contains("It adds +yen.") && !after.contains(IS_OLD),
        "{after}"
    );
}

/// As the task says it: a claim that isn't true any more must not stay only because the agent
/// has nothing to put in its place.
#[tokio::test(start_paused = true)]
async fn an_empty_text_takes_the_old_words_away() {
    let nothing = |heading| section(heading, " ");
    for (repair, start) in [
        (
            json!([nothing("Test plan")]),
            "## What\n\nIt takes cards.\n\n## Test plan\n\n- [ ] Tried\n",
        ),
        (json!([nothing("Test plan"), nothing("What")]), TEMPLATE),
    ] {
        let (stage, id) = repaired(with_template(), &repair).await;
        stage.until_phase(id, Phase::Clean).await;
        let after = body(&stage);
        assert!(after.starts_with(start), "{after}");
        assert!(!after.contains(OLD) && !after.contains(IS_OLD), "{after}");
    }
}

/// Its conversation can be a new one, and it doesn't see the description.
#[tokio::test(start_paused = true)]
async fn whoever_repairs_knows_the_words_that_would_stay() {
    let (stage, id) = repaired(with_template(), &json!([])).await;
    stage.until_phase(id, Phase::Clean).await;
    let jobs = jobs(&stage);
    assert_eq!(jobs[1].data.get("template_words"), None);
    assert_eq!(jobs[3].data["template_words"], first_words(OLD));
    let words = &jobs[3].instructions;
    for part in [
        "- `template_words`",
        "keeps the words from before",
        "an empty `text`",
        "since the branch began",
        "still true",
    ] {
        assert!(words.contains(part), "{part} is missing:\n{words}");
    }
}

/// The agent has words for only one of them.
#[tokio::test(start_paused = true)]
async fn of_two_headings_with_one_name_none_loses_its_words() {
    let plan = Plan {
        template: Some("## Notes\n\n## Tests\n\n## Notes\n".into()),
        ..plan()
    };
    let first = json!([
        section("Notes", "One."),
        section("Tests", OLD),
        section("Notes", "Two.")
    ]);
    let turns = [
        Turn::plans(),
        writes("+form", 0, &first),
        finds_one(),
        writes("+yen", 1, &json!([section("Notes", "Newer.")])),
        says("gone"),
    ];
    let stage = Stage::with_team(plan, settings(), Some(Team::new(turns)));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    let start = format!("## Notes\n\nNewer.\n\n## Tests\n\n{OLD}\n\n## Notes\n\nTwo.\n");
    assert!(after.starts_with(&start), "{after}");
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
        assert!(kept.remove("arounds").is_some());
        store
            .save_notes(NoteKind::Proof, id, &[note])
            .expect("save");
    }
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(after.contains(OLD) && !after.contains(NEW), "{after}");
    assert!(after.contains("It adds +yen."), "{after}");
    assert!(!after.contains(IS_OLD), "{after}");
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

/// The next text says so, and nothing that was reviewed is missing.
#[tokio::test(start_paused = true)]
async fn new_words_that_got_lost_on_their_way_are_sent_again() {
    let (stage, id) = reworded(with_template(), &first_words(NEW), says("gone")).await;
    stage.world.truth().plan.loses_words = true;
    stage.until_phase(id, Phase::Clean).await;
    assert!(!stage.world.truth().plan.loses_words);
    let after = body(&stage);
    assert!(after.contains(NEW) && !after.contains(OLD), "{after}");
}

/// Also if the box was ticked just before the last text arrived.
#[tokio::test(start_paused = true)]
async fn words_are_renewed_again_once_the_old_text_is_back() {
    const TICK: (&str, &str) = ("- [ ]", "- [x]");
    let gone = |number| json!({ "number": number, "now": "gone", "line": null, "words": "Ok" });
    for is_late in [false, true] {
        let turns = [
            Turn::plans(),
            writes("+form", 0, &first_words(OLD)),
            finds_one(),
            writes("+yen", 1, &json!([section("Test plan", "Four tests.")])),
            review(
                "met",
                &json!([finding("It forgets euros", "high")]),
                &json!([gone(1)]),
            ),
            writes("+euro", 1, &json!([section("Test plan", NEW)])),
            review("met", &json!([]), &json!([gone(1), gone(2)])),
        ];
        let stage = Stage::with_team(with_template(), settings(), Some(Team::new(turns)));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");
        stage.until_step(id, Step::Fix).await;
        if is_late {
            // The first description after the opening has nothing new around our part.
            stage.world.truth().plan.late_edit = Some(TICK);
        } else {
            edit(&stage, TICK.0, TICK.1);
        }
        let began = Instant::now();
        while count(&stage, id, Step::Fix) < 2 {
            assert!(began.elapsed() < Duration::from_secs(9000), "no second fix");
            sleep(SHORT).await;
        }
        let between = body(&stage);
        assert!(
            between.contains(OLD) && between.contains(TICK.1),
            "{between}"
        );
        edit(&stage, TICK.1, TICK.0);
        stage.until_phase(id, Phase::Clean).await;
        let after = body(&stage);
        assert!(after.contains(NEW) && !after.contains(OLD), "{after}");
        assert!(!after.contains(IS_OLD), "{after}");
    }
}

/// Nothing but these words can be wrong too.
#[tokio::test(start_paused = true)]
async fn only_the_words_below_a_heading_can_be_written_anew() {
    let swapped = json!([
        section("Test plan", OLD),
        section("What", "It takes cards.")
    ]);
    for (again, reviews) in [
        (first_words(NEW), 2),
        (json!([section("Test plan", "")]), 2),
        // Another review would read the same.
        (first_words(OLD), 1),
        (swapped, 1),
        (json!([section("## Test  plan", OLD)]), 1),
        (json!([section("Elsewhere", NEW)]), 1),
    ] {
        let (stage, id) = reworded(with_template(), &again, says("gone")).await;
        rests(&stage, id).await;
        assert_eq!(count(&stage, id, Step::Review), reviews, "{again}");
        assert_eq!(body(&stage).contains(OLD), reviews == 1, "{again}");
    }
}

/// Another review would read the same as before.
#[tokio::test(start_paused = true)]
async fn words_that_can_not_arrive_are_not_worth_a_review() {
    let is_private = Plan {
        is_public: true,
        message: Some("Take cards".into()),
        template: Some("## What\n\n## Test plan\n\n## Card\n\n- [ ] Tried\n".into()),
        ..plan()
    };
    for (plan, words, is_ticked) in [
        (with_template(), NEW, true),
        // With the heading below it, this is the title of the story.
        (is_private, "Pay by", false),
    ] {
        let (stage, id) = reworded(plan, &first_words(words), says("still_there")).await;
        stage.until_step(id, Step::Fix).await;
        if is_ticked {
            edit(&stage, "- [ ]", "- [x]");
        }
        rests(&stage, id).await;
        assert_eq!(count(&stage, id, Step::Review), 1, "{words}");
        assert!(stage.work(id).hold.is_some(), "{words}");
        assert!(body(&stage).contains(OLD), "{}", body(&stage));
    }
}

/// The user leaves the finding for a reason, so no agent is asked for the words again.
#[tokio::test(start_paused = true)]
async fn words_that_can_not_arrive_yet_are_not_forgotten() {
    for is_taken_back in [false, true] {
        let (stage, id) = reworded(with_template(), &first_words(NEW), says("gone")).await;
        stage.until_step(id, Step::Fix).await;
        edit(&stage, "- [ ]", "- [x]");
        rests(&stage, id).await;
        assert!(stage.work(id).hold.is_some());
        if is_taken_back {
            edit(&stage, "- [x]", "- [ ]");
        }
        let decided = stage.works.decide(id, point(&stage, id), leaves("Fine"));
        decided.await.expect("a decision");
        stage.until_phase(id, Phase::Clean).await;
        let after = body(&stage);
        assert_eq!(after.contains(NEW), is_taken_back, "{after}");
        assert_eq!(after.contains(OLD), !is_taken_back, "{after}");
        assert_eq!(after.contains(IS_OLD), !is_taken_back, "{after}");
        assert_eq!(count(&stage, id, Step::Review), 1);
    }
}

/// Then a review too many is better than words that nobody sends.
#[tokio::test(start_paused = true)]
async fn other_words_count_if_nobody_can_look_whether_they_arrive() {
    for (words, reviews) in [(NEW, 2), (OLD, 1)] {
        let (stage, id) = reworded(with_template(), &first_words(words), says("gone")).await;
        let began = Instant::now();
        while jobs(&stage).len() < 4 {
            assert!(began.elapsed() < Duration::from_secs(9000), "no fourth job");
            sleep(SHORT).await;
        }
        stage.world.truth().plan.bad_texts = vec![PortError::Offline];
        rests(&stage, id).await;
        assert!(stage.world.truth().plan.bad_texts.is_empty());
        assert_eq!(count(&stage, id, Step::Review), reviews, "{words}");
        assert!(body(&stage).contains(words), "{}", body(&stage));
    }
}

/// Nobody can tell what they were, and the agent of the repair hasn't said anything about them.
#[tokio::test(start_paused = true)]
async fn words_stay_if_nobody_can_read_what_the_agent_said() {
    let (stage, id) = repaired(with_template(), &json!([])).await;
    stage.until_step(id, Step::Fix).await;
    {
        let mut store = stage.store.lock().expect("the store");
        let notes = store.notes(NoteKind::Proof, id).expect("notes").items;
        let note = notes.into_iter().find(|note| note.id == "agent-text");
        let mut note = note.expect("what the agent said");
        note.version += 1;
        store
            .save_notes(NoteKind::Proof, id, &[note])
            .expect("save");
    }
    stage.until_phase(id, Phase::Clean).await;
    let after = body(&stage);
    assert!(after.contains(OLD), "{after}");
    assert!(after.contains("It adds +yen."), "{after}");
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

/// Also in a part of the template that is written anew.
#[tokio::test(start_paused = true)]
async fn new_words_have_no_key_that_is_left_out() {
    let again = json!([section("Test plan", "Five tests for PAY-1, all pass.")]);
    let private = Plan {
        message: Some("Pay by card".into()),
        ..with_template()
    };
    let turns = [
        Turn::plans(),
        writes("+form", 0, &first_words(OLD)),
        finds_one(),
        writes("+yen", 1, &again),
        says("gone"),
    ];
    let team = Team::new(turns);
    team.pr.lock().expect("means").hides_key = true;
    let stage = Stage::with_team(private, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");

    stage.until_phase(id, Phase::Clean).await;

    let after = body(&stage);
    assert!(
        after.contains("Five tests for the story, all pass."),
        "{after}"
    );
    assert!(!after.contains("PAY-1"), "{after}");
}
