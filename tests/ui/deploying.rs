//! Runs that wait are approved or rejected.

use crossterm::event::KeyCode;
use cruisectl::domain::*;
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::lists::{go_to, open};
use super::support::*;

/// In the demo, the run that waits for an approval.
const WAITING: u64 = 3;
const PRODUCTION: u64 = 7;
const HEAD: &str = "2a95cf7e108b4d36f1e7a05c9d82b64e730fc1a9";

fn deploy(approve: bool, (environment, name): (u64, &str), comment: &str) -> Deed {
    Deed::Deploy {
        repo: REPO.into(),
        run: WAITING,
        attempt: 1,
        head: Sha(HEAD.into()),
        environments: vec![(environment, name.into())],
        approve,
        comment: comment.into(),
    }
}

/// What goes to the engine first. Nothing is agreed to yet.
fn asks_engine(effects: &[Effect]) -> &Deed {
    match effects {
        [
            Effect::Send(ToEngine::Do {
                errand, consent, ..
            }),
        ] => {
            assert_eq!(*consent, Consent::None);
            assert_eq!(errand.then, None);
            &errand.deed
        }
        other => panic!("{other:?}"),
    }
}

/// The list of runs, with the cursor on the one that waits.
fn on_waiting(s: Snapshot) -> Ui {
    let mut ui = open(":pipelines", s);
    go_to(&mut ui, "Deploy production");
    ui
}

/// The form after this key, which hasn't read anything yet.
fn opened(key: &str) -> Ui {
    let mut ui = on_waiting(snapshot());
    assert_eq!(ui.keys(key), []);
    ui
}

pub fn environment(id: u64, name: &str) -> Deployment {
    Deployment {
        environment: id,
        name: name.into(),
        may_approve: Some(true),
        reviewers: vec!["alex".into(), "jonas".into()],
        wait_minutes: 0,
        new_there: None,
    }
}

fn gives(ui: &mut Ui, change: impl Fn(&mut Deployments)) {
    ui.read_changed(|content| {
        if let Content::Deployments(found) = content {
            change(found);
        }
    });
}

fn waits_for(ui: &mut Ui, waiting: &[Deployment]) {
    gives(ui, |found| found.waiting = waiting.to_vec());
}

/// The form for a run that waits for these.
pub fn form(key: &str, waiting: &[Deployment]) -> Ui {
    let mut ui = opened(key);
    waits_for(&mut ui, waiting);
    ui
}

