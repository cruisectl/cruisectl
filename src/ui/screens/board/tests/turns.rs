//! Whose turn a card says it is, and the words that say why.

use jiff::SignedDuration;
use ratatui::style::{Color, Modifier, Style};
use uuid::Uuid;

use super::support::*;
use crate::domain::fixtures::work;
use crate::domain::work::{
    Hold, Part, PartOf, PartState, Phase, Step, Waiting, Why, WorkId, WorkView,
};
use crate::domain::{
    Cleanliness, EditStage, Flaw, Pr, Review, Session, SessionState, Sha, Snapshot, Story,
    UnsavedEdit, Verdict, samples,
};
use crate::ui::signs;
use crate::ui::theme::{Theme, Tone};

/// The demo without agents, where the pull request of this story has failed checks.
fn with_broken(name: &str) -> Snapshot {
    let demo = demo_sprint();
    let prs = demo.prs.into_iter().map(|pr| {
        if pr.story != Some(key(name)) {
            return pr;
        }
        Pr {
            clean: Cleanliness::NotClean {
                flaws: vec![Flaw::Conflict],
                gaps: Vec::new(),
            },
            ..pr
        }
    });
    Snapshot {
        prs: prs.collect(),
        sessions: Vec::new(),
        ..demo
    }
}

/// How the first cell on the board looks that has this symbol before this text. The card
/// with the cursor has no colors of its own.
fn look_of(ui: &Ui, symbol: &str, text: &str) -> (Color, Modifier) {
    let buffer = ui.buffer();
    let area = buffer.area;
    let places = (0..area.height).flat_map(|y| (0..area.width).map(move |x| (x, y)));
    let is_here = |(x, y): &(u16, u16)| {
        let rest = (*x..area.width).map(|x| buffer[(x, *y)].symbol());
        rest.collect::<String>()
            .starts_with(&format!("{symbol}{text}"))
    };
    let mut places = places.filter(is_here);
    let place = places.next().expect("the text is on the board");
    look(buffer[place].style())
}

fn look(style: Style) -> (Color, Modifier) {
    (style.fg.unwrap_or(Color::Reset), style.add_modifier)
}

/// What failed is Lena's to repair, the review is mine.
#[test]
fn a_failure_of_a_colleague_does_not_hide_that_it_is_my_turn() {
    let waits_for_me = with_broken("PAY-129");
    assert_eq!(
        alone(waits_for_me.clone(), "PAY-129", 160),
        "! PAY-129 #91 3 pts / Token refresh / Lena · your review, 2h / not clean: conflicts"
    );

    let prs = waits_for_me.prs.iter().cloned().map(|pr| Pr {
        reviewers: Vec::new(),
        ..pr
    });
    let nobody_waits = Snapshot {
        prs: prs.collect(),
        ..waits_for_me.clone()
    };
    assert_eq!(
        alone(nobody_waits, "PAY-129", 160),
        "✗ PAY-129 #91 3 pts / Token refresh / Lena · not clean: conflicts"
    );
}

#[test]
fn a_failure_that_is_mine_to_repair_keeps_its_sign() {
    let commented = Snapshot {
        sessions: Vec::new(),
        ..alarming_sprint("Alex", "Jonas")
    };
    let card = alone(commented.clone(), "PAY-148", 160);
    assert!(card.starts_with("✗ "), "my story: {card}");
    assert!(card.contains("Jonas commented"), "{card}");

    let of_lena = with(commented, "PAY-148", |story| Story {
        assignee: Some(person("Lena")),
        ..story
    });
    let card = alone(of_lena, "PAY-148", 160);
    assert!(card.starts_with("✗ "), "my pull request: {card}");
}

#[test]
fn a_broken_card_in_the_last_column_is_not_shown_as_done() {
    let snapshot = with(with_broken("PAY-133"), "PAY-133", |story| Story {
        status: samples::status("Done"),
        ..story
    });
    let card = alone(snapshot, "PAY-133", 160);
    assert!(card.starts_with("✗ PAY-133"), "{card}");
}

