//! What an agent saw when it tried the app, in the tab Agent.

use cruisectl::domain::trial::TrialOutcome;
use cruisectl::domain::work::{
    AboutTrial, FindingId, FindingNow, Hold, Need, Open, SeenCriterion, SeenTrial,
    SeenTrialFinding, Step, WorkId, WorkPage,
};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const PATH: &str = "/home/alex/.local/share/cruisectl/trials/1/total.png";
const PICTURE: &str = "See the picture";
const OPENING: &str = " Opening the picture.";

fn criterion(words: &str, outcome: TrialOutcome, says: &str) -> SeenCriterion {
    SeenCriterion {
        words: Some(words.into()),
        outcome,
        says: Some(says.into()),
    }
}

fn finding(words: &str, state: FindingNow) -> SeenTrialFinding {
    SeenTrialFinding {
        words: words.into(),
        state,
        steps: vec!["Open /refund".into(), "Press Refund twice".into()],
        output: Some("Refunded 24.00\nof 12.00".into()),
        picture: Some("total.png".into()),
    }
}

fn trial() -> SeenTrial {
    SeenTrial {
        by: Some("Claude Code".into()),
        commit: "1a2b3c4".into(),
        is_old: false,
        at: Some(ago(12)),
        about: Some(AboutTrial {
            has_started: true,
            has_browser: true,
            changed: Some(Vec::new()),
            more_changed: 0,
            lost_pictures: 0,
        }),
        criteria: vec![
            criterion("Refunds a part", TrialOutcome::Works, "5.00 came back."),
            criterion(
                "Refunds only once",
                TrialOutcome::Fails,
                "It took both clicks.",
            ),
            criterion(
                "Sends an email",
                TrialOutcome::NotTried,
                "There is no mail server.",
            ),
        ],
        findings: vec![finding("A second click refunds again.", FindingNow::Open)],
        gone: 0,
        left_out: 0,
        checked: vec!["The form with an empty amount".into()],
    }
}

fn page(change: impl FnOnce(&mut SeenTrial)) -> WorkPage {
    let mut trial = trial();
    change(&mut trial);
    WorkPage {
        trial: Some(trial),
        ..red_page()
    }
}

fn open(change: impl FnOnce(&mut SeenTrial)) -> Ui {
    let mut ui = open_work(one(|_| {}), page(change));
    ui.size = (80, 120);
    ui
}

fn about(change: impl FnOnce(&mut AboutTrial)) -> Ui {
    open(|trial| change(trial.about.as_mut().expect("how it was tried")))
}

/// The rows as one text, so that a line break doesn't matter.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '❯'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_says(ui: &Ui, text: &str) {
    assert!(words(ui).contains(text), "{text}\n{}", ui.text());
}

#[test]
fn the_page_of_a_work_shows_the_last_trial() {
    let mut ui = open(|_| {});
    ui.size = (80, 50);
    insta::assert_snapshot!("trial_80x50", ui.text());
}

/// The page is only drawn anew if something on it has changed.
#[test]
fn the_age_of_a_trial_goes_on_by_itself() {
    let ui = open(|trial| trial.at = Some(ago(12) - SignedDuration::from_secs(30)));
    assert_says(&ui, "by Claude Code, 12m ago");
    let later = ui.buffer_at(now() + SignedDuration::from_secs(31));
    let rows = lines(&later).join("\n");
    assert!(rows.contains("by Claude Code, 13m ago"), "{rows}");
    // Nothing else is older by a minute, so nothing else can have drawn it anew.
    assert!(rows.contains("Last tests  27m ago"), "{rows}");
}

#[test]
fn a_page_without_a_trial_says_nothing_about_one() {
    let ui = open_work(one(|_| {}), red_page());
    assert!(!ui.shows("trial"), "{}", ui.text());
}

#[test]
fn each_outcome_is_told_apart() {
    let ui = open(|_| {});
    for text in [
        "✓ Refunds a part works",
        "✗ Refunds only once doesn't work",
        "~ Sends an email not tried",
    ] {
        assert_says(&ui, text);
    }
}