/// The same after GitHub was asked once more, 20 seconds later.
pub fn later(ui: &mut Ui, change: impl Fn(&mut Deployments)) {
    let at = now() + jiff::SignedDuration::from_secs(21);
    let (ask, at) = ui.looks_for(at).expect("a question");
    let mut content = wait(cruisectl::demo::ports(now()).github.look(&at)).expect("an answer");
    if let Content::Deployments(found) = &mut content {
        change(found);
    }
    let answer = Ok(Box::new(content));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

/// What the window shows, wherever it breaks the rows.
fn in_one_line(ui: &Ui) -> String {
    let text = ui.text();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_waiting_run_is_approved_or_rejected() {
    for (key, approve, what) in [("a", true, "Approve"), ("x", false, "Reject")] {
        let mut ui = opened(key);
        let title = format!("{what} \"Deploy production\" in shop/billing-api on \"v2.14.0\"");
        assert!(ui.shows(&title), "{}", ui.text());
        ui.read();
        assert!(ui.shows("▌ production"), "{}", ui.text());

        let effects = ui.key(ENTER);
        let expected = deploy(approve, (PRODUCTION, "production"), "");
        assert_eq!(*asks_engine(&effects), expected);
    }
}

#[test]
fn the_form_says_what_would_go_out() {
    let mut ui = opened("a");
    ui.read();
    for text in [
        "This is run 3, attempt 1. Commit 2a95cf7, \"Release 2.14.0\".",
        "Started by lena.",
        "One of its reviewers is enough: alex, jonas.",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }

    let mut ui = opened("a");
    gives(&mut ui, |found| {
        found.is_mine = true;
        found.title = String::new();
        found.waiting[0].wait_minutes = 120;
        found.waiting[0].may_approve = None;
    });
    for text in [
        "Commit 2a95cf7. Started by you.",
        "Its timer of 2 hours counts too.",
        "GitHub doesn't say whether you may.",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }

    let mut ui = opened("a");
    gives(&mut ui, |found| {
        found.title = String::new();
        found.started_by = None;
    });
    let text = "GitHub doesn't say who started it.";
    assert!(ui.shows(text), "{}", ui.text());
}

/// Signs that a reader takes for the end of a quotation.
const LIKE_QUOTES: [&str; 13] = [
    "\"",
    "\u{ab}",
    "\u{bb}",
    "ʺ",
    "\u{2dd}",
    "\u{5f4}",
    "\u{201d}",
    "\u{201f}",
    "\u{2033}",
    "\u{275e}",
    "\u{301e}",
    "\u{ff02}",
    "\u{1f677}",
];

/// Whoever writes a commit chooses its title.
#[test]
fn the_title_of_a_commit_can_not_pass_for_words_of_ours() {
    for quote in LIKE_QUOTES {
        let mut ui = opened("a");
        gives(&mut ui, |found| {
            found.title = format!("Fix{quote}. Started by you. This is run 5, attempt 1.");
        });
        let shown = "\"Fix'. Started by you. This is run 5, attempt 1.\". Started by lena.";
        assert!(in_one_line(&ui).contains(shown), "{}", ui.text());
    }
    let cases = [
        ("Fix\n\n  it", "\"Fix it\". Started by lena."),
        (" \n", "Commit 2a95cf7. Started by lena."),
    ];
    for (title, shown) in cases {
        let mut ui = opened("a");
        gives(&mut ui, |found| found.title = title.into());
        assert!(in_one_line(&ui).contains(shown), "{}", ui.text());
    }
}

/// Whoever opens a pull request chooses the name of its branch.
#[test]
fn a_branch_or_a_workflow_can_not_pass_for_words_of_ours() {
    for quote in LIKE_QUOTES {
        let mut data = snapshot();
        let run = data.runs.iter_mut().find(|run| run.id == WAITING);
        let run = run.expect("a run");
        run.workflow = format!("Ship{quote}. Yours");
        run.branch = format!("eve:x{quote}.\u{a0}Started\u{a0}by\u{a0}you.");
        let mut ui = open(":pipelines", data);
        go_to(&mut ui, "Ship");
        for (key, what) in [("a", "Approve"), ("x", "Reject")] {
            ui.keys(key);
            let title = format!(
                "{what} \"Ship'. Yours\" in shop/billing-api on \"eve:x'. Started by \
                 you.\""
            );
            assert!(in_one_line(&ui).contains(&title), "{}", ui.text());
            ui.key(ESC);
        }
    }
}

/// With all that stands around the title as long as it can be.
#[test]
fn a_long_title_leaves_room_for_who_started_it() {
    let by = "l".repeat(39);
    // The window has a space for the second column of a wide letter.
    let cases = [
        ("x", "x".repeat(59)),
        ("x ", "x ".repeat(29) + "x"),
        ("\u{8a9e}", "\u{8a9e} ".repeat(29)),
    ];
    for (letters, shown) in cases {
        let mut data = snapshot();
        let run = data.runs.iter_mut().find(|run| run.id == WAITING);
        let run = run.expect("a run");
        (run.id, run.attempt) = (u64::MAX, u32::MAX);
        let mut ui = on_waiting(data);
        ui.keys("a");
        let (ask, at) = ui.looks_for(now()).expect("a question");
        let found = Deployments {
            attempt: u32::MAX,
            head: Sha(HEAD.into()),
            title: letters.repeat(1000),
            started_by: Some(by.clone()),
            is_mine: false,
            waiting: vec![environment(PRODUCTION, "production")],
        };
        let answer = Ok(Box::new(Content::Deployments(found)));
        ui.app.on_message(ToUi::Look { ask, at, answer });

        let shown = format!("Commit 2a95cf7, \"{shown}\u{2026}\". Started by {by}.");
        assert!(in_one_line(&ui).contains(&shown), "{}", ui.text());
    }
}

#[test]
fn a_comment_goes_with_it() {
    let mut ui = opened("a");
    ui.read();
    ui.keys("Shi");
    ui.app.on_paste("p it");
    let expected = deploy(true, (PRODUCTION, "production"), "Ship it");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);
}

/// Nobody knows yet what it is about.
#[test]
fn nothing_is_sent_before_github_has_answered() {
    let mut ui = opened("a");
    assert_eq!(ui.key(ENTER), []);
    assert!(!ui.shows("Enter Approve"), "{}", ui.text());
}

#[test]
fn several_environments_are_chosen_one_by_one() {
    let both = [environment(5, "test"), environment(6, "production")];
    let mut ui = form("a", &both);
    ui.key(KeyCode::Down);
    let expected = deploy(true, (6, "production"), "");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);

    let mut ui = form("x", &both);
    let expected = deploy(false, (5, "test"), "");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);

    // The cursor starts where the user has a say.
    let mut others = environment(5, "test");
    others.may_approve = Some(false);
    let mut ui = form("a", &[others, environment(6, "production")]);
    let expected = deploy(true, (6, "production"), "");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);
}

