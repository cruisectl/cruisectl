//! The question whether an agent may see the code of a repo, on the form before the start.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use cruisectl::domain::{
    AgentAnswer, AgentNote, AgentOffer, AgentRequest, AgentToAllow, AgentYes, LocalNote,
    LostStories, Price, RepoToAllow, StoryKey,
};
use cruisectl::ui::app::Effect;
use insta::assert_snapshot;

use super::starting::*;
use super::starting_care::needs_login;
use super::support::*;

const PAY: &str = "shop/billing-api";
const WEB: &str = "shop/web-shop";
const NONE_YET: &str = "none may see this repo yet";
const TOO_SOON: &str = "That key came too soon. Press Ctrl+s again.";
const NOTHING_CHANGED: &str = "Nothing was changed, because";

fn to_allow(id: &str, name: &str) -> AgentToAllow {
    AgentToAllow {
        id: id.into(),
        name: name.into(),
        model: None,
        why_not: None,
        loses: Vec::new(),
        leaves_none: Vec::new(),
        takes_out: Vec::new(),
    }
}

fn note(id: &str, model: Option<&str>, receiver: Option<&str>) -> AgentNote {
    AgentNote {
        agent: id.into(),
        model: model.map(Into::into),
        receiver: receiver.map(Into::into),
        price: Price::Told,
        goes_on: true,
        needs: None,
    }
}

fn question(repo: &str) -> RepoToAllow {
    let copilot = AgentToAllow {
        why_not: Some("It can't start yet.".into()),
        ..to_allow("copilot", "GitHub Copilot CLI")
    };
    RepoToAllow {
        repo: repo.into(),
        folders: vec!["~/work/shop".into()],
        agents: vec![
            to_allow("claude", "Claude Code"),
            to_allow("codex", "Codex"),
            copilot,
        ],
    }
}

/// The settings allow no agent in the first repo, and one in the second one.
fn closed() -> AgentOffer {
    let mut offer = offer(STORY);
    offer.repos[0].agents.clear();
    offer.to_allow = vec![question(PAY)];
    offer.notes = vec![
        note("claude", None, Some("Anthropic")),
        note("codex", None, Some("OpenAI")),
    ];
    offer
}

/// Only the repo in which none may work.
fn only_closed() -> AgentOffer {
    let mut offer = closed();
    offer.repos.truncate(1);
    offer
}

/// After the user has gone to Claude Code.
fn at_claude(offer: AgentOffer) -> Ui {
    let mut ui = with_form(offer);
    ui.click(NONE_YET);
    says(&ui, "Claude Code (1 of 3)");
    ui
}

fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '\n'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn says(ui: &Ui, text: &str) {
    assert!(words(ui).contains(text), "{text}\n{}", ui.text());
}

#[track_caller]
fn says_not(ui: &Ui, text: &str) {
    assert!(!words(ui).contains(text), "{text}\n{}", ui.text());
}

#[track_caller]
fn allows(effects: &[Effect]) -> (u64, AgentYes) {
    match asked(effects) {
        (ask, AgentRequest::Allow(yes)) => (ask, *yes),
        other => panic!("{other:?}"),
    }
}

/// With Claude Code in the settings.
fn open() -> AgentOffer {
    let mut open = offer(STORY);
    open.notes = closed().notes;
    open
}

fn ctrl_s() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)
}

