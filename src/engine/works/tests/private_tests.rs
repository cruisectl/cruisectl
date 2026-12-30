//! Nothing that only this computer or the story knows gets out, however it is written.

use serde_json::json;

use super::draft_tests::{TITLE, opened, says, with_message};
use super::review_tests::finds_nothing;
use super::story_tests::failed_check;
use super::*;
use crate::clean::without_colors;
use crate::domain::fixtures::pr_id;
use crate::domain::samples::{noted, token};
use crate::secrets::Secret;

const LOGIN: &str = "Hunter22";
const NAMELESS: &str = "Change by an agent";

/// Only letters and digits, as somebody could still read them.
fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.collect::<String>().to_lowercase()
}

/// The public pull request of an agent that has this title and says these words everywhere.
/// `message` is what the commit has to say.
async fn public(story: &str, title: &str, words: &str, message: &str, titles: &[&str]) -> FakePr {
    let said = json!({
        "title": title,
        "summary": words,
        "sections": [{ "heading": "Why", "text": words }],
    });
    let plan = Plan {
        is_public: true,
        template: Some("## Why\n".into()),
        titles: titles.iter().map(ToString::to_string).collect(),
        ..with_message(message)
    };
    opened(plan, says(&said), |team| {
        team.change_story(|now| now.title = story.into());
        team.hidden.add(vec![Secret::new(LOGIN)]);
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn markdown_hides_nothing_that_is_private() {
    let mut told = Vec::new();
    for (story, words) in [
        (TITLE, "It does Pay by **card** now."),
        (TITLE, "It does *Pay by* card now."),
        (TITLE, "It does Pay by ca**rd** now."),
        (TITLE, "It does \"Pa\u{200b}y by card\" now."),
        (TITLE, "It does Pay&#8203; by c&#97;rd now."),
        (TITLE, "It does `Pay&nbsp;by card` now."),
        (TITLE, "- Pay by\n  card"),
        (TITLE, "> Pay by\n> card"),
        (TITLE, "- Pay\n- by\n- card"),
        (TITLE, "Pay by\n\ncard"),
        (TITLE, "```\nPay by\ncard\n```"),
        (TITLE, "| Pay by | card |\n|---|---|\n| a | b |"),
        (TITLE, "It has `Pay by` card now."),
        (TITLE, "Pay-by-card works, and pay_by_card too."),
        (TITLE, "It does P a y by c a r d now."),
        (TITLE, "Pay [by](https://example.com) card"),
        (TITLE, "Pay by ca<b></b>rd"),
        (TITLE, "See [it](https://example.com/pay-by-card)"),
        (TITLE, "\u{ff30}ay by card"),
        ("Rename user_id for Contoso", "Rename user\\_id for Contoso"),
        ("Search & pay for Contoso", "Search &amp; pay for Contoso"),
        (
            "\u{c9}tape f\u{fc}r Contoso",
            "E\u{301}tape fu\u{308}r Contoso",
        ),
        (TITLE, "See https://shop\\.atlassian\\.net/browse/PAY-1"),
        (TITLE, "See https://shop.atl\u{200b}assian.net/browse/PAY-1"),
        (
            TITLE,
            "See https://shop&#46;atlassian&period;net/browse/PAY-1",
        ),
        (TITLE, "See https://shop%2Eatlassian%2Enet/browse/PAY-1"),
        (TITLE, "See [it](https://shop.atlassian.net/browse/PAY-1)"),
        (TITLE, "It is in /home/al\u{200b}ex/a and /home/**alex**"),
        (TITLE, "The key is Hunter\\22"),
        (TITLE, "The key is Hunt~~er~~22"),
        (TITLE, "The key is Hunt*er22"),
        (TITLE, "The key is Hunt\u{200b}er22, or Hunt&#101;r22"),
    ] {
        let message = "Add a form";
        let pr = public(story, message, words, message, &[]).await;
        let private = [story, "shop.atlassian", "/home/alex", LOGIN];
        let is_told = |text: &&str| letters(&pr.body).contains(&letters(text));
        let is_told = private.iter().any(is_told);
        let other = ["E\u{301}", "%2E", "\u{ff30}"];
        if is_told || other.iter().any(|text| pr.body.contains(text)) {
            told.push(format!("{words:?}:\n{}", pr.body));
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n\n"));
}

/// The words of the agent can become private only beside those of the template. What is on
/// GitHub can't be taken back, so they stay away as a whole.
#[tokio::test(start_paused = true)]
async fn words_that_become_private_in_their_place_are_left_out() {
    let said = json!({
        "title": "Add a form",
        "summary": "It has a form.",
        "sections": [{ "heading": "Pay by", "text": "card, or by phone" }],
    });
    let plan = Plan {
        is_public: true,
        template: Some("## Pay by\n".into()),
        ..with_message("Add a form")
    };
    let pr = opened(plan, says(&said), |_| {}).await;
    assert!(pr.body.starts_with("## Pay by\n\n<!--"), "{}", pr.body);
    assert!(!pr.body.contains("It has a form"), "{}", pr.body);
    let left_out = "cruisectl left its words out, since they tell something that isn't public.";
    assert!(pr.body.contains(left_out), "{}", pr.body);
}

/// Words that only look a bit like the private ones stay.
#[tokio::test(start_paused = true)]
async fn what_is_not_private_is_told() {
    let words = "People can pay by cards. See `src/card.rs` and https://example.com/atlassian.";
    let pr = public(TITLE, "Add a form", words, "Add a form", &[]).await;
    // Its summary says the same, so our part doesn't repeat it.
    assert_eq!(pr.body.matches("People can pay by cards.").count(), 1);
    assert_eq!(pr.body.matches("`src/card.rs`").count(), 1, "{}", pr.body);
}

#[tokio::test(start_paused = true)]
async fn a_title_with_an_invisible_sign_is_still_the_one_of_the_story() {
    for title in ["Pa\u{200b}y by card", "Pay by `card`", "Pay by ca&#114;d"] {
        let pr = public(TITLE, title, "x", NAMELESS, &[]).await;
        assert_eq!(pr.title, NAMELESS, "{title}");
    }
}

/// The first letter of a title can become a small one, and then nobody would find it.
#[tokio::test(start_paused = true)]
async fn a_title_that_starts_with_a_known_login_loses_it() {
    let titles = ["fix: round totals"; 10];
    let message = "feat: *** opens it";
    let pr = public(TITLE, "Hunter22 opens it", "x", message, &titles).await;
    assert_eq!(pr.title, message);
}

/// The same for a title that comes from Jira.
#[tokio::test(start_paused = true)]
async fn the_title_of_a_story_loses_a_known_login() {
    let message = "feat: *** opens it";
    let plan = Plan {
        titles: vec!["fix: round totals".into(); 10],
        ..with_message(message)
    };
    let pr = opened(plan, says(&json!({})), |team| {
        team.change_story(|now| now.title = "Hunter\u{200b}22 opens it".into());
        team.hidden.add(vec![Secret::new(LOGIN)]);
    })
    .await;
    assert_eq!(pr.title, message);
}

/// The agent can still use the one that it was told first.
#[tokio::test(start_paused = true)]
async fn a_title_from_before_a_rename_stays_private_too() {
    let words =
        |title: &str, summary: &str| json!({ "title": title, "summary": summary, "sections": [] });
    let team = Team::new([
        Turn::plans(),
        says(&words("Pay by card", "It does Pay by card.")),
        Turn {
            adds: "+more",
            ..says(&words("", ""))
        },
    ]);
    let plan = Plan {
        is_public: true,
        tests_want: Some("more".into()),
        ..with_message(NAMELESS)
    };
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_step(id, Step::Test).await;
    team.change_story(|now| now.title = "Something else".into());
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let pr = stage.world.truth().prs[0].clone();
    assert_eq!(pr.title, NAMELESS);
    assert!(pr.body.contains("It does the story."), "{}", pr.body);
}

/// Only the words that somebody could see through are missing.
#[tokio::test(start_paused = true)]
async fn what_an_agent_says_elsewhere_stays() {
    let said = json!({
        "title": NAMELESS,
        "summary": "It logs Hunt~~er~~22",
        "sections": [{ "heading": "Why", "text": "Nobody could pay." }],
    });
    let plan = Plan {
        template: Some("## Why\n".into()),
        ..with_message("PAY-1 Pay by card")
    };

    let pr = opened(plan, says(&said), |team| {
        team.hidden.add(vec![Secret::new(LOGIN)]);
    })
    .await;

    assert!(!pr.body.contains("Hunt"), "{}", pr.body);
    assert!(pr.body.contains("left its words out"), "{}", pr.body);
    assert!(pr.body.contains("Nobody could pay."), "{}", pr.body);
}

/// What the agent said is harmless, but our own way to write it would make the login whole.
#[tokio::test(start_paused = true)]
async fn no_way_to_write_it_brings_the_login_of_an_agent_to_github() {
    const VALUE: &str = "xmade-up-value-0123456789";
    let mut told = Vec::new();
    for is_public in [false, true] {
        for (words, title) in [
            (VALUE.to_string(), "Add ***"),
            (VALUE.replace('-', r"\-"), NAMELESS),
            (VALUE.replace("made", "**made**"), NAMELESS),
            (VALUE.replace("made", "&#109;ade"), NAMELESS),
            (VALUE.replace("made", "ma\u{200b}de"), "Add ***"),
            // What is left of a code for a color.
            (VALUE.replace("made", "ma\u{1b}[31mde\u{1b}[0m"), "Add ***"),
            (VALUE.replace("made", "ma[1;32mde"), "Add ***"),
            (
                VALUE.replace("-up", "-/home/alex/works/feat/pay-1/up"),
                "Add ***",
            ),
        ] {
            let said = json!({
                "title": format!("Add {words}"),
                "summary": format!("It is {words}, see."),
                "sections": [{ "heading": "Why", "text": format!("For {words}.") }],
            });
            let title = if is_public {
                title
            } else {
                "PAY-1 Pay by card"
            };
            let plan = Plan {
                is_public,
                template: Some("## Why\n".into()),
                agents_login: Some(VALUE),
                ..with_message(title)
            };
            let pr = opened(plan, says(&said), |_| {}).await;
            let texts = [&pr.body, &without_colors(&pr.body)];
            let is_told = texts.map(|text| letters(text).contains(&letters(VALUE)));
            if pr.title != title || is_told.contains(&true) {
                told.push(format!("{words:?}: {}\n{}", pr.title, pr.body));
            }
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n\n"));
}

/// Everybody could read it there, and nobody could take it back.
#[tokio::test(start_paused = true)]
async fn no_text_goes_out_while_nobody_knows_the_logins_of_agents() {
    let stage = Stage::with_team(Plan::default(), settings(), Some(Team::new([])));
    let (mut saved, mut record) = failed_check();
    record.before.head = Some(Sha("c1".into()));
    saved.work.pr = Some(pr_id(1));
    stage.world.truth().was_opened();
    for hides_logins in [false, true] {
        stage.world.truth().plan.hides_logins = hides_logins;
        let words = stage.words();
        let message = words.message(&saved).await;
        let mut failures: Vec<_> = message.err().into_iter().collect();
        for step in [Step::Open, Step::Describe] {
            record.step = step;
            failures.extend(words.deed(&saved, &record).await.err());
        }
        let expected = if hides_logins { 3 } else { 0 };
        let is_it = |failure: &Failure| failure.why == "nobody knows the logins";
        assert!(failures.iter().all(is_it), "{failures:?}");
        assert_eq!(failures.len(), expected);
    }
}

/// The other parts of a text can have one too, such as the title of the story.
#[tokio::test(start_paused = true)]
async fn a_finished_text_with_a_login_does_not_go_out() {
    let team = Team::new([Turn::plans(), says(&json!({}))]);
    team.change_story(|now| now.title = "Hunt~~er~~22 opens it".into());
    team.hidden.add(vec![Secret::new(LOGIN)]);
    let stage = Stage::with_team(Plan::default(), settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");

    let hold = stage.until_held(id).await.to_string();

    assert!(hold.contains("one of your logins"), "{hold}");
    assert!(!hold.contains("Hunt"), "{hold}");
    assert_eq!(stage.world.truth().deeds, Vec::<String>::new());
}

/// The public pull request of an agent whose story has these lines, and that says this.
async fn quoting(title: &str, words: &str, message: &str) -> FakePr {
    let said = json!({
        "title": title,
        "summary": words,
        "sections": [{ "heading": "Why", "text": words }],
    });
    let plan = Plan {
        is_public: true,
        template: Some("## Why\n".into()),
        ..with_message(message)
    };
    opened(plan, says(&said), |team| {
        team.change_story(|now| {
            now.criteria = vec![
                "Visa works".into(),
                "Contoso sees at once which of its shops has paid".into(),
            ];
        });
    })
    .await
}

/// An agent can take the words of the story for its own.
#[tokio::test(start_paused = true)]
async fn no_text_of_the_story_gets_into_a_public_repo() {
    for (words, private) in [
        ("Now Visa works.", "visaworks"),
        ("Now Vi**sa** works.", "visaworks"),
        (
            "One sees at once which of its shops has paid.",
            "seesatoncewhich",
        ),
        ("One sees `at once` which of its shops", "seesatoncewhich"),
    ] {
        let pr = quoting("Add a form", words, "Add a form").await;
        assert!(
            !letters(&pr.body).contains(private),
            "{words}:\n{}",
            pr.body
        );
    }
    for title in ["Visa works", "See at once which of its shops has paid"] {
        let pr = quoting(title, "It has a form.", NAMELESS).await;
        assert_eq!(pr.title, NAMELESS, "{title}");
        assert!(pr.body.contains("It has a form."), "{}", pr.body);
    }
}

/// Nobody who quotes a criterion quotes its label.
#[tokio::test(start_paused = true)]
async fn a_criterion_without_its_label_does_not_get_into_a_public_repo() {
    for (criterion, quote) in [
        (
            "AC1: Refunds arrive in two days",
            "Refunds arrive in two days",
        ),
        ("Then Contoso gets a refund", "Contoso gets a refund"),
        ("The user can pay back", "Pay back"),
    ] {
        let said = json!({
            "title": quote,
            "summary": format!("It has a form. Now {quote}."),
            "sections": [],
        });
        let plan = Plan {
            is_public: true,
            ..with_message(NAMELESS)
        };
        let pr = opened(plan, says(&said), |team| {
            team.change_story(|now| now.criteria = vec![criterion.into()]);
        })
        .await;
        assert_eq!(pr.title, NAMELESS, "{criterion}");
        assert!(!pr.body.contains(quote), "{criterion}: {}", pr.body);
        assert!(pr.body.contains("It has a form."), "{}", pr.body);
    }
}

/// The story can change after the agent has read it.
#[tokio::test(start_paused = true)]
async fn texts_from_before_a_change_stay_private_too() {
    let words = |summary: &str| json!({ "title": "", "summary": summary, "sections": [] });
    let team = Team::new([
        Turn::plans(),
        says(&words("Now Visa works.")),
        Turn {
            adds: "+more",
            ..says(&words(""))
        },
    ]);
    let plan = Plan {
        is_public: true,
        tests_want: Some("more".into()),
        ..with_message(NAMELESS)
    };
    let stage = Stage::with_team(plan, settings(), Some(team.clone()));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    stage.until_step(id, Step::Test).await;
    team.change_story(|now| now.criteria = vec!["Yen work".into()]);
    stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

    let body = stage.world.truth().prs[0].body.clone();
    assert!(body.contains("Now the story."), "{body}");
}

/// Most stories have such a subtask, and many criteria begin with a number.
#[tokio::test(start_paused = true)]
async fn usual_words_beside_a_story_stay_in_a_public_text() {
    for (title, words) in [
        ("Add a form with unit tests", "Unit tests cover the form."),
        ("Say which card is shown", "A message is shown."),
    ] {
        let said = json!({ "title": title, "summary": words, "sections": [] });
        let plan = Plan {
            is_public: true,
            ..with_message(title)
        };
        let pr = opened(plan, says(&said), |team| {
            team.change_story(|now| {
                now.criteria = vec!["404 is shown".into()];
                now.subtasks[0].title = "Unit tests".into();
            });
        })
        .await;
        assert_eq!(pr.title, title);
        assert!(pr.body.contains(words), "{}", pr.body);
    }
}

const OWN_WORDS: &str = "Contoso pays only by Visa until its audit in March";

/// The agent repeats what the user told it, with the story or later.
async fn public_with_own_words(is_later: bool, title: &str, summary: &str) -> FakePr {
    let said = json!({ "title": title, "summary": summary, "sections": [] });
    // The made-up Git compares the message of the commit with this one.
    let message = if title == OWN_WORDS { NAMELESS } else { title };
    let plan = Plan {
        is_public: true,
        ..with_message(message)
    };
    let asks = json!({ "steps": [], "tests": [], "risks": [], "cannot": "Which?" });
    let turns = [Turn::answers(asks), Turn::plans(), says(&said)];
    let stage = Stage::with_team(plan, settings(), Some(Team::new(turns)));
    stage.start().await;
    let words = format!("- {OWN_WORDS}. Only Visa.");
    let mut new = new_work(1);
    new.beside.agent = Some("claude".into());
    if !is_later {
        new.beside.words = Some(serde_json::from_value(json!(words)).expect("words"));
    }
    let id = stage.works.add(new).await.expect("add");
    stage.until_held(id).await;
    let answer = if is_later { words } else { "Go on".into() };
    stage.wish(id, Wish::SendBack(answer)).await;
    stage
        .until(id, "opened", |state| state.saved.work.pr.is_some())
        .await;
    let truth = stage.world.truth();
    truth.prs[0].clone()
}

#[tokio::test(start_paused = true)]
async fn own_words_stay_out_of_a_public_description() {
    for is_later in [false, true] {
        let summary = format!("It has a form. {OWN_WORDS}.");
        let pr = public_with_own_words(is_later, "Add a form", &summary).await;
        assert_eq!(pr.title, "Add a form", "{is_later}");
        assert!(!pr.body.contains(OWN_WORDS), "{is_later}: {}", pr.body);
    }
}

#[tokio::test(start_paused = true)]
async fn own_words_stay_out_of_a_public_title_and_commit() {
    for is_later in [false, true] {
        let pr = public_with_own_words(is_later, OWN_WORDS, "It has a form.").await;
        assert_eq!(pr.title, NAMELESS, "{is_later}");
    }
}

/// The user sends a note on a line, and the agent repeats it in what it says of its fix.
async fn public_after_a_note(title: &str, summary: &str) -> FakePr {
    public_after(&format!("- {OWN_WORDS}. Only Visa."), title, summary).await
}

async fn public_after(words: &str, title: &str, summary: &str) -> FakePr {
    let first = json!({ "title": NAMELESS, "summary": "It has a form.", "sections": [] });
    let said = json!({ "title": title, "summary": summary, "sections": [] });
    let answers = json!([{ "number": 1, "how": "fixed", "reason": OWN_WORDS }]);
    let answer = json!({ "answers": answers, "pull_request": said, "cannot": null });
    let fix = Turn {
        adds: "+visa",
        ..Turn::answers(answer)
    };
    let plan = Plan {
        is_public: true,
        ..with_message(NAMELESS)
    };
    let turns = [
        Turn::plans(),
        says(&first),
        finds_nothing(),
        fix,
        finds_nothing(),
    ];
    let team = Team::new(turns);
    team.hidden.add(vec![Secret::new(LOGIN)]);
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let mut new = new_work(1);
    new.beside.agent = Some("claude".into());
    let id = stage.works.add(new).await.expect("add");
    stage.until_phase(id, Phase::Clean).await;
    let mut note = noted();
    note.note.body = words.into();
    let notes = vec![note];
    let text = String::new();
    stage.wish(id, Wish::SendNotes { text, notes }).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    let truth = stage.world.truth();
    truth.prs[0].clone()
}

/// The user writes a note for the agent alone, as they write a text.
#[tokio::test(start_paused = true)]
async fn the_words_of_a_note_stay_out_of_a_public_description() {
    let summary = format!("It takes cards. {OWN_WORDS}.");
    let pr = public_after_a_note(NAMELESS, &summary).await;
    let part = pr.part.expect("our part");
    assert!(part.contains("It takes cards."), "{part}");
    assert!(!part.contains("Contoso"), "{part}");
}

/// The agent only knows them with the mark, and says them like that.
#[tokio::test(start_paused = true)]
async fn the_words_beside_a_secret_stay_out_of_a_public_description() {
    let (before, after) = ("Contoso pays with ", " until March");
    let with = |secret: &str| format!("{before}{secret}{after}");
    for (secret, mark) in [(&*token(), "(hidden)"), (LOGIN, "***")] {
        let summary = format!("It takes cards. {}.", with(mark));
        let pr = public_after(&format!("{}.", with(secret)), NAMELESS, &summary).await;
        let part = pr.part.expect("our part");
        assert!(part.contains("It takes cards."), "{part}");
        assert!(!part.contains("Contoso"), "{part}");
    }

    let [written, told] = [&*token(), "(hidden)"].map(with);

    let words = format!("It has a form. {told}. Nobody knows.");
    for title in [&written, &written.replace('_', "\\_")] {
        let pr = public(title, NAMELESS, &words, NAMELESS, &[]).await;
        assert!(!pr.body.contains("Contoso"), "{}", pr.body);
        // As a title, it names nothing else either.
        let pr = public(title, &told, "It has a form.", NAMELESS, &[]).await;
        assert_eq!(pr.title, NAMELESS);
    }
}

/// The agent never saw the login itself.
#[tokio::test(start_paused = true)]
async fn a_title_with_a_known_login_stays_private_with_the_mark_too() {
    let [written, told] =
        [LOGIN, "(hidden)"].map(|secret| format!("Contoso pays with {secret} until March"));

    let words = format!("It has a form. {told}. Nobody knows.");
    let pr = public(&written, NAMELESS, &words, NAMELESS, &[]).await;
    assert!(!pr.body.contains("Contoso"), "{}", pr.body);

    let pr = public(&written, &told, "It has a form.", NAMELESS, &[]).await;
    assert_eq!(pr.title, NAMELESS);
}

/// The made-up Git compares the message of the commit.
#[tokio::test(start_paused = true)]
async fn the_words_of_a_note_stay_out_of_a_public_title_and_commit() {
    let pr = public_after_a_note(OWN_WORDS, "It takes cards.").await;
    assert_eq!(pr.title, NAMELESS);
}

/// They can be as usual as the words of any text.
#[tokio::test(start_paused = true)]
async fn a_few_usual_own_words_stay_in_a_public_text() {
    let pr = public_with_own_words(false, "Add a form", "It takes only Visa.").await;
    assert!(pr.body.contains("It takes only Visa."), "{}", pr.body);
}

/// Only the check reads the comments, and it tells the next agents what it found there.
#[tokio::test(start_paused = true)]
async fn what_the_check_found_in_a_comment_stays_private() {
    const REASON: &str = "Contoso pays forty euros less with {} until March";
    const QUESTION: &str = "Does Fabrikam get the same price with {}?";
    let answers = || [Wish::SendBack("For all of them".into()), Wish::Go];
    let cases = answers().map(|wish| (wish, "Visa".into(), "Visa"));
    let marked = answers().map(|wish| (wish, token(), "(hidden)"));
    for (wish, written, told) in cases.into_iter().chain(marked) {
        let [reason, question] = [REASON, QUESTION].map(|text| text.replace("{}", told));
        let said = json!({
            "title": NAMELESS,
            "summary": format!("It has a form. {reason}. {question} Nobody knows."),
            "sections": [],
        });
        let team = Team::new([Turn::plans(), says(&said)]);
        let [why, asks] = [REASON, QUESTION].map(|text| text.replace("{}", &written));
        let why = format!("Only a comment says this: {why}.");
        let unclear = Turn::judges("unclear", &why, &[&asks]);
        team.checks.lock().expect("checks").push_back(unclear);
        let plan = Plan {
            is_public: true,
            ..with_message(NAMELESS)
        };
        let stage = Stage::with_team(plan, settings(), Some(team.clone()));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");
        let hold = stage.until_held(id).await;
        assert!(matches!(hold, Hold::Needs(Need::NotReady(_))), "{hold:?}");
        stage.wish(id, wish.clone()).await;
        stage.until_phase(id, Phase::Doing(Step::AskCopilot)).await;

        let planned = team.jobs()[0].data.to_string();
        assert!(planned.contains(&reason) && planned.contains(&question));
        let pr = stage.world.truth().prs[0].clone();
        for private in ["Contoso", "forty euros", "Fabrikam"] {
            assert!(!pr.body.contains(private), "{wish:?}\n{}", pr.body);
        }
        assert!(pr.body.contains("It has a form."), "{}", pr.body);
    }
}
