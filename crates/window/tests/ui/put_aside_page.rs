//! What `Enter` opens in the list of saved work: all that is known about one of them.

use crossterm::event::KeyCode;
use cruisectl::domain::put_aside::{
    AsideCommit, AsideFiles, AsideKind, AsideList, FirstOf, OnlyAside,
};
use cruisectl::domain::{Content, Sha, Subject};
use cruisectl::protocol::ToUi;

use super::lists::*;
use super::put_aside::{
    all, answer, assert_says, below, commits, entry, first_of, looked, nothing, showing, three,
};
use super::support::*;

const LOST: &str = "Nothing would be lost with it";
const NOT_COUNTED: &str = "its changed, new and ignored files aren't counted.";

fn names(names: &[&str]) -> FirstOf<String> {
    FirstOf {
        first: names.iter().map(|name| (*name).into()).collect(),
        total: names.len(),
    }
}

fn commit(id: &str, title: &str) -> AsideCommit {
    AsideCommit {
        id: Sha(id.into()),
        title: title.into(),
        date: Some(ago(4 * 24 * 60)),
        is_amended: false,
    }
}

fn of(commits: Vec<AsideCommit>) -> FirstOf<AsideCommit> {
    FirstOf {
        total: commits.len(),
        first: commits,
    }
}

/// One of all there can be.
fn full() -> OnlyAside {
    let amended = AsideCommit {
        is_amended: true,
        ..commit("77aa001", "Add the card frm")
    };
    OnlyAside {
        own: of(vec![commit("1f0c2ab", "Add the card form"), amended]),
        agent: of(vec![commit("9be0031", "Check the date of the card")]),
        staged: names(&["src/date.rs"]),
        files: Some(AsideFiles {
            changed: names(&["src/card.rs", "src/form.rs"]),
            new: names(&["notes/"]),
            ignored: names(&[".env"]),
        }),
        repos: names(&["vendor/bank"]),
        too_deep: names(&["fixtures/a/b/c"]),
    }
}

/// The page of the first one.
fn page(only: OnlyAside) -> Ui {
    let mut ui = looked(Ok(only));
    ui.size = (80, 60);
    ui.key(KeyCode::Enter);
    ui
}

/// The page asks for itself, the list has its own answer.
fn opened(only: Result<OnlyAside, &str>) -> Ui {
    let mut ui = page(nothing());
    let at = Subject::OnlyAside(three().entries[0].id.clone());
    let only = only.map(|only| Content::OnlyAside(Box::new(only)));
    answer(&mut ui, &at, only);
    ui
}

pub fn opened_full() -> Ui {
    opened(Ok(full()))
}

#[test]
fn enter_shows_every_commit_and_file_by_name() {
    let ui = opened(Ok(full()));

    let texts = [
        "feat/PAY-142-card-form in shop/pay",
        "Other repos",
        "vendor/bank",
        "Very deep folders",
        "fixtures/a/b/c",
        "Commits",
        "Add the card form",
        "Commits of the agent",
        "Check the date of the card",
        "Staged files",
        "src/date.rs",
        "Changed files",
        "src/card.rs",
        "src/form.rs",
        "New files and folders",
        "notes/",
        "Ignored files and folders",
        ".env",
    ];
    assert_order(&ui, &texts);
    insta::assert_snapshot!("put_aside_page_80x60", ui.text());
}

#[test]
fn only_what_is_there_has_a_heading() {
    let ui = opened(Ok(OnlyAside {
        own: of(vec![commit("1f0c2ab", "Add the card form")]),
        ..nothing()
    }));
    assert_shows(&ui, &["Commits", "Add the card form"]);
    for heading in [
        "Commits of the agent",
        "Staged",
        "Changed",
        "New",
        "Ignored",
        "Other repos",
    ] {
        assert!(!ui.shows(heading), "{heading} in\n{}", ui.text());
    }
    assert!(!below(&ui).contains(LOST), "{}", ui.text());
}

#[test]
fn it_says_how_many_more_there_are() {
    let ui = opened(Ok(OnlyAside {
        own: commits(3),
        staged: first_of(2),
        ..nothing()
    }));
    assert_says(&ui, "Commits 3");
    assert_says(&ui, "and 2 more");
    assert_says(&ui, "Staged files 2 src/card.rs and 1 more");
}