#[test]
fn an_old_trial_says_so() {
    let says = "It tried commit 1a2b3c4, and there is a newer one.";
    assert_says(&open(|trial| trial.is_old = true), says);
    assert!(!words(&open(|_| {})).contains("newer one"));
}

/// Otherwise it would look like a trial that found nothing.
#[test]
fn an_app_that_nobody_could_try_says_so() {
    let ui = about(|about| about.has_started = false);
    assert_says(
        &ui,
        "The app didn't start or wasn't ready, so no agent has tried anything.",
    );

    let ui = open(|trial| {
        for one in &mut trial.criteria {
            one.outcome = TrialOutcome::NotTried;
        }
    });
    assert_says(&ui, "It could try none of the acceptance criteria.");
}

#[test]
fn what_makes_a_trial_weaker_is_named() {
    let ui = about(|about| about.has_browser = false);
    assert_says(&ui, "The agent had no browser, so it has seen no page.");
    let ui = about(|about| about.changed = Some(vec!["src/tax.rs".into(), "a.rs".into()]));
    assert_says(
        &ui,
        "These files of the commit were changed meanwhile, so the agent may have tried something \
         else: src/tax.rs, a.rs",
    );
    assert!(!words(&ui).contains("a.rs and"), "{}", ui.text());
    // Without it, a list that was cut would look whole.
    let ui = about(|about| {
        about.changed = Some(vec!["src/tax.rs".into(), "a.rs".into()]);
        about.more_changed = 3;
    });
    assert_says(&ui, "src/tax.rs, a.rs and 3 more");
    let ui = about(|about| about.changed = None);
    let nobody = "Nobody knows whether files of the commit were changed meanwhile.";
    assert_says(&ui, nobody);
    let ui = about(|about| about.lost_pictures = 2);
    assert_says(&ui, "2 pictures that the agent names could not be kept.");
    let ui = open(|trial| trial.about = None);
    assert_says(&ui, "It isn't known any more how the app was tried.");
}

#[test]
fn what_became_of_a_finding_is_named() {
    let agreed = FindingNow::Rejected { is_agreed: true };
    let disputed = FindingNow::Rejected { is_agreed: false };
    let states = [
        (FindingNow::Open, "open"),
        (FindingNow::Wanted, "you want it fixed"),
        (
            FindingNow::SaidFixed,
            "fixed, as the agent says that wrote it",
        ),
        (agreed, "both agents say it's no fault"),
        (disputed, "the agent that wrote it says it's wrong"),
        (FindingNow::Left, "left as it is, as you said"),
    ];
    for (state, text) in states {
        let ui = open(|trial| trial.findings[0].state = state);
        assert_says(&ui, text);
    }
}

#[test]
fn what_is_only_counted_is_named() {
    let ui = open(|trial| (trial.gone, trial.left_out) = (2, 1));
    assert_says(&ui, "2 earlier findings are gone.");
    assert_says(&ui, "It had 1 more finding, which wasn't kept.");
}

/// Whoever answers has to see it before everything else.
#[test]
fn a_question_about_the_trial_shows_it_first() {
    let failed = Need::StepFailed {
        step: Step::Try,
        why: "The app has ended".into(),
    };
    let disputed = |id: &str| Need::Disputed(vec![Open::Finding(FindingId(id.into()))]);
    let needs = [
        (failed, true),
        (Need::TrialsUsed, true),
        (disputed("trial/1"), true),
        (disputed("f1"), false),
        (Need::TestsRed, false),
    ];
    for (need, is_first) in needs {
        let mut ui = open_work(one(|x| x.hold = Some(Hold::Needs(need))), page(|_| {}));
        ui.size = (80, 120);
        let (_, trial) = ui.place_of("Last trial of the app");
        let (_, facts) = ui.place_of("Work folder");
        assert_eq!(trial < facts, is_first, "{}", ui.text());
    }
}