#[test]
fn no_answer_is_chosen_beforehand() {
    let mut ui = with_form(only_closed());
    ui.size = (80, 24);
    assert_snapshot!("allowing_none_yet", ui.text());
    says(&ui, NONE_YET);
    assert!(!ui.shows("Ctrl+s"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    // No key is silent.
    says(&ui, "Choose an agent first");
    ui.key(KeyCode::Right);
    says_not(&ui, "Choose an agent first");
}

/// The text of the user isn't on the screen then, so nobody would see where it went.
#[test]
fn a_pasted_text_goes_nowhere_while_the_question_is_open() {
    let mut ui = with_form(only_closed());
    let before = ui.text();
    assert_eq!(ui.app.on_paste("PASTED"), []);
    assert_eq!(ui.text(), before);
}

#[test]
fn the_question_says_who_gets_what_and_a_yes_sends_exactly_that() {
    let mut offer = only_closed();
    let lost = |program: &str, projects: &[&str]| LostStories {
        program: program.into(),
        projects: projects.iter().map(ToString::to_string).collect(),
    };
    let claude = &mut offer.to_allow[0].agents[0];
    claude.loses = vec![
        lost("GitHub Copilot CLI", &["PAY"]),
        lost("Codex", &["PAY"]),
        lost("OpenCode", &["PAY", "OPS"]),
    ];
    claude.leaves_none = vec!["OPS".into()];
    claude.takes_out = vec!["PAY".into()];
    offer.notes[0].needs = Some("Claude Code needs its login for agents first.".into());
    offer.to_allow[0].folders.push("~/copies/shop".into());
    let seen = offer.to_allow[0].clone();
    let mut ui = at_claude(offer);
    ui.size = (80, 40);
    says(&ui, "Claude Code needs its login for agents first.");
    // The form says that again before the start, so it is left out here if there is no room.
    ui.size = (80, 24);
    assert_snapshot!("allowing_claude", ui.text());
    for text in [
        "May Claude Code see the code of shop/billing-api?",
        "goes to Anthropic",
        "~/work/shop and ~/copies/shop",
        "GitHub Copilot CLI and Codex then can't write or check stories of PAY any more.",
        "OpenCode then can't write or check stories of PAY and OPS any more.",
        "No program is left then for stories of OPS.",
        "Another repo keeps the stories of PAY on this computer.",
    ] {
        says(&ui, text);
    }
    let (_, yes) = allows(&ui.ctrl('s'));
    let wanted = AgentYes {
        story: StoryKey(STORY.into()),
        seen,
        agent: "claude".into(),
        model: None,
    };
    assert_eq!(yes, wanted);
    says(&ui, "Saving it in your settings.");
    assert_eq!(ui.ctrl('s'), [], "only once");
}

#[test]
fn after_a_yes_the_form_goes_on_with_what_the_user_wrote() {
    // They write for another repo first.
    let mut ui = with_form(closed());
    ui.key(KeyCode::Right);
    ui.click("Don't push.");
    ui.key(KeyCode::End);
    ui.keys(" Plan first.");
    ui.click("goes from To Do to In Progress");
    ui.click(WEB);
    ui.click(NONE_YET);
    let (ask, _) = allows(&ui.ctrl('s'));
    let mut now = open();
    now.repos[0].agents.insert(0, agent("codex", "Codex", None));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(now)));
    says(&ui, "Claude Code may see shop/billing-api now.");
    says(&ui, "stays in To Do");
    // A key on its way was meant for the question.
    assert_eq!(ui.key_after(100, KeyCode::Null), []);
    let (_, start) = starts(&ui.ctrl('s'));
    assert_eq!((&*start.repo, &*start.agent), (PAY, "claude"));
    assert!(start.instructions.ends_with(" Plan first."), "{start:?}");
}

/// The same key starts the agent.
#[test]
fn a_second_press_does_not_start_the_agent_unseen() {
    let mut ui = at_claude(only_closed());
    let (ask, _) = allows(&ui.ctrl('s'));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(open())));
    let later = now() + Duration::from_secs(10);
    ui.buffer_at(later);
    let soon = later + Duration::from_millis(100);
    assert_eq!(ui.app.on_key(ctrl_s(), soon), []);
    says(&ui, TOO_SOON);
    starts(&ui.app.on_key(ctrl_s(), later + Duration::from_secs(1)));
}

