//! Pull requests are merged, and what can follow that.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyEventState, KeyModifiers};
use cruisectl::domain::*;
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::issues::on_github;
use super::lists::open;
use super::support::*;
use super::terminal_support::with_shell;

const BRANCH: &str = "PAY-133-audit-log-endpoint";
const TITLE: &str = "Add audit log endpoint (#83)";

fn head() -> Sha {
    let mut s = snapshot();
    pr_in(&mut s, 83).head.clone()
}

/// The form on the page of a pull request, before GitHub has answered.
fn opened() -> Ui {
    opened_with(snapshot())
}

fn opened_with(data: Snapshot) -> Ui {
    let mut ui = detail(data, pr(83));
    assert_eq!(ui.command(":merge"), []);
    ui
}

fn gives(ui: &mut Ui, change: impl Fn(&mut MergePlan)) {
    ui.read_changed(|content| {
        if let Content::MergePlan(plan) = content {
            plan.merge = MergeState::Ready;
            plan.clean = Cleanliness::Clean(plan.head.clone());
            change(plan);
        }
    });
}

fn form(change: impl Fn(&mut MergePlan)) -> Ui {
    let mut ui = opened();
    gives(&mut ui, change);
    ui
}

/// The same after GitHub was asked once more, 20 seconds later.
fn later(ui: &mut Ui, change: impl Fn(&mut MergePlan)) {
    let at = now() + jiff::SignedDuration::from_secs(21);
    let (ask, at) = ui.looks_for(at).expect("a question");
    let mut content = look_in_demo(&at).expect("an answer");
    if let Content::MergePlan(plan) = &mut content {
        plan.merge = MergeState::Ready;
        change(plan);
    }
    let answer = Ok(Box::new(content));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

fn merge(method: Option<MergeMethod>, title: &str, body: &str) -> Deed {
    Deed::Merge {
        pr: pr_id(83),
        head: head(),
        base: "main".into(),
        method,
        title: title.into(),
        body: body.into(),
    }
}

/// The number and the deed that go to the engine. Nothing is agreed to yet.
fn sent(effects: &[Effect]) -> (u64, Deed) {
    match effects {
        [
            Effect::Send(ToEngine::Do {
                id,
                errand,
                consent: Consent::None,
                ..
            }),
        ] => {
            assert_eq!(errand.then, None);
            (*id, errand.deed.clone())
        }
        other => panic!("{other:?}"),
    }
}

fn tick(ui: &mut Ui) -> Vec<Effect> {
    ui.buffer();
    let effects = ui.app.on_tick(now()).into_iter();
    effects
        .filter(|effect| matches!(effect, Effect::Send(ToEngine::Do { .. })))
        .collect()
}

#[track_caller]
fn shows(ui: &Ui, texts: &[&str]) {
    for text in texts {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

#[track_caller]
fn sends_nothing(ui: &mut Ui) {
    assert_eq!(ui.ctrl('s'), [], "{}", ui.text());
}

#[test]
fn the_form_shows_what_would_be_merged() {
    let ui = form(|_| {});
    insta::assert_snapshot!(ui.text());
}

/// Whoever opens a pull request chooses its title.
#[test]
fn a_title_can_not_pass_for_words_of_the_forms() {
    for quote in ["\"", "\u{bb}", "\u{201d}", "\u{ff02}"] {
        let mut s = snapshot();
        pr_in(&mut s, 83).title = format!("Fix{quote} is clean");
        for what in ["Merge", "Review", "Send"] {
            let mut ui = tab(s.clone(), pr(83), "4");
            match what {
                "Merge" => ui.command(":merge"),
                "Review" => ui.keys("a"),
                _ => ui.keys("p"),
            };
            let title = format!("{what} {} \"Fix' is clean\"", pr_id(83));
            assert!(ui.shows(&title), "{}", ui.text());
        }
    }
}

#[test]
fn the_proposed_texts_go_out_with_the_commit() {
    let mut ui = form(|_| {});
    let expected = merge(Some(MergeMethod::Squash), TITLE, "");
    assert_eq!(sent(&ui.ctrl('s')).1, expected);
}

/// Some terminals also tell whether it is on.
#[test]
fn a_form_is_sent_with_num_lock_too() {
    let mut ui = form(|_| {});
    let state = KeyEventState::NUM_LOCK;
    let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    ui.buffer();
    let later = now() + Duration::from_secs(1);
    let effects = ui.app.on_key(KeyEvent { state, ..ctrl_s }, later);
    let expected = merge(Some(MergeMethod::Squash), TITLE, "");
    assert_eq!(sent(&effects).1, expected);
}

#[test]
fn the_user_can_write_other_texts() {
    let mut ui = form(|_| {});
    ui.key(KeyCode::Tab);
    ui.keys("!");
    ui.key(KeyCode::Tab);
    ui.keys("Keeps");
    ui.app.on_paste(" 90 days.\nNot more.");
    let body = "Keeps 90 days.\nNot more.";
    let expected = merge(Some(MergeMethod::Squash), &format!("{TITLE}!"), body);
    assert_eq!(sent(&ui.ctrl('s')).1, expected);
}

#[test]
fn every_way_keeps_its_own_texts() {
    let mut ui = form(|_| {});
    ui.key(KeyCode::Tab);
    ui.keys("!");
    ui.click("Merge commit");
    shows(&ui, &["Title   Merge pull request #83"]);
    ui.click("Rebase");
    shows(&ui, &["The commits keep their texts."]);
    assert!(!ui.shows("Title   "), "{}", ui.text());
    ui.key(KeyCode::Right);
    let expected = merge(Some(MergeMethod::Squash), &format!("{TITLE}!"), "");
    assert_eq!(sent(&ui.ctrl('s')).1, expected);

    let mut ui = form(|_| {});
    ui.click("Rebase");
    let expected = merge(Some(MergeMethod::Rebase), "", "");
    assert_eq!(sent(&ui.ctrl('s')).1, expected);
}

const ADDRESS: &str = "The text has an email address. It stays in the history of \"main\".";

/// GitHub proposes the addresses of the commits, and the text can be longer than its field.
#[test]
fn an_address_in_the_text_is_told_while_it_is_there() {
    let body = "* One\n\nCo-authored-by: Alex <alex@example.com>";
    let mut ui = form(|plan| {
        for way in &mut plan.ways {
            if way.method == MergeMethod::Squash {
                way.body = body.into();
            }
        }
    });
    shows(&ui, &[ADDRESS]);
    let deed = merge(Some(MergeMethod::Squash), TITLE, body);
    assert_eq!(sent(&ui.ctrl('s')).1, deed, "it only tells");

    let mut ui = form(|_| {});
    assert!(!ui.shows("email address"), "{}", ui.text());
    ui.key(KeyCode::Tab);
    ui.keys(" by alex@example.com");
    shows(&ui, &[ADDRESS]);
    ui.click("Rebase");
    assert!(!ui.shows("email address"), "{}", ui.text());
    ui.click("One commit");
    ui.key(KeyCode::Tab);
    ui.ctrl('u');
    assert!(!ui.shows("email address"), "{}", ui.text());
}

/// Then nobody can see the text, nor change it.
#[test]
fn an_address_is_not_told_if_the_text_is_not_shown() {
    let ui = form(|plan| {
        plan.ways
            .iter_mut()
            .for_each(|way| way.body = "By alex@example.com".into());
        plan.merge = MergeState::Blocked {
            by: vec![MergeBlock::Conflict],
            gaps: Vec::new(),
        };
    });
    assert!(!ui.shows("By alex"), "{}", ui.text());
    assert!(!ui.shows("email address"), "{}", ui.text());
}

#[test]
fn only_the_address_of_somebody_is_told() {
    for (text, is_told) in [
        ("Co-authored-by: Alex <alex@example.com>", true),
        ("Ask alex.b+pay@mail.example.com.", true),
        ("mailto:ALEX@EXAMPLE.COM", true),
        ("Ask \"alex@example.com\"'s team", true),
        ("This is alex@example.com\u{2019}s idea", true),
        ("alex@example.com\u{2014}thanks", true),
        ("|alex@example.com|Bob|", true),
        ("mailto:alex@example.com?subject=x", true),
        ("Ask alex@example.com: they know it", true),
        ("Ask alex@163.com...", true),
        (
            "<1+alex@users.noreply.github.com> and alex@example.com",
            true,
        ),
        (
            "Co-authored-by: Alex <1+alex@users.noreply.github.com>",
            false,
        ),
        ("Co-authored-by: Bot <noreply@example.com>", false),
        ("Signed-off-by: Bot <No-Reply@example.com>", false),
        ("Thanks to @alex and @shop/pay", false),
        ("Update tool@1.2.3 and actions/checkout@v4", false),
        (
            "Update lodash@4.17.x, node@20.x and react@18.3.0-next.canary",
            false,
        ),
        ("Update tool@v2.0.0-rc.one and @types/node@20.x", false),
        ("Add logo@2x.png", false),
        ("cc:@shop.team", false),
        ("Clone git@example.com:shop/pay", false),
        ("See https://alex@example.com/pay", false),
        ("Costs 3 @ 5.", false),
    ] {
        let ui = form(|plan| plan.ways.iter_mut().for_each(|way| way.body = text.into()));
        assert_eq!(ui.shows(ADDRESS), is_told, "{text}\n{}", ui.text());
    }
}

#[test]
fn a_method_that_is_not_allowed_is_not_offered() {
    let only = |plan: &mut MergePlan| plan.ways.retain(|way| way.method == MergeMethod::Merge);
    let mut ui = form(only);
    for text in ["One commit", "Rebase"] {
        assert!(!ui.shows(text), "{text}\n{}", ui.text());
    }
    let deed = sent(&ui.ctrl('s')).1;
    let Deed::Merge { method, .. } = deed else {
        panic!("{deed:?}");
    };
    assert_eq!(method, Some(MergeMethod::Merge));

    let mut ui = form(|plan| plan.ways.clear());
    shows(&ui, &["The rules of this repo allow no way of merging."]);
    sends_nothing(&mut ui);
}

#[test]
fn a_stack_is_refused() {
    let mut ui = form(|plan| plan.is_stacked = true);
    shows(&ui, &["This is part of a stack. Merge it in the browser."]);
    sends_nothing(&mut ui);
}

#[test]
fn a_new_head_is_never_merged() {
    let other = |plan: &mut MergePlan| plan.head = Sha("feedfeed".into());
    let mut ui = form(other);
    shows(&ui, &["New commits came since you looked."]);
    sends_nothing(&mut ui);

    // Also if they come while the form is open.
    let mut ui = form(|_| {});
    later(&mut ui, other);
    shows(&ui, &["New commits came since you looked."]);
    sends_nothing(&mut ui);
}

/// The list can be newer than the changes that the user has just read.
#[test]
fn the_commit_of_the_changes_counts() {
    let mut ui = tab(snapshot(), pr(83), "4");
    show(
        &mut ui,
        with(|s| pr_in(s, 83).head = Sha("feedfeed".into())),
    );
    ui.command(":merge");
    let plan_of_new = |plan: &mut MergePlan| plan.head = Sha("feedfeed".into());
    gives(&mut ui, plan_of_new);
    shows(&ui, &["New commits came since you looked."]);
    sends_nothing(&mut ui);
}

#[test]
fn what_blocks_a_merge_is_listed() {
    let mut ui = form(|plan| {
        plan.merge = MergeState::Blocked {
            by: vec![MergeBlock::Conflict, MergeBlock::Draft],
            gaps: Vec::new(),
        };
    });
    shows(
        &ui,
        &[
            "GitHub doesn't let this be merged yet:",
            &format!("- {}", MergeBlock::Conflict),
            &format!("- {}", MergeBlock::Draft),
        ],
    );
    sends_nothing(&mut ui);
}

/// Then GitHub decides, and the question before names it too.
#[test]
fn what_nobody_knows_is_not_called_fine() {
    let gap = || vec![Gap::NotReadYet];
    let mut ui = form(|plan| {
        plan.merge = MergeState::Unknown(gap());
        plan.clean = Cleanliness::Unknown(gap());
    });
    shows(
        &ui,
        &[
            "Nobody knows whether GitHub lets this be merged:",
            "Nobody knows whether it is clean:",
        ],
    );
    assert!(!ui.shows("It is clean."), "{}", ui.text());
    let expected = merge(Some(MergeMethod::Squash), TITLE, "");
    assert_eq!(sent(&ui.ctrl('s')).1, expected);
}

/// A check can still appear then, and the form is open before that is over.
#[test]
fn the_form_says_that_it_is_early_until_it_is_not() {
    let mut ui = form(|plan| plan.clean = Cleanliness::Unknown(vec![Gap::JustChanged]));
    shows(
        &ui,
        &["It has just changed, so a check may still start. Wait about a minute."],
    );

    later(&mut ui, |plan| {
        plan.clean = Cleanliness::Clean(plan.head.clone());
    });

    shows(&ui, &["It is clean."]);
    assert!(!ui.shows("It has just changed"), "{}", ui.text());
}

#[test]
fn a_queue_decides_about_the_method_and_the_texts() {
    let mut ui = form(|plan| plan.has_queue = true);
    shows(
        &ui,
        &["The branch has a merge queue.", "Ctrl+s Into the queue"],
    );
    assert!(!ui.shows("Title   "), "{}", ui.text());
    assert_eq!(sent(&ui.ctrl('s')).1, merge(None, "", ""));
}

#[test]
fn nothing_is_merged_before_github_has_answered() {
    let mut ui = opened();
    sends_nothing(&mut ui);
    assert!(!ui.shows("Ctrl+s"), "{}", ui.text());
}

#[test]
fn a_commit_needs_a_title() {
    let mut ui = form(|_| {});
    ui.key(KeyCode::Tab);
    ui.ctrl('u');
    sends_nothing(&mut ui);
    shows(&ui, &["Write a title first."]);
}

/// The user goes on with it later, also with another way than the first.
#[test]
fn texts_that_were_kept_come_back() {
    let deed = merge(Some(MergeMethod::Merge), "Mine", "And this.");
    let kept = KeptText {
        notes: Vec::new(),
        id: uuid::Uuid::from_u128(1),
        me: snapshot().github_me.map(|me| me.id),
        deed: deed.clone(),
        at: now(),
    };
    let mut ui = detail(with(|s| s.texts.push(kept)), pr(83));
    ui.command(":merge");
    gives(&mut ui, |_| {});
    assert_eq!(sent(&ui.ctrl('s')).1, deed);
}

#[test]
fn leaving_asks_only_about_own_texts() {
    let mut ui = form(|_| {});
    ui.key(ESC);
    assert!(!ui.shows("Throw your text away?"), "{}", ui.text());
    assert!(!ui.shows("Ctrl+s"), "{}", ui.text());

    let mut ui = form(|_| {});
    ui.key(KeyCode::Tab);
    ui.keys("!");
    ui.key(ESC);
    shows(&ui, &["Throw your text away?"]);
}

#[test]
fn what_is_over_is_not_merged() {
    for (state, text) in [
        (PrState::Merged(now()), "This is merged already."),
        (PrState::Closed(now()), "This is closed."),
    ] {
        let mut ui = detail(with(|s| pr_in(s, 83).state = state), pr(83));
        ui.command(":merge");
        shows(&ui, &[text]);
        assert!(!ui.shows("Ctrl+s"), "{}", ui.text());
    }
}

fn merged(s: &mut Snapshot) {
    pr_in(s, 83).state = PrState::Merged(now());
}

/// After GitHub said that it is done.
fn after_merge() -> Ui {
    after_merge_of(snapshot())
}

fn after_merge_of(data: Snapshot) -> Ui {
    let mut ui = opened_with(data);
    gives(&mut ui, |_| {});
    let (id, _) = sent(&ui.ctrl('s'));
    let done = ActionOutcome::Done("Merged shop/billing-api#83.".into());
    ui.app.on_message(outcome(id, done));
    ui
}

fn delete_branch() -> Deed {
    Deed::DeleteBranch {
        pr: pr_id(83),
        branch: BRANCH.into(),
        head: head(),
    }
}

/// Each is a question that the user can leave with `Esc`.
#[test]
fn the_branch_and_the_story_are_offered_after_the_merge() {
    let mut ui = after_merge();
    // The engine deletes nothing before it knows of the merge.
    assert_eq!(tick(&mut ui), []);
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    let (id, deed) = sent(&tick(&mut ui));
    assert_eq!(deed, delete_branch());
    // One after the other.
    assert_eq!(tick(&mut ui), []);
    assert!(!ui.shows("is merged."), "{}", ui.text());
    let question = ActionOutcome::NeedsConfirmation("Delete it?".into());
    ui.app.on_message(outcome(id, question));
    shows(&ui, &["Delete it?"]);
    assert_eq!(ui.key(ESC), []);

    assert_eq!(tick(&mut ui), []);
    shows(
        &ui,
        &["The pull request of PAY-133 is merged.", "to \"Done\"?"],
    );
    let effects = ui.key(KeyCode::Char('y'));
    let [
        Effect::Send(ToEngine::Act {
            action, confirmed, ..
        }),
    ] = &effects[..]
    else {
        panic!("{effects:?}");
    };
    assert_eq!(*action, move_story("PAY-133"));
    assert!(!confirmed);
    assert_eq!(tick(&mut ui), []);
}

#[test]
fn a_no_moves_no_story() {
    let mut ui = after_merge();
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    let (id, _) = sent(&tick(&mut ui));
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed("No.".into())));
    assert_eq!(tick(&mut ui), []);
    shows(&ui, &["to \"Done\"?"]);
    assert_eq!(ui.key(ESC), []);
    assert_eq!(tick(&mut ui), []);
    assert!(!ui.shows("to \"Done\"?"), "{}", ui.text());
}

#[test]
fn an_issue_is_not_offered_to_be_moved() {
    let mut ui = after_merge_of(on_github(snapshot()));
    let news = on_github(with(merged));
    ui.app.on_message(ToUi::Snapshot(Box::new(news)));
    let (id, deed) = sent(&tick(&mut ui));
    assert_eq!(deed, delete_branch());
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed("No.".into())));
    assert_eq!(tick(&mut ui), []);
    assert!(!ui.shows("is merged."), "{}", ui.text());
}

