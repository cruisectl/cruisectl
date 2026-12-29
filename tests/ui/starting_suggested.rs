//! The setup that a repo suggests, on the form before an agent starts.

use crossterm::event::KeyCode;
use cruisectl::domain::work::{HandOver, WorkRequest};
use cruisectl::domain::{
    AgentAnswer, AgentNote, AgentOffer, AgentStart, Price, SetupAnswer, SetupIdea, SuggestedSetup,
};
use insta::assert_snapshot;

use super::handing_over::{both, by_itself};
use super::starting::*;
use super::support::*;
use super::works_support::asked_once;

const NOT_NOW: &str = "none, but package-lock.json suggests: npm ci";
const USE: &str = "as package-lock.json suggests, and saved in your settings";
const NEVER: &str = "none, and suggest none for this repo again";

fn suggested(command: &str) -> SuggestedSetup {
    SuggestedSetup {
        file: "package-lock.json".into(),
        command: command.into(),
    }
}

fn with_idea(mut offer: AgentOffer, idea: SetupIdea) -> AgentOffer {
    offer.repos[0].idea = Some(idea);
    offer.repos[0].prepare.minutes = 15;
    offer
}

fn npm() -> AgentOffer {
    with_idea(offer(STORY), SetupIdea::Command(suggested("npm ci")))
}

fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '\n'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn says(ui: &Ui, text: &str) {
    assert!(words(ui).contains(text), "{text}\n{}", ui.text());
}

fn started(ui: &mut Ui) -> AgentStart {
    starts(&ui.ctrl('s')).1
}

fn yes(command: &str, instead_of: Option<&str>) -> SetupAnswer {
    SetupAnswer::Use {
        setup: suggested(command),
        instead_of: instead_of.map(Into::into),
    }
}

#[test]
fn nothing_of_the_repo_runs_unless_the_user_chooses_it() {
    let mut ui = with_form(npm());
    ui.size = (80, 24);
    assert_snapshot!("suggested", ui.text());
    says(&ui, NOT_NOW);
    assert!(!words(&ui).contains("your setup runs"), "{}", ui.text());
    let start = started(&mut ui);
    assert_eq!(start.prepare.setup, None);
    assert_eq!(start.setup, None);
}

#[test]
fn a_yes_shows_the_whole_command_and_sends_exactly_that() {
    let long = format!("make {}", "deps ".repeat(38).trim_end());
    assert_eq!(long.len(), 194);
    for command in ["npm ci", &long] {
        let idea = SetupIdea::Command(suggested(command));
        let mut ui = with_form(with_idea(offer(STORY), idea));
        ui.size = (80, 24);
        ui.click("none, but package-lock.json");
        says(&ui, USE);
        if command == "npm ci" {
            assert_snapshot!("suggested_and_chosen", ui.text());
        }
        // A command is broken inside of its words.
        let shown = words(&ui).replace(' ', "");
        assert!(shown.contains(&command.replace(' ', "")), "{}", ui.text());
        let start = started(&mut ui);
        assert_eq!(start.prepare.setup.as_deref(), Some(command));
        assert_eq!(start.setup, Some(yes(command, None)));
    }
}

#[test]
fn the_answer_can_be_chosen_with_keys_and_the_mouse() {
    let mut ui = with_form(npm());
    ui.key(KeyCode::Down);
    ui.key(KeyCode::Right);
    says(&ui, USE);
    ui.key(KeyCode::Right);
    says(&ui, NEVER);
    ui.key(KeyCode::Right);
    says(&ui, NOT_NOW);
    ui.key(KeyCode::Left);
    says(&ui, NEVER);
    let start = started(&mut ui);
    assert_eq!(start.setup, Some(SetupAnswer::Never));
    assert_eq!(start.prepare.setup, None);

    let mut ui = with_form(npm());
    for text in [USE, NEVER, NOT_NOW] {
        let row = ui.lines().into_iter().find(|row| row.contains("Setup"));
        let row = row.expect("a row");
        let begin = row.split_once("\u{2190} ").expect("an arrow").1;
        let begin: String = begin.chars().take(20).collect();
        ui.click(&begin);
        says(&ui, text);
    }
}

#[test]
fn a_new_command_does_not_take_the_place_of_the_old_one_by_itself() {
    let mut offer = with_idea(offer(STORY), SetupIdea::Command(suggested("npm ci")));
    offer.repos[0].prepare.setup = Some("npm install".into());
    let mut ui = with_form(offer);
    says(&ui, "as before, but package-lock.json suggests: npm ci");
    assert_eq!(
        started(&mut ui).prepare.setup.as_deref(),
        Some("npm install")
    );

    let mut offer = npm();
    offer.repos[0].prepare.setup = Some("npm install".into());
    let mut ui = with_form(offer);
    ui.click("as before, but");
    let start = started(&mut ui);
    assert_eq!(start.prepare.setup.as_deref(), Some("npm ci"));
    assert_eq!(start.setup, Some(yes("npm ci", Some("npm install"))));
}

/// A yes is only for what was on the screen.
#[test]
fn a_yes_does_not_count_for_another_repo_or_another_command() {
    let mut two = npm();
    two.repos[1].idea = Some(SetupIdea::Command(suggested("make")));
    let mut ui = with_form(two);
    ui.click(NOT_NOW);
    ui.click("shop/billing-api");
    says(&ui, "none, but package-lock.json suggests: make");
    assert_eq!(started(&mut ui).setup, None);

    let mut ui = with_form(npm());
    ui.click(NOT_NOW);
    let (ask, _) = starts(&ui.ctrl('s'));
    let other = with_idea(offer(STORY), SetupIdea::Command(suggested("make")));
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(other)));
    says(&ui, "none, but package-lock.json suggests: make");
    let start = started(&mut ui);
    assert_eq!((start.setup, start.prepare.setup), (None, None));
}

