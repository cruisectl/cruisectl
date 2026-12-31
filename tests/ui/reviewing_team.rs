//! A pull request goes to the team: no draft any more, and with reviewers.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::work::Phase;
use cruisectl::domain::*;
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::{SignedDuration, Timestamp};

use super::detail_support::*;
use super::support::*;

/// A draft, and one that isn't.
pub const DRAFT: u32 = 88;
pub const READY: u32 = 83;

fn head(number: u32) -> Sha {
    pr_in(&mut snapshot(), number).head.clone()
}

/// Jira has said that the story is there already.
pub fn form(number: u32) -> Ui {
    form_of(snapshot(), number, |trip| ToReview::There {
        key: trip.key,
        status: "In Review".into(),
    })
}

/// The form with what Jira says about a story that could move, and nobody to ask yet.
pub fn form_of(data: Snapshot, number: u32, say: impl Fn(ReviewTrip) -> ToReview) -> Ui {
    form_of_team(data, number, say, ToTeam::default())
}

/// The same, and who else gets a message if it is a draft.
pub fn form_of_team(
    data: Snapshot,
    number: u32,
    say: impl Fn(ReviewTrip) -> ToReview,
    team: ToTeam,
) -> Ui {
    let trip = trip(&data, number);
    let mut ui = detail(data, pr(number));
    assert_eq!(ui.keys("p"), []);
    tell(&mut ui, now(), say(trip));
    if number == DRAFT {
        tell_team(&mut ui, now(), team);
    }
    empty(&mut ui);
    ui
}

/// Takes out the reviewers that are there already.
fn empty(ui: &mut Ui) {
    for _ in 0..20 {
        ui.key(KeyCode::Backspace);
    }
}

/// The engine says who else gets a message.
pub fn tell_team(ui: &mut Ui, at: Timestamp, team: ToTeam) {
    let (ask, asked) = ui.looks_for(at).expect("a question");
    assert_eq!(asked, Subject::ToTeam(pr_id(DRAFT)));
    let answer = Ok(Box::new(Content::ToTeam(Box::new(team))));
    ui.app.on_message(ToUi::Look {
        ask,
        at: asked,
        answer,
    });
}

fn owned_by(names: &[&str]) -> ToTeam {
    ToTeam {
        owners: Owners {
            names: names.iter().map(ToString::to_string).collect(),
            unread: None,
        },
        ..ToTeam::default()
    }
}

pub fn goes(trip: ReviewTrip) -> ToReview {
    ToReview::Goes(Box::new(trip))
}

fn stays(trip: ReviewTrip) -> ToReview {
    let why = "The story could go to \"Review\" or \"Test\", so it stays where it is.".into();
    ToReview::Stays { key: trip.key, why }
}

fn trip(data: &Snapshot, number: u32) -> ReviewTrip {
    let id = pr_id(number);
    let pr = data.prs.iter().find(|pr| pr.id == id).expect("in the demo");
    ReviewTrip {
        key: pr.story.clone().expect("a story"),
        account: data.account.clone(),
        from: status("In Progress"),
        to: status("In Review"),
        column: Some("In Review".into()),
    }
}

/// The engine answers the question of the form.
fn tell(ui: &mut Ui, at: Timestamp, to: ToReview) {
    let (ask, asked) = ui.looks_for(at).expect("a question");
    let story = to.key().clone();
    let repo = pr_id(DRAFT).repo;
    assert_eq!(asked, Subject::ToReview { story, repo });
    let answer = Ok(Box::new(Content::ToReview(to)));
    ui.app.on_message(ToUi::Look {
        ask,
        at: asked,
        answer,
    });
}

fn sent(effects: &[Effect]) -> (u64, Errand) {
    match effects {
        [
            Effect::Send(ToEngine::Do {
                id,
                errand,
                consent: Consent::None,
                ..
            }),
        ] => (*id, (**errand).clone()),
        other => panic!("{other:?}"),
    }
}

fn ready() -> Deed {
    Deed::SetDraft {
        pr: pr_id(DRAFT),
        head: head(DRAFT),
        draft: false,
    }
}

fn ask(number: u32, people: &[&str]) -> Deed {
    Deed::AskReviewers {
        pr: pr_id(number),
        head: head(number),
        people: people.iter().map(ToString::to_string).collect(),
    }
}