/// Some keyboards wait almost a second before they repeat a key.
#[test]
fn one_long_press_never_allows_and_starts() {
    let other_question = || {
        let mut now = only_closed();
        now.repos[0].agents = open().repos[0].agents.clone();
        AgentAnswer::Changed(Box::new(now))
    };
    for first_repeat in [0, 250, 500, 900] {
        for answered in [AgentAnswer::Offer(Box::new(open())), other_question()] {
            let mut ui = at_claude(only_closed());
            let (ask, _) = allows(&ui.ctrl('s'));
            answer(&mut ui, ask, answered);
            let later = now() + Duration::from_secs(10);
            ui.buffer_at(later);
            for at in (first_repeat..5_000).step_by(33) {
                let at = later + Duration::from_millis(at);
                assert_eq!(ui.app.on_key(ctrl_s(), at), [], "{first_repeat} {at}");
                ui.buffer_at(at);
            }
            // They let go of it.
            starts(&ui.app.on_key(ctrl_s(), later + Duration::from_secs(6)));
        }
    }
}

/// The yes goes into the settings. It could have been held since long before the question.
#[test]
fn a_held_key_allows_nothing() {
    let mut ui = at_claude(only_closed());
    ui.buffer();
    let later = now() + Duration::from_secs(5);
    let held = KeyEvent {
        kind: KeyEventKind::Repeat,
        ..ctrl_s()
    };
    assert_eq!(ui.app.on_key(held, later), []);
    allows(&ui.app.on_key(ctrl_s(), later));
}

#[test]
fn a_yes_right_after_the_form_came_up_does_not_count() {
    let mut ui = at_claude(only_closed());
    ui.buffer();
    let soon = now() + Duration::from_millis(100);
    assert_eq!(ui.app.on_key(ctrl_s(), soon), []);
    says(&ui, TOO_SOON);
    allows(&ui.ctrl('s'));
}

/// The arrow and the yes can come at once, before anything is drawn.
#[test]
fn a_yes_only_counts_for_a_question_that_was_on_the_screen() {
    let mut both = closed();
    both.repos[1].agents.clear();
    both.to_allow.push(question(WEB));
    let to_agent = |ui: &mut Ui| {
        ui.click(NONE_YET);
        ui.blind_key(KeyCode::Right);
    };
    // The cursor stays at the repo, and the other one has the same choices.
    let to_repo = |ui: &mut Ui| {
        ui.blind_key(KeyCode::Right);
        ui.blind_key(KeyCode::Tab);
        ui.blind_key(KeyCode::Right);
    };
    let by_mouse = |ui: &mut Ui| {
        ui.click(NONE_YET);
    };
    let ways: [&dyn Fn(&mut Ui); 3] = [&to_agent, &to_repo, &by_mouse];
    for (at, choose) in ways.into_iter().enumerate() {
        let mut ui = with_form(both.clone());
        ui.buffer();
        choose(&mut ui);
        let later = now() + Duration::from_secs(10);
        assert_eq!(ui.app.on_key(ctrl_s(), later), [], "{at}: not seen");
        ui.buffer_at(later);
        // Each one that comes too early puts it off.
        for soon in [300, 600] {
            let soon = later + Duration::from_millis(soon);
            assert_eq!(ui.app.on_key(ctrl_s(), soon), [], "{at}: not read");
        }
        allows(&ui.app.on_key(ctrl_s(), later + Duration::from_secs(1)));
    }
}

/// Nobody has to wait between two agents.
#[test]
fn the_arrows_can_be_pressed_as_fast_as_the_user_likes() {
    let mut ui = with_form(only_closed());
    ui.buffer();
    ui.blind_key(KeyCode::Right);
    ui.blind_key(KeyCode::Right);
    says(&ui, "Codex (2 of 3)");
}

/// The words for the agent aren't on the screen then.
#[test]
fn the_editor_does_not_open_at_the_question() {
    let mut ui = at_claude(only_closed());
    for key in ['e', 'f', 'y'] {
        assert_eq!(ui.ctrl(key), [], "{key}");
    }
    says(&ui, "May Claude Code see the code of shop/billing-api?");
}