#[test]
fn it_says_that_nothing_would_be_lost_only_if_that_is_sure() {
    let ui = opened(Ok(nothing()));
    assert_says(
        &ui,
        "Nothing would be lost with it, going by what was last loaded from GitHub.",
    );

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
        let ui = opened(Ok(only));
        assert!(!below(&ui).contains(LOST), "{}", ui.text());
        assert!(!below(&ui).contains("nowhere else"), "{}", ui.text());
    }
}

#[test]
fn what_nobody_looked_into_comes_first() {
    let ui = opened(Ok(OnlyAside {
        files: None,
        repos: names(&["vendor/bank"]),
        own: of(vec![commit("1f0c2ab", "Add the card form")]),
        ..nothing()
    }));
    assert_order(
        &ui,
        &[
            "Nobody looked into 1 other repo",
            "vendor/bank",
            "Add the card form",
        ],
    );
    assert_says(&ui, NOT_COUNTED);

    let ui = opened(Ok(OnlyAside {
        files: None,
        ..nothing()
    }));
    assert_says(&ui, NOT_COUNTED);
}

/// Else it looks like work that the branch doesn't have.
#[test]
fn an_earlier_version_of_a_commit_is_marked() {
    let ui = opened(Ok(full()));
    let line = |text: &str| ui.lines()[line_of(&ui, text)].clone();
    assert!(
        line("Add the card frm").contains("earlier version"),
        "{}",
        ui.text()
    );
    assert!(
        !line("Add the card form").contains("earlier version"),
        "{}",
        ui.text()
    );
}

#[test]
fn the_names_are_safe_to_show() {
    let hidden = "a\u{e0041}b";
    let mut list = three();
    list.entries[0].branch = format!("feat/{hidden}");
    let at = Subject::OnlyAside(list.entries[0].id.clone());
    let mut ui = showing(list);
    ui.size = (80, 60);
    ui.key(KeyCode::Enter);
    let only = OnlyAside {
        own: of(vec![commit("1f0c2ab", hidden)]),
        agent: of(vec![commit("9be0031", hidden)]),
        staged: names(&[hidden]),
        files: Some(AsideFiles {
            changed: names(&[hidden]),
            new: names(&[hidden]),
            ignored: names(&[hidden]),
        }),
        repos: names(&[hidden]),
        too_deep: names(&[hidden]),
    };
    answer(&mut ui, &at, Ok(Content::OnlyAside(Box::new(only))));

    let found = ui.text().matches("ab").count();
    assert!(found >= 9, "{found} in\n{}", ui.text());
    assert!(!ui.text().contains('\u{e0041}'), "{}", ui.text());
}

#[test]
fn it_says_that_it_reads_and_why_it_could_not() {
    let list = three();
    let at = Subject::OnlyAside(list.entries[0].id.clone());
    let mut ui = showing(list);
    ui.key(KeyCode::Enter);
    assert_says(&ui, "Loading...");
    assert!(!below(&ui).contains(LOST), "{}", ui.text());

    answer(&mut ui, &at, Err("The folder isn't there any more."));
    assert_says(&ui, "The folder isn't there any more.");
    assert!(!below(&ui).contains(LOST), "{}", ui.text());
    assert_shows(&ui, &["R Reload"]);
}

