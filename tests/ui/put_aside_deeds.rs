//! Putting saved work back, and deleting it for good.

use crossterm::event::KeyCode;
use cruisectl::domain::put_aside::{
    AsideCommit, AsideDeletion, AsideFiles, AsideId, AsideKind, AsideList, AsideMark, FirstOf,
    OnlyAside, PutBack, RescuedWork,
};
use cruisectl::domain::{Sha, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::lists::*;
use super::put_aside::{
    all, assert_says, below, commits, entry, first_of, looked, nothing, showing, three,
};
use super::support::*;

const PATH: &str = "/home/me/work/shop/pay/feat~PAY-142-card-form";

fn id() -> AsideId {
    three().entries[0].id.clone()
}

/// The number and the entry of the only wish.
#[track_caller]
fn put_back(effects: &[Effect]) -> (u64, AsideId) {
    match effects {
        [Effect::Send(ToEngine::PutBack { ask, id })] => (*ask, id.clone()),
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn delete(effects: &[Effect]) -> (u64, AsideId, Option<AsideMark>) {
    match effects {
        [Effect::Send(ToEngine::DeleteAside { ask, id, agreed })] => {
            (*ask, id.clone(), agreed.clone())
        }
        other => panic!("{other:?}"),
    }
}

fn mark(text: &str) -> AsideMark {
    AsideMark(text.into())
}

fn asks(ui: &mut Ui, ask: u64, only: OnlyAside, mark: AsideMark) {
    let only = Box::new(only);
    let answer = Ok(Box::new(AsideDeletion::Asks { only, mark }));
    ui.app.on_message(ToUi::DeleteAside { ask, answer });
    ui.buffer();
}

/// The question of the first one, with this in it.
fn asked_about(only: OnlyAside) -> Ui {
    let mut ui = looked(Ok(nothing()));
    ui.size = (80, 45);
    let (ask, ..) = delete(&ui.keys("x"));
    asks(&mut ui, ask, only, mark("one"));
    ui
}

/// The text of the question, without the breaks of its lines.
fn question(ui: &Ui) -> String {
    let rows = ui.below().into_iter().skip(1);
    let is_answer = |row: &String| ["❯ Not now", "❯ Keep it"].iter().any(|no| row.contains(no));
    let rows = rows.take_while(|row| !is_answer(row));
    let rows: Vec<_> = rows.map(|row| row.trim().to_owned()).collect();
    rows.join(" ")
}

#[track_caller]
fn assert_asks(ui: &Ui, text: &str) {
    assert!(question(ui).contains(text), "no {text:?} in\n{}", ui.text());
}

/// Whether the list is read anew at once and not only with the next round.
fn reads_the_list_again(ui: &mut Ui) -> bool {
    ui.looks_for(now())
        .is_some_and(|(_, at)| at == Subject::PutAside)
}

#[test]
fn the_hints_name_both() {
    let ui = showing(three());
    assert!(ui.hints().contains("r Put back"), "{}", ui.hints());
    assert!(ui.hints().contains("x Delete"), "{}", ui.hints());
}

#[test]
fn it_goes_back_only_after_a_yes() {
    let mut ui = looked(Ok(nothing()));
    assert_eq!(ui.keys("r"), []);
    assert_says(&ui, "Put back feat/PAY-142-card-form in shop/pay?");
    insta::assert_snapshot!("put_aside_back_80x24", ui.text());
    assert_eq!(ui.keys("n"), []);

    ui.keys("r");
    let (ask, what) = put_back(&ui.keys("y"));
    assert_eq!(what, id());
    assert_says(&ui, "Putting it back...");

    let answer = Ok(Box::new(PutBack::WorkFolder(PATH.into())));
    ui.app.on_message(ToUi::PutBack { ask, answer });

    assert_says(&ui, &format!("The work folder is back in {PATH}."));
    assert!(!ui.shows("Putting it back"), "{}", ui.text());
    assert!(reads_the_list_again(&mut ui));
}

/// An agent that works by itself takes over what is in its Git folder.
#[test]
fn before_the_yes_the_user_knows_what_becomes_of_it() {
    let texts = [
        (AsideKind::WorkFolder, "goes back to its place"),
        (
            AsideKind::WorkFolder,
            "the next agent there takes that over",
        ),
        (AsideKind::AgentGit, "though nobody has looked at them"),
        (AsideKind::AgentGit, "and they stay in this list too"),
        (AsideKind::LeftByAgent, "They are on no branch there"),
    ];
    for (kind, text) in texts {
        let mut ui = showing(AsideList {
            entries: vec![entry(kind, "a", 3)],
            unread: Vec::new(),
        });
        ui.keys("r");
        assert_asks(&ui, text);
    }
}

#[test]
fn it_says_where_the_commits_are_and_what_is_not_there() {
    let rescued = RescuedWork {
        path: PATH.into(),
        commits: commits(2),
        staged: first_of(1),
        repos: first_of(2),
    };
    let answers = [
        (
            PutBack::AgentGit(PATH.into()),
            vec!["The agent has its commits again, for the work folder"],
        ),
        (
            PutBack::NewFolder(RescuedWork {
                staged: first_of(0),
                repos: first_of(0),
                ..rescued.clone()
            }),
            vec![
                "There is a new work folder with 2 commits",
                "refs/agent/kept",
            ],
        ),
        (
            PutBack::NewFolder(rescued),
            vec!["Not in it: 1 staged file and 2 other repos."],
        ),
    ];
    for (answer, texts) in answers {
        let is_whole = !texts[0].starts_with("Not");
        let mut ui = showing(three());
        ui.keys("r");
        let (ask, _) = put_back(&ui.keys("y"));
        let answer = Ok(Box::new(answer));
        ui.app.on_message(ToUi::PutBack { ask, answer });
        for text in texts {
            assert_says(&ui, text);
        }
        assert_eq!(below(&ui).contains("Not in it"), !is_whole, "{}", ui.text());
    }
}

#[test]
fn it_says_why_it_was_not_put_back() {
    let mut ui = looked(Ok(nothing()));
    ui.keys("r");
    let (ask, _) = put_back(&ui.keys("y"));
    let answer = Err("There is another work folder in its place.".into());
    ui.app.on_message(ToUi::PutBack { ask, answer });
    assert_says(&ui, "There is another work folder in its place.");
    ui.key(KeyCode::Esc);
    assert!(!ui.shows("Putting it back"), "{}", ui.text());
    assert!(reads_the_list_again(&mut ui));
}

/// Nothing goes before the user has read what would be lost, and the yes is for exactly that.
#[test]
fn it_is_deleted_only_after_a_yes_to_what_would_be_lost() {
    let mut ui = looked(Ok(nothing()));
    ui.size = (80, 45);
    let (ask, what, agreed) = delete(&ui.keys("x"));
    assert_eq!((what, agreed), (id(), None));
    assert_says(
        &ui,
        "Looking at what would be lost with it, also on GitHub...",
    );

    let only = OnlyAside {
        own: commits(2),
        files: Some(AsideFiles {
            changed: first_of(1),
            new: first_of(12),
            ignored: first_of(0),
        }),
        ..nothing()
    };
    asks(&mut ui, ask, only, mark("one"));

    let texts = [
        "Delete feat/PAY-142-card-form in shop/pay for good?",
        "2 commits:",
        "1 changed file:",
        "12 new files or folders:",
        "Nothing can bring it back.",
    ];
    for text in texts {
        assert_asks(&ui, text);
    }
    assert!(!ui.shows("would be lost with it, also"), "{}", ui.text());
    insta::assert_snapshot!("put_aside_delete_80x45", ui.text());

    let (ask, what, agreed) = delete(&ui.keys("y"));
    assert_eq!((what, agreed), (id(), Some(mark("one"))));
    assert_says(&ui, "Deleting it...");
    let answer = Ok(Box::new(AsideDeletion::Deleted { rest: None }));
    ui.app.on_message(ToUi::DeleteAside { ask, answer });
    assert_says(&ui, "Deleted feat/PAY-142-card-form in shop/pay.");
    assert!(reads_the_list_again(&mut ui));
}

/// A work folder can be put aside twice for one branch.
#[test]
fn the_question_says_which_of_two_with_one_name() {
    let mut list = three();
    list.entries[1].branch = list.entries[0].branch.clone();
    list.entries[1].path = "/home/me/other-place".into();
    let mut ui = showing(list);
    ui.size = (80, 45);
    ui.keys("jr");
    assert_asks(&ui, "Put back feat/PAY-142-card-form in shop/pay?");
    assert_asks(&ui, "This is about /home/me/other-place.");
    ui.keys("n");
    let (ask, ..) = delete(&ui.keys("x"));
    asks(&mut ui, ask, nothing(), mark("one"));
    assert_asks(&ui, "This is about /home/me/other-place.");
}

#[test]
fn a_no_deletes_nothing() {
    let mut ui = asked_about(nothing());
    assert_eq!(ui.keys("n"), []);
    assert_shows(&ui, &["feat/PAY-142-card-form"]);
}

#[test]
fn nothing_is_asked_as_if_it_was_harmless_while_somebody_did_not_look() {
    let ui = asked_about(nothing());
    assert_asks(&ui, "Nothing would be lost with it");

    let unsure = [
        OnlyAside {
            files: None,
            ..nothing()
        },
        OnlyAside {
            repos: first_of(1),
            ..nothing()
        },
        OnlyAside {
            too_deep: first_of(1),
            ..nothing()
        },
    ];
    for only in unsure {
        let ui = asked_about(only);
        assert_asks(&ui, "Nobody looked");
        assert!(!question(&ui).contains("Nothing would be"), "{}", ui.text());
    }
}

#[test]
fn a_long_list_is_cut_and_says_how_to_see_the_rest() {
    let names: Vec<String> = (1..=7).map(|n| format!("src/part_{n}.rs")).collect();
    let seven = FirstOf {
        total: names.len(),
        first: names,
    };
    let ui = asked_about(OnlyAside {
        staged: seven,
        ..nothing()
    });
    assert_asks(&ui, "- src/part_5.rs");
    assert_asks(&ui, "- and 2 more");
    assert!(!ui.shows("part_6"), "{}", ui.text());
    assert_asks(&ui, "keep it and press Enter in the list");

    for only in [
        OnlyAside {
            own: commits(7),
            ..nothing()
        },
        OnlyAside {
            agent: commits(7),
            ..nothing()
        },
    ] {
        assert_asks(&asked_about(only), "keep it and press Enter in the list");
    }

    let ui = asked_about(OnlyAside {
        staged: first_of(1),
        ..nothing()
    });
    assert!(!question(&ui).contains("more"), "{}", ui.text());
}

/// The yes was for something else.
#[test]
fn what_has_changed_since_is_asked_again() {
    let mut ui = asked_about(nothing());
    assert!(!question(&ui).contains("has changed"), "{}", ui.text());
    let (ask, ..) = delete(&ui.keys("y"));
    let only = OnlyAside {
        staged: first_of(1),
        ..nothing()
    };
    asks(&mut ui, ask, only, mark("two"));

    assert_asks(
        &ui,
        "what would be lost has changed since you were asked, in it or on GitHub.",
    );
    assert!(!ui.shows("Deleting it..."), "{}", ui.text());
    assert_asks(&ui, "1 staged file:");
    let (.., agreed) = delete(&ui.keys("y"));
    assert_eq!(agreed, Some(mark("two")));
}

#[test]
fn a_rest_and_a_failure_are_told() {
    let answers = [
        (
            Ok(Box::new(AsideDeletion::Deleted {
                rest: Some(PATH.into()),
            })),
            format!("but not all of it. The rest is in {PATH}"),
        ),
        (
            Err("A terminal is still open in it.".into()),
            "A terminal is still open in it.".into(),
        ),
    ];
    for (answer, text) in answers {
        let mut ui = asked_about(nothing());
        let (ask, ..) = delete(&ui.keys("y"));
        ui.app.on_message(ToUi::DeleteAside { ask, answer });
        assert_says(&ui, &text);
        ui.key(KeyCode::Esc);
        assert!(!ui.shows("Deleting it..."), "{}", ui.text());
        assert!(reads_the_list_again(&mut ui));
    }
}

#[test]
fn a_second_wish_waits_for_the_first_answer() {
    let mut ui = showing(three());
    let (ask, ..) = delete(&ui.keys("x"));
    assert_eq!(ui.keys("x"), []);
    assert_says(&ui, "still at the last thing");

    // Another one can go meanwhile.
    go_to(&mut ui, "fix/refund");
    let (_, other, _) = delete(&ui.keys("x"));
    assert_ne!(other, id());

    // The question still is about the first one, wherever the cursor is.
    asks(&mut ui, ask, nothing(), mark("one"));
    assert_asks(&ui, "Delete feat/PAY-142-card-form in shop/pay for good?");
}

/// Else a key for the form deletes something.
#[test]
fn the_question_waits_behind_what_is_open() {
    let mut ui = showing(three());
    let (ask, ..) = delete(&ui.keys("x"));
    ui.keys("w");
    assert_shows(&ui, &["New story"]);
    asks(&mut ui, ask, nothing(), mark("one"));
    assert!(!ui.shows("for good?"), "{}", ui.text());
    ui.key(KeyCode::Esc);
    assert_shows(&ui, &["for good?"]);
}

#[test]
fn the_question_comes_over_the_page_of_a_work() {
    let mut ui = showing(three());
    let (ask, ..) = delete(&ui.keys("x"));
    ui.key(KeyCode::Enter);
    asks(&mut ui, ask, nothing(), mark("one"));
    assert_shows(&ui, &["for good?", "A whole work folder"]);
    ui.keys("n");
    assert!(!ui.shows("for good?"), "{}", ui.text());
    assert_shows(&ui, &["To get a file back"]);
}

#[test]
fn without_an_answer_nobody_says_that_it_worked() {
    let mut ui = asked_about(nothing());
    delete(&ui.keys("y"));
    ui.app.on_message(ToUi::Bye);
    assert_says(&ui, "the work may be deleted already");
    ui.app.on_message(same_version());
    assert!(reads_the_list_again(&mut ui));

    let mut ui = showing(three());
    ui.keys("r");
    put_back(&ui.keys("y"));
    ui.app.on_message(ToUi::Bye);
    assert_says(&ui, "the work may be back in its place already");

    // It only looked.
    let mut ui = showing(three());
    delete(&ui.keys("x"));
    ui.app.on_message(ToUi::Bye);
    assert!(!ui.shows("may be"), "{}", ui.text());
    assert!(!ui.shows("would be lost with it, also"), "{}", ui.text());
    ui.keys("x");
    assert!(!ui.shows("would be lost with it, also"), "{}", ui.text());
}

/// The message line promises that `r` restarts it.
#[test]
fn without_an_engine_r_restarts_it() {
    let mut ui = showing(three());
    ui.app.on_message(ToUi::Bye);
    assert!(!ui.hints().contains("Put back"), "{}", ui.hints());
    ui.keys("r");
    assert!(!ui.shows("Put back feat/"), "{}", ui.text());
}

/// It isn't about what lies below the story.
#[test]
fn an_open_story_keeps_the_keys_from_the_list() {
    let mut ui = showing(three());
    ui.keys("gn");
    assert!(!ui.shows("Put aside"), "{}", ui.text());
    for key in ["x", "r"] {
        assert_eq!(ui.keys(key), []);
        assert!(!ui.shows("Please confirm"), "{}", ui.text());
    }
    assert!(!ui.hints().contains("Put back"), "{}", ui.hints());
}

#[test]
fn both_work_with_the_mouse() {
    let mut ui = showing(three());
    ui.click("Put back");
    assert_asks(&ui, "Put back feat/PAY-142-card-form");
    ui.click("❯ Not now");
    let (_, what, _) = delete(&ui.click("Delete"));
    assert_eq!(what, id());
}

#[test]
fn what_nobody_could_read_is_neither_put_back_nor_deleted() {
    let mut ui = showing(all());
    assert!(!ui.hints().contains("Delete"), "{}", ui.hints());
    for key in ["x", "r"] {
        assert_eq!(ui.keys(key), []);
        assert_says(&ui, "Nobody could read this, so");
    }
}

/// Perhaps nobody has read the list yet, so it doesn't say that there is none.
#[test]
fn without_an_entry_nobody_says_that_it_could_not_be_read() {
    let says_so = |ui: &mut Ui| {
        for key in ["x", "r"] {
            assert_eq!(ui.keys(key), []);
            assert_says(ui, "No saved work is chosen here.");
        }
    };
    says_so(&mut showing(AsideList::default()));
    says_so(&mut open(":saved", snapshot()));
    let mut filtered = showing(all());
    filtered.keys("/nowhere");
    filtered.key(KeyCode::Enter);
    says_so(&mut filtered);
}

/// At this size, most of it is below the edge.
#[test]
fn a_yes_counts_only_after_all_that_would_be_lost_was_shown() {
    let mut ui = looked(Ok(nothing()));
    ui.size = (80, 24);
    let (ask, ..) = delete(&ui.keys("x"));
    let only = OnlyAside {
        own: commits(7),
        agent: commits(7),
        staged: first_of(7),
        ..nothing()
    };
    asks(&mut ui, ask, only, mark("one"));
    assert!(!ui.shows("Nothing can bring it back."), "{}", ui.text());
    assert_eq!(ui.keys("y"), []);

    for _ in 0..40 {
        ui.keys("j");
        ui.buffer();
    }

    assert_shows(&ui, &["Nothing can bring it back."]);
    let (.., agreed) = delete(&ui.keys("y"));
    assert_eq!(agreed, Some(mark("one")));
}

#[test]
fn a_long_name_is_whole_in_the_question() {
    let name = format!("services/{}src/main/File1.java", "deep-folder/".repeat(7));
    let ui = asked_about(OnlyAside {
        staged: FirstOf {
            first: vec![name.clone()],
            total: 1,
        },
        ..nothing()
    });
    let text = question(&ui).replace(' ', "");
    assert!(text.contains(&format!("-{name}")), "{}", ui.text());
}

#[test]
fn hidden_letters_stay_out_of_the_question_and_the_answer() {
    let hidden = "a\u{e0041}b";
    let name = || FirstOf {
        first: vec![hidden.into()],
        total: 1,
    };
    let commit = AsideCommit {
        id: Sha("1f0c2ab".into()),
        title: hidden.into(),
        date: None,
        is_amended: true,
    };
    let commits = || FirstOf {
        first: vec![commit.clone()],
        total: 1,
    };
    let mut list = three();
    list.entries[0].branch = hidden.into();
    list.entries[0].id.repo = hidden.into();
    list.entries[0].path = hidden.into();
    let mut ui = showing(list);
    ui.size = (80, 45);
    ui.keys("r");
    assert_asks(&ui, "Put back ab in ab?");
    assert_asks(&ui, "This is about ab.");
    let (ask, _) = put_back(&ui.keys("y"));
    let answer = Ok(Box::new(PutBack::WorkFolder(hidden.into())));
    ui.app.on_message(ToUi::PutBack { ask, answer });
    assert_says(&ui, "back in ab.");

    let (ask, ..) = delete(&ui.keys("x"));
    let only = OnlyAside {
        own: commits(),
        agent: commits(),
        staged: name(),
        files: Some(AsideFiles {
            changed: name(),
            new: name(),
            ignored: name(),
        }),
        repos: name(),
        too_deep: name(),
    };
    asks(&mut ui, ask, only, mark("one"));
    let text = question(&ui);
    assert_eq!(text.matches("- ab").count(), 8, "{}", ui.text());
    assert_eq!(text.matches("(an earlier version)").count(), 2);
    assert!(!ui.text().contains('\u{e0041}'), "{}", ui.text());
}