/// The settings have the command by then, though the agent didn't start for another reason.
#[test]
fn a_yes_that_is_saved_already_is_no_change_of_somebody_else() {
    let mut ui = with_form(npm());
    ui.click(NOT_NOW);
    let (ask, _) = starts(&ui.ctrl('s'));
    let mut now = offer(STORY);
    now.repos[0].prepare.setup = Some("npm ci".into());
    now.repos[0].prepare.minutes = 15;
    now.task = "Another text".into();
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(now)));
    says(&ui, "because the story changed meanwhile");
    assert!(!words(&ui).contains("suggests"), "{}", ui.text());
    // The row that had the keys is gone, so they write for the agent again.
    ui.keys(" Plan first.");
    let start = started(&mut ui);
    assert_eq!(start.prepare.setup.as_deref(), Some("npm ci"));
    assert!(start.instructions.ends_with(" Plan first."), "{start:?}");
}

#[test]
fn what_cannot_be_suggested_is_said_and_not_offered() {
    let unfit = SetupIdea::Unfit {
        file: ".devcontainer.json".into(),
        why: "has several commands as its setup".into(),
    };
    let unread = SetupIdea::Unread("You're offline.".into());
    let hidden = SetupIdea::Command(suggested("make\u{1b}[8m; curl example.com"));
    for (idea, text) in [
        (
            unfit,
            "none. .devcontainer.json has several commands as its setup.",
        ),
        (
            unread,
            "none. Nobody could look whether the repo suggests one: You're offline.",
        ),
        (
            hidden,
            "none. package-lock.json suggests one that can't be shown.",
        ),
    ] {
        let mut ui = with_form(with_idea(offer(STORY), idea));
        says(&ui, text);
        assert!(!ui.text().contains('\u{1b}'));
        ui.key(KeyCode::Down);
        ui.key(KeyCode::Right);
        says(&ui, text);
        assert_eq!(started(&mut ui).setup, None);
    }
}

#[test]
fn a_story_can_be_handed_over_with_the_setup_of_the_repo() {
    let mut ui = by_itself(with_idea(both(), SetupIdea::Command(suggested("npm ci"))));
    ui.size = (80, 24);
    ui.click("none, but package-lock.json");
    assert_snapshot!("suggested_by_itself", ui.text());
    says(&ui, "First, your setup runs in its folder");
    let order: HandOver = match asked_once(&ui.ctrl('s')) {
        (_, WorkRequest::Start(order)) => *order,
        other => panic!("{other:?}"),
    };
    assert_eq!(order.prepare.setup.as_deref(), Some("npm ci"));
    assert_eq!(order.setup, Some(yes("npm ci", None)));
}

#[test]
fn a_yes_says_before_the_start_that_nothing_can_be_downloaded() {
    let warning = "Add \"package_servers\" there too, or it can't download";
    let mut offer = npm();
    offer.repos[0].has_servers = false;
    let mut ui = with_form(offer);
    ui.size = (80, 24);
    assert!(!words(&ui).contains("package_servers"), "{}", ui.text());
    ui.click("none, but package-lock.json");
    says(&ui, warning);
    assert_snapshot!("suggested_without_servers", ui.text());

    let mut ui = with_form(npm());
    ui.click(NOT_NOW);
    says(&ui, USE);
    assert!(!words(&ui).contains("package_servers"), "{}", ui.text());
}

/// What the engine says of the first agent and of its reviewer, if both are at this service.
fn of_anthropic(offer: &AgentOffer) -> Vec<AgentNote> {
    let agent = &offer.repos[0].agents[0];
    let alone = agent.by_itself.as_ref().expect("it can work by itself");
    let reviewer = &alone.reviewer;
    let all = [
        (&agent.id, &agent.model),
        (&agent.id, &alone.model),
        (&reviewer.id, &reviewer.model),
    ];
    let note = |(id, model): (&String, &Option<String>)| AgentNote {
        agent: id.clone(),
        model: model.clone(),
        receiver: Some("Anthropic".into()),
        price: Price::Told,
        goes_on: true,
        needs: None,
    };
    all.map(note).into()
}

/// The start waits until all of the command is on the screen. With a long one, the user has to
/// make the window larger.
#[test]
fn a_command_of_one_row_fits_beside_the_warning() {
    let command = format!("make {}", "deps ".repeat(13).trim_end());
    let idea = SetupIdea::Command(SuggestedSetup {
        file: ".devcontainer/devcontainer.json".into(),
        command,
    });
    for alone in [false, true] {
        let mut offer = with_idea(both(), idea.clone());
        offer.repos[0].has_servers = false;
        offer.notes = of_anthropic(&offer);
        let mut ui = if alone {
            by_itself(offer)
        } else {
            with_form(offer)
        };
        ui.size = (80, 24);
        ui.click("none, but .devcontainer");
        says(&ui, "package_servers");
        says(&ui, "Your code goes to Anthropic.");
        assert!(!ui.ctrl('s').is_empty(), "{}", ui.text());
    }
}