#[test]
fn an_old_answer_stays_on_the_page_and_says_so() {
    let mut ui = opened(Ok(full()));
    let (ask, at) = ui.looks_for(ago(-1)).expect("a question");
    assert!(matches!(at, Subject::OnlyAside(_)), "{at:?}");
    let answer = Err("Git didn't answer.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert_says(&ui, "This is from");
    assert_shows(&ui, &["Add the card form"]);
}

#[test]
fn esc_leads_back_to_the_same_row() {
    let mut ui = showing(three());
    go_to(&mut ui, "fix/refund");
    let row = cursor_row(&ui);
    ui.key(KeyCode::Enter);
    assert!(!ui.shows("docs/fees"), "{}", ui.text());

    ui.key(KeyCode::Esc);

    assert_eq!(cursor_row(&ui), row);
}

#[test]
fn a_double_click_opens_it_too() {
    let mut ui = showing(three());
    ui.double_click("docs/fees");
    assert_shows(&ui, &["docs/fees in shop/pay", "Esc Close"]);
    assert!(!ui.shows("fix/refund"), "{}", ui.text());
}

#[test]
fn a_long_page_can_be_searched() {
    let many: Vec<String> = (1..=90).map(|n| format!("src/part_{n}.rs")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut ui = opened(Ok(OnlyAside {
        staged: names(&many),
        ..nothing()
    }));
    assert!(!ui.shows("src/part_77.rs"), "{}", ui.text());
    ui.keys("/part_77");
    ui.key(KeyCode::Enter);
    assert_shows(&ui, &["src/part_77.rs", "Search: part_77"]);
}

#[test]
fn what_nobody_could_read_has_no_page() {
    let mut ui = showing(all());
    assert!(!ui.hints().contains("Open"), "{}", ui.hints());
    ui.key(KeyCode::Enter);
    assert_says(&ui, "There is nothing to open here.");
}

#[test]
fn the_hints_offer_to_open_one() {
    let ui = showing(three());
    assert!(ui.hints().contains("Enter Open"), "{}", ui.hints());
}

#[test]
fn how_to_get_it_back_depends_on_what_it_is() {
    let page = |kind| {
        let list = AsideList {
            entries: vec![entry(kind, "a", 3)],
            unread: Vec::new(),
        };
        let mut ui = showing(list);
        ui.key(KeyCode::Enter);
        ui
    };
    assert_says(
        &page(AsideKind::WorkFolder),
        "To get a file back, copy it out of this folder.",
    );
    for kind in [AsideKind::AgentGit, AsideKind::LeftByAgent] {
        assert_says(&page(kind), "Run no Git command inside of this folder");
    }
}

/// A commit can't be copied, and one kind of them is in a Git folder that isn't safe.
#[test]
fn commits_have_their_own_advice() {
    const OWN: &str = "use Git in this folder";
    const AGENT: &str = "Run no Git command inside of that";
    let ui = opened(Ok(OnlyAside {
        own: commits(1),
        ..nothing()
    }));
    assert_says(&ui, OWN);
    assert!(!below(&ui).contains(AGENT), "{}", ui.text());

    let ui = opened(Ok(OnlyAside {
        agent: commits(1),
        ..nothing()
    }));
    assert_says(&ui, AGENT);
    assert_says(&ui, ".git/agent.git");
    assert!(!below(&ui).contains(OWN), "{}", ui.text());
}

/// There, all is in the Git folder of the agent.
#[test]
fn nobody_is_sent_into_the_git_folder_of_an_agent() {
    for kind in [AsideKind::AgentGit, AsideKind::LeftByAgent] {
        let list = AsideList {
            entries: vec![entry(kind, "a", 3)],
            unread: Vec::new(),
        };
        let at = Subject::OnlyAside(list.entries[0].id.clone());
        let mut ui = showing(list);
        ui.size = (80, 60);
        ui.key(KeyCode::Enter);
        let only = OnlyAside {
            own: commits(1),
            agent: commits(1),
            ..nothing()
        };
        answer(&mut ui, &at, Ok(Content::OnlyAside(Box::new(only))));

        assert_shows(&ui, &["Commits of the agent"]);
        assert!(!below(&ui).contains("use Git in"), "{}", ui.text());
        let warnings = below(&ui).matches("Run no Git command").count();
        assert_eq!(warnings, 1, "{}", ui.text());
    }
}

/// Else somebody deletes a folder with the only copy of a file.
#[test]
fn the_search_does_not_deny_what_it_does_not_know() {
    let mut ui = opened(Ok(OnlyAside {
        staged: first_of(33),
        ..nothing()
    }));
    assert_says(&ui, "and 32 more, which the search doesn't find");
    ui.keys("/many_230");
    assert_says(&ui, "no match in what is listed");

    let mut ui = opened(Ok(OnlyAside {
        staged: first_of(1),
        ..nothing()
    }));
    ui.keys("/many_230");
    assert_says(&ui, "no match");
    assert!(!below(&ui).contains("in what is listed"), "{}", ui.text());
}

#[test]
fn the_search_does_not_deny_what_nobody_looked_into() {
    let unread = [
        Ok(OnlyAside {
            files: None,
            ..nothing()
        }),
        Ok(OnlyAside {
            repos: first_of(1),
            ..nothing()
        }),
        Ok(OnlyAside {
            too_deep: first_of(1),
            ..nothing()
        }),
        Err("Git took too long"),
    ];
    for only in unread {
        let case = format!("{only:?}");
        let mut ui = opened(only);
        ui.keys("/notes.txt");
        assert!(ui.shows("no match in what is listed"), "{case}");
    }

    let mut ui = showing(three());
    ui.key(KeyCode::Enter);
    ui.keys("/notes.txt");
    assert_says(&ui, "no match in what is listed");
}

const LONG_REASON: &str = "Your settings have no repo shop/pay any more, so cruisectl doesn't \
    know whether its work is on GitHub. Add the repo again with cruisectl setup.";

#[test]
fn a_long_reason_is_whole() {
    let mut ui = showing(three());
    let at = Subject::OnlyAside(three().entries[0].id.clone());
    ui.key(KeyCode::Enter);
    answer(&mut ui, &at, Err(LONG_REASON));
    assert_says(&ui, LONG_REASON);
    assert_eq!(below(&ui).matches("Your settings have").count(), 1);
    assert_shows(&ui, &["R Reload", "Esc Close"]);

    let mut ui = opened(Ok(full()));
    let (ask, at) = ui.looks_for(ago(-1)).expect("a question");
    let answer = Err(LONG_REASON.into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert_says(&ui, "This is from");
    assert_says(&ui, LONG_REASON);
    assert_order(&ui, &["This is from", "Add the card form"]);
}

fn deep(name: &str) -> String {
    let folders = "deep-folder/".repeat(8);
    format!("services/{name}/{folders}src/main/java/com/example/shop/PaymentController.java")
}

/// The text without any space, so that a break anywhere doesn't matter.
fn dense(ui: &Ui) -> String {
    ui.text().split_whitespace().collect()
}

#[test]
fn long_names_are_whole() {
    let paths = [deep("one"), deep("two"), "x".repeat(200)];
    let title = "Take the date of the card from the bank and not from the form ".repeat(3);
    let old = AsideCommit {
        is_amended: true,
        ..commit("1f0c2ab", title.trim_end())
    };
    let mut ui = opened(Ok(OnlyAside {
        own: of(vec![old]),
        staged: names(&[&paths[0], &paths[1], &paths[2]]),
        ..nothing()
    }));
    for path in &paths {
        assert!(dense(&ui).contains(path.as_str()), "{}", ui.text());
    }
    assert_says(&ui, title.trim_end());
    assert_says(&ui, "an earlier version 6 Mar 2026");
    insta::assert_snapshot!("put_aside_page_long_80x60", ui.text());

    // Also over the end of a row.
    ui.keys("/two/deep-folder/deep-folder/deep-folder/deep-folder/deep-folder/deep-folder/deep-folder/deep-folder/src");
    assert_says(&ui, "1 of 1");
}

#[test]
fn a_click_goes_to_its_row() {
    let mut ui = opened(Ok(full()));
    ui.click("src/form.rs");
    assert_shows(&ui, &["❯  src/form.rs"]);
}

#[test]
fn the_search_takes_clicks_and_pasted_text() {
    let mut ui = opened(Ok(full()));
    ui.keys("/");
    ui.app.on_paste("rc/card");
    assert_says(&ui, "/rc/card");
    let (x, y) = ui.place_of("/rc/card");
    ui.mouse(LEFT, (x + 1, y));
    ui.keys("s");
    assert_says(&ui, "/src/card");
    assert_says(&ui, "Search: src/card 1 of 1");
}

/// The user reads them to find the right one.
#[test]
fn its_age_goes_on_while_it_is_open() {
    let ui = opened(Ok(full()));
    let text = |at| lines(&ui.buffer_at(at)).join("\n");
    assert!(text(now()).contains("put aside 3d ago"));
    assert!(text(ago(-24 * 60)).contains("put aside 4d ago"));
}