fn copilot(number: u32, effort: Effort) -> Deed {
    Deed::AskCopilot {
        pr: pr_id(number),
        head: head(number),
        effort,
    }
}

#[test]
fn a_draft_is_marked_ready_before_anybody_is_asked() {
    let mut ui = form(DRAFT);
    ui.keys("lena, @shop/payments lena");
    insta::assert_snapshot!(ui.text());
    let errand = sent(&ui.ctrl('s')).1;
    assert_eq!(errand.deed, ready());
    assert_eq!(errand.then, Some(ask(DRAFT, &["lena", "shop/payments"])));
}

#[test]
fn a_draft_can_go_out_without_reviewers() {
    let mut ui = form(DRAFT);
    let errand = sent(&ui.ctrl('s')).1;
    assert_eq!((errand.deed, errand.then), (ready(), None));
}

#[test]
fn what_is_ready_needs_somebody_to_ask() {
    let mut ui = form(READY);
    assert!(ui.shows("It is no draft any more."), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows("Name a reviewer first."), "{}", ui.text());
    ui.keys("mia");
    let errand = sent(&ui.ctrl('s')).1;
    assert_eq!((errand.deed, errand.then), (ask(READY, &["mia"]), None));
}

#[test]
fn a_click_on_a_known_name_adds_it_and_another_takes_it_out() {
    let mut ui = form(DRAFT);
    ui.click("Lena");
    assert!(ui.shows("Reviewers   Lena"), "{}", ui.text());
    let (column, row) = ui.places_of("Lena").pop().expect("a name");
    ui.mouse(LEFT, (column, row));
    assert!(!ui.shows("Reviewers   Lena"), "{}", ui.text());
}

#[test]
fn flaws_and_gaps_are_named_before_it_goes_out() {
    let data = with(|s| {
        pr_in(s, DRAFT).clean = Cleanliness::NotClean {
            flaws: vec![Flaw::Conflict],
            gaps: vec![Gap::NotReadYet],
        };
    });
    let ui = form_of(data, DRAFT, goes);
    let texts = [
        "It isn't clean:".to_string(),
        format!("- {}", Flaw::Conflict),
        format!("- {}", Gap::NotReadYet),
    ];
    for text in texts {
        assert!(ui.shows(&text), "{text}\n{}", ui.text());
    }
}

/// It costs money, so it is never a part of something else.
#[test]
fn copilot_has_a_question_of_its_own() {
    let mut ui = form(READY);
    ui.click("Balanced");
    let errand = sent(&ui.ctrl('s')).1;
    let expected = copilot(READY, Effort::Balanced);
    assert_eq!((errand.deed, errand.then), (expected, None));

    let mut ui = form(DRAFT);
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Right);
    let (id, errand) = sent(&ui.ctrl('s'));
    assert_eq!((errand.deed, errand.then), (ready(), None));
    let done = ActionOutcome::Done("Ready for review.".into());
    ui.app.on_message(outcome(id, done));
    ui.buffer();
    let next = ui.app.on_tick(now()).into_iter();
    let next: Vec<_> = next
        .filter(|effect| matches!(effect, Effect::Send(ToEngine::Do { .. })))
        .collect();
    assert_eq!(sent(&next).1.deed, copilot(DRAFT, Effort::Lite));
}

/// Whoever is asked gets a message, so the question before that says what speaks against
/// it.
#[test]
fn what_is_not_clean_is_named_before_others_are_asked() {
    let data = with(|s| {
        let names = ["one", "two", "three", "four"];
        pr_in(s, READY).clean = Cleanliness::NotClean {
            flaws: names.map(|name| Flaw::CheckFailed(name.into())).into(),
            gaps: Vec::new(),
        };
    });
    for deed in [ask(READY, &["mia"]), copilot(READY, Effort::Lite)] {
        let Some(Ask::Yes(question)) = question_about(&deed.into(), &data) else {
            panic!("no question");
        };
        for name in ["one", "two", "three", "four"] {
            let flaw = Flaw::CheckFailed(name.into()).to_string();
            assert!(question.contains(&flaw), "{question}");
        }
    }
}

