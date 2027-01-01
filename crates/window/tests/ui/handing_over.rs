//! Handing a story over to an agent that works by itself, on the form for its start.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::work::{HandOver, OwnWords, Phase, WorkRequest};
use cruisectl::domain::{
    AgentAnswer, AgentNote, AgentOffer, Alone, BoardId, ByItself, CopiedFile, JiraAccount,
    LocalNote, Preparing, Price, RepoChecks, Reviewer, Snapshot, StoryKey,
};
use cruisectl::protocol::{ActionOutcome, ToUi};
use cruisectl::ui::editor::Edited;
use insta::assert_snapshot;

use super::detail_support::show;
use super::starting::{
    STORY, after_a_move, alone, answer, asked, form, is_act, offer, offers_agent, on_story_of,
    starts, with_form,
};
use super::starting_care::{LEFT, needs_fresh, needs_login};
use super::support::*;
use super::works_support::{asked_for, asked_once, one, token};

const LIVE: &str = "in a terminal, with you";
const BY_ITSELF: &str = "by itself, and asks you when it needs you";

/// Stories can be handed over.
pub fn both() -> AgentOffer {
    AgentOffer {
        by_itself: Some(ByItself {
            hours: 4,
            dollars: 20,
            million_tokens: 30,
        }),
        ..offer(STORY)
    }
}

/// The user has chosen that the agent works by itself.
pub fn by_itself(offer: AgentOffer) -> Ui {
    let mut ui = with_form(offer);
    ui.click(LIVE);
    assert!(ui.shows(BY_ITSELF), "{}", ui.text());
    ui
}

/// From an agent that works by itself, past the one without planned checks.
fn back_to_terminal(ui: &mut Ui) {
    ui.click(BY_ITSELF);
    ui.click(NO_CHECKS);
    assert!(ui.shows(LIVE), "{}", ui.text());
}

#[track_caller]
fn hands_over(ui: &mut Ui) -> (u64, HandOver) {
    match asked_once(&ui.ctrl('s')) {
        (id, WorkRequest::Start(order)) => (id, *order),
        other => panic!("{other:?}"),
    }
}

fn words(ui: &Ui) -> String {
    let rows = ui.lines();
    let rows = rows.iter().map(|row| row.trim_matches([' ', '│']));
    rows.collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn says(ui: &Ui, text: &str) {
    assert!(words(ui).contains(text), "{text}\n{}", ui.text());
}

/// The moves of stories that the app sends now.
fn moves(ui: &mut Ui) -> usize {
    let effects = ui.app.on_tick(now());
    effects.iter().filter(|effect| is_act(effect)).count()
}

#[test]
fn how_a_story_is_handed_over() {
    for (columns, rows) in [(80, 24), (160, 45)] {
        let mut ui = by_itself(both());
        ui.size = (columns, rows);
        let name = format!("by_itself_{columns}x{rows}");
        assert_snapshot!(name, ui.text());
    }
}

#[test]
fn the_user_sees_the_setup_and_each_copied_file_before_they_hand_a_story_over() {
    let mut offer = both();
    offer.repos[0].prepare = Preparing {
        setup: Some("npm ci".into()),
        minutes: 15,
        files: vec![CopiedFile {
            path: ".env.test".into(),
            may_be_secret: true,
        }],
        tries_app: false,
    };
    let mut ui = by_itself(offer.clone());
    assert_snapshot!(ui.text());
    hands_over(&mut ui);

    // Nobody agrees to what they can't read.
    offer.repos[0].prepare.files = (1..=60)
        .map(|at| CopiedFile {
            path: format!("config/number-{at}.toml"),
            may_be_secret: false,
        })
        .collect();
    let mut ui = with_form(offer);
    ui.size = (160, 45);
    ui.click(LIVE);
    assert!(ui.shows(BY_ITSELF), "{}", ui.text());
    assert!(ui.shows("config/number-60.toml"), "{}", ui.text());
    ui.size = (80, 24);
    assert!(ui.shows("Make the window larger"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
}

#[test]
fn nobody_sees_a_choice_that_cant_be_made() {
    let ui = form();
    assert!(!ui.shows(LIVE), "{}", ui.text());
    assert!(!ui.shows("by itself"), "{}", ui.text());
}

/// The one that costs more has to be chosen.
#[test]
fn an_agent_works_with_the_user_unless_they_choose_otherwise() {
    let mut ui = with_form(both());
    assert!(ui.shows(LIVE), "{}", ui.text());
    starts(&ui.ctrl('s'));
}

#[test]
fn a_story_is_handed_over_as_the_user_has_seen_and_chosen_it() {
    let s = snapshot();
    let mut offer = both();
    offer.repos[1].agents[0].by_itself = Ok(alone(Some("sonnet")));
    let prepare = Preparing {
        setup: Some("npm ci".into()),
        minutes: 7,
        files: Vec::new(),
        tries_app: false,
    };
    offer.repos[1].prepare = prepare.clone();
    offer.repos[1].opened = Some("Others in your network may reach it.".into());
    let mut ui = with_form(offer.clone());
    // To the other repo, and then to the choice of how it works.
    ui.key(KeyCode::Right);
    ui.key(KeyCode::Down);
    ui.key(KeyCode::Down);
    ui.key(KeyCode::Right);
    says(&ui, "Claude Code, model sonnet");

    let (id, order) = hands_over(&mut ui);

    let wanted = HandOver {
        story: StoryKey(STORY.into()),
        account: s.account.clone(),
        me: s.github_me.as_ref().map(|me| me.id.clone()),
        repo: "shop/web-shop".into(),
        agent: Some("claude".into()),
        model: Some("sonnet".into()),
        branch: offer.repos[1].branch.clone().expect("a branch"),
        reviewer: alone(None).reviewer,
        words: None,
        asks_copilot: true,
        plans_checks: true,
        only_here: false,
        prepare: prepare.clone(),
        setup: None,
        opened: offer.repos[1].opened.clone(),
    };
    assert!(wanted.opened.is_some());
    assert!(wanted.me.is_some());
    assert_eq!(order, wanted);
    assert!(ui.shows("Handing it over."), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), [], "only once");

    let done = ActionOutcome::Done(format!("{STORY} is handed to claude."));
    ui.app.on_message(outcome(id, done));
    says(
        &ui,
        "PAY-155 is handed to claude. :queue shows how far it is.",
    );
    assert!(!ui.shows(BY_ITSELF), "{}", ui.text());
}

#[test]
fn the_user_sees_how_far_it_goes_by_itself() {
    let mut ui = by_itself(both());
    says(&ui, "after 4 hours or $20");
    says(&ui, "On GitHub, it acts as Alex");
    assert!(!words(&ui).contains("no test command"), "{}", ui.text());

    ui.click("shop/billing-api");
    says(&ui, "Without a test command in your settings");
}

/// It sees the code and costs money too.
#[test]
fn the_agent_that_reviews_is_named() {
    let ui = by_itself(both());
    says(
        &ui,
        "Then a second agent reviews it: OpenCode, model openai/gpt-5.",
    );

    let mut offer = both();
    let mut other = alone(None);
    other.reviewer.name = "\u{1b}[31m\u{202e}Bad".into();
    other.reviewer.model = None;
    offer.repos[0].agents[0].by_itself = Ok(other);
    let ui = by_itself(offer);
    says(&ui, "a second agent reviews it: [31mBad.");
}

/// Each review can cost money, so nobody gets one without having read that.
#[test]
fn the_user_sees_that_copilot_is_asked_before_they_hand_a_story_over() {
    let text = "Copilot does too, and each of its reviews can cost money.";
    let mut ui = by_itself(both());
    assert!(!words(&ui).contains("Copilot"), "{}", ui.text());
    assert!(!hands_over(&mut ui).1.asks_copilot);

    let mut offer = both();
    offer.repos[0].asks_copilot = true;
    let mut ui = with_form(offer.clone());
    assert!(!words(&ui).contains("Copilot"), "nobody asks it there");
    ui.click(LIVE);
    says(&ui, text);
    assert!(hands_over(&mut ui).1.asks_copilot);
}

const NO_CHECKS: &str = "by itself, without planned checks, for small stories";
const WITH_CHECKS: &str = "by itself, with planned checks";
const WITHOUT: &str = "Without planned checks, the agents don't agree first on how to check each \
    criterion. The tests and the review stay the same.";

/// For a small story, planning them takes longer than it helps.
#[test]
fn the_user_can_hand_a_story_over_without_planned_checks() {
    let mut ui = by_itself(both());
    ui.click(BY_ITSELF);
    says(&ui, NO_CHECKS);
    assert!(!hands_over(&mut ui).1.plans_checks);

    let mut ui = by_itself(both());
    assert!(hands_over(&mut ui).1.plans_checks);
}

#[test]
fn the_keys_go_through_all_ways_to_work_in_both_directions() {
    let mut ui = with_form(both());
    ui.key(KeyCode::Down);
    for way in [BY_ITSELF, NO_CHECKS, LIVE] {
        ui.key(KeyCode::Right);
        says(&ui, way);
    }
    for way in [NO_CHECKS, BY_ITSELF, LIVE] {
        ui.key(KeyCode::Left);
        says(&ui, way);
    }
}

/// Without that, it would read as if nobody tested the story.
#[test]
fn the_form_says_what_is_left_out_without_planned_checks() {
    let mut ui = by_itself(both());
    ui.size = (100, 40);
    assert!(!words(&ui).contains("agree first"), "{}", ui.text());
    ui.click(BY_ITSELF);
    assert!(words(&ui).contains(WITHOUT), "{}", ui.text());

    // The terminal has no plan at all.
    ui.click(NO_CHECKS);
    assert!(!words(&ui).contains("agree first"), "{}", ui.text());
}

/// It is no reason to ask for a larger window. A long branch takes the room here.
#[test]
fn a_small_window_leaves_out_what_the_choice_means() {
    let (mut told, mut silent) = (0, 0);
    for length in (0..900).step_by(60) {
        let mut offer = both();
        offer.repos[0].branch = Ok(format!("feat/{}", "x".repeat(length)));
        let mut planned = with_form(offer);
        planned.size = (80, 60);
        planned.click(LIVE);
        planned.size = (80, 24);
        let does_start = planned.shows("Ctrl+s");

        let mut without = planned;
        without.size = (80, 60);
        without.click(BY_ITSELF);
        without.size = (80, 24);
        let text = without.text();
        assert_eq!(without.shows("Ctrl+s"), does_start, "{length}: {text}");
        if does_start {
            assert!(without.shows(NO_CHECKS), "{length}: {text}");
            let is_told = words(&without).contains(WITHOUT);
            told += usize::from(is_told);
            silent += usize::from(!is_told);
        }
    }
    assert!(told > 0 && silent > 0, "{told} {silent}");
}

/// So the settings only decide what comes first.
#[test]
fn a_repo_without_planned_checks_still_offers_them_for_one_story() {
    let mut offer = both();
    offer.repos[0].checks = RepoChecks::LeftOut;
    let mut ui = with_form(offer.clone());
    ui.click(LIVE);
    says(&ui, NO_CHECKS);
    assert!(!hands_over(&mut ui).1.plans_checks);

    let mut ui = with_form(offer.clone());
    ui.click(LIVE);
    ui.click(NO_CHECKS);
    says(&ui, WITH_CHECKS);
    assert!(hands_over(&mut ui).1.plans_checks);

    // What was chosen for one repo says nothing about the next one.
    let mut ui = with_form(offer);
    ui.click(LIVE);
    ui.click(NO_CHECKS);
    ui.click("shop/billing-api");
    says(&ui, BY_ITSELF);
    ui.click("shop/web-shop");
    says(&ui, NO_CHECKS);
}

#[test]
fn a_story_moves_once_it_is_handed_over() {
    let mut ui = by_itself(both());
    let (id, _) = hands_over(&mut ui);
    assert_eq!(moves(&mut ui), 0);
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Done.".into())));
    assert_eq!(moves(&mut ui), 1);
    assert_eq!(moves(&mut ui), 0, "only once");

    let mut ui = by_itself(both());
    ui.click("goes from To Do to In Progress");
    let (id, _) = hands_over(&mut ui);
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Done.".into())));
    assert_eq!(moves(&mut ui), 0);
}

/// The engine can be done with the second wish first.
#[test]
fn an_answer_is_for_the_wish_with_its_number() {
    let mut ui = by_itself(both());
    let (story, _) = hands_over(&mut ui);
    ui.key(ESC);
    show(&mut ui, one(|work| work.story = StoryKey("PAY-151".into())));
    ui.command(":queue");
    let (pause, request) = asked_once(&ui.keys("P"));
    assert!(matches!(request, WorkRequest::Tell { .. }), "{request:?}");

    ui.app
        .on_message(outcome(pause, ActionOutcome::Done("Paused.".into())));
    assert!(ui.shows("Paused."), "{}", ui.text());
    assert_eq!(moves(&mut ui), 0);
    ui.app
        .on_message(outcome(story, ActionOutcome::Done("Done.".into())));
    assert_eq!(moves(&mut ui), 1);
}

#[test]
fn after_a_refusal_the_form_is_there_with_the_reason() {
    let mut ui = by_itself(both());
    let (id, _) = hands_over(&mut ui);
    let why = "Another agent still works on the branch feat/x.";
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed(why.into())));
    says(&ui, why);
    says(&ui, "after 4 hours or $20");
    assert!(ui.shows(BY_ITSELF), "{}", ui.text());
    assert_eq!(moves(&mut ui), 0);
    hands_over(&mut ui);
}