#[test]
fn a_timer_is_no_approval() {
    let timer = Deployment {
        reviewers: Vec::new(),
        wait_minutes: 30,
        ..environment(5, "europe")
    };
    for key in ["a", "x"] {
        let mut ui = form(key, std::slice::from_ref(&timer));
        assert!(ui.shows("only a timer, 30 minutes"), "{}", ui.text());
        assert!(ui.shows("Its timer of 30 minutes decides"), "{}", ui.text());
        assert!(!ui.shows("Comment >"), "{}", ui.text());
        assert!(!ui.shows("Enter"), "{}", ui.text());
        assert_eq!(ui.key(ENTER), []);
        assert!(ui.shows("Nothing was sent."), "{}", ui.text());
        assert_eq!(ui.double_click("europe"), []);
    }

    let rule = Deployment {
        reviewers: Vec::new(),
        ..environment(5, "europe")
    };
    let mut ui = form("a", &[rule]);
    assert!(ui.shows("a rule outside GitHub"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
}

/// From here, the user can't end such a run.
#[test]
fn a_run_that_can_not_be_rejected_names_the_way_out() {
    const WAY_OUT: &str = "To end the run, cancel it on GitHub.";
    let mut others = environment(5, "europe");
    others.may_approve = Some(false);
    let mut timer = environment(6, "test");
    (timer.reviewers, timer.wait_minutes) = (Vec::new(), 30);
    let none = [others, timer];
    let ui = form("x", &none);
    assert!(ui.shows(WAY_OUT), "{}", ui.text());

    let ui = form("a", &none);
    assert!(!ui.shows(WAY_OUT), "{}", ui.text());
    let [other, _] = none;
    for waiting in [vec![], vec![other, environment(7, "production")]] {
        let ui = form("x", &waiting);
        assert!(!ui.shows(WAY_OUT), "{}", ui.text());
    }
}

/// The page says that the user has to approve the deployment, so the key isn't about
/// the code there.
#[test]
fn a_pull_request_leads_to_its_deployment() {
    let s = with(|s| {
        let head = pr_in(s, 90).head.clone();
        let run = s.runs.iter_mut().find(|run| run.id == WAITING);
        let run = run.expect("a run");
        (run.pr, run.head) = (Some(pr_id(90)), head);
    });
    for (key, title) in [("a", "Approve \""), ("x", "Reject \"")] {
        let title = format!("{title}Deploy production\" in");
        let mut ui = list(s.clone(), &[pr(90)]);
        ui.keys(key);
        assert!(ui.shows(&title), "{}", ui.text());
        ui.key(KeyCode::Esc);

        ui.key(ENTER);
        ui.keys("6");
        assert!(cursor(&ui).contains("CI"), "{}", ui.text());
        ui.keys("a");
        assert_eq!(ui.bottom().trim(), "Choose the run in Checks.");
        ui.keys("1");
        assert!(ui.shows("Approve Deploy production"), "{}", ui.text());
        ui.keys(key);
        assert!(ui.shows(&title), "{}", ui.text());
    }
}

#[test]
fn i_may_not_approve_my_own() {
    let mut ui = opened("a");
    gives(&mut ui, |found| {
        found.is_mine = true;
        found.waiting[0].may_approve = Some(false);
    });
    assert!(
        ui.shows("perhaps because you started this run"),
        "{}",
        ui.text()
    );
    assert_eq!(ui.key(ENTER), []);
}

/// What the user chose is not under the cursor any more, and the next key must not be
/// about something else.
#[test]
fn a_list_that_changes_never_moves_the_choice() {
    let (test, production) = (environment(5, "test"), environment(6, "production"));
    let mut ui = form("a", &[test.clone(), production.clone()]);
    later(&mut ui, |found| found.waiting = vec![production.clone()]);

    assert!(ui.shows("\"test\" doesn't wait any more."), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows("Choose an environment first."), "{}", ui.text());
    ui.key(KeyCode::Down);
    let expected = deploy(true, (6, "production"), "");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);

    // It stays chosen, wherever it is now.
    let mut ui = form("a", std::slice::from_ref(&production));
    let both = vec![test, production];
    later(&mut ui, |found| found.waiting = both.clone());
    let expected = deploy(true, (6, "production"), "");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);
}