#[test]
fn copilot_is_not_among_the_people() {
    let review = |id: &str, name: &str, ai| Review {
        person: Person {
            id: id.into(),
            name: name.into(),
        },
        is_team: false,
        verdict: Verdict::Commented,
        asked: None,
        commit: None,
        ai,
    };
    let ai = AiReview {
        effort: None,
        first_line: "Overview".into(),
    };
    let data = with(|s| {
        let repo = pr_id(READY).repo;
        let is_other = |pr: &&mut Pr| pr.id.repo == repo && pr.id.number != READY;
        let other = s.prs.iter_mut().find(is_other).expect("another");
        other.reviewers.extend([
            review("900", "mia", None),
            review("901", "helpful-robot", Some(ai.clone())),
            review("902", "copilot-pull-request-reviewer", None),
        ]);
    });
    let mut ui = detail(data, pr(READY));
    ui.keys("p");
    assert!(ui.shows("Known here: "), "{}", ui.text());
    assert!(!ui.shows("robot"), "{}", ui.text());
    assert!(!ui.shows("copilot-pull"), "{}", ui.text());

    ui.keys("mia, Copilot");
    assert_eq!(ui.ctrl('s'), []);
    let why = "Choose Copilot below, it can cost money.";
    assert!(ui.shows(why), "{}", ui.text());
}

#[test]
fn the_story_goes_along_and_the_form_says_where() {
    let trip = trip(&snapshot(), DRAFT);
    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.keys("lena");
    insta::assert_snapshot!(ui.text());

    let errand = sent(&ui.ctrl('s')).1;

    assert_eq!(errand.deed, ready());
    assert_eq!(errand.then, Some(ask(DRAFT, &["lena"])));
    assert_eq!(errand.story, Some(goes(trip)));
}

/// Such a board of Jira has columns for the review too.
#[test]
fn a_story_of_a_board_without_sprints_goes_along() {
    let data = Snapshot {
        board: BoardKind::Columns,
        ..snapshot()
    };
    let mut ui = form_of(data, DRAFT, goes);
    assert!(sent(&ui.ctrl('s')).1.story.is_some());
}

#[test]
fn a_story_that_stays_says_why_in_the_form_and_in_the_question() {
    let to = stays(trip(&snapshot(), DRAFT));
    let mut ui = form_of(snapshot(), DRAFT, stays);
    assert!(!ui.shows("Move to review"), "{}", ui.text());
    insta::assert_snapshot!(ui.text());

    let errand = sent(&ui.ctrl('s')).1;

    assert_eq!(errand.story, Some(to));
    let Some(Ask::Yes(question)) = question_about(&errand, &snapshot()) else {
        panic!("no question");
    };
    assert!(
        question.contains("could go to \"Review\" or \"Test\""),
        "{question}"
    );
}

#[test]
fn a_story_that_is_there_already_needs_no_word_in_the_question() {
    let mut ui = form(DRAFT);
    assert!(ui.shows("is in \"In Review\" already."), "{}", ui.text());
    assert!(!ui.shows("Move to review"), "{}", ui.text());
    assert_eq!(sent(&ui.ctrl('s')).1.story, None);
}

/// Nothing is asked about it either.
#[test]
fn an_issue_without_statuses_needs_no_word_in_the_question() {
    let mut ui = form_of(snapshot(), DRAFT, |trip| {
        ToReview::OnlyOpenOrClosed(trip.key)
    });
    assert_eq!(sent(&ui.ctrl('s')).1.story, None);
}

/// A pull request for several stories of Jira is rare, and its page names them.
#[test]
fn the_form_says_nothing_about_other_stories_of_jira() {
    let own = trip(&snapshot(), DRAFT).key;
    let data = with(|s| {
        let others = s.stories.iter().filter(|story| !is_done(s, story));
        let others = others.map(|story| story.key.clone());
        pr_in(s, DRAFT).also = others.filter(|key| *key != own).collect();
    });
    let ui = form_of(data, DRAFT, goes);
    assert!(!ui.shows("where they are"), "{}", ui.text());
}

#[test]
fn the_user_can_leave_the_story_with_the_mouse_and_the_keys() {
    let key = trip(&snapshot(), DRAFT).key;
    let left = format!("{key} stays where it is.");

    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.click("Leave it");
    assert!(ui.shows(&left), "{}", ui.text());
    assert_eq!(sent(&ui.ctrl('s')).1.story, None);

    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Right);
    assert!(ui.shows(&left), "{}", ui.text());
    ui.click("Move to review");
    assert!(!ui.shows(&left), "{}", ui.text());
    assert!(sent(&ui.ctrl('s')).1.story.is_some());
}