#[test]
fn a_form_that_was_closed_too_early_says_how_the_handing_over_ended() {
    let ends = [
        (
            ActionOutcome::Done(format!("{STORY} is handed to claude.")),
            "is handed to claude.",
        ),
        (
            ActionOutcome::Failed("The disk is full.".into()),
            "PAY-155 isn't handed over. The disk is full.",
        ),
    ];
    for (end, text) in ends {
        let mut ui = by_itself(both());
        ui.size = (160, 24);
        let (id, _) = hands_over(&mut ui);
        ui.key(ESC);
        assert!(
            ui.shows("The story is still being handed over."),
            "{}",
            ui.text()
        );
        ui.app.on_message(outcome(id, end));
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

/// The engine looks whether it is still the one of the form.
#[test]
fn a_story_is_handed_over_with_the_account_it_is_of() {
    let account = JiraAccount {
        site: "shop.example.com".into(),
        email: "robin@example.com".into(),
        board: BoardId::Jira(1),
    };
    let mut ui = on_story_of(Snapshot {
        account: Some(account.clone()),
        ..snapshot()
    });
    opens_again(&mut ui);
    ui.click(LIVE);
    let (_, order) = hands_over(&mut ui);
    assert_eq!(order.account, Some(account));
}

#[test]
fn the_next_form_stays_when_the_story_before_it_is_handed_over() {
    let mut ui = by_itself(both());
    let (id, _) = hands_over(&mut ui);
    ui.key(ESC);
    opens_again(&mut ui);
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Done.".into())));
    assert!(ui.shows(LIVE), "{}", ui.text());
}

#[test]
fn without_an_answer_nobody_says_that_the_story_isnt_handed_over() {
    let mut ui = by_itself(both());
    ui.size = (160, 24);
    hands_over(&mut ui);
    ui.app.on_message(ToUi::Bye);
    let text = "It's unclear whether PAY-155 is handed over. Look at :queue first.";
    assert!(ui.shows(text), "{}", ui.text());
}

fn writes(ui: &mut Ui, text: &str) {
    assert_eq!(asked_for(&ui.ctrl('e')), []);
    ui.app.on_edited_text(Edited {
        text: Some(text.into()),
        ..Edited::default()
    });
}

fn told(order: &HandOver) -> Option<&str> {
    order.words.as_ref().map(OwnWords::as_str)
}

fn opens_again(ui: &mut Ui) {
    let (ask, _) = asked(&ui.keys("s"));
    answer(ui, ask, AgentAnswer::Offer(Box::new(both())));
}

#[test]
fn an_agent_that_works_by_itself_gets_what_the_user_tells_it() {
    let mut ui = by_itself(both());
    says(&ui, "You can tell the agent more:");
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    for c in "Only sVisa".chars() {
        ui.key(KeyCode::Char(c));
    }
    ui.app.on_paste(", and\nno form");
    says(&ui, "You tell the agent:");
    assert!(ui.shows("Only sVisa, and"), "{}", ui.text());

    let (_, order) = hands_over(&mut ui);

    assert_eq!(told(&order), Some("Only sVisa, and\nno form"));
}

/// It has our instructions already, and those for a terminal would be wrong for it.
#[test]
fn without_own_words_an_agent_by_itself_gets_none() {
    let mut ui = by_itself(both());
    assert!(!ui.shows("Work on the story."), "{}", ui.text());
    let (_, order) = hands_over(&mut ui);
    assert_eq!(order.words, None);

    let mut ui = by_itself(both());
    writes(&mut ui, " \n ");
    assert_eq!(hands_over(&mut ui).1.words, None);
}

/// Whoever writes first and then chooses how it works loses nothing.
#[test]
fn own_words_come_along_when_the_agent_works_another_way() {
    let mut ui = with_form(both());
    // Behind the last instruction, and in a line of its own.
    ui.click("Don't push.");
    ui.key(KeyCode::End);
    ui.app.on_paste(" Plan first.\nOnly Visa.");
    ui.click(LIVE);
    assert!(ui.shows("Only Visa."), "{}", ui.text());
    assert!(ui.shows("Plan first."), "{}", ui.text());
    assert!(!ui.shows("Don't push."), "{}", ui.text());

    writes(&mut ui, "Only Visa.\nNo form.");
    back_to_terminal(&mut ui);
    // They wrote there too, so it stays as it was.
    assert!(ui.shows("Don't push."), "{}", ui.text());
    assert!(ui.shows("Only Visa."), "{}", ui.text());
    assert!(!ui.shows("No form."), "{}", ui.text());
    ui.click(LIVE);
    assert_eq!(told(&hands_over(&mut ui).1), Some("Only Visa.\nNo form."));

    let mut ui = by_itself(both());
    writes(&mut ui, "Only Visa.");
    back_to_terminal(&mut ui);
    let start = starts(&ui.ctrl('s')).1;
    assert_eq!(
        start.instructions,
        "Work on the story.\nDon't push.\n\nOnly Visa."
    );
}

/// The user has looked, and no agent has it.
#[test]
fn a_story_can_be_handed_over_again_when_the_engine_is_back() {
    let mut ui = by_itself(both());
    hands_over(&mut ui);
    ui.app.on_message(ToUi::Bye);
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(snapshot())));
    hands_over(&mut ui);
}