#[test]
fn nothing_is_offered_without_that_merge() {
    // Somebody closed it, or added something first.
    let closed = with(|s| pr_in(s, 83).state = PrState::Closed(now()));
    let other = with(|s| {
        merged(s);
        pr_in(s, 83).head = Sha("feedfeed".into());
    });
    for data in [closed, other] {
        let mut ui = after_merge();
        ui.app.on_message(ToUi::Snapshot(Box::new(data)));
        assert_eq!(tick(&mut ui), []);
        ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
        assert_eq!(tick(&mut ui), []);
        assert!(!ui.shows("Please confirm"), "{}", ui.text());
    }
}

/// The branch would be deleted with a login that didn't merge.
#[test]
fn another_login_is_offered_no_branch() {
    let mut ui = after_merge();
    let other = with(|s| {
        merged(s);
        s.github_me = Some(person("lena"));
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(other)));
    assert_eq!(tick(&mut ui), []);
    shows(&ui, &["to \"Done\"?"]);
}

#[test]
fn only_what_makes_sense_is_offered() {
    // GitHub deletes the branch itself.
    let mut ui = form(|plan| plan.deletes_branch = true);
    let (id, _) = sent(&ui.ctrl('s'));
    let done = ActionOutcome::Done("Merged.".into());
    ui.app.on_message(outcome(id, done));
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    assert_eq!(tick(&mut ui), []);
    shows(&ui, &["to \"Done\"?"]);

    // The story is done already.
    let mut ui = after_merge();
    let done = with(|s| {
        merged(s);
        let key = StoryKey("PAY-133".into());
        let story = s.stories.iter_mut().find(|story| story.key == key);
        story.expect("the story").status = status("Done");
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(done)));
    let (id, _) = sent(&tick(&mut ui));
    ui.app
        .on_message(outcome(id, ActionOutcome::Done("Gone.".into())));
    assert_eq!(tick(&mut ui), []);
    assert!(!ui.shows("Please confirm"), "{}", ui.text());
}