/// Jira can give another answer while the form is open.
#[test]
fn a_choice_that_comes_back_is_still_what_the_user_chose() {
    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.click("Leave it");
    let trip = trip(&snapshot(), DRAFT);
    let later = |seconds| now() + SignedDuration::from_secs(seconds);

    tell(&mut ui, later(21), stays(trip.clone()));
    assert!(!ui.shows("Leave it"), "{}", ui.text());
    tell_team(&mut ui, later(21), ToTeam::default());
    tell(&mut ui, later(42), goes(trip));

    assert!(ui.shows("[Leave it]"), "{}", ui.text());
    tell_team(&mut ui, later(42), ToTeam::default());
    assert_eq!(sent(&ui.ctrl('s')).1.story, None);
}

/// Copilot costs money, so a key for the choice that went away must not reach it.
#[test]
fn a_key_for_a_choice_that_went_away_chooses_nothing_else() {
    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    let trip = trip(&snapshot(), DRAFT);
    tell(&mut ui, now() + SignedDuration::from_secs(21), stays(trip));

    ui.key(KeyCode::Right);

    assert!(ui.shows("[No]"), "{}", ui.text());
    ui.keys("mia");
    assert!(ui.shows("Reviewers   mia"), "{}", ui.text());
}

#[test]
fn the_other_fields_keep_the_keys_if_the_choice_goes_away() {
    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.key(KeyCode::Tab);
    let trip = trip(&snapshot(), DRAFT);
    tell(&mut ui, now() + SignedDuration::from_secs(21), stays(trip));

    ui.key(KeyCode::Right);

    assert!(ui.shows("[Lite]"), "{}", ui.text());
}

#[test]
fn the_last_row_keeps_the_keys_if_the_choice_goes_away_or_comes_back() {
    let mut ui = form_of(snapshot(), DRAFT, goes);
    ui.key(KeyCode::BackTab);
    let row = "❯ Send   Ctrl+s or F2";
    assert!(ui.shows(row), "{}", ui.text());

    let trip = trip(&snapshot(), DRAFT);
    let later = |seconds| now() + SignedDuration::from_secs(seconds);
    tell(&mut ui, later(21), stays(trip.clone()));
    assert!(!ui.shows("[Move to review]"), "{}", ui.text());
    assert!(ui.shows(row), "{}", ui.text());

    tell_team(&mut ui, later(42), ToTeam::default());
    tell(&mut ui, later(42), goes(trip));
    assert!(ui.shows("[Move to review]"), "{}", ui.text());
    assert!(ui.shows(row), "{}", ui.text());
}