#[test]
fn a_change_that_is_being_saved_asks_for_nothing() {
    let demo = demo_sprint();
    let story = demo.stories.iter().find(|story| story.key.0 == "PAY-155");
    let story = story.expect("a story of the demo").clone();
    for (stage, sign, tone) in [
        (EditStage::Writing, "!", Tone::Ask),
        (EditStage::Saving, "○", Tone::Quiet),
        (EditStage::Unclear, "!", Tone::Ask),
        (EditStage::Replaced, "!", Tone::Ask),
    ] {
        let edit = UnsavedEdit {
            story: story.id.clone(),
            key: story.key.clone(),
            title: story.title.clone(),
            stage,
            is_on_disk: true,
        };
        let snapshot = Snapshot {
            edits: vec![edit],
            ..demo.clone()
        };
        let card = alone(snapshot.clone(), "PAY-155", 160);
        assert!(card.starts_with(&format!("{sign} PAY-155")), "{card}");

        let theme = Theme::new(true);
        let mut ui = Ui::showing(snapshot, LARGE);
        ui.app = ui.app.with_theme(theme);
        ui.keys("l");
        let words = card.rsplit(" / ").next().expect("the last line");
        let (first, rest) = words.split_at(1);
        let shown = look_of(&ui, first, rest);
        assert_eq!(shown, look(theme.word(tone)), "{words}");
    }
}

#[test]
fn a_quiet_agent_is_not_shown_at_work() {
    let running = |quiet_since| {
        let demo = demo_sprint();
        let session = Session {
            state: SessionState::Running { quiet_since },
            ..demo.sessions[0].clone()
        };
        let name = session.story.0.clone();
        let snapshot = Snapshot {
            sessions: vec![session],
            ..demo
        };
        alone(snapshot, &name, 160)
    };

    let quiet = running(Some(now()));
    assert!(quiet.starts_with("~ "), "{quiet}");
    assert!(quiet.ends_with("claude is quiet"), "{quiet}");
    let busy = running(None);
    assert!(busy.starts_with("● "), "{busy}");
    assert!(busy.ends_with("claude runs"), "{busy}");
}

/// The failure is known. Whether the agent repairs it is not.
#[test]
fn a_failure_shows_before_a_quiet_agent() {
    let with_agent = |state: SessionState| {
        let demo = demo_sprint();
        let sessions = demo.sessions.iter().cloned();
        let sessions = sessions.map(|session| Session {
            story: key("PAY-148"),
            state: state.clone(),
            ..session
        });
        let sessions = sessions.take(1).collect();
        alone(Snapshot { sessions, ..demo }, "PAY-148", 160)
    };

    let quiet = with_agent(SessionState::Running {
        quiet_since: Some(now()),
    });
    assert!(quiet.starts_with("✗ PAY-148"), "{quiet}");
    assert!(quiet.contains("claude is quiet"), "{quiet}");
    let busy = with_agent(SessionState::Working);
    assert!(busy.starts_with("● PAY-148"), "{busy}");
}

/// PAY-155 with this work of an agent, which has no pull request yet.
fn with_work(work: WorkView) -> Snapshot {
    Snapshot {
        works: Some(vec![work]),
        ..demo_sprint()
    }
}