#[test]
fn own_words_are_there_again_until_the_story_is_handed_over() {
    let mut ui = by_itself(both());
    writes(&mut ui, "Only Visa.");
    ui.key(ESC);
    assert!(
        ui.shows("What you wrote is here again the next time."),
        "{}",
        ui.text()
    );
    opens_again(&mut ui);
    ui.click(LIVE);
    assert!(ui.shows("Only Visa."), "{}", ui.text());

    let (id, order) = hands_over(&mut ui);
    assert_eq!(told(&order), Some("Only Visa."));
    let refused = ActionOutcome::Failed("The disk is full.".into());
    ui.app.on_message(outcome(id, refused));
    assert!(ui.shows("Only Visa."), "{}", ui.text());
    let (id, _) = hands_over(&mut ui);
    // The form can be closed before the answer.
    ui.key(ESC);
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Done.".into())));

    opens_again(&mut ui);
    assert!(!ui.shows("Only Visa."), "{}", ui.text());
    ui.click(LIVE);
    assert!(!ui.shows("Only Visa."), "{}", ui.text());
}

/// Nothing that the user has written may get lost.
#[test]
fn words_for_an_agent_in_a_terminal_stay_if_another_one_got_others() {
    let mut ui = with_form(both());
    writes(&mut ui, "Only read it.");
    ui.click(LIVE);
    writes(&mut ui, "Only Visa.");
    let (id, _) = hands_over(&mut ui);
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Done.".into())));

    opens_again(&mut ui);
    assert!(ui.shows("Only read it."), "{}", ui.text());
    ui.click(LIVE);
    assert!(!ui.shows("Only Visa."), "{}", ui.text());
}

#[test]
fn too_many_words_are_refused_before_anything_is_sent() {
    let mut ui = by_itself(both());
    let text = "x".repeat(OwnWords::MOST + 1);
    writes(&mut ui, &text);
    assert_eq!(ui.ctrl('s'), []);
    says(&ui, "has at most 10,000 characters. Make it shorter.");
    writes(&mut ui, &text[1..]);
    assert_eq!(told(&hands_over(&mut ui).1), Some(&text[1..]));
}

#[test]
fn nothing_is_handed_over_with_words_that_the_window_has_no_room_for() {
    let mut seen = [0, 0];
    for length in 1..10 {
        let mut offer = both();
        offer.repos[0].branch = Ok("x".repeat(60 * length));
        let mut ui = with_form(offer);
        ui.size = (160, 45);
        ui.click(LIVE);
        writes(&mut ui, "Only Visa.");
        ui.size = (80, 24);
        let is_whole = !ui.shows("Make the window larger");
        assert_eq!(ui.shows("Only Visa."), is_whole, "{}", ui.text());
        seen[usize::from(is_whole)] += 1;
    }
    assert!(seen[0] > 0 && seen[1] > 0, "{seen:?}");
}

/// Also what they have changed there themselves.
#[test]
fn the_user_reads_that_all_changes_of_the_folder_are_pushed() {
    let text = "All changes in its work folder go into the pull request, also your own.";
    let mut offer = both();
    offer.repos[0].has_tests = false;
    let mut ui = by_itself(offer);
    for size in [(80, 24), (160, 45)] {
        ui.size = size;
        says(&ui, text);
        says(&ui, "after 4 hours or $20");
        says(&ui, "Without a test command in your settings");
        says(&ui, "You can tell the agent more:");
    }
    // An agent in a terminal pushes nothing.
    back_to_terminal(&mut ui);
    assert!(!words(&ui).contains(text), "{}", ui.text());
}

/// Somebody else logged in to GitHub while the form was open.
#[test]
fn the_form_follows_the_login_on_github() {
    let mut ui = by_itself(both());
    let mut s = snapshot();
    let me = s.github_me.as_mut().expect("a login");
    me.id = "U_lena".into();
    me.name = "Lena".into();
    ui.app.on_message(ToUi::Snapshot(Box::new(s.clone())));

    let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    let later = now() + Duration::from_secs(1);
    assert_eq!(ui.app.on_key(ctrl_s, later), [], "it was not drawn yet");
    says(&ui, "On GitHub, it acts as Lena");
    says(&ui, "somebody else now");
    // The next sync brings nothing new about it, so the keys go on working.
    ui.app.on_message(ToUi::Snapshot(Box::new(s)));
    let (id, order) = {
        let effects = ui.app.on_key(ctrl_s, later);
        match asked_once(&effects) {
            (id, WorkRequest::Start(order)) => (id, *order),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(order.me.as_deref(), Some("U_lena"));

    // Also if the engine was the first to notice it.
    let mut other = snapshot();
    other.github_me.as_mut().expect("a login").id = "U_kim".into();
    let why = "You are logged in to GitHub as somebody else now. Look at it again first.";
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed(why.into())));
    show(&mut ui, other);
    assert_eq!(hands_over(&mut ui).1.me.as_deref(), Some("U_kim"));
}

#[test]
fn a_new_name_of_the_same_login_is_just_shown() {
    let mut ui = by_itself(both());
    let mut s = snapshot();
    s.github_me.as_mut().expect("a login").name = "Alex Doe".into();
    show(&mut ui, s);
    says(&ui, "On GitHub, it acts as Alex Doe.");
    assert!(!words(&ui).contains("somebody else"), "{}", ui.text());
    hands_over(&mut ui);
}

/// Without this, somebody who writes would lose letters.
#[test]
fn a_new_login_on_github_does_not_disturb_whoever_writes_to_an_agent_in_a_terminal() {
    let mut ui = with_form(both());
    for _ in 0..3 {
        ui.key(KeyCode::Tab);
    }
    let mut s = snapshot();
    s.github_me.as_mut().expect("a login").id = "U_lena".into();
    ui.buffer();
    ui.app.on_message(ToUi::Snapshot(Box::new(s)));
    ui.blind_key(KeyCode::Tab);
    assert!(!ui.shows("somebody else now"), "{}", ui.text());
    ui.key(KeyCode::BackTab);
    ui.blind_key(KeyCode::Char('Q'));
    assert!(ui.shows("Q"), "{}", ui.text());
    starts(&ui.ctrl('s'));
}