/// It would push away what the user is typing.
#[test]
fn an_offer_waits_until_nothing_else_is_open() {
    let mut ui = after_merge();
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    ui.keys(":wo");
    assert_eq!(tick(&mut ui), []);
    ui.key(ESC);
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

#[test]
fn an_offer_waits_behind_a_question_and_behind_the_help() {
    let mut ui = after_merge();
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    let (id, _) = sent(&tick(&mut ui));
    ui.keys("?");
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed("No.".into())));
    assert_eq!(tick(&mut ui), []);
    assert!(!ui.shows("to \"Done\"?"), "{}", ui.text());
    ui.key(ESC);
    assert_eq!(tick(&mut ui), []);
    shows(&ui, &["to \"Done\"?"]);

    let mut ui = after_merge();
    assert_eq!(ui.command(":merge"), []);
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    assert_eq!(tick(&mut ui), []);
    ui.key(ESC);
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

/// The merge is done, and the user looks at the backlog by now.
fn in_backlog_after_merge() -> Ui {
    let mut ui = open(":backlog", snapshot());
    ui.double_click("PAY-133");
    ui.command(":merge");
    gives(&mut ui, |_| {});
    let (id, _) = sent(&ui.ctrl('s'));
    let done = ActionOutcome::Done("Merged.".into());
    ui.app.on_message(outcome(id, done));
    ui.key(ESC);
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    ui
}