/// A sign alone would say that something goes on, but not what.
#[test]
fn a_card_says_what_an_agent_does_by_itself() {
    let steps = [Step::Folder, Step::Readiness, Step::Plan, Step::Build];
    let steps = steps.into_iter().map(|step| (Phase::Doing(step), None));
    let whys = [
        Why::Slot,
        Why::UsageLimit,
        Why::ChecksRunning,
        Why::Answers,
        Why::OwnData,
        Why::OtherHead,
    ];
    let waits = whys.into_iter().map(|why| (Phase::Checking, Some(why)));
    let others = [Phase::Queued, Phase::Checking, Phase::WithTeam].map(|phase| (phase, None));
    for (phase, why) in steps.chain(waits).chain(others) {
        let wait = why.map(|why| Waiting {
            why,
            since: now(),
            until: None,
        });
        let sign = match phase {
            Phase::Doing(_) => signs::AT_WORK,
            _ => signs::WAITS,
        };
        let work = WorkView {
            wait,
            ..work("PAY-155", phase, 0)
        };
        for width in [80, 100, 120, 160] {
            let card = alone(with_work(work.clone()), "PAY-155", width);
            assert!(card.starts_with(&format!("{sign} ")), "{card}");
            assert!(!card.ends_with("lookup"), "{width}, {phase:?}: {card}");
        }
    }

    let build = work("PAY-155", Phase::Doing(Step::Build), 0);
    assert_eq!(
        alone(with_work(build), "PAY-155", 160),
        "● PAY-155 3 pts / Cache customer lookup / building the story"
    );
}

fn asked_an_hour_ago(review: Review) -> Review {
    Review {
        asked: Some(now() - SignedDuration::from_hours(1)),
        ..review
    }
}

/// My work has one reason for each card, here the review that is older than the work.
#[test]
fn a_reviewer_is_named_once_beside_the_work_of_an_agent() {
    let checking = WorkView {
        since: now(),
        ..work("PAY-133", Phase::Checking, 0)
    };
    let demo = with_work(checking);
    // With less to say, there is room for a second time.
    let prs = demo.prs.iter().cloned().map(|pr| Pr {
        clean: Cleanliness::Clean(Sha("c01".into())),
        reviewers: pr
            .reviewers
            .iter()
            .cloned()
            .map(asked_an_hour_ago)
            .collect(),
        ..pr
    });
    let snapshot = Snapshot {
        prs: prs.collect(),
        ..demo
    };
    assert_eq!(
        alone(snapshot, "PAY-133", 160),
        "○ PAY-133 #83 5 pts / Audit log endpoint / clean · waiting for Lena"
    );
}

/// In a narrow column there is no room for the whole sentence.
#[test]
fn a_long_reason_of_an_agent_becomes_a_word() {
    let waiting = WorkView {
        wait: Some(Waiting {
            why: Why::OwnData,
            since: now(),
            until: None,
        }),
        ..work("PAY-155", Phase::Checking, 0)
    };
    let card = alone(with_work(waiting), "PAY-155", 100);
    assert!(card.ends_with("lookup / waits"), "{card}");
}

/// The rest of a change that was split only waits for its part, whatever that does.
#[test]
fn of_a_split_work_and_its_part_the_card_tells_about_the_part() {
    let wait = |why| Waiting {
        why,
        since: now(),
        until: None,
    };
    let whole = WorkView {
        wait: Some(wait(Why::Part { number: 1, of: 2 })),
        parts: vec![Part {
            number: 1,
            state: PartState::Open,
            work: None,
        }],
        ..work("PAY-155", Phase::Checking, 0)
    };
    for (phase, why, expected) in [
        (Phase::Doing(Step::Build), None, "building the story"),
        (
            Phase::Checking,
            Some(Why::ChecksRunning),
            "The checks are running",
        ),
        (
            Phase::Doing(Step::Build),
            Some(Why::Slot),
            "Waits for a free agent",
        ),
        (Phase::Queued, None, "waits to begin"),
        (Phase::WithTeam, None, "with the team"),
    ] {
        let part = WorkView {
            id: WorkId(Uuid::from_u128(2)),
            part: Some(PartOf {
                split: whole.id,
                number: 1,
                of: 2,
            }),
            wait: why.map(wait),
            ..work("PAY-155", phase, 1)
        };
        let only = Snapshot {
            works: Some(vec![part.clone()]),
            ..with_work(part.clone())
        };
        let only = alone(only, "PAY-155", 160);
        assert!(only.contains(expected), "{only}");
        for works in [
            vec![whole.clone(), part.clone()],
            vec![part.clone(), whole.clone()],
        ] {
            let both = Snapshot {
                works: Some(works),
                ..with_work(part.clone())
            };
            assert_eq!(alone(both, "PAY-155", 160), only, "{phase:?}");
        }
    }
}