fn asked(effects: &[Effect]) -> Option<(u64, WorkId, String)> {
    match effects {
        [Effect::Send(ToEngine::OpenPicture { ask, work, name })] => {
            Some((*ask, *work, name.clone()))
        }
        _ => None,
    }
}

fn wish(ui: &Ui, effects: &[Effect]) -> u64 {
    let (ask, work, name) = asked(effects).unwrap_or_else(|| panic!("{effects:?}\n{}", ui.text()));
    let s = one(|_| {});
    assert_eq!(work, s.works.expect("works")[0].id);
    assert_eq!(name, "total.png");
    ask
}

fn answer(ui: &mut Ui, ask: u64, answer: Result<&str, &str>) {
    let answer = answer.map(Into::into).map_err(Into::into);
    ui.app.on_message(ToUi::Picture { ask, answer });
}

/// The pictures that should open now.
fn shown(ui: &mut Ui) -> Vec<String> {
    let effects = ui.app.on_tick(now()).into_iter();
    let shown = effects.filter_map(|effect| match effect {
        Effect::ShowPicture(path) => Some(path),
        _ => None,
    });
    shown.collect()
}

fn with_cursor_at_picture() -> Ui {
    let mut ui = open(|_| {});
    assert_eq!(ui.click(PICTURE), []);
    ui
}

#[test]
fn a_picture_opens_with_the_keys_and_the_mouse() {
    let ways: [fn(&mut Ui) -> Vec<Effect>; 4] = [
        |ui| ui.keys("o"),
        |ui| ui.key(ENTER),
        |ui| ui.double_click(PICTURE),
        |ui| {
            ui.right_click(PICTURE);
            ui.click("Open the picture")
        },
    ];
    for way in ways {
        let mut ui = with_cursor_at_picture();
        let effects = way(&mut ui);
        let ask = wish(&ui, &effects);
        assert_eq!(ui.bottom(), OPENING);
        assert_eq!(
            shown(&mut ui),
            Vec::<String>::new(),
            "nobody knows where it is"
        );
        answer(&mut ui, ask, Ok(PATH));
        assert_eq!(shown(&mut ui), [PATH]);
        assert_eq!(shown(&mut ui), Vec::<String>::new(), "only once");
    }
}

/// Everywhere else, the key opens the page of the story.
#[test]
fn only_the_row_of_a_picture_opens_one() {
    let mut ui = open(|_| {});
    ui.click("A second click refunds again.");
    assert!(!ui.hints().contains("Open the picture"), "{}", ui.hints());
    assert_eq!(asked(&ui.keys("o")), None);
}

#[test]
fn a_key_that_repeats_opens_a_picture_once() {
    let mut ui = with_cursor_at_picture();
    let effects = ui.keys("o");
    wish(&ui, &effects);
    assert_eq!(ui.keys("o"), []);
}

#[test]
fn a_picture_that_is_gone_says_so() {
    let mut ui = with_cursor_at_picture();
    let effects = ui.keys("o");
    let ask = wish(&ui, &effects);
    let gone = "This picture can't be opened.";
    answer(&mut ui, ask, Err(gone));
    assert_eq!(shown(&mut ui), Vec::<String>::new());
    assert_eq!(ui.bottom(), format!(" {gone}"));
}

#[test]
fn a_late_answer_to_an_older_wish_opens_nothing() {
    let mut ui = with_cursor_at_picture();
    let effects = ui.keys("o");
    let ask = wish(&ui, &effects);
    answer(&mut ui, ask + 1, Ok(PATH));
    assert_eq!(shown(&mut ui), Vec::<String>::new());
}

#[test]
fn without_a_program_for_pictures_its_place_is_there_to_copy() {
    let mut ui = open(|_| {});
    ui.size = (80, 24);
    ui.app.on_no_viewer(PATH);
    assert!(ui.shows("The picture could not be opened"), "{}", ui.text());
    assert!(ui.shows(PATH), "{}", ui.text());
    assert!(!ui.shows("browser"), "{}", ui.text());
    ui.key_after(0, ESC);
    assert!(!ui.shows(PATH), "{}", ui.text());
}