/// The engine would refuse it, and only after a sync the login can be there.
#[test]
fn without_a_known_login_on_github_nothing_is_handed_over() {
    let mut s = snapshot();
    s.github_me = None;
    let mut ui = on_story_of(s);
    let (ask, _) = asked(&ui.keys("s"));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(both())));
    starts_nothing(&mut ui, "who is logged in to GitHub");

    show(&mut ui, snapshot());
    says(&ui, "On GitHub, it acts as Alex");
    assert!(!words(&ui).contains("who is logged in"), "{}", ui.text());
    assert!(!words(&ui).contains("somebody else"), "{}", ui.text());
    let me = snapshot().github_me.map(|me| me.id);
    assert_eq!(hands_over(&mut ui).1.me, me);
}

#[track_caller]
fn starts_nothing(ui: &mut Ui, why: &str) {
    ui.click(LIVE);
    says(ui, why);
    assert_eq!(ui.ctrl('s'), []);
}

/// Even where all the other texts stand too.
#[test]
fn in_a_small_window_the_whole_reason_of_a_refusal_is_there() {
    let mut offer = both();
    offer.repos[0].has_tests = false;
    let mut ui = with_form(offer);
    ui.size = (80, 24);
    ui.key(KeyCode::Char('x'));
    ui.ctrl('e');
    ui.app.on_edited_text(Edited {
        text: Some("Only read it.".into()),
        ..Edited::default()
    });
    ui.click(LIVE);
    says(&ui, "after 4 hours or $20");
    let (id, _) = hands_over(&mut ui);
    let why = "An earlier work on the branch feat/PAY-155-cache-customer-lookup of \
        shop/web-shop can't be read, so nobody knows how far it came. Look at that branch. If \
        you want to begin anew, set another \"branch\" for this repo in your settings.";
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed(why.into())));
    says(&ui, why);
    says(&ui, "On GitHub, it acts as Alex");
    says(&ui, "Without a test command in your settings");

    // As soon as something else is chosen, all of it is there to agree to.
    ui.click("shop/billing-api");
    says(&ui, "after 4 hours or $20");
}

/// Some can only work in one of the two ways.
#[test]
fn an_agent_that_cant_work_that_way_says_why() {
    let mut offer = both();
    offer.repos.truncate(1);
    offer.repos[0].agents[0].by_itself = Err("It has no single model.".into());
    let mut ui = by_itself(offer.clone());
    says(&ui, "It has no single model.");
    assert_eq!(ui.ctrl('s'), []);
    back_to_terminal(&mut ui);
    assert!(!ui.shows("It has no single model."), "{}", ui.text());

    offer.repos[0].agents[0].why_not = Some("Not in a terminal.".into());
    offer.repos[0].agents[0].by_itself = Ok(alone(None));
    let mut ui = with_form(offer);
    says(&ui, "Not in a terminal.");
    assert_eq!(ui.ctrl('s'), []);
    ui.click(LIVE);
    hands_over(&mut ui);
}