#[test]
fn a_whole_sentence_gets_no_age() {
    let paused = WorkView {
        hold: Some(Hold::Paused),
        since: now() - SignedDuration::from_hours(3),
        ..work("PAY-155", Phase::Checking, 0)
    };
    let card = alone(with_work(paused), "PAY-155", 160);
    assert!(card.contains("Paused. Go on when you like."), "{card}");
    assert!(!card.contains(".,"), "{card}");
}

/// The column says it already, or says it better.
#[test]
fn an_idle_card_does_not_say_that_it_is_in_progress() {
    let idle = Snapshot {
        sessions: Vec::new(),
        prs: Vec::new(),
        ..demo_sprint()
    };
    assert_eq!(
        alone(idle, "PAY-151", 160),
        "○ PAY-151 3 pts / Add rate limit"
    );
}

/// The demo, where PAY-129 waits for these people since five days.
fn waiting_for(names: &[&str]) -> Snapshot {
    let demo = demo_sprint();
    let me = demo.github_me.clone().expect("a login");
    let prs = demo.prs.iter().cloned().map(|pr| {
        let model = pr.reviewers.first().cloned();
        let reviewers = names.iter().zip(model.into_iter().cycle());
        let reviewers = reviewers.map(|(name, model)| Review {
            person: if *name == "me" {
                me.clone()
            } else {
                person(name)
            },
            verdict: Verdict::Waiting,
            asked: Some(now() - SignedDuration::from_hours(5 * 24)),
            ..model
        });
        Pr {
            reviewers: reviewers.collect(),
            ..pr
        }
    });
    Snapshot {
        prs: prs.collect(),
        ..demo
    }
}

#[test]
fn the_time_that_i_let_others_wait_is_told_once() {
    let card = alone(waiting_for(&["me"]), "PAY-129", 160);
    assert!(card.contains("your review, 5d"), "{card}");
    assert!(!card.contains("late"), "{card}");

    let card = alone(waiting_for(&["Priya"]), "PAY-129", 160);
    assert!(card.contains("late: 5d"), "{card}");
}

/// Nothing else says it, so the card rather grows.
#[test]
fn a_long_wait_for_me_is_told_in_a_narrow_column_too() {
    assert_eq!(
        alone(waiting_for(&["me"]), "PAY-129", 100),
        "! PAY-129 #91 3 pts / Token refresh / Lena / your review, 5d / not proven"
    );
}

#[test]
fn the_sign_and_the_brackets_have_their_colors() {
    let theme = Theme::new(true);
    let mut ui = Ui::showing(demo_sprint(), LARGE);
    ui.app = ui.app.with_theme(theme);
    for (sign, text, tone) in [
        ("!", " PAY-142", Tone::Ask),
        ("●", " PAY-151", Tone::Busy),
        ("○", " PAY-133", Tone::Quiet),
        ("✓", " PAY-130", Tone::Good),
    ] {
        let shown = look_of(&ui, sign, text);
        assert_eq!(shown, look(theme.sign(tone)), "{text}");
    }
    assert_eq!(look_of(&ui, "[", "To Do"), look(theme.here()));
    let late = look_of(&ui, "l", "ate: 5d");
    assert_eq!(late, look(Style::new()), "it is no failure");
}

#[test]
fn a_reason_with_a_name_from_outside_is_cleaned() {
    let card = alone(
        alarming_sprint("Lena", "Jo\u{202e}nas\nBauer"),
        "PAY-148",
        160,
    );
    assert!(card.contains("Lena · Jonas Bauer commented"), "{card}");
}