/// Nothing is asked yet, so it has nothing to do with the clicks.
#[test]
fn an_offer_between_two_clicks_does_not_part_them() {
    let mut before = in_backlog_after_merge();
    assert_eq!(sent(&tick(&mut before)).1, delete_branch());
    before.double_click("PAY-133");
    shows(&before, &["Backlog / PAY-133"]);

    let mut ui = in_backlog_after_merge();
    let place = ui.place_of("PAY-133");
    ui.mouse(LEFT, place);
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
    ui.buffer();
    // It was the second click at all, so it was at 2,000 ms.
    ui.blind_mouse(LEFT, place, 2_100);
    assert_eq!(ui.text(), before.text());
}

/// The second click was meant for the story that was there before.
#[test]
fn a_question_that_comes_between_two_clicks_is_not_answered() {
    let question = "to \"Done\"?";
    let before_it = || {
        let mut ui = in_backlog_after_merge();
        let (id, _) = sent(&tick(&mut ui));
        let no = ActionOutcome::Failed("No.".into());
        ui.app.on_message(outcome(id, no));
        ui
    };
    let mut asked = before_it();
    assert_eq!(tick(&mut asked), []);
    for answer in ["Not now", "Move the story  "] {
        let place = asked.place_of(answer);
        let mut ui = before_it();
        ui.mouse(LEFT, place);
        // As the program does it: the question is there only after the first click.
        let soon = now() + Duration::from_millis(2_050);
        ui.app.on_tick(soon);
        ui.buffer_at(soon);
        assert_eq!(ui.blind_mouse(LEFT, place, 2_100), [], "{answer}");
        shows(&ui, &[question]);
    }
}