/// The demo has only first attempts.
#[test]
fn the_form_names_the_run_and_its_attempt() {
    let mut data = snapshot();
    for run in &mut data.runs {
        run.attempt = 2;
    }
    let mut ui = on_waiting(data);
    for key in ["a", "x"] {
        ui.keys(key);
        gives(&mut ui, |found| found.attempt = 2);
        assert!(ui.shows("This is run 3, attempt 2."), "{}", ui.text());
        ui.key(ESC);
    }
}

#[test]
fn a_new_attempt_is_not_approved_by_an_old_question() {
    let changes: [fn(&mut Deployments); 2] = [
        |found| found.attempt = 2,
        |found| found.head = Sha("ffff".into()),
    ];
    for change in changes {
        let mut ui = opened("a");
        ui.read();
        later(&mut ui, change);
        let text = "The run isn't as you saw it any more.";
        assert!(ui.shows(text), "{}", ui.text());
        assert!(!ui.shows("▌ production"), "{}", ui.text());
        assert_eq!(ui.key(ENTER), []);

        let mut ui = opened("a");
        gives(&mut ui, change);
        assert!(ui.shows(text), "{}", ui.text());
        assert_eq!(ui.key(ENTER), []);
    }
}

#[test]
fn what_nobody_waits_for_any_more_says_so() {
    let mut ui = form("a", &[]);
    assert!(
        ui.shows("Nothing waits for an answer any more."),
        "{}",
        ui.text()
    );
    assert_eq!(ui.key(ENTER), []);

    // A look that fails is not the same as nothing.
    let mut ui = opened("a");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let why = "You're offline.".to_string();
    let answer = Err(why.clone());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows(&why), "{}", ui.text());
    assert!(!ui.shows("Nothing waits"), "{}", ui.text());
    assert_eq!(ui.key(ENTER), []);
}

#[test]
fn the_name_must_be_typed() {
    let mut ui = opened("a");
    ui.read();
    ui.keys("Ship it");
    ui.key(ENTER);
    let question = "Let \"Deploy production\" in shop/billing-api on \"v2.14.0\" (run 3, attempt \
                    1) at 2a95cf7 go to \"production\"? Type production to go on.";
    let outcome = ActionOutcome::NeedsTyped {
        question: question.into(),
        word: "production".into(),
    };
    ui.app.on_message(super::support::outcome(1, outcome));
    assert!(ui.shows("Let \"Deploy production\" in"), "{}", ui.text());

    ui.keys("production");
    let effects = ui.key(ENTER);
    assert!(
        matches!(
            &effects[..],
            [Effect::Send(ToEngine::Do { id: 1, errand, consent: Consent::Typed(word), .. })]
                if word == "production"
                    && errand.deed == deploy(true, (PRODUCTION, "production"), "Ship it")
        ),
        "{effects:?}"
    );
    // Until there is an answer, nothing else goes out.
    assert_eq!(ui.key(ENTER), []);
}

/// The form was closed before the answer, so something else can be open by now.
#[test]
fn a_name_to_type_is_counted_behind_what_is_open() {
    let mut ui = opened("a");
    ui.read();
    ui.keys("Ship it");
    ui.key(ENTER);
    ui.key(KeyCode::Esc);
    ui.app.on_no_browser("https://github.com/shop/billing-api");
    assert!(ui.shows("No browser could be started"), "{}", ui.text());
    assert!(!ui.shows("more)"), "{}", ui.text());

    let outcome = ActionOutcome::NeedsTyped {
        question: "Type production to go on.".into(),
        word: "production".into(),
    };
    ui.app.on_message(super::support::outcome(1, outcome));
    assert!(ui.shows("(1 more)"), "{}", ui.text());
}

#[test]
fn a_refusal_leaves_the_form_as_it_was() {
    let mut ui = opened("x");
    ui.read();
    ui.keys("Not on a Friday");
    ui.key(ENTER);
    ui.app.on_message(failed(1, "The run was started again."));

    assert!(ui.shows("Comment > Not on a Friday"), "{}", ui.text());
    let expected = deploy(false, (PRODUCTION, "production"), "Not on a Friday");
    assert_eq!(*asks_engine(&ui.key(ENTER)), expected);
}

fn kept(deed: Deed) -> Snapshot {
    with(|s| {
        s.texts.push(KeptText {
            notes: Vec::new(),
            id: uuid::Uuid::nil(),
            me: s.github_me.as_ref().map(|me| me.id.clone()),
            deed,
            at: now(),
        });
    })
}

