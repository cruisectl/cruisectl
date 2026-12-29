//! The story of a pull request that goes to the team.

use super::super::fake::{Reply, after, failing, missing, reading_after};
use super::*;
use crate::domain::{BoardId, Choice, Column, Person, ReviewTrip, StatusId, Subject, ToReview};
use crate::domain::{Content, FieldAsk};
use crate::ports::StoryWays;
use tokio::task::JoinHandle;

const STORY: &str = "PAY-142";

impl World {
    fn draft(&self) -> Pr {
        let now = self.t.now();
        let mut drafts = now.prs.iter().filter(|pr| pr.is_open() && pr.draft);
        drafts.next().expect("one in the demo").clone()
    }

    async fn look(&self) -> Result<ToReview, String> {
        let at = Subject::ToReview {
            story: key(STORY),
            repo: "shop/pay".into(),
        };
        match *self.t.engine.look_at(at).await? {
            Content::ToReview(to) => Ok(to),
            other => panic!("{other:?}"),
        }
    }

    /// What the user reads if the story stays.
    async fn why_it_stays(&self) -> String {
        match self.look().await {
            Ok(ToReview::Stays { why, .. }) => why,
            other => panic!("{other:?}"),
        }
    }

    fn give_to(&self, person: Option<&str>) {
        let person = person.map(|name| Person {
            id: name.to_lowercase(),
            name: name.into(),
        });
        self.t.engine.change(|state| {
            let mut stories = state.board.stories.iter_mut();
            let story = stories.find(|story| story.key == key(STORY));
            story.expect("on the board").assignee = person;
        });
    }

    async fn status_in_jira(&self) -> String {
        let stories = self.t.fake.stories().await;
        let story = stories.into_iter().find(|story| story.key == key(STORY));
        story.expect("in Jira").status.name
    }
}

fn trip(from: &str, to: &str) -> ReviewTrip {
    ReviewTrip {
        key: key(STORY),
        account: None,
        from: status(from),
        to: status(to),
        column: Some(to.into()),
    }
}

fn ready(pr: &Pr) -> Errand {
    let trip = trip("In Progress", "In Review");
    let ready = Deed::SetDraft {
        pr: pr.id.clone(),
        head: pr.head.clone(),
        draft: false,
    };
    Errand {
        story: Some(ToReview::Goes(Box::new(trip))),
        ..ready.into()
    }
}

fn with_reviewer(pr: &Pr) -> Errand {
    Errand {
        then: Some(Deed::AskReviewers {
            pr: pr.id.clone(),
            head: pr.head.clone(),
            people: vec!["lena".into()],
        }),
        ..ready(pr)
    }
}