#[test]
fn without_the_engine_nothing_is_allowed() {
    let mut ui = at_claude(only_closed());
    ui.app.on_disconnect();
    assert_eq!(ui.ctrl('s'), []);
    says_not(&ui, "Saving it in your settings.");
    says(&ui, "May Claude Code see the code of shop/billing-api?");
}

/// An answer to a yes on a form that was closed since.
#[test]
fn an_older_answer_does_not_touch_the_next_form() {
    let mut ui = at_claude(only_closed());
    let (older, _) = allows(&ui.ctrl('s'));
    ui.key(ESC);
    let (ask, _) = asked(&ui.keys("s"));
    answer(&mut ui, older, AgentAnswer::Offer(Box::new(open())));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(open())));
    starts(&ui.ctrl('s'));
}

/// The command for it is about an agent in the other repo.
#[test]
fn a_missing_login_elsewhere_is_no_part_of_the_question() {
    let mut ui = with_form(closed());
    ui.key(KeyCode::Right);
    let (ask, _) = starts(&ui.ctrl('s'));
    answer(&mut ui, ask, needs_login());
    says(&ui, "There is no login for agents yet.");
    ui.click(WEB);
    ui.click(NONE_YET);
    says_not(&ui, "There is no login for agents yet.");
    allows(&ui.ctrl('s'));
}

#[test]
fn esc_changes_nothing_and_the_next_s_asks_again() {
    let mut ui = at_claude(only_closed());
    assert_eq!(ui.key(ESC), []);
    says(&ui, "No agent has started.");
    let (ask, request) = asked(&ui.keys("s"));
    assert_eq!(request, AgentRequest::Look(StoryKey(STORY.into())));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(only_closed())));
    says(&ui, NONE_YET);
}

#[test]
fn each_repo_is_asked_on_its_own() {
    let mut both = closed();
    both.repos[1].agents.clear();
    both.to_allow.push(question(WEB));
    let mut ui = with_form(both);
    ui.click(NONE_YET);
    ui.click(PAY);
    says(&ui, "shop/web-shop (2 of 2)");
    says(&ui, NONE_YET);
    ui.click(NONE_YET);
    assert_eq!(allows(&ui.ctrl('s')).1.seen, question(WEB));
}

#[test]
fn where_an_agent_may_work_nobody_is_asked() {
    let mut ui = with_form(closed());
    ui.key(KeyCode::Right);
    says(&ui, "Claude Code, model opus (1 of 2)");
    says_not(&ui, NONE_YET);
    starts(&ui.ctrl('s'));
    let mut allowed = open();
    allowed.to_allow = vec![question(PAY)];
    starts(&with_form(allowed).ctrl('s'));
    // Or if the engine has nothing to ask.
    let mut offer = only_closed();
    offer.to_allow.clear();
    let ui = with_form(offer);
    says(&ui, "Your settings allow no agent there.");
}