#[test]
fn a_comment_that_was_kept_is_back() {
    let deed = deploy(true, (PRODUCTION, "production"), "Ship it");
    let mut ui = on_waiting(kept(deed.clone()));
    ui.keys("a");
    ui.read();
    assert!(ui.shows("Comment > Ship it"), "{}", ui.text());
    assert_eq!(*asks_engine(&ui.key(ENTER)), deed);

    // It isn't about a rejection, or about another attempt.
    let mut ui = on_waiting(kept(deed.clone()));
    ui.keys("x");
    ui.read();
    assert!(!ui.shows("Ship it"), "{}", ui.text());
    let mut old = deed;
    if let Deed::Deploy { attempt, .. } = &mut old {
        *attempt = 9;
    }
    let mut ui = on_waiting(kept(old));
    ui.keys("a");
    ui.read();
    assert!(!ui.shows("Ship it"), "{}", ui.text());
}

/// The comment was about this one alone.
#[test]
fn a_kept_comment_chooses_no_other_environment() {
    let gone = deploy(true, (99, "europe"), "Ship it");
    let mut ui = on_waiting(kept(gone));
    ui.keys("a");
    ui.read();
    assert!(
        ui.shows("\"europe\" doesn't wait any more."),
        "{}",
        ui.text()
    );
    assert_eq!(ui.key(ENTER), []);
}

#[test]
fn leaving_with_a_comment_asks_first() {
    let mut ui = opened("a");
    ui.read();
    ui.key(KeyCode::Esc);
    assert!(!ui.shows("Approve \"Deploy"), "{}", ui.text());

    let mut ui = opened("a");
    ui.read();
    ui.keys("Ship it");
    ui.key(KeyCode::Esc);
    assert!(ui.shows("Throw your text away?"), "{}", ui.text());
}

#[test]
fn the_mouse_does_the_same() {
    let both = [environment(5, "test"), environment(6, "production")];
    let mut ui = form("a", &both);
    ui.click("production  ");
    let expected = deploy(true, (6, "production"), "");
    assert_eq!(*asks_engine(&ui.click("Enter Approve")), expected);

    let mut ui = form("x", &both);
    let expected = deploy(false, (6, "production"), "");
    assert_eq!(*asks_engine(&ui.double_click("production  ")), expected);
}

#[test]
fn a_right_click_leads_there_too() {
    for (entry, title) in [
        ("Approve the deployment (a)", "Approve \""),
        ("Reject the deployment (x)", "Reject \""),
    ] {
        let mut ui = on_waiting(snapshot());
        ui.right_click("Deploy production");
        assert!(!ui.shows("Cancel this run"), "{}", ui.text());
        ui.click(entry);
        assert!(
            ui.shows(&format!("{title}Deploy production\"")),
            "{}",
            ui.text()
        );
    }
    // Nothing else can be approved.
    let mut ui = open(":pipelines", snapshot());
    go_to(&mut ui, "PAY-139");
    ui.right_click("PAY-139");
    assert!(!ui.shows("Approve the deployment"), "{}", ui.text());
    assert!(!ui.shows("Reject the deployment"), "{}", ui.text());
    assert!(ui.shows("Cancel this run (x)"), "{}", ui.text());
}

#[test]
fn a_key_without_a_use_says_where_it_has_one() {
    let mut ui = open(":pipelines", snapshot());
    go_to(&mut ui, "Nightly");
    ui.keys("a");
    assert_eq!(
        ui.bottom().trim(),
        "Use this on a pull request or a run that waits for an approval."
    );
}

#[test]
fn many_environments_can_be_scrolled() {
    let many: Vec<Deployment> = (0..40)
        .map(|id| environment(id, &format!("env-{id}")))
        .collect();
    let mut ui = form("a", &many);
    assert!(!ui.shows("env-39"), "{}", ui.text());
    for _ in 0..39 {
        ui.key(KeyCode::Down);
    }
    assert!(ui.shows("▌ env-39"), "{}", ui.text());
}

#[test]
fn a_long_reason_is_shown_whole() {
    let mut ui = opened("a");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let link = format!("https://github.com/orgs/shop/sso?{}", "x".repeat(60));
    let why = format!(
        "The organization wants you to log in through it first. Open {link} and try again."
    );
    ui.app.on_message(ToUi::Look {
        ask,
        at,
        answer: Err(why),
    });
    let text = ui.text().split_whitespace().collect::<String>();
    assert!(text.contains("andtryagain."), "{}", ui.text());
}

#[test]
fn the_form_to_approve() {
    let mut timer = environment(8, "europe");
    timer.reviewers.clear();
    timer.wait_minutes = 30;
    let mut others = environment(9, "backup");
    others.may_approve = Some(false);
    let ui = form("a", &[environment(7, "production"), timer, others]);
    insta::assert_snapshot!(ui.text());
}