#[test]
fn an_offer_waits_behind_an_open_terminal() {
    let mut ui = open(":backlog", with_shell());
    ui.double_click("PAY-133");
    ui.command(":merge");
    gives(&mut ui, |_| {});
    let (id, _) = sent(&ui.ctrl('s'));
    let done = ActionOutcome::Done("Merged.".into());
    ui.app.on_message(outcome(id, done));
    ui.key(ESC);
    ui.command(":agents");
    ui.keys("/shell");
    ui.key(ENTER);
    ui.key(ENTER);
    let mut news = with_shell();
    merged(&mut news);
    ui.app.on_message(ToUi::Snapshot(Box::new(news)));
    assert_eq!(tick(&mut ui), [], "{}", ui.text());
    ui.command(":work");
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

#[test]
fn an_offer_waits_for_the_engine() {
    let mut ui = after_merge();
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    ui.app.on_disconnect();
    assert_eq!(tick(&mut ui), []);
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

/// What it lacks can still be there.
#[test]
fn an_offer_outlives_a_cut_snapshot() {
    let mut ui = after_merge();
    let cut = with(|s| {
        s.prs.retain(|pr| pr.id != pr_id(83));
        s.is_cut = true;
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(cut)));
    assert_eq!(tick(&mut ui), []);
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

#[test]
fn a_form_that_was_closed_too_early_has_its_offers_too() {
    let mut ui = form(|_| {});
    let (id, _) = sent(&ui.ctrl('s'));
    ui.key(ESC);
    assert!(!ui.shows("Waiting for GitHub."), "{}", ui.text());
    let done = ActionOutcome::Done("Merged.".into());
    ui.app.on_message(outcome(id, done));
    ui.app.on_message(ToUi::Snapshot(Box::new(with(merged))));
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

/// A queue can take hours, and then the deed counts as taken.
#[test]
fn after_a_queue_the_offers_still_come() {
    let mut ui = form(|_| {});
    let (id, deed) = sent(&ui.ctrl('s'));
    let me = snapshot().github_me.map(|me| me.id);
    let taken = ActionOutcome::Taken {
        text: "It is in the queue.".into(),
        since: now(),
    };
    ui.app.on_message(outcome(id, taken));
    assert_eq!(tick(&mut ui), []);
    let ended = with(|s| {
        merged(s);
        s.ended.push(Ended {
            id: DeedId::of(me.as_deref(), &deed),
            since: now(),
            is_made: true,
        });
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(ended)));
    assert_eq!(sent(&tick(&mut ui)).1, delete_branch());
}

#[test]
fn a_form_never_merges_into_another_branch_than_it_showed() {
    let mut ui = form(|_| {});
    shows(&ui, &["into \"main\"."]);
    later(&mut ui, |plan| plan.base = "release/production".into());
    shows(&ui, &["It goes into another branch now."]);
    assert_eq!(ui.ctrl('s'), []);

    // The question names the one that the user saw, whatever the list has.
    let deed = merge(Some(MergeMethod::Squash), "Title", "");
    let s = with(|s| pr_in(s, 83).base = "release/production".into());
    let Some(Ask::Yes(question)) = question_about(&deed.into(), &s) else {
        panic!("no question");
    };
    assert!(question.contains("into \"main\""), "{question}");
}

/// It could read like one of our sentences.
#[test]
fn the_name_of_a_branch_stands_in_quotes() {
    let ui = form(|plan| plan.base = "main.\u{a0}It\u{a0}is\u{a0}clean".into());
    shows(&ui, &["into \"main. It is clean\"."]);
}

/// The story is offered after the merge only if it surely ends with that.
#[test]
fn a_story_is_not_offered_if_its_work_may_go_on() {
    let goes_on: [fn(&mut Snapshot); 5] = [
        |s| pr_in(s, 83).link = Link::Guess,
        |s| pr_in(s, 83).link = Link::Number,
        |s| pr_in(s, 83).base = "release/2".into(),
        // It was opened while the merge waited in a queue.
        |s| {
            let mut other = pr_in(s, 83).clone();
            other.id.number = 999;
            other.state = PrState::Open;
            s.prs.push(other);
        },
        |s| {
            for repo in &mut s.repos {
                repo.default_branch = None;
            }
        },
    ];
    for change in goes_on {
        let mut ui = form(|plan| plan.deletes_branch = true);
        let (id, _) = sent(&ui.ctrl('s'));
        let done = ActionOutcome::Done("Merged.".into());
        ui.app.on_message(outcome(id, done));
        let after = with(|s| {
            merged(s);
            change(s);
        });
        ui.app.on_message(ToUi::Snapshot(Box::new(after)));
        assert_eq!(tick(&mut ui), []);
        assert!(!ui.shows("to \"Done\"?"), "{}", ui.text());
    }
}