#[test]
fn an_agent_that_can_not_start_can_not_be_allowed() {
    let mut ui = with_form(only_closed());
    ui.key(KeyCode::Left);
    says(&ui, "GitHub Copilot CLI (3 of 3)");
    says(&ui, "It can't start yet.");
    says_not(&ui, "May GitHub Copilot CLI see");
    assert!(!ui.shows("Ctrl+s"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    // Once around, there is no answer again.
    ui.key(KeyCode::Right);
    says(&ui, NONE_YET);
}

#[test]
fn it_works_with_the_mouse() {
    let mut ui = with_form(only_closed());
    ui.click(NONE_YET);
    says(&ui, "goes to Anthropic");
    ui.click("Claude Code (1 of 3)");
    says(&ui, "goes to OpenAI");
    let (_, yes) = allows(&ui.click("Allow it"));
    assert_eq!(yes.agent, "codex");
}

#[test]
fn the_question_also_says_why_this_repo_comes_first() {
    let mut offer = closed();
    let why = "The title names shop/billing-api. Your settings have shop/web-shop first for PAY.";
    offer.repos[0].why_first = Some(why.into());
    let mut ui = at_claude(offer);
    says(&ui, why);
    says(&ui, "May Claude Code see the code of shop/billing-api?");
    ui.click(PAY);
    says_not(&ui, "The title names");
}

/// All of it has to be there, since the user agrees to it.
#[test]
fn a_question_that_does_not_fit_takes_no_yes() {
    let mut offer = only_closed();
    let folders = (1..=20).map(|copy| format!("~/work/copies/of/the/shop/for/customer-{copy}"));
    offer.to_allow[0].folders = folders.collect();
    let mut ui = with_form(offer);
    ui.click(NONE_YET);
    says(&ui, "Make the window larger");
    assert!(!ui.shows("Allow it"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    ui.size = (160, 45);
    says(&ui, "for/customer-19 and ~/work");
    allows(&ui.ctrl('s'));
}

#[test]
fn a_yes_to_an_older_question_shows_the_new_one() {
    let mut ui = at_claude(only_closed());
    let (ask, _) = allows(&ui.ctrl('s'));
    let mut now = only_closed();
    now.to_allow[0].folders.push("~/copies/shop".into());
    answer(&mut ui, ask, AgentAnswer::Changed(Box::new(now.clone())));
    says(&ui, NOTHING_CHANGED);
    says(&ui, NONE_YET);
    ui.click(NONE_YET);
    assert_eq!(allows(&ui.ctrl('s')).1.seen, now.to_allow[0]);
}

#[test]
fn the_line_to_add_can_be_read_in_a_small_window() {
    let mut ui = at_claude(only_closed());
    let (ask, _) = allows(&ui.ctrl('s'));
    let long = "Could not change /home/robin/.config/cruisectl/config.toml, since it can't be \
                written. Nothing was changed. Write this into the entry of each of these folders \
                yourself: ~/work/shop, ~/copies/shop, ~/other/copies/of/the/shop.";
    let line = "agents = [\"claude\"]";
    let why = format!("{long}\n{line}");
    answer(&mut ui, ask, AgentAnswer::Failed(why));
    ui.size = (80, 24);
    shows_both(&ui, long, line);
    // It can be tried again.
    allows(&ui.ctrl('s'));

    // Without room for both, the question gives way.
    let mut offer = only_closed();
    offer.to_allow[0].agents[0].loses = (0..9)
        .map(|at| LostStories {
            program: format!("Program {at}"),
            projects: vec![format!("PAY{at}")],
        })
        .collect();
    let mut ui = with_form(offer);
    ui.size = (120, 50);
    ui.click(NONE_YET);
    let (ask, _) = allows(&ui.ctrl('s'));
    answer(&mut ui, ask, AgentAnswer::Failed(format!("{long}\n{line}")));
    ui.size = (80, 24);
    shows_both(&ui, long, line);
    says_not(&ui, "May Claude Code see");
    assert_eq!(ui.ctrl('s'), [], "not without the question");
}

/// The line in a row of its own.
#[track_caller]
fn shows_both(ui: &Ui, text: &str, line: &str) {
    says(ui, text);
    let mut rows = ui.lines().into_iter();
    let row = rows.find(|row| row.contains("agents ="));
    let row = row.unwrap_or_else(|| panic!("{}", ui.text()));
    assert_eq!(row.replace('│', "").trim(), line);
}

#[test]
fn a_model_on_this_computer_is_named_as_one() {
    let model = "ollama/qwen3:8b";
    let mut offer = only_closed();
    offer.to_allow[0].agents[0] = AgentToAllow {
        model: Some(model.into()),
        ..to_allow("opencode", "OpenCode")
    };
    offer.notes.push(note("opencode", Some(model), None));
    let local = LocalNote {
        agent: "opencode".into(),
        model: model.into(),
        is_here: true,
        is_elsewhere: false,
        warning: Some("It is weak.".into()),
        advice: Some("Take a larger one.".into()),
    };
    offer.local = vec![local.clone()];
    let mut ui = with_form(offer.clone());
    ui.click(NONE_YET);
    says(&ui, "OpenCode, model ollama/qwen3:8b (1 of 3)");
    says(&ui, "cruisectl sends none of that to an AI service");
    says(&ui, "It is weak. Take a larger one.");
    assert_eq!(allows(&ui.ctrl('s')).1.model.as_deref(), Some(model));

    // Nobody knows where it runs.
    offer.local = vec![LocalNote {
        is_here: false,
        warning: Some("Ollama doesn't answer.".into()),
        advice: None,
        ..local
    }];
    let mut ui = with_form(offer);
    ui.click(NONE_YET);
    says_not(&ui, "sends none of that");
    says(&ui, "Nobody can say where its model runs");
    says(&ui, "Ollama doesn't answer.");
    allows(&ui.ctrl('s'));
}

/// The agent wouldn't start with it.
#[test]
fn a_model_of_ollama_on_the_internet_can_not_be_allowed() {
    let model = "ollama/gpt-oss:120b-cloud";
    let mut offer = only_closed();
    offer.to_allow[0].agents[0] = AgentToAllow {
        model: Some(model.into()),
        ..to_allow("opencode", "OpenCode")
    };
    offer.notes.push(note("opencode", Some(model), None));
    let why = "gpt-oss:120b-cloud runs at ollama.com and not on this computer.";
    offer.local = vec![LocalNote {
        agent: "opencode".into(),
        model: model.into(),
        is_here: false,
        is_elsewhere: true,
        warning: Some(why.into()),
        advice: None,
    }];
    let mut ui = with_form(offer);
    ui.click(NONE_YET);
    says(&ui, why);
    says_not(&ui, "Nobody can say");
    says_not(&ui, "May OpenCode see");
    assert!(!ui.shows("Allow it"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
}

/// The settings can change although the form is gone.
#[test]
fn after_the_form_is_closed_the_user_still_hears_what_became_of_the_yes() {
    let ended = |answered: Option<AgentAnswer>| {
        let mut ui = at_claude(only_closed());
        let (ask, _) = allows(&ui.ctrl('s'));
        ui.key(ESC);
        says(&ui, "Your settings are still being changed.");
        match answered {
            Some(answered) => answer(&mut ui, ask, answered),
            None => ui.app.on_disconnect(),
        }
        ui
    };
    let ui = ended(Some(AgentAnswer::Offer(Box::new(open()))));
    says(&ui, "Claude Code may see shop/billing-api now.");
    let ui = ended(Some(AgentAnswer::Changed(Box::new(only_closed()))));
    says(&ui, "Claude Code may not see shop/billing-api yet, because");
    // Another window has allowed one meanwhile, the same or another one.
    let ui = ended(Some(AgentAnswer::Changed(Box::new(open()))));
    says(&ui, "Claude Code may see shop/billing-api now.");
    let mut other = open();
    other.repos[0].agents = vec![agent("codex", "Codex", None)];
    let ui = ended(Some(AgentAnswer::Changed(Box::new(other))));
    says(&ui, "Claude Code may not see shop/billing-api yet, because");
    let ui = ended(Some(AgentAnswer::Failed("The disk is full.".into())));
    says(&ui, "The disk is full.");
    let ui = ended(None);
    says(
        &ui,
        "It's unclear whether Claude Code may see shop/billing-api now.",
    );
}

/// Names come from the settings, but a repo can have written into them.
#[test]
fn nothing_in_the_question_changes_the_terminal() {
    let mut offer = only_closed();
    offer.to_allow[0].folders = vec!["~/work\u{1b}[31m/shop\u{202e}".into()];
    offer.to_allow[0].agents[0].takes_out = vec!["P\u{1b}[8mAY".into()];
    offer.to_allow[0].agents[0].loses = vec![LostStories {
        program: "Codex\u{1b}[8m".into(),
        projects: vec!["O\u{202e}PS".into()],
    }];
    let ui = at_claude(offer);
    let text = ui.text();
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text}");
    says(&ui, "~/work[31m/shop");
}