/// Otherwise the pull request would go alone, and nobody would hear of it.
#[test]
fn nothing_goes_out_before_it_is_known_where_the_story_goes() {
    let mut ui = detail(snapshot(), pr(DRAFT));
    ui.keys("p");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(ui.ctrl('s'), []);
    assert!(
        ui.shows("Wait until Jira says where the story goes"),
        "{}",
        ui.text()
    );

    let answer = Err("Jira didn't answer in time.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows("Jira didn't answer in time."), "{}", ui.text());
    assert!(ui.shows("Ctrl+r Try again"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);

    ui.click("Leave it");
    tell_team(&mut ui, now(), ToTeam::default());
    let errand = sent(&ui.ctrl('s')).1;
    assert_eq!((errand.deed, errand.story), (ready(), None));
}

/// The message can't be taken back.
#[test]
fn nothing_goes_out_before_it_is_known_who_else_gets_a_message() {
    let mut ui = detail(snapshot(), pr(DRAFT));
    ui.keys("p");
    let trip = trip(&snapshot(), DRAFT);
    tell(&mut ui, now(), goes(trip));
    assert!(ui.shows("Loading"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    let wait = "Wait until it's clear who gets a message and how big the change is.";
    assert!(ui.shows(wait), "{}", ui.text());

    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Err("The login changed meanwhile.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows("The login changed meanwhile."), "{}", ui.text());
    assert!(ui.shows("Ctrl+r Try again"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);

    ui.ctrl('r');
    tell_team(&mut ui, now(), owned_by(&["@shop/payments"]));
    let errand = sent(&ui.ctrl('s')).1;
    assert_eq!(errand.team, Some(owned_by(&["@shop/payments"])));
}

#[test]
fn the_owners_of_the_code_are_in_the_form_and_in_the_question() {
    let mut ui = form_of(snapshot(), DRAFT, goes);
    assert!(!ui.shows("owners"), "{}", ui.text());
    let later = now() + SignedDuration::from_secs(21);
    let story = trip(&snapshot(), DRAFT);
    tell(&mut ui, later, goes(story));
    tell_team(&mut ui, later, owned_by(&["@shop/payments", "@mia"]));
    insta::assert_snapshot!(ui.text());

    let errand = sent(&ui.ctrl('s')).1;
    let Some(Ask::Yes(question)) = question_about(&errand, &snapshot()) else {
        panic!("no question");
    };
    assert!(question.contains("@shop/payments"), "{question}");
}

/// Nobody gets a message by itself for one that is ready already.
#[test]
fn only_a_draft_waits_for_the_owners_of_the_code() {
    let mut ui = form(READY);
    assert_eq!(ui.looks_for(now()), None);
    ui.keys("mia");
    assert_eq!(sent(&ui.ctrl('s')).1.team, None);
}

fn reviewed_by(id: &str, name: &str, is_team: bool) -> Review {
    Review {
        person: Person {
            id: id.into(),
            name: name.into(),
        },
        is_team,
        verdict: Verdict::Approved,
        asked: None,
        commit: None,
        ai: None,
    }
}

/// The same people look at most pull requests of a repo.
#[test]
fn a_draft_starts_with_the_reviewers_of_the_last_pull_request() {
    let data = with(|s| {
        let last = pr_in(s, 85);
        // Whoever answers a comment is among them too.
        let me = last.author.clone();
        last.reviewers = vec![
            reviewed_by(&me.id, &me.name, false),
            reviewed_by("7", "mia", false),
            reviewed_by("8", "payments", true),
            reviewed_by("9", "copilot-pull-request-reviewer", false),
        ];
    });
    let open = |data: Snapshot, number| {
        let mut ui = detail(data, pr(number));
        ui.keys("p");
        ui
    };
    let mut ui = open(data.clone(), DRAFT);
    let trip = trip(&data, DRAFT);
    tell(&mut ui, now(), goes(trip));
    tell_team(&mut ui, now(), ToTeam::default());
    assert!(ui.shows("Reviewers   mia, shop/payments,"), "{}", ui.text());
    assert!(ui.shows("The reviewers are those of #85."), "{}", ui.text());
    let errand = sent(&ui.ctrl('s')).1;
    assert_eq!(errand.then, Some(ask(DRAFT, &["mia", "shop/payments"])));

    // What the user writes comes after them.
    let mut ui = open(data.clone(), DRAFT);
    ui.keys("lena");
    assert!(ui.shows("   mia, shop/payments, lena"), "{}", ui.text());
    assert!(!ui.shows("The reviewers are those"), "{}", ui.text());

    // Somebody is asked already, it was no draft any more, or it isn't theirs.
    let mut asked = data.clone();
    pr_in(&mut asked, DRAFT).reviewers = pr_in(&mut asked, 83).reviewers.clone();
    let mut ready = data.clone();
    let me = pr_in(&mut ready, DRAFT).author.clone();
    let its = pr_in(&mut ready, READY);
    (its.author, its.reviewers) = (me, Vec::new());
    let mut others = data;
    pr_in(&mut others, DRAFT).author = person("lena");
    for (data, number) in [(asked, DRAFT), (ready, READY), (others, DRAFT)] {
        let ui = open(data, number);
        assert!(!ui.shows("mia, shop/payments"), "{number}: {}", ui.text());
    }
}

/// Another repo has other people, and others choose others.
#[test]
fn only_the_last_own_pull_request_of_the_repo_counts() {
    let data = with(|s| {
        let last = pr_in(s, 85).clone();
        pr_in(s, 85).reviewers = vec![reviewed_by("7", "mia", false)];
        for (repo, author, number) in [
            ("shop/other", last.author.clone(), 990),
            (&*last.id.repo, person("lena"), 991),
        ] {
            s.prs.push(Pr {
                id: PrId {
                    repo: repo.into(),
                    number,
                },
                author,
                reviewers: vec![reviewed_by("8", "sam", false)],
                ..last.clone()
            });
        }
    });
    let mut ui = detail(data, pr(DRAFT));
    ui.keys("p");
    assert!(ui.shows("Reviewers   mia"), "{}", ui.text());
}

/// The loop asks Copilot before the work is clean, and users answer comments themselves.
#[test]
fn whoever_was_not_asked_by_the_user_leaves_the_reviewers_of_the_last_one() {
    let data = with(|s| {
        pr_in(s, 85).reviewers = vec![reviewed_by("7", "mia", false)];
        let its = pr_in(s, DRAFT);
        let me = its.author.clone();
        let mut bot = reviewed_by("10", "reviewer[bot]", false);
        bot.ai = Some(AiReview {
            effort: None,
            first_line: "Fine".into(),
        });
        its.reviewers = vec![
            reviewed_by("9", "copilot-pull-request-reviewer", false),
            reviewed_by(&me.id, &me.name, false),
            bot,
        ];
    });
    let mut ui = detail(data, pr(DRAFT));
    ui.keys("p");
    assert!(ui.shows("Reviewers   mia"), "{}", ui.text());
}

#[test]
fn the_newest_answer_counts() {
    let mut ui = form_of(snapshot(), DRAFT, goes);
    let later = now() + SignedDuration::from_secs(21);
    let to = stays(trip(&snapshot(), DRAFT));

    tell(&mut ui, later, to.clone());
    tell_team(&mut ui, later, ToTeam::default());

    assert_eq!(sent(&ui.ctrl('s')).1.story, Some(to));
}

/// The team asked for changes, or the first try had a question of Jira.
#[test]
fn what_is_with_the_team_already_can_move_its_story_alone() {
    let trip = trip(&snapshot(), READY);
    let mut ui = form_of(snapshot(), READY, goes);

    let effects = ui.ctrl('s');

    assert_eq!(effects, [act(1, trip.action(), false)]);
    assert!(!ui.shows("Reviewers   "), "{}", ui.text());
    let options = vec![Choice {
        via: "31".into(),
        label: "Review".into(),
    }];
    let question = "Which way?".into();
    let choose = ActionOutcome::Choose { question, options };
    ui.app.on_message(outcome(1, choose));
    assert!(ui.shows("Which way?"), "{}", ui.text());
    let mut answered = trip.action();
    if let Action::MoveStory { via, .. } = &mut answered {
        *via = Some("31".into());
    }
    assert_eq!(ui.keys("1"), [act(1, answered, false)]);

    let mut ui = form_of(snapshot(), READY, stays);
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows("Name a reviewer first."), "{}", ui.text());
}

#[test]
fn a_story_of_another_account_does_not_move_alone() {
    let other = JiraAccount {
        site: "other.example.com".into(),
        email: "alex@example.com".into(),
        board: cruisectl::domain::BoardId::Jira(7),
    };
    let mut ui = form_of(snapshot(), READY, |trip| {
        goes(ReviewTrip {
            account: Some(other.clone()),
            ..trip
        })
    });
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows("The Jira account changed"), "{}", ui.text());
}

#[test]
fn a_guess_never_moves_a_story() {
    let guessed = with(|s| pr_in(s, DRAFT).link = Link::Guess);
    let numbered = with(|s| pr_in(s, DRAFT).link = Link::Number);
    let key = trip(&guessed, DRAFT).key;
    let gone = with(|s| s.stories.retain(|story| story.key != key));
    let none = with(|s| {
        let pr = pr_in(s, DRAFT);
        (pr.story, pr.link) = (None, Link::Manual);
    });
    let cases = [
        (guessed, "Only the text of the pull request names"),
        (numbered, "Only the number in the branch fits"),
        (gone, "The board doesn't show"),
        (none, "Send shop/"),
    ];
    for (data, text) in cases {
        let mut ui = detail(data, pr(DRAFT));
        ui.keys("p");
        assert!(ui.shows(text), "{text}\n{}", ui.text());
        assert!(!ui.shows("Leave it"), "{}", ui.text());
        // Jira isn't asked where it goes.
        tell_team(&mut ui, now(), ToTeam::default());
        assert_eq!(sent(&ui.ctrl('s')).1.story, None);
    }
}

#[test]
fn another_draft_of_the_story_is_named() {
    let story = pr_in(&mut snapshot(), DRAFT).story.clone();
    let data = with(|s| {
        let other = pr_in(s, READY);
        other.draft = true;
        other.story.clone_from(&story);
    });
    let ui = form_of(data.clone(), DRAFT, goes);
    let text = format!("still a draft: {}.", pr_id(READY));
    assert!(ui.shows(&text), "{}", ui.text());

    // Neither one that is ready nor one that is closed.
    let no_drafts: [fn(&mut Pr); 2] = [
        |pr| pr.draft = false,
        |pr| pr.state = PrState::Closed(now()),
    ];
    for change in no_drafts {
        let mut data = data.clone();
        change(pr_in(&mut data, READY));
        let ui = form_of(data, DRAFT, goes);
        assert!(!ui.shows("still a draft"), "{}", ui.text());
    }
}

#[test]
fn without_an_engine_the_form_stays() {
    let mut ui = form_of(snapshot(), READY, goes);
    ui.app.on_disconnect();
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows("The engine isn't running."), "{}", ui.text());
    assert!(ui.shows("Move to review"), "{}", ui.text());
}

/// If only the story moves, no question comes after the key.
#[test]
fn a_key_before_the_place_was_on_the_screen_moves_nothing() {
    let send = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    let later = now() + SignedDuration::from_secs(21);
    let trip = trip(&snapshot(), READY);
    let mut ui = detail(snapshot(), pr(READY));
    ui.keys("p");
    ui.buffer();
    tell(&mut ui, now(), goes(trip.clone()));
    assert_eq!(ui.app.on_key(send, later), []);

    // The next answer names another place.
    let mut ui = form_of(snapshot(), READY, goes);
    ui.buffer();
    let to = status("Done");
    tell(&mut ui, later, goes(ReviewTrip { to, ..trip.clone() }));
    assert_eq!(ui.app.on_key(send, later), []);

    // The same one again changes nothing on the screen.
    let mut ui = form_of(snapshot(), READY, goes);
    ui.buffer();
    tell(&mut ui, later, goes(trip.clone()));
    assert_eq!(ui.app.on_key(send, later), [act(1, trip.action(), false)]);
}

/// Otherwise, a list becomes one paragraph that nobody can read.
#[test]
fn a_question_with_a_word_keeps_its_lines() {
    let deep = "services/billing/src/main/java/com/example/shop/payments";
    let size = ChangeSize {
        lines: 5_600,
        files: 131,
        is_cut: false,
        largest: vec![
            (format!("{deep}/CardProvider.java"), 4_000),
            ("src/pay.rs".into(), 700),
        ],
        generated: Generated {
            lines: 7_800,
            files: 3,
        },
    };
    let most = Most::Usual;
    let team = ToTeam {
        size: HowBig::Known { size, most },
        work: Some(AboutWork::default()),
        ..owned_by(&["@shop/payments"])
    };
    let mut ui = detail(snapshot(), pr(DRAFT));
    ui.keys("p");
    tell(&mut ui, now(), goes(trip(&snapshot(), DRAFT)));
    tell_team(&mut ui, now(), team);
    let (id, errand) = sent(&ui.ctrl('s'));
    let works = super::works_support::one(|work| {
        work.phase = Phase::Clean;
        work.pr = Some(pr_id(DRAFT));
    });
    let data = with(|s| s.works = works.works);
    let Some(Ask::Word { question, word }) = question_about(&errand, &data) else {
        panic!("no word");
    };
    let question = format!(
        "{question}\n│ The words of somebody, which are longer than one row that has room for them\nHid\u{200d}den"
    );
    ui.app
        .on_message(outcome(id, ActionOutcome::NeedsTyped { question, word }));
    let mut all = ui.text();
    for _ in 0..30 {
        ui.key(KeyCode::Down);
        all += &ui.text();
    }
    for row in [
        "   - \"…/shop/payments/CardProvider.java\": 4000 lines",
        "   - \"src/pay.rs\": 700 lines",
        "   Type override to send it all the same.",
        "  │ The words of somebody",
        "  │ them",
        "   Hidden",
    ] {
        assert!(all.contains(row), "{row}\n{all}");
    }
}