#[test]
fn in_a_window_that_is_too_small_nothing_is_handed_over() {
    let mut long = both();
    long.repos[0].branch = Ok(format!("feat/{}", "x".repeat(900)));
    let mut ui = with_form(long);
    ui.size = (160, 45);
    ui.click(LIVE);
    ui.size = (80, 24);
    assert!(ui.shows("Make the window larger"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    ui.size = (160, 45);
    says(&ui, "after 4 hours or $20");
    hands_over(&mut ui);
}

#[test]
fn no_agent_is_offered_for_a_story_that_one_builds_already() {
    let with = |phase| {
        move |s: &mut Snapshot| {
            let mut works = one(|work| work.phase = phase).works.expect("works");
            works[0].story = StoryKey(STORY.into());
            works[0].hold = None;
            s.works = Some(works);
        }
    };
    let ui = after_a_move(with(Phase::Queued));
    assert!(!offers_agent(&ui), "{}", ui.text());
    let ui = after_a_move(with(Phase::Dropped));
    assert!(offers_agent(&ui), "{}", ui.text());

    // A story of the same name on another site is another one.
    let ui = after_a_move(|s| {
        with(Phase::Queued)(s);
        let works = s.works.as_mut().expect("works");
        works[0].account = Some(JiraAccount {
            site: "other.example.com".into(),
            email: "alex@example.com".into(),
            board: BoardId::Jira(1),
        });
    });
    assert!(offers_agent(&ui), "{}", ui.text());
}

#[test]
fn the_price_of_copilot_is_seen_in_a_small_window() {
    let mut offer = both();
    offer.repos[0].asks_copilot = true;
    let mut ui = by_itself(offer);
    ui.size = (80, 24);
    says(
        &ui,
        "Copilot does too, and each of its reviews can cost money.",
    );
}

#[test]
fn a_name_from_github_reaches_the_terminal_only_cleaned() {
    let mut s = snapshot();
    s.github_me.as_mut().expect("a login").name = "\u{1b}[31m\u{202e}b\u{e0061}ad".into();
    let mut ui = on_story_of(s);
    let (ask, _) = asked(&ui.keys("s"));
    answer(&mut ui, ask, AgentAnswer::Offer(Box::new(both())));
    ui.click(LIVE);
    let text = ui.text();
    assert!(text.contains("bad"), "{text}");
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
}

/// It only came along to the other way to work.
#[test]
fn an_older_version_of_sent_words_does_not_come_back() {
    let mut ui = by_itself(both());
    writes(&mut ui, "Only Visa.");
    back_to_terminal(&mut ui);
    ui.click(LIVE);
    writes(&mut ui, "Only Visa and Mastercard.");
    let (id, _) = hands_over(&mut ui);
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Done.".into())));
    opens_again(&mut ui);
    assert!(!ui.shows("Only Visa."), "{}", ui.text());
}

/// The form opens for an agent in a terminal, whatever it was closed with.
#[test]
fn kept_words_are_seen_when_the_form_opens_again() {
    let mut ui = by_itself(both());
    writes(&mut ui, "Only Visa.");
    ui.key(ESC);
    assert!(ui.shows("What you wrote is here again the next time."));
    opens_again(&mut ui);
    assert!(ui.shows("Only Visa."), "{}", ui.text());
}

const WEAK: &str = "qwen3:8b keeps only 4,096 tokens in mind.";
const ADVICE: &str =
    "Agents need about 64,000 tokens: start Ollama with OLLAMA_CONTEXT_LENGTH=64000.";

fn note(model: &str, warning: Option<&str>) -> LocalNote {
    LocalNote {
        agent: "opencode".into(),
        model: model.into(),
        is_here: true,
        is_elsewhere: false,
        warning: warning.map(Into::into),
        advice: warning.map(|_| ADVICE.into()),
    }
}

/// `OpenCode` with this model, and after it a reviewer with that one.
fn with_models(writer: &str, reviewer: (&str, &str), notes: Vec<LocalNote>) -> AgentOffer {
    let mut offer = both();
    offer.local = notes;
    let agent = &mut offer.repos[0].agents[0];
    agent.id = "opencode".into();
    agent.name = "OpenCode".into();
    agent.model = Some(writer.into());
    agent.by_itself = Ok(Alone {
        model: Some(writer.into()),
        reviewer: Reviewer {
            id: reviewer.0.into(),
            name: if reviewer.0 == "claude" {
                "Claude Code"
            } else {
                "OpenCode"
            }
            .into(),
            model: Some(reviewer.1.into()),
        },
    });
    offer
}

const QWEN: &str = "ollama/qwen3:8b";
const NOBODY_ELSE: &str = "sends your code to no AI service";

#[test]
fn a_weak_model_is_named_before_the_loop_and_not_refused() {
    let offer = with_models(QWEN, ("opencode", QWEN), vec![note(QWEN, Some(WEAK))]);
    let mut ui = with_form(offer.clone());
    says(&ui, WEAK);
    says(&ui, NOBODY_ELSE);
    assert_snapshot!("a_weak_model_in_a_terminal_80x24", ui.text());

    ui.click(LIVE);
    says(&ui, WEAK);
    says(&ui, NOBODY_ELSE);
    says(&ui, "OpenCode with the same model.");
    says(&ui, "asks you before it goes on after 4 hours or $20");
    assert_eq!(words(&ui).matches(WEAK).count(), 1, "{}", ui.text());
    assert_snapshot!("a_weak_model_by_itself_80x24", ui.text());
    assert!(hands_over(&mut ui).1.only_here);
}

/// A warning refuses nothing, so it must not take the room that the start needs.
#[test]
fn a_warning_leaves_room_for_the_start_in_a_small_window() {
    let gemma = "ollama/gemma3:4b";
    let unknown = "Ollama can't say how much qwen3:8b keeps in mind.";
    let other = "gemma3:4b keeps only 8,192 tokens in mind.";
    for (reviewer, of_reviewer, warning) in [
        (("opencode", QWEN), None, unknown),
        (("opencode", QWEN), None, WEAK),
        (("opencode", gemma), Some(other), unknown),
        (("opencode", gemma), Some(other), WEAK),
        (("claude", "opus"), None, unknown),
    ] {
        for has_tests in [true, false] {
            let mut notes = vec![note(QWEN, Some(warning))];
            notes.extend(of_reviewer.map(|of| note(gemma, Some(of))));
            let mut offer = with_models(QWEN, reviewer, notes);
            offer.repos[0].has_tests = has_tests;
            let mut ui = by_itself(offer);
            assert_eq!(ui.size, (80, 24));
            // There isn't always room for all of it, but the user has to know when it stops.
            says(&ui, "before it goes on after 4 hours or $20");
            says(&ui, warning);
            says(&ui, of_reviewer.unwrap_or_default());
            assert_eq!(words(&ui).matches(ADVICE).count(), 1, "{}", ui.text());
            assert_eq!(!ui.shows("nobody tests what it builds"), has_tests);
            let is_only_here = reviewer.0 == "opencode";
            assert_eq!(hands_over(&mut ui).1.only_here, is_only_here);
        }
    }
}

/// Then there is a warning about each of them, and nothing else is wrong.
#[test]
fn two_small_models_leave_room_for_the_start_in_a_small_window() {
    let gemma = "ollama/gemma3:4b";
    let small = |name: &str| format!("{name} is small, so it often needs your help.");
    let of_model = |model, name| LocalNote {
        advice: None,
        ..note(model, Some(&small(name)))
    };
    for (has_tests, asks_copilot) in [(true, false), (true, true), (false, false), (false, true)] {
        let notes = vec![of_model(QWEN, "qwen3:8b"), of_model(gemma, "gemma3:4b")];
        let mut offer = with_models(QWEN, ("opencode", gemma), notes);
        offer.repos[0].has_tests = has_tests;
        offer.repos[0].asks_copilot = asks_copilot;
        let mut ui = by_itself(offer);
        assert_eq!(ui.size, (80, 24));
        says(&ui, &small("qwen3:8b"));
        says(&ui, &small("gemma3:4b"));
        assert_eq!(hands_over(&mut ui).1.asks_copilot, asks_copilot);
    }
}

/// In a terminal too, whatever the engine answers.
#[test]
fn a_warning_leaves_room_for_every_answer_in_a_small_window() {
    let unknown = "Ollama can't say how much qwen3:8b keeps in mind.";
    let most = "qwen3:8b can keep at most 32,768 tokens in mind, and agents need about 64,000. \
                Better choose another model.";
    let small = "qwen3:8b is small, so it often needs your help.";
    let failed = "The work folder of feat/PAY-155-cache-customer-lookup can't be made: there is \
                  something else at its place. Move it away and try again.";
    for has_loop in [true, false] {
        for (warning, advice) in [(unknown, true), (WEAK, true), (most, false), (small, false)] {
            let mut of_model = note(QWEN, Some(warning));
            of_model.advice = of_model.advice.filter(|_| advice);
            let mut offer = with_models(QWEN, ("opencode", QWEN), vec![of_model]);
            offer.by_itself = offer.by_itself.filter(|_| has_loop);
            let mut refused = offer.clone();
            refused.repos[0].agents[0].why_not = Some(failed.into());
            let mut ui = with_form(refused.clone());
            says(&ui, warning);
            says(&ui, failed);
            assert_eq!(ui.ctrl('s'), []);

            let changed = AgentAnswer::Changed(Box::new(refused));
            for (told, expected, key) in [
                (needs_fresh(LEFT), LEFT, Some('f')),
                (
                    needs_login(),
                    "There is no login for agents yet.",
                    Some('s'),
                ),
                (AgentAnswer::Failed(failed.into()), failed, Some('s')),
                (changed, "Look at it again first.", None),
            ] {
                let mut ui = with_form(offer.clone());
                assert_eq!(ui.size, (80, 24));
                says(&ui, warning);
                let (ask, _) = starts(&ui.ctrl('s'));
                let is_question = matches!(told, AgentAnswer::NeedsFresh { .. });
                answer(&mut ui, ask, told);

                says(&ui, expected);
                // Who gets the code belongs to what the user agrees to.
                says(&ui, NOBODY_ELSE);
                assert_eq!(!words(&ui).contains(warning), is_question, "{}", ui.text());
                match key {
                    Some(key) => _ = starts(&ui.ctrl(key)),
                    None => assert_eq!(ui.ctrl('s'), []),
                }
            }
        }
    }
}

/// What the engine said was about the agent before, and the user hasn't read this warning.
#[test]
fn a_warning_is_there_after_a_change_of_agent() {
    for told in [needs_login(), needs_fresh(LEFT)] {
        let mut offer = with_models(QWEN, ("opencode", QWEN), vec![note(QWEN, Some(WEAK))]);
        let claude = both().repos[0].agents[0].clone();
        offer.repos[0].agents.insert(0, claude);
        let mut ui = with_form(offer);
        assert!(!words(&ui).contains(WEAK), "{}", ui.text());
        let (ask, _) = starts(&ui.ctrl('s'));
        answer(&mut ui, ask, told);

        ui.click("Claude Code (1 of 2)");
        says(&ui, "OpenCode, model ollama/qwen3:8b");
        says(&ui, WEAK);
    }
}

/// Whoever copies it must not get the next sentence too.
#[test]
fn nothing_follows_a_command_in_its_row() {
    let gemma = "ollama/gemma3:4b";
    let get = "Get it with: ollama pull qwen3:8b";
    let missing = LocalNote {
        is_here: false,
        advice: None,
        ..note(QWEN, Some(get))
    };
    let weak = "gemma3:4b keeps only 8,192 tokens in mind.";
    let notes = vec![missing.clone(), note(gemma, Some(weak))];
    let mut ui = by_itself(with_models(QWEN, ("opencode", gemma), notes));
    let has_own_row = |ui: &Ui| {
        let rows = ui.lines();
        let mut rows = rows.iter().map(|row| row.trim_matches([' ', '│']));
        rows.any(|row| row == get)
    };
    assert!(has_own_row(&ui), "{}", ui.text());
    says(&ui, &format!("{weak} {ADVICE}"));
    hands_over(&mut ui);

    // The same reason is there once.
    let of_gemma = LocalNote {
        model: gemma.into(),
        ..missing.clone()
    };
    let ui = by_itself(with_models(
        QWEN,
        ("opencode", gemma),
        vec![missing, of_gemma],
    ));
    assert!(has_own_row(&ui), "{}", ui.text());
    assert_eq!(words(&ui).matches(get).count(), 1, "{}", ui.text());
}

#[test]
fn a_reviewer_elsewhere_is_named() {
    let gemma = "ollama/gemma3:4b";
    let notes = || vec![note(QWEN, None), note(gemma, None)];
    let sees = "runs on this computer, but your code also goes to ";

    let mut ui = by_itself(with_models(QWEN, ("claude", "opus"), notes()));
    says(&ui, "reviews it: Claude Code, model opus.");
    says(&ui, &format!("{sees}Claude Code."));
    assert!(!words(&ui).contains(NOBODY_ELSE), "{}", ui.text());
    assert!(!hands_over(&mut ui).1.only_here);

    let mut offer = with_models(QWEN, ("claude", "opus"), notes());
    offer.repos[0].asks_copilot = true;
    let mut ui = by_itself(offer);
    ui.size = (120, 40);
    says(&ui, &format!("{sees}Claude Code and to Copilot."));

    let mut offer = with_models(QWEN, ("opencode", gemma), notes());
    let ui = by_itself(offer.clone());
    says(&ui, NOBODY_ELSE);
    offer.repos[0].asks_copilot = true;
    let mut ui = by_itself(offer);
    says(&ui, &format!("{sees}Copilot."));
    assert!(!hands_over(&mut ui).1.only_here);
    assert!(!words(&ui).contains(NOBODY_ELSE), "{}", ui.text());
}

#[test]
fn a_reviewer_is_named_with_its_model_unless_the_agent_has_the_same() {
    let review = |writer: Option<&str>, id: &str, model: Option<&str>| {
        let mut offer = with_models(QWEN, (id, QWEN), Vec::new());
        let agent = &mut offer.repos[0].agents[0];
        let alone = agent.by_itself.as_mut().expect("it can");
        alone.model = writer.map(Into::into);
        alone.reviewer.model = model.map(Into::into);
        words(&by_itself(offer))
    };
    for (writer, id, model, expected) in [
        (
            Some(QWEN),
            "opencode",
            Some(QWEN),
            "OpenCode with the same model.",
        ),
        (
            Some(QWEN),
            "opencode",
            Some("openai/x"),
            "OpenCode, model openai/x.",
        ),
        (
            Some("opus"),
            "claude",
            Some("opus"),
            "Claude Code, model opus.",
        ),
        (None, "opencode", None, "OpenCode."),
    ] {
        let words = review(writer, id, model);
        let expected = format!("Then a second agent reviews it: {expected}");
        assert!(words.contains(&expected), "{expected} {words}");
    }
}

/// Ollama could hand on all texts.
#[test]
fn a_model_that_nobody_could_look_at_is_not_called_local() {
    let gemma = "ollama/gemma3:4b";
    let away = |model: &str| LocalNote {
        is_here: false,
        ..note(model, Some("It runs at https://ollama.com."))
    };
    let ui = by_itself(with_models(QWEN, ("opencode", QWEN), vec![away(QWEN)]));
    says(&ui, "It runs at https://ollama.com.");
    assert!(!words(&ui).contains("on this computer"), "{}", ui.text());

    let notes = vec![note(QWEN, None), away(gemma)];
    let ui = by_itself(with_models(QWEN, ("opencode", gemma), notes));
    says(
        &ui,
        "your code also goes to OpenCode, model ollama/gemma3:4b.",
    );
    says(&ui, "It runs at https://ollama.com.");

    // Only the reviewer runs here, so that says nothing about the code.
    let notes = vec![note(QWEN, None)];
    let ui = by_itself(with_models("openai/gpt-5", ("opencode", QWEN), notes));
    assert!(!words(&ui).contains("this computer"), "{}", ui.text());
}

#[test]
fn an_agent_in_a_terminal_has_no_reviewer() {
    let mut offer = with_models(QWEN, ("claude", "opus"), vec![note(QWEN, None)]);
    offer.repos[0].asks_copilot = true;
    let ui = with_form(offer);
    says(&ui, NOBODY_ELSE);
}

/// Its name comes from the settings, and the place from Ollama.
#[test]
fn a_warning_about_a_model_hides_nothing() {
    // Some of these would stay in the text of a cell, where nobody sees them.
    let hidden = ['\u{202e}', '\u{1b}', '\u{e0041}', '\u{200d}'];
    let bad: String = hidden.iter().flat_map(|sign| ['a', *sign]).collect();
    let warning = format!("It runs at {bad}.");
    let offer = with_models(QWEN, ("claude", "opus"), vec![note(QWEN, Some(&warning))]);
    let ui = with_form(offer);
    says(&ui, "It runs at aaaa.");
}

fn service(program: &str) -> &'static str {
    match program {
        "Codex" => "OpenAI",
        "OpenCode" => "OpenRouter",
        _ => "Anthropic",
    }
}

/// One with this program and model, and after it a reviewer with that one.
fn with_notes(writer: (&str, Price), reviewer: (&str, Price)) -> AgentOffer {
    let id = |name: &str| name.to_lowercase();
    let note = |(name, price): (&str, Price)| AgentNote {
        agent: id(name),
        model: None,
        receiver: Some(service(name).into()),
        price,
        goes_on: false,
        needs: None,
    };
    let mut offer = both();
    offer.notes = vec![note(writer), note(reviewer)];
    let agent = &mut offer.repos[0].agents[0];
    agent.id = id(writer.0);
    agent.name = writer.0.into();
    agent.by_itself = Ok(Alone {
        model: None,
        reviewer: Reviewer {
            id: id(reviewer.0),
            name: reviewer.0.into(),
            model: None,
        },
    });
    offer
}

const CODEX: (&str, Price) = ("Codex", Price::Untold);
const CLAUDE: (&str, Price) = ("Claude", Price::Told);
const OPEN_CODE: (&str, Price) = ("OpenCode", Price::TellsSome);
const NO_WAY_BACK: &str = "Once it has ended, its conversation can't go on.";

/// Nobody may believe in a limit that doesn't hold.
#[test]
fn a_limit_in_dollars_is_only_named_as_far_as_it_holds() {
    let of_codex = "Codex doesn't say what it costs, so tokens count too.";
    let some = "OpenCode only knows some prices. Without one, tokens count too.";
    let none = "Codex doesn't say what it costs, so there is no limit in dollars.";
    let (dollars, both) = (
        "after 4 hours or $20 of work",
        "after 4 hours, $20 or 30 million tokens of work",
    );
    let tokens = "after 4 hours or 30 million tokens of work";
    for (writer, reviewer, limit, texts) in [
        (CODEX, CODEX, tokens, vec![none]),
        (CODEX, CLAUDE, both, vec![of_codex]),
        (CLAUDE, CODEX, both, vec![of_codex]),
        (CLAUDE, OPEN_CODE, both, vec![some]),
        (CODEX, OPEN_CODE, both, vec![of_codex, some]),
        (CLAUDE, CLAUDE, dollars, vec![]),
    ] {
        for size in [(80, 24), (160, 45)] {
            let mut ui = by_itself(with_notes(writer, reviewer));
            ui.size = size;
            says(&ui, limit);
            for text in [of_codex, some, none] {
                let count = words(&ui).matches(text).count();
                assert_eq!(count, usize::from(texts.contains(&text)), "{}", ui.text());
            }
            hands_over(&mut ui);
        }
    }
}

#[test]
fn what_an_agent_needs_first_is_said_before_the_start() {
    let key = "Codex needs an API key of OpenAI. An account of ChatGPT doesn't work yet.";
    let how = "Start it, and cruisectl shows the command for that.";
    let mut offer = with_notes(CODEX, CODEX);
    for note in &mut offer.notes {
        note.needs = Some(key.into());
    }
    let mut ui = with_form(offer.clone());
    says(&ui, &format!("{key} {how}"));
    assert_snapshot!("codex_in_a_terminal_80x24", ui.text());
    ui.click(LIVE);
    says(&ui, &format!("{key} {how}"));
    assert_eq!(words(&ui).matches(key).count(), 1, "{}", ui.text());
    assert_snapshot!("codex_by_itself_80x24", ui.text());
    hands_over(&mut ui);

    // The one that reviews has nothing to do in a terminal.
    let mut offer = with_notes(CLAUDE, CODEX);
    offer.notes[1].needs = Some("\u{1b}[31mIt needs a \u{202e}key.".into());
    let mut ui = with_form(offer);
    assert!(!words(&ui).contains("needs a key"), "{}", ui.text());
    ui.click(LIVE);
    let how = "Without it, the work stops before the review. To get the command, start Codex in \
               a terminal.";
    says(&ui, &format!("[31mIt needs a key. {how}"));
    assert!(!words(&ui).contains("Start it,"), "{}", ui.text());
}

/// It only informs. Without a login, the agent doesn't start.
#[test]
fn a_small_window_leaves_out_why_another_agent_is_first_before_what_the_agent_needs() {
    let first = "Your settings name GitHub Copilot CLI for shop/billing-api, but it can't start \
                 there.";
    let more = "An agent could use its login on GitHub, so it can't work in a \
                terminal of cruisectl yet.";
    let needs = "Claude Code needs a login for agents first.";
    let mut offer = offer(STORY);
    offer.repos.truncate(1);
    offer.notes = vec![AgentNote {
        agent: "claude".into(),
        model: None,
        receiver: Some("Anthropic".into()),
        price: Price::Told,
        goes_on: true,
        needs: Some(format!("{needs} It is another one than yours.")),
    }];
    let too_small = "Make the window larger to see all that you agree to.";
    // The files that it gets take the room, since no form is there in a smaller window.
    let shown = |offer: &AgentOffer| -> (Vec<[bool; 4]>, Vec<bool>) {
        let filled = (0..=20).map(|files| {
            let mut offer = offer.clone();
            let files = (0..files).map(|at| CopiedFile {
                path: format!("config/settings-for-the-tests-{at}.env"),
                may_be_secret: false,
            });
            offer.repos[0].prepare = Preparing {
                setup: None,
                minutes: 15,
                files: files.collect(),
                tries_app: false,
            };
            let ui = with_form(offer);
            assert_eq!(ui.size, (80, 24));
            let words = words(&ui);
            let texts = [first, more, needs, "It is another one than yours."];
            (
                texts.map(|text| words.contains(text)),
                words.contains(too_small),
            )
        });
        filled.unzip()
    };

    let without = shown(&offer);
    offer.repos[0].passed_over = Some(format!("{first}\u{202e} {more}"));
    let mut with = shown(&offer);

    with.0.dedup();
    let steps = [
        [true, true, true, true],
        [true, false, true, false],
        [false, false, true, false],
        [false, false, false, false],
    ];
    assert_eq!(with.0, steps);
    assert_eq!(with.1, without.1, "the form has room for as much as before");
}

fn with_missing_keys(writer: (&str, Price), reviewer: (&str, Price)) -> AgentOffer {
    let mut offer = with_notes(writer, reviewer);
    for note in &mut offer.notes {
        let needs = match &*note.agent {
            "codex" => "Codex needs an API key of OpenAI. An account of ChatGPT doesn't work yet.",
            "opencode" => "OpenCode needs an API key for anthropic. An account there doesn't work.",
            _ => "Claude Code needs a login of its own for agents.",
        };
        note.needs = Some(needs.into());
    }
    offer
}

/// The user agrees that a second program reads their files, so the form names it.
#[test]
fn the_form_says_that_the_second_agent_tries_the_app() {
    let mut offer = with_notes(CLAUDE, CODEX);
    offer.repos[0].prepare = Preparing {
        setup: None,
        minutes: 15,
        files: vec![CopiedFile {
            path: ".env.test".into(),
            may_be_secret: true,
        }],
        tries_app: true,
    };
    let trial = "Then a second agent reviews it and tries the app: Codex";
    let reads = "The second agent, Codex, can too when it tries the app.";
    let mut ui = with_form(offer.clone());
    ui.size = (160, 45);
    assert!(!words(&ui).contains("tries the app"), "{}", ui.text());
    ui.click(LIVE);
    says(&ui, "can read .env.test, which may hold secrets.");
    says(&ui, reads);
    says(&ui, trial);

    // The same program can ask another service, and that one gets the file then.
    let mut other = offer.clone();
    let alone = other.repos[0].agents[0].by_itself.as_mut().expect("it can");
    alone.reviewer.name = "OpenCode".into();
    alone.reviewer.model = Some("openai/gpt-5".into());
    let mut ui = with_form(other);
    ui.size = (160, 45);
    ui.click(LIVE);
    says(
        &ui,
        "The second agent, OpenCode (openai), can too when it tries",
    );

    // Without such a file, there is nothing else to agree to.
    offer.repos[0].prepare.files.clear();
    let mut ui = with_form(offer);
    ui.size = (160, 45);
    ui.click(LIVE);
    says(&ui, trial);
    assert!(!words(&ui).contains("can too"), "{}", ui.text());
}

/// Below it stands the command, and the user may have run it already.
#[test]
fn a_command_for_the_login_replaces_what_the_agent_needs() {
    for size in [(80, 24), (160, 45)] {
        let mut ui = with_form(with_missing_keys(CODEX, CLAUDE));
        ui.size = size;
        says(&ui, "Codex needs an API key of OpenAI.");
        let ask = starts(&ui.ctrl('s')).0;
        let command = "cd '/x' && codex login --with-api-key";
        let needs = AgentAnswer::NeedsLogin {
            why: "Codex needs a key for agents.".into(),
            command: command.into(),
            notes: Vec::new(),
        };
        answer(&mut ui, ask, needs);
        says(&ui, command);
        assert!(!words(&ui).contains("needs an API key"), "{}", ui.text());
        assert!(!words(&ui).contains("shows the command"), "{}", ui.text());

        // That says nothing about the other one.
        ui.size = (160, 45);
        ui.click(LIVE);
        assert!(!words(&ui).contains("needs an API key"), "{}", ui.text());
        says(
            &ui,
            "Claude Code needs a login of its own for agents. Without it,",
        );
    }
}

/// One of them has a key for each service.
#[test]
fn the_same_program_can_need_something_else_for_the_review() {
    let mut offer = with_missing_keys(OPEN_CODE, OPEN_CODE);
    let Ok(alone) = &mut offer.repos[0].agents[0].by_itself else {
        panic!("it can work by itself");
    };
    alone.reviewer.model = Some("openai/gpt-6-sol".into());
    offer.notes[1].model.clone_from(&alone.reviewer.model);
    let for_review = "OpenCode needs an API key for openai.";
    offer.notes[1].needs = Some(for_review.into());
    let mut ui = with_form(offer);
    ui.size = (160, 45);
    ui.click(LIVE);
    says(&ui, "OpenCode needs an API key for anthropic.");
    says(&ui, for_review);
}

const TOO_SMALL: &str = "Make the window larger";
const SETUP: [&str; 4] = [
    "up to 15 minutes:",
    "npm ci",
    "files of yours: config/local.toml, .env.test",
    "can read .env.test, which may hold secrets.",
];

/// They only inform, so nobody has to see all of them to start.
#[test]
fn what_an_agent_needs_gives_way_to_the_start() {
    let setup = Preparing {
        setup: Some("npm ci".into()),
        minutes: 15,
        files: [("config/local.toml", false), (".env.test", true)]
            .map(|(path, may_be_secret)| CopiedFile {
                path: path.into(),
                may_be_secret,
            })
            .into(),
        tries_app: false,
    };
    let with_trial = Preparing {
        tries_app: true,
        ..setup.clone()
    };
    let programs = [CODEX, CLAUDE, OPEN_CODE];
    let pairs = programs.map(|one| programs.map(|other| (one, other)));
    let (mut shorter, mut gave_way, mut agreed) = (0, 0, 0);
    for (writer, reviewer) in pairs.into_iter().flatten() {
        for (asks_copilot, has_tests, prepare) in [
            (false, true, None),
            (true, true, None),
            (false, false, None),
            (true, false, None),
            (false, true, Some(&setup)),
            (false, true, Some(&with_trial)),
        ] {
            let form = |mut offer: AgentOffer, is_alone: bool| {
                let repo = &mut offer.repos[0];
                repo.asks_copilot = asks_copilot;
                repo.has_tests = has_tests;
                repo.prepare = prepare.cloned().unwrap_or_default();
                let mut ui = with_form(offer);
                if is_alone {
                    ui.size = (200, 60);
                    ui.click(LIVE);
                }
                ui
            };
            for is_alone in [false, true] {
                let mut with = form(with_missing_keys(writer, reviewer), is_alone);
                for size in [(80, 24), (100, 30), (60, 24)] {
                    with.size = size;
                    let seen = words(&with);
                    let names_it = seen.contains(" needs a");
                    shorter += usize::from(names_it && !seen.contains("the command"));
                    gave_way += usize::from(!names_it);
                    if seen.contains(TOO_SMALL) {
                        let mut plain = with_notes(writer, reviewer);
                        // What doesn't count for the limit is agreed to as well, and beside a
                        // setup it can need the last row.
                        if !is_alone || prepare.is_none() {
                            plain.notes.clear();
                        }
                        let mut without = form(plain, is_alone);
                        without.size = size;
                        assert!(words(&without).contains(TOO_SMALL), "{}", with.text());
                    } else if prepare.is_some() && size.0 >= 80 {
                        // They agree to these, so all of them are there.
                        for text in SETUP {
                            assert!(seen.contains(text), "{text}: {}", with.text());
                        }
                        let tries = is_alone && prepare.is_some_and(|with| with.tries_app);
                        let says_so = seen.contains("can too when it tries the app.");
                        assert_eq!(says_so, tries, "{}", with.text());
                        agreed += 1;
                    }
                }
            }
        }
    }
    assert!(shorter > 0, "some windows only have room for what it needs");
    assert!(gave_way > 0, "some have no room for them");
    assert!(agreed > 0, "some have room for the setup");
}

/// Without this, only a missing sentence would say that a service gets the code.
#[test]
fn the_services_that_get_the_code_are_named_before_the_start() {
    for (writer, reviewer, live, alone) in [
        (CODEX, CODEX, "OpenAI", "OpenAI"),
        (CODEX, CLAUDE, "OpenAI", "OpenAI and to Anthropic"),
        (
            CLAUDE,
            OPEN_CODE,
            "Anthropic",
            "Anthropic and to OpenRouter",
        ),
    ] {
        let mut offer = with_notes(writer, reviewer);
        let mut ui = with_form(offer.clone());
        assert_eq!(ui.size, (80, 24));
        says(&ui, &format!("Your code goes to {live}."));
        ui.click(LIVE);
        says(&ui, &format!("Your code goes to {alone}."));
        assert!(!hands_over(&mut ui).1.only_here);

        offer.repos[0].asks_copilot = true;
        let mut ui = with_form(offer);
        says(&ui, &format!("Your code goes to {live}."));
        ui.click(LIVE);
        says(&ui, &format!("Your code goes to {alone} and to Copilot."));
    }
}

/// The reviewer can be the one that a service runs, or the only one that none does.
#[test]
fn a_service_is_named_beside_a_model_on_this_computer() {
    let of = |agent: &str, model: &str, receiver: &str| AgentNote {
        agent: agent.into(),
        model: Some(model.into()),
        receiver: Some(receiver.into()),
        price: Price::Told,
        goes_on: true,
        needs: None,
    };
    let mut offer = with_models(QWEN, ("claude", "opus"), vec![note(QWEN, None)]);
    offer.notes = vec![of("claude", "opus", "Anthropic")];
    let ui = by_itself(offer);
    says(
        &ui,
        "on this computer, but your code also goes to Anthropic.",
    );

    let gpt = "openai/gpt-6-sol";
    let away = LocalNote {
        is_here: false,
        ..note(QWEN, None)
    };
    for (local, whole) in [
        (note(QWEN, None), "Your code goes to OpenAI."),
        (
            away,
            "Your code goes to OpenAI and to OpenCode, model ollama/qwen3:8b.",
        ),
    ] {
        let mut offer = with_models(gpt, ("opencode", QWEN), vec![local]);
        offer.notes = vec![of("opencode", gpt, "OpenAI")];
        let mut ui = by_itself(offer);
        says(&ui, whole);
        assert!(!hands_over(&mut ui).1.only_here);
    }
}

/// Ollama can be slow, and the agent can start all the same.
#[test]
fn who_reviews_is_named_also_if_ollama_has_not_answered() {
    let away = LocalNote {
        is_here: false,
        ..note(QWEN, None)
    };
    let mut offer = with_models(QWEN, ("claude", "opus"), vec![away]);
    says_nothing_of_services(&by_itself(offer.clone()));
    offer.notes = vec![AgentNote {
        agent: "claude".into(),
        model: Some("opus".into()),
        receiver: Some("Anthropic".into()),
        price: Price::Told,
        goes_on: true,
        needs: None,
    }];
    let mut ui = by_itself(offer.clone());
    says(&ui, "For the review, your code goes to Anthropic.");
    assert!(!hands_over(&mut ui).1.only_here);

    offer.repos[0].asks_copilot = true;
    let mut ui = by_itself(offer);
    says(
        &ui,
        "For the review, your code goes to Anthropic and to Copilot.",
    );
    // In a terminal, nobody reviews.
    back_to_terminal(&mut ui);
    says_nothing_of_services(&ui);
}

fn says_nothing_of_services(ui: &Ui) {
    let words = words(ui);
    assert!(!words.contains("code goes to"), "{}", ui.text());
}

#[test]
fn a_conversation_that_can_not_go_on_is_named_only_in_a_terminal() {
    let mut ui = with_form(with_notes(CODEX, CODEX));
    says(&ui, NO_WAY_BACK);
    ui.click(LIVE);
    assert!(!words(&ui).contains(NO_WAY_BACK), "{}", ui.text());
}

#[test]
fn an_agent_without_gaps_shows_none() {
    let plain = both();
    let mut offer = with_notes(("Claude Code", Price::Told), ("OpenCode", Price::Told));
    for note in &mut offer.notes {
        note.goes_on = true;
        // Who gets the code is no gap.
        note.receiver = None;
    }
    offer.repos = plain.repos.clone();
    offer.notes[0].agent = "claude".into();
    offer.notes[1].model = Some("openai/gpt-5".into());
    let (mut one, mut other) = (with_form(plain), with_form(offer));
    assert_eq!(one.text(), other.text());
    one.click(LIVE);
    other.click(LIVE);
    assert_eq!(one.text(), other.text());
}

/// The reason why nothing has started counts more.
#[test]
fn what_an_agent_can_not_do_leaves_room_for_every_answer() {
    let mut offer = with_notes(CODEX, CODEX);
    offer.repos[0].asks_copilot = true;
    offer.repos[0].has_tests = false;
    for note in &mut offer.notes {
        note.needs = Some(
            "Codex needs an API key of OpenAI. An account of ChatGPT doesn't work yet.".into(),
        );
    }
    for lives in [true, false] {
        let mut ui = with_form(offer.clone());
        assert_eq!(ui.size, (80, 24));
        let ask = if lives {
            starts(&ui.ctrl('s')).0
        } else {
            ui.click(LIVE);
            hands_over(&mut ui).0
        };
        let why = "Another agent still works on the branch feat/PAY-155-cache-customer-lookup. \
                   Wait until it has ended, or stop it on the Agents tab. Then start this one \
                   again, and it finds the files as they are.";
        if lives {
            answer(&mut ui, ask, AgentAnswer::Failed(why.into()));
        } else {
            ui.app
                .on_message(outcome(ask, ActionOutcome::Failed(why.into())));
        }
        says(&ui, why);
        assert!(!ui.shows("Make the window larger"), "{}", ui.text());
    }
}

#[test]
fn own_words_with_a_login_go_to_an_agent_only_after_a_yes() {
    let text = format!("Use {}", token());
    for alone in [false, true] {
        let mut ui = if alone { by_itself(both()) } else { form() };
        ui.size = (80, 24);
        writes(&mut ui, &text);
        assert_eq!(ui.ctrl('s'), [], "{alone}");
        assert!(ui.shows("Please confirm"), "{}", ui.text());
        assert!(ui.shows("Send it to the agent anyway?"), "{}", ui.text());

        assert_eq!(ui.keys("n"), []);
        assert!(!ui.shows("Please confirm"), "{}", ui.text());
        assert!(ui.shows("Use ghp_"), "{}", ui.text());

        ui.ctrl('s');
        let effects = ui.keys("y");
        if alone {
            let (_, WorkRequest::Start(order)) = asked_once(&effects) else {
                panic!("{effects:?}")
            };
            assert_eq!(told(&order), Some(&*text));
        } else {
            assert_eq!(starts(&effects).1.instructions, text);
        }
        // The form waits, as without the question.
        assert_eq!(ui.ctrl('s'), [], "{alone}");
    }
}

/// The yes to one thing is none to the other.
#[test]
fn a_fresh_folder_is_still_agreed_to_after_the_question_about_a_login() {
    let mut ui = form();
    writes(&mut ui, &format!("Use {}", token()));
    ui.ctrl('s');
    let (ask, _) = starts(&ui.keys("y"));
    answer(&mut ui, ask, needs_fresh(LEFT));
    assert_eq!(ui.ctrl('f'), []);
    let (_, start) = starts(&ui.keys("y"));
    assert!(start.fresh.is_some());
}

#[test]
fn a_yes_to_a_login_in_the_words_hands_nothing_over_as_somebody_else() {
    let mut ui = by_itself(both());
    writes(&mut ui, &format!("Use {}", token()));
    ui.ctrl('s');
    let mut s = snapshot();
    let me = s.github_me.as_mut().expect("a login");
    me.id = "U_lena".into();
    me.name = "Lena".into();
    show(&mut ui, s);
    assert_eq!(ui.keys("y"), []);
    says(&ui, "On GitHub, it acts as Lena");
    says(&ui, "somebody else now");
    assert_eq!(ui.ctrl('s'), []);
    let (_, WorkRequest::Start(order)) = asked_once(&ui.keys("y")) else {
        panic!("{}", ui.text())
    };
    assert_eq!(order.me.as_deref(), Some("U_lena"));
}