fn read(outcome: ActionOutcome) -> (String, bool) {
    match outcome {
        ActionOutcome::Made { text, is_whole, .. } => (text, is_whole),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn one_yes_moves_the_story_after_the_pull_request() {
    let w = World::new().await;
    let errand = with_reviewer(&w.draft());
    let NeedsConfirmation(question) = w.order(1, &errand, &Consent::None).await else {
        panic!("no question");
    };
    let line = "\nPAY-142 moves from \"In Progress\" to \"In Review\".";
    assert!(question.contains(line), "{question}");
    assert!(w.t.fake.changes().is_empty());

    let (text, is_whole) = read(w.order(1, &errand, &YES).await);

    assert!(is_whole, "{text}");
    assert!(text.ends_with(" Moved PAY-142 to In Review."), "{text}");
    assert_eq!(w.hands.deeds().len(), 2);
    assert_eq!(
        w.t.fake.changes(),
        ["move PAY-142: In Progress > In Review"]
    );
    // It is a move like any other, so it can be taken back.
    assert!(matches!(w.t.undo().await, Done(_)));
    assert_eq!(w.status_in_jira().await, "In Progress");
}

#[tokio::test(start_paused = true)]
async fn the_story_waits_until_github_is_done() {
    let w = World::new().await;
    w.hands.take_seconds(5);
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(4_000).await;
    assert!(w.t.fake.changes().is_empty());

    // Nobody has to listen any more.
    doing.abort();
    wait_ms(2_000).await;

    assert_eq!(w.status_in_jira().await, "In Review");
}

#[tokio::test(start_paused = true)]
async fn if_the_pull_request_did_not_go_the_story_stays() {
    let w = World::new().await;
    let errand = ready(&w.draft());
    w.hands.answer(Err(PortError::Refused("No.".into())));

    let outcome = w.agree_to(1, &errand).await;

    assert_eq!(text(outcome), "Nothing was changed. No.");
    assert!(w.t.fake.changes().is_empty());

    // Nobody knows whether it went.
    w.hands.answer(Err(lost()));
    let outcome = w.agree_to(2, &errand).await;
    assert!(matches!(outcome, NeedsConfirmation(_)), "{outcome:?}");
    assert!(w.t.fake.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_story_goes_even_if_the_reviewers_were_not_asked() {
    let w = World::new().await;
    w.hands.answer(Ok(Made::Done));
    w.hands
        .answer(Err(PortError::Refused("Nobody is called lena.".into())));

    let (text, is_whole) = read(w.agree_to(1, &with_reviewer(&w.draft())).await);

    assert!(!is_whole);
    assert!(text.contains("Nobody is called lena."), "{text}");
    assert!(text.ends_with("Moved PAY-142 to In Review."), "{text}");
}

/// The pull request is with the team all the same.
#[tokio::test(start_paused = true)]
async fn a_story_that_somebody_moved_meanwhile_stays_where_it_is() {
    let w = World::new().await;
    w.t.moved_elsewhere(STORY, "In Progress", "To Do").await;

    let (text, is_whole) = read(w.agree_to(1, &ready(&w.draft())).await);

    assert!(!is_whole);
    assert!(text.contains("problem with the move of PAY-142"), "{text}");
    assert!(text.contains("To Do"), "{text}");
    assert_eq!(w.status_in_jira().await, "To Do");
    assert_eq!(w.hands.deeds().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_question_of_jira_leaves_the_story_and_says_how_to_go_on() {
    let ways = vec![Choice {
        via: "51".into(),
        label: "Approve".into(),
    }];
    let field = FieldAsk {
        id: "resolution".into(),
        name: "Resolution".into(),
        options: Vec::new(),
    };
    for why in [PortError::Choose(ways), PortError::NeedsFields(vec![field])] {
        let w = World::new().await;
        w.t.fake.on_change(failing(why));

        let (text, is_whole) = read(w.agree_to(1, &ready(&w.draft())).await);

        assert!(!is_whole);
        assert!(text.contains("Jira has a question"), "{text}");
        assert!(
            text.contains("send the pull request to the team once more"),
            "{text}"
        );
        assert_eq!(w.status_in_jira().await, "In Progress");
    }
}

#[tokio::test(start_paused = true)]
async fn what_went_wrong_in_jira_is_not_said_about_the_pull_request() {
    let w = World::new().await;
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    w.t.engine.change(|state| state.offline = true);

    let (text, is_whole) = read(w.order(1, &errand, &YES).await);

    assert!(!is_whole);
    assert!(
        text.contains("You're offline. The story stays where it is. To move it, send the pull"),
        "{text}"
    );
    assert!(!text.contains("Nothing was changed"), "{text}");
}

/// Another try would be refused in the same way.
#[tokio::test(start_paused = true)]
async fn without_the_right_to_move_the_story_nobody_is_told_to_try_again() {
    let w = World::new().await;
    let why = crate::github::Failed::MissingRight {
        needs: "Must have write access".into(),
    };
    w.t.fake.on_change(failing(why.into()));

    let (text, is_whole) = read(w.agree_to(1, &ready(&w.draft())).await);

    assert!(!is_whole);
    assert!(text.contains("Must have write access"), "{text}");
    assert!(!text.contains("once more"), "{text}");
}

/// Neither the board nor another try can move it then.
#[tokio::test(start_paused = true)]
async fn a_story_that_left_the_board_is_not_to_be_moved_there() {
    let w = World::new().await;
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    w.hands.take_seconds(5);
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(1_000).await;
    w.t.engine.change(|state| state.board.stories.clear());

    let (text, is_whole) = read(doing.await.expect("no panic"));

    assert!(!is_whole);
    let end = "Can't find PAY-142 on your board. Look for it in Jira.";
    assert!(text.ends_with(end), "{text}");
}

#[tokio::test(start_paused = true)]
async fn the_question_names_the_owner_and_a_yes_counts_only_for_them() {
    let w = World::new().await;
    w.give_to(Some("Lena"));
    let errand = ready(&w.draft());
    let NeedsConfirmation(question) = w.order(1, &errand, &Consent::None).await else {
        panic!("no question");
    };
    assert!(question.contains(" It is Lena's story."), "{question}");
    let (text, _) = read(w.order(1, &errand, &YES).await);
    assert!(text.ends_with("Moved PAY-142 to In Review."), "{text}");

    // Another owner before the yes is another question.
    let w = World::new().await;
    w.order(1, &errand, &Consent::None).await;
    w.give_to(Some("Lena"));
    let asked = w.order(1, &errand, &YES).await;
    assert!(matches!(asked, NeedsConfirmation(_)), "{asked:?}");
    assert!(w.hands.deeds().is_empty());

    // Or while GitHub is busy.
    w.hands.take_seconds(5);
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(1_000).await;
    w.give_to(Some("Mia"));
    let (text, is_whole) = read(doing.await.expect("no panic"));
    assert!(!is_whole);
    assert!(text.contains("the story of somebody else by now"), "{text}");
    assert!(w.t.fake.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_story_of_another_account_is_never_touched() {
    let of = |story: &str, board, draft: &Pr| {
        let mut other = trip("In Progress", "In Review");
        other.key = key(story);
        other.account = Some(crate::domain::JiraAccount {
            site: "other.example.com".into(),
            email: "alex@example.com".into(),
            board,
        });
        Errand {
            story: Some(ToReview::Goes(Box::new(other))),
            ..ready(draft)
        }
    };
    for (story, board, service) in [
        ("shop/pay#1", BoardId::of_issues(None), "GitHub"),
        (STORY, BoardId::Jira(7), "Jira"),
    ] {
        let w = World::new().await;
        let errand = of(story, board, &w.draft());
        let (text, is_whole) = read(w.agree_to(1, &errand).await);
        assert!(!is_whole);
        let end = format!(
            "This wasn't sent to {service}, because the account changed. Log in as before if you \
             still want it."
        );
        assert!(text.ends_with(&end), "{text}");
        assert!(w.t.fake.changes().is_empty());
    }

    // Our log would name a story that this account may not have.
    let w = World::new().await;
    w.hands.answer(Ok(Made::Pending(None)));
    let errand = of(STORY, BoardId::Jira(7), &w.draft());
    w.agree_to(1, &errand).await;
    let log = w.t.now().log.clone();
    assert!(
        log.iter()
            .all(|entry| entry.target.as_deref() != Some(STORY))
    );
}

/// The user reads what became of both, whenever the engine ends.
#[tokio::test(start_paused = true)]
async fn a_stop_leaves_the_story_or_says_that_its_move_is_unclear() {
    let w = World::new().await;
    w.hands.take_seconds(5);
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let sent = errand.clone();
    let doing = tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), sent, &YES).await });
    wait_ms(1_000).await;
    w.t.engine.give_up_running();
    let end = text(doing.await.expect("no panic"));
    assert!(end.contains("unclear whether this worked"), "{end}");
    assert!(end.ends_with("PAY-142 wasn't moved."), "{end}");
    assert!(w.t.fake.changes().is_empty());

    let w = World::new().await;
    w.t.fake.on_change(after(5));
    w.order(1, &errand, &Consent::None).await;
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(1_000).await;
    w.t.engine.give_up_running();
    let (end, is_whole) = read(doing.await.expect("no panic"));
    assert!(!is_whole);
    assert!(end.contains("problem with the move of PAY-142"), "{end}");
    assert!(end.contains("unclear"), "{end}");
    assert!(!end.contains("To move it"), "{end}");
}

/// Nobody has agreed to the move this time.
#[tokio::test(start_paused = true)]
async fn if_an_older_try_is_found_the_story_waits_for_the_next_one() {
    let w = World::new().await;
    let errand = ready(&w.draft());
    w.hands.answer(Err(lost()));
    let asked = w.agree_to(1, &errand).await;
    assert!(matches!(asked, NeedsConfirmation(_)), "{asked:?}");
    w.hands.find(Ok(Found::Made(Made::Done)));

    let (text, is_whole) = read(w.order(2, &errand, &Consent::None).await);

    assert!(!is_whole);
    assert!(text.contains("PAY-142 wasn't moved yet."), "{text}");
    assert!(w.t.fake.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn only_what_goes_to_the_team_takes_a_story_along() {
    let w = World::new().await;
    let pr = w.draft();
    let back = Deed::SetDraft {
        pr: pr.id.clone(),
        head: pr.head.clone(),
        draft: true,
    };
    for deed in [back, comment(&pr.id), merge(&pr)] {
        let errand = Errand {
            story: ready(&pr).story,
            ..deed.into()
        };
        let outcome = w.order(1, &errand, &Consent::None).await;
        assert!(matches!(outcome, Failed(_)), "{outcome:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_engine_finds_where_the_story_goes() {
    let w = World::new().await;

    let expected = trip("In Progress", "In Review");
    assert_eq!(w.look().await, Ok(ToReview::Goes(Box::new(expected))));

    w.t.act(move_to(STORY, "In Review")).await;
    let there = ToReview::There {
        key: key(STORY),
        status: "In Review".into(),
    };
    assert_eq!(w.look().await, Ok(there));
}

/// The team sent it back, and the board doesn't know that yet.
#[tokio::test(start_paused = true)]
async fn each_look_asks_jira_anew() {
    let w = World::new().await;
    w.t.moved_elsewhere(STORY, "In Progress", "To Do").await;

    let to = w.look().await.expect("an answer");

    assert_eq!(to.trip(), Some(&trip("To Do", "In Review")));
}

#[tokio::test(start_paused = true)]
async fn the_setting_decides_and_a_doubt_about_it_leaves_the_story() {
    let w = World::new().await;
    let set = |to| *w.t.fake.review_column.lock().expect("lock") = to;
    set(Ok(Some("To Do".into())));
    let why = w.why_it_stays().await;
    assert!(why.contains("comes after \"To Do\""), "{why}");

    set(Err(PortError::Refused(
        "The settings have a mistake.".into(),
    )));
    let why = w.why_it_stays().await;
    let expected = "The settings have a mistake. Until then, the story stays where it is.";
    assert_eq!(why, expected);
}

#[tokio::test(start_paused = true)]
async fn without_a_review_column_the_story_stays() {
    let w = World::new().await;
    *w.t.fake.ways.lock().expect("lock") = |ways| {
        let is_other = |status: &Status| status.name != "In Review";
        let others =
            |all: Option<Vec<Status>>| all.map(|all| all.into_iter().filter(is_other).collect());
        Ok(StoryWays {
            statuses: others(ways.statuses),
            ways: others(ways.ways),
            ..ways
        })
    };

    let why = w.why_it_stays().await;

    assert!(
        why.contains("found no column or status for reviews"),
        "{why}"
    );
}

#[tokio::test(start_paused = true)]
async fn two_review_columns_are_a_question() {
    let w = World::new().await;
    w.t.engine.change(|state| {
        state.board.columns.insert(
            2,
            Column {
                name: "Code Review".into(),
                statuses: vec![StatusId("77".into())],
                ..state.board.columns[2].clone()
            },
        );
    });
    *w.t.fake.ways.lock().expect("lock") = |mut ways| {
        let other = Status {
            id: StatusId("77".into()),
            name: "Code Review".into(),
        };
        ways.statuses.as_mut().expect("statuses").push(other);
        Ok(ways)
    };

    let why = w.why_it_stays().await;

    assert!(why.contains("\"In Review\" or \"Code Review\""), "{why}");
}

#[tokio::test(start_paused = true)]
async fn what_was_not_read_never_moves_a_story() {
    type Change = fn(StoryWays) -> Result<StoryWays, PortError>;
    let cases: [(Change, &str); 2] = [
        (
            |ways| Ok(StoryWays { ways: None, ..ways }),
            "where Jira lets you move",
        ),
        (
            |ways| {
                Ok(StoryWays {
                    statuses: None,
                    ..ways
                })
            },
            "which statuses this story can have",
        ),
    ];
    for (change, part) in cases {
        let w = World::new().await;
        *w.t.fake.ways.lock().expect("lock") = change;
        let why = w.why_it_stays().await;
        assert!(why.contains(part), "{why}");
    }

    let w = World::new().await;
    w.t.engine.change(|state| state.board.columns.clear());
    let why = w.why_it_stays().await;
    assert!(why.contains("the columns of the board"), "{why}");

    let w = World::new().await;
    w.t.fake
        .on_story(failing(PortError::NoAnswer("Jira didn't answer.".into())));
    assert_eq!(w.look().await, Err("Jira didn't answer.".into()));
    w.t.fake.on_story(Reply::default());

    w.t.engine
        .change(|state| state.board.stories.retain(|story| story.key != key(STORY)));
    let why = w.why_it_stays().await;
    assert_eq!(
        why,
        "The board doesn't show the story, so it stays where it is. Move it in Jira."
    );
}

/// Somebody can take away the columns of a Project, or give it some, after the last sync. Only
/// what the board of the user shows may change, also if the names fit.
#[tokio::test(start_paused = true)]
async fn no_story_moves_on_another_board_than_the_user_sees() {
    for is_shown_on_project in [true, false] {
        let w = World::new().await;
        *w.t.fake.review_column.lock().expect("lock") = Ok(Some("In Review".into()));
        if is_shown_on_project {
            w.t.engine.change(|state| {
                for story in &mut state.board.stories {
                    story.status.id = story.status.id.on_project();
                }
            });
        } else {
            *w.t.fake.ways.lock().expect("lock") = |mut ways| {
                let lists = [ways.statuses.as_mut(), ways.ways.as_mut()];
                let listed = lists.into_iter().flatten().flatten();
                for status in listed.chain([&mut ways.now]) {
                    status.id = status.id.on_project();
                }
                Ok(ways)
            };
        }

        let why = w.why_it_stays().await;

        assert!(why.contains("come from somewhere else by now"), "{why}");
    }
}

/// The columns can be those of another board by then.
#[tokio::test(start_paused = true)]
async fn another_login_during_the_look_ends_it() {
    let w = World::new().await;
    let engine = w.t.engine.clone();
    let other = move || engine.logins().send_modify(|login| *login += 1);
    *w.t.fake.meanwhile.lock().expect("lock") = Some(Box::new(other));

    let changed = "The login changed meanwhile.";
    assert_eq!(w.look().await, Err(changed.into()));
}

/// Nobody knows yet whether the team gets it.
#[tokio::test(start_paused = true)]
async fn what_github_only_took_does_not_move_the_story_yet() {
    let w = World::new().await;
    w.hands.answer(Ok(Made::Pending(None)));

    let outcome = w.agree_to(1, &ready(&w.draft())).await;

    let ActionOutcome::Taken { text, .. } = outcome else {
        panic!("{outcome:?}");
    };
    let end = "PAY-142 stays where it is. To move it, send the pull request to the team once \
        more, or move it on the board.";
    assert!(text.ends_with(end), "{text}");
    assert!(w.t.fake.changes().is_empty());
}

/// Jira can leave out the name of where the story is.
#[tokio::test(start_paused = true)]
async fn a_status_without_a_name_gets_it_from_the_list() {
    let w = World::new().await;
    *w.t.fake.ways.lock().expect("lock") = |mut ways| {
        ways.now.name.clear();
        Ok(ways)
    };

    let expected = trip("In Progress", "In Review");
    assert_eq!(w.look().await, Ok(ToReview::Goes(Box::new(expected))));
}

#[tokio::test(start_paused = true)]
async fn whoever_asks_somebody_again_takes_the_story_along() {
    let w = World::new().await;
    let pr = w.pr();
    let again = Deed::AskReviewers {
        pr: pr.id.clone(),
        head: pr.head.clone(),
        people: vec!["lena".into()],
    };
    let errand = Errand {
        story: ready(&pr).story,
        ..again.into()
    };

    let (text, is_whole) = read(w.agree_to(1, &errand).await);

    assert!(is_whole, "{text}");
    assert_eq!(w.status_in_jira().await, "In Review");
}

/// Begins to send the draft with its story. GitHub needs another second.
async fn sending(w: &World) -> JoinHandle<ActionOutcome> {
    w.hands.take_seconds(5);
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(4_000).await;
    doing
}

/// The user moves it on the board after the yes, while another change is on its way.
#[tokio::test(start_paused = true)]
async fn a_newer_move_of_the_user_is_never_lost() {
    for (first, last) in [
        (rank(STORY, None), "To Do"),
        (move_to(STORY, "To Do"), "Done"),
    ] {
        let w = World::new().await;
        let doing = sending(&w).await;
        w.t.fake.on_change(after(3));
        let first = w.t.start(first).await;
        let newer = w.t.start(move_to(STORY, last)).await;

        let (text, is_whole) = read(doing.await.expect("no panic"));

        assert!(matches!(first.await.expect("act"), Done(_)));
        let moved = Done(format!("Moved PAY-142 to {last}."));
        assert_eq!(newer.await.expect("act"), moved);
        assert_eq!(w.status_in_jira().await, last);
        assert!(!is_whole);
        let place = format!("was in In Progress and is now in {last}. To move it, send");
        assert!(text.contains(&place), "{text}");
    }
}

/// The other way round, the newer one counts too.
#[tokio::test(start_paused = true)]
async fn a_move_after_ours_replaces_it_and_we_say_so() {
    let w = World::new().await;
    w.t.fake.on_change(after(3));
    let first = w.t.start(rank(STORY, None)).await;
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(1_000).await;
    let newer = w.t.start(move_to(STORY, "To Do")).await;

    let (text, is_whole) = read(doing.await.expect("no panic"));

    assert!(!is_whole);
    let end = "PAY-142 wasn't moved, because of another change of it.";
    assert!(text.ends_with(end), "{text}");
    assert!(matches!(first.await.expect("act"), Done(_)));
    assert!(matches!(newer.await.expect("act"), Done(_)));
    assert_eq!(w.status_in_jira().await, "To Do");
}

/// Many teams let Jira do this once the pull request is ready.
#[tokio::test(start_paused = true)]
async fn a_story_that_got_there_meanwhile_is_no_problem() {
    for is_known in [false, true] {
        let w = World::new().await;
        let doing = sending(&w).await;
        w.t.moved_elsewhere(STORY, "In Progress", "In Review").await;
        if is_known {
            w.t.engine.sync().await;
        }

        let (text, is_whole) = read(doing.await.expect("no panic"));

        assert!(is_whole, "{text}");
        let end = " PAY-142 is in In Review already.";
        assert!(text.ends_with(end), "{text}");
        assert_eq!(w.t.now().log[0].result, "ok, nothing to change");
        // It wasn't us, so there is nothing to take back.
        let undone = w.t.undo().await;
        assert!(matches!(undone, Failed(_)), "{undone:?}");
        assert_eq!(w.status_in_jira().await, "In Review");
    }
}

#[tokio::test(start_paused = true)]
async fn a_move_of_the_user_meanwhile_is_not_someone_elses() {
    let w = World::new().await;
    let doing = sending(&w).await;
    w.t.act(move_to(STORY, "To Do")).await;

    let (text, _) = read(doing.await.expect("no panic"));

    assert!(text.contains("is now in To Do. To move it, send"), "{text}");
    assert!(!text.contains("Someone else"), "{text}");
}

/// Whoever has closed the window reads nothing else.
#[tokio::test(start_paused = true)]
async fn the_log_says_that_a_story_stayed() {
    let told = |w: &World| {
        let log = w.t.now().log.clone();
        let its = |entry: &&LogEntry| entry.target.as_deref() == Some(STORY);
        log.iter().find(its).map(|entry| entry.result.clone())
    };

    // Another owner, a question of Jira and a move of a colleague.
    let ways = vec![Choice {
        via: "51".into(),
        label: "Approve".into(),
    }];
    let w = World::new().await;
    let doing = sending(&w).await;
    w.t.engine.forget_client(w.t.me);
    w.give_to(Some("Mia"));
    doing.await.expect("no panic");
    let why = told(&w).expect("a line");
    assert!(why.starts_with("PAY-142 stays where it is, because it's the story of"));

    let w = World::new().await;
    let doing = sending(&w).await;
    w.t.engine.forget_client(w.t.me);
    w.t.fake.on_change(failing(PortError::Choose(ways)));
    doing.await.expect("no panic");
    assert!(told(&w).is_some());

    let w = World::new().await;
    let doing = sending(&w).await;
    w.t.engine.forget_client(w.t.me);
    w.t.moved_elsewhere(STORY, "In Progress", "To Do").await;
    doing.await.expect("no panic");
    assert!(told(&w).is_some());

    // An older try that was found, one that GitHub only took, and one that got lost.
    let w = World::new().await;
    let errand = ready(&w.draft());
    w.hands.answer(Err(lost()));
    w.agree_to(1, &errand).await;
    assert_eq!(told(&w), None);
    w.hands.find(Ok(Found::Made(Made::Done)));
    w.order(2, &errand, &Consent::None).await;
    let why = told(&w).expect("a line");
    assert!(why.starts_with("PAY-142 wasn't moved yet."), "{why}");

    let w = World::new().await;
    w.hands.answer(Ok(Made::Pending(None)));
    w.agree_to(1, &errand).await;
    let why = told(&w).expect("a line");
    assert!(why.starts_with("PAY-142 stays where it is."), "{why}");

    // With another login to GitHub, there is not even a question about a lost answer.
    let w = World::new().await;
    w.hands.answer(Err(lost()));
    let doing = sending(&w).await;
    let other = Some("mia".into());
    w.t.engine.change(|state| state.github.me_now = other);
    let end = text(doing.await.expect("no panic"));
    assert!(end.ends_with("PAY-142 wasn't moved."), "{end}");
    assert_eq!(told(&w).expect("a line"), "PAY-142 wasn't moved.");
}

/// The user goes on with the story, while a rule in Jira has done our move.
#[tokio::test(start_paused = true)]
async fn what_waits_behind_a_story_that_got_there_still_goes() {
    let w = World::new().await;
    let errand = ready(&w.draft());
    w.order(1, &errand, &Consent::None).await;
    w.t.fake.on_change(reading_after(3));
    let (engine, client, me) = (w.t.engine.clone(), w.t.me, w.login());
    let doing =
        tokio::spawn(async move { engine.do_deed(client, 1, Some(&me), errand, &YES).await });
    wait_ms(1_000).await;
    w.t.moved_elsewhere(STORY, "In Progress", "In Review").await;
    let newer = w.t.start(move_to(STORY, "Done")).await;

    let (text, is_whole) = read(doing.await.expect("no panic"));

    assert!(is_whole, "{text}");
    assert_eq!(
        newer.await.expect("act"),
        Done("Moved PAY-142 to Done.".into())
    );
}

/// Nobody can tell yet where an undo that waits leads.
#[tokio::test(start_paused = true)]
async fn the_log_also_says_that_a_story_was_busy() {
    let w = World::new().await;
    let doing = sending(&w).await;
    w.t.fake.on_change(after(3));
    let first = w.t.start(move_to(STORY, "To Do")).await;
    let undo = w.t.start(w.t.latest_undo()).await;

    let (text, is_whole) = read(doing.await.expect("no panic"));

    assert!(!is_whole);
    let log = w.t.now().log.clone();
    let is_told = |entry: &LogEntry| text.contains(&entry.result);
    let its = log.iter().filter(|entry| entry.what == "move to In Review");
    assert_eq!(
        its.filter(|entry| is_told(entry)).count(),
        1,
        "{text} {log:#?}"
    );
    first.await.expect("act");
    undo.await.expect("act");
}

/// The other change says why, and nobody made one in between.
#[tokio::test(start_paused = true)]
async fn a_stop_while_our_move_waits_is_no_success() {
    let w = World::new().await;
    let doing = sending(&w).await;
    w.t.fake.on_change(after(30));
    let _first = w.t.start(rank(STORY, None)).await;
    let newer = w.t.start(move_to(STORY, "To Do")).await;
    wait_ms(2_000).await;

    w.t.engine.give_up_waiting();

    let (text, is_whole) = read(doing.await.expect("no panic"));
    assert!(!is_whole);
    let end = "PAY-142 wasn't moved, because of another change of it.";
    assert!(text.ends_with(end), "{text}");
    assert!(matches!(newer.await.expect("act"), Failed(_)));
    w.t.engine.give_up_running();
}

/// The board can be older than what Jira has just said.
#[tokio::test(start_paused = true)]
async fn only_a_fresh_look_tells_that_a_story_got_there() {
    let no_answer = failing(PortError::NoAnswer("Jira didn't answer.".into()));
    for sync in [no_answer, missing(&[Some(42)])] {
        let w = World::new().await;
        let doing = sending(&w).await;
        w.t.moved_elsewhere(STORY, "In Progress", "In Review").await;
        w.t.engine.sync().await;
        w.t.moved_elsewhere(STORY, "In Review", "Done").await;
        w.t.fake.on_fetch(sync);

        let (text, is_whole) = read(doing.await.expect("no panic"));

        assert_eq!(w.t.status(STORY), "In Review");
        assert!(!is_whole);
        assert!(text.contains("is now in Done"), "{text}");
    }
}