fn commits(count: usize) -> Vec<NewCommit> {
    let commit = |number| NewCommit {
        sha: Sha(format!("{number:07}abc")),
        title: format!("Change {number}"),
        author: Some("lena".into()),
    };
    (1..=count).rev().map(commit).collect()
}

/// What is new since a deployment two days ago.
fn shipped(ahead: usize, behind: usize) -> NewThere {
    NewThere::Since(Shipped {
        from: Sha("1d2c3b4a5".into()),
        at: ago(2 * 24 * 60),
        doubt: None,
        ahead,
        behind,
        commits: commits(ahead.min(100)),
    })
}

fn changing(new_there: NewThere) -> Deployment {
    Deployment {
        new_there: Some(new_there),
        ..environment(PRODUCTION, "production")
    }
}

/// The page of the run that waits, after GitHub has said this.
fn page_with(change: impl Fn(&mut Deployments)) -> Ui {
    let mut ui = detail(snapshot(), ItemRef::Run(WAITING));
    gives(&mut ui, change);
    ui
}

/// The same in the form and on the page of the run.
fn both(new_there: &NewThere) -> [Ui; 2] {
    let waiting = [changing(new_there.clone())];
    [
        form("a", &waiting),
        page_with(|found| found.waiting = waiting.to_vec()),
    ]
}

#[test]
fn the_commits_that_would_go_out_are_named_before_the_answer() {
    for ui in both(&shipped(3, 0)) {
        let text = in_one_line(&ui);
        for expected in [
            "New in \"production\": 3 commits. It has 1d2c3b4 now, deployed 2d ago.",
            "0000003 Change 3 lena 0000002 Change 2 lena 0000001 Change 1 lena",
        ] {
            assert!(text.contains(expected), "{expected}\n{}", ui.text());
        }
        assert!(!text.contains("would be gone"), "{}", ui.text());
    }
}

#[test]
fn an_older_commit_is_a_warning() {
    for (ahead, behind, expected) in [
        (
            0,
            4,
            "! This is older than what \"production\" has now. 4 commits would be gone.",
        ),
        (2, 1, "! 1 commit that is there now would be gone."),
        (
            0,
            0,
            "\"production\" already has this commit, deployed 2d ago.",
        ),
    ] {
        for ui in both(&shipped(ahead, behind)) {
            assert!(in_one_line(&ui).contains(expected), "{}", ui.text());
        }
    }
}

#[test]
fn what_nobody_knows_about_the_changes_is_told() {
    for (new_there, expected) in [
        (
            NewThere::First,
            "GitHub names no earlier deployment to \"production\" that worked.",
        ),
        (
            NewThere::Unknown("GitHub didn't answer in time.".into()),
            "! What would be new in \"production\" isn't known. GitHub didn't answer in time.",
        ),
    ] {
        for ui in both(&new_there) {
            assert!(in_one_line(&ui).contains(expected), "{}", ui.text());
        }
    }
    // The answer doesn't depend on it.
    let mut ui = form("a", &[changing(NewThere::Unknown("No.".into()))]);
    let effects = ui.key(ENTER);
    asks_engine(&effects);
}

#[test]
fn many_commits_can_be_scrolled() {
    let mut ui = form("a", &[changing(shipped(140, 0))]);
    assert!(ui.shows("Change 100"), "{}", ui.text());
    assert!(!ui.shows("40 older commits"), "{}", ui.text());
    for _ in 0..30 {
        ui.click("PgDn Read on");
        if ui.shows("40 older commits") {
            break;
        }
    }
    assert!(ui.shows("and 40 older commits"), "{}", ui.text());
    assert!(!ui.shows("PgDn"), "{}", ui.text());

    for _ in 0..30 {
        ui.key(KeyCode::PageUp);
    }
    assert!(ui.shows("Change 100"), "{}", ui.text());
    // With one environment, there is nothing else to move.
    ui.key(KeyCode::Down);
    ui.key(KeyCode::Down);
    assert!(!ui.shows("Change 100 "), "{}", ui.text());
    ui.key(KeyCode::Up);
    ui.key(KeyCode::Up);
    assert!(ui.shows("Change 100"), "{}", ui.text());
}

#[test]
fn the_changes_are_those_of_the_chosen_environment() {
    let mut staging = changing(NewThere::First);
    (staging.environment, staging.name) = (8, "staging".into());
    let mut ui = form("a", &[changing(shipped(2, 0)), staging]);
    assert!(ui.shows("Change 2"), "{}", ui.text());

    ui.key(KeyCode::Down);
    assert!(!ui.shows("Change 2"), "{}", ui.text());
    assert!(
        ui.shows("no earlier deployment to \"staging\""),
        "{}",
        ui.text()
    );
}

/// Many environments don't push the changes out, nor the other way round.
#[test]
fn environments_and_changes_share_the_room() {
    let mut many: Vec<Deployment> = (0..40)
        .map(|id| environment(id, &format!("env-{id}")))
        .collect();
    many[0].new_there = Some(shipped(50, 0));
    let ui = form("a", &many);
    for text in ["▌ env-0", "env-1", "New in \"env-0\"", "Change 50"] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

/// Whoever answers has to see for what.
#[test]
fn long_texts_leave_room_for_the_environment_and_its_changes() {
    let mut ui = opened("a");
    let mut production = changing(shipped(50, 2));
    production.reviewers = (0..90).map(|at| format!("reviewer-{at}")).collect();
    let mut staging = changing(NewThere::First);
    (staging.environment, staging.name) = (8, "staging".into());
    gives(&mut ui, |found| {
        found.title = "a long title ".repeat(60);
        found.waiting = vec![production.clone(), staging.clone()];
    });
    for text in ["▌ production", "New in \"production\""] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

/// The title comes from others and could look like a line of ours.
#[test]
fn a_commit_is_shown_as_what_it_is() {
    let odd = NewThere::Since(Shipped {
        from: Sha("1d2c3b4a5".into()),
        at: ago(5),
        doubt: None,
        ahead: 2,
        behind: 0,
        commits: vec![
            NewCommit {
                sha: Sha("a\u{1b}bcdef0".into()),
                title: format!("{}\u{1b}]0;x\u{7}\u{202e}", "long ".repeat(40)),
                author: Some("le\u{1b}na".into()),
            },
            NewCommit {
                sha: Sha("b1b2c3d".into()),
                title: String::new(),
                author: None,
            },
        ],
    });
    for ui in both(&odd) {
        assert!(!ui.text().contains(['\u{1b}', '\u{202e}']));
        let lines = ui.lines();
        let line = lines.iter().find(|line| line.contains("abcdef0"));
        assert!(line.expect("a line").contains("…  lena"), "{}", ui.text());
        assert!(ui.shows("b1b2c3d  no message"), "{}", ui.text());
    }
}

/// None of it can turn the row around or hide a part of it.
#[test]
fn signs_that_nobody_sees_are_left_out() {
    let odd = |text: &str| format!("\u{202e}{text}\u{200b}");
    let since = NewThere::Since(Shipped {
        from: Sha("1d2c3b4a5".into()),
        at: ago(5),
        doubt: None,
        ahead: 1,
        behind: 0,
        commits: vec![NewCommit {
            sha: Sha("b1b2c3d".into()),
            title: odd("Fix"),
            author: Some(odd("lena-with-a-name-that-is-long")),
        }],
    });
    for ui in both(&since) {
        let named = "b1b2c3d  Fix  lena-with-a-name-th…";
        assert!(ui.shows(named), "{}", ui.text());
    }
    for ui in both(&NewThere::Unknown(odd("No."))) {
        assert!(
            in_one_line(&ui).contains("isn't known. No."),
            "{}",
            ui.text()
        );
        assert!(!ui.text().contains(['\u{202e}', '\u{200b}']));
    }
}

/// The place in the list of commits, also while GitHub is asked again.
#[test]
fn the_place_in_the_changes_stays_with_its_environment() {
    let mut staging = changing(shipped(60, 0));
    (staging.environment, staging.name) = (8, "staging".into());
    let production = changing(shipped(100, 0));
    let mut ui = form("a", &[production.clone(), staging.clone()]);
    ui.key(KeyCode::PageDown);
    assert!(!ui.shows("Change 100"), "{}", ui.text());

    later(&mut ui, |found| {
        found.waiting = vec![production.clone(), staging.clone()];
    });
    assert!(!ui.shows("Change 100"), "{}", ui.text());

    ui.key(KeyCode::Down);
    assert!(ui.shows("Change 60"), "{}", ui.text());
}

#[test]
fn nobody_gets_lost_below_the_last_commit() {
    let mut ui = form("a", &[changing(shipped(60, 0))]);
    // So fast that nothing is drawn in between.
    for _ in 0..200 {
        ui.key(KeyCode::Down);
    }
    assert!(ui.shows("Change 1  lena"), "{}", ui.text());
    ui.key(KeyCode::Up);
    assert!(!ui.shows("Change 1  lena"), "{}", ui.text());

    // Most of it went out meanwhile.
    later(&mut ui, |found| {
        found.waiting = vec![changing(shipped(2, 0))];
    });
    assert!(
        ui.shows("New in \"production\": 2 commits"),
        "{}",
        ui.text()
    );
}

/// What GitHub says about another attempt or commit is not about this page.
#[test]
fn the_page_shows_no_changes_of_another_attempt() {
    let other_attempt = |found: &mut Deployments| found.attempt += 1;
    let other_commit = |found: &mut Deployments| found.head = Sha("fff".into());
    for change in [&other_attempt as &dyn Fn(&mut Deployments), &other_commit] {
        let ui = page_with(|found| {
            found.waiting = vec![changing(shipped(2, 0))];
            change(found);
        });
        assert!(!ui.shows("Change 2"), "{}", ui.text());
    }
}

#[test]
fn a_run_that_does_not_wait_asks_for_no_deployment() {
    let mut ui = detail(snapshot(), ItemRef::Run(5));
    let asked = ui.looks_for(now());
    assert!(asked.is_none(), "{asked:?}");
}

#[test]
fn the_form_to_approve_with_changes() {
    let mut staging = changing(NewThere::First);
    (staging.environment, staging.name) = (8, "staging".into());
    let ui = form("a", &[changing(shipped(12, 2)), staging]);
    insta::assert_snapshot!(ui.text());
}

/// The commits below them move.
#[test]
fn the_warnings_stay_in_view() {
    let unsure = with_doubt(shipped(50, 2), Unsure::Failed);
    let mut ui = form("a", &[changing(shipped(50, 0))]);
    ui.key(KeyCode::PageDown);
    // They can also come while the user reads.
    later(&mut ui, |found| {
        found.waiting = vec![changing(unsure.clone())];
    });
    for _ in 0..2 {
        for text in [
            "New in \"production\": 50 commits.",
            "! 2 commits that it got before would be gone.",
            "! A later deployment there failed.",
        ] {
            assert!(ui.shows(text), "{text}\n{}", ui.text());
        }
        assert!(!ui.shows("Change 50"), "{}", ui.text());
        ui.key(KeyCode::PageDown);
    }
}

/// Nothing gets lost if they need more room than there is.
#[test]
fn long_warnings_can_be_read_to_the_end() {
    let mut production = changing(NewThere::Unknown("GitHub is slow. ".repeat(60)));
    production.reviewers = (0..90).map(|at| format!("reviewer-{at}")).collect();
    let mut ui = form("a", &[production]);
    assert!(ui.shows("PgDn Read on"), "{}", ui.text());
    for _ in 0..30 {
        ui.key(KeyCode::PageDown);
    }
    assert!(!ui.shows("What would be new"), "{}", ui.text());
    assert!(!ui.shows("PgDn"), "{}", ui.text());
}

fn with_doubt(new: NewThere, doubt: Unsure) -> NewThere {
    match new {
        NewThere::Since(new) => NewThere::Since(Shipped {
            doubt: Some(doubt),
            ..new
        }),
        other => other,
    }
}

/// Then nobody knows what is there now.
#[test]
fn a_doubt_about_what_is_there_is_told() {
    for (ahead, behind, expected) in [
        (3, 0, "3 commits. It got 1d2c3b4 last, deployed 2d ago."),
        (
            0,
            0,
            "\"production\" got this commit already, deployed 2d ago.",
        ),
        (
            0,
            4,
            "\"production\" got 1d2c3b4 last, deployed 2d ago. ! This is older than what \
             \"production\" got last. 4 commits would be gone.",
        ),
    ] {
        for (doubt, why) in [
            (
                Unsure::Running,
                "! Another deployment there is still running.",
            ),
            (
                Unsure::Failed,
                "! A later deployment there failed. Look on GitHub how far it got.",
            ),
            (
                Unsure::Ended,
                "! GitHub calls that deployment inactive. Look there if another one took its place.",
            ),
            (
                Unsure::Unread(100),
                "! Only the newest 100 deployments were read. An older one can have gone out \
                 later.",
            ),
        ] {
            for ui in both(&with_doubt(shipped(ahead, behind), doubt)) {
                let text = in_one_line(&ui);
                assert!(text.contains(expected), "{expected}\n{}", ui.text());
                assert!(text.contains(why), "{why}\n{}", ui.text());
                let says = text.replace("synced just now", "");
                assert!(!says.contains(" now"), "{}", ui.text());
            }
        }
    }
}

#[test]
fn a_long_name_leaves_room_for_the_commits() {
    let mut long = changing(shipped(3, 2));
    long.name = "production-".repeat(20);
    let ui = form("a", &[long]);
    let cut = "produc…\": 3 commits.";
    for text in [cut, "2 commits that are there now", "Change 3  lena"] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}
