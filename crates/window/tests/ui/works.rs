//! What an agent does with a story by itself, in the tab Agent.

use cruisectl::domain::work::{
    Act, AgentNow, Change, Deed, Hold, HowEnded, LeftOver, Need, Open, OrderId, OutOfMemory,
    PastStep, Phase, Running, SeenTests, Spent, Standstill, Step, TestsEnd, Tried, Waiting, Why,
    WorkPage, WorkView,
};
use cruisectl::domain::{BoardId, JiraAccount, PrId, Snapshot, StoryKey, Subject};
use cruisectl::protocol::ToUi;
use jiff::SignedDuration;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

fn tab_of(s: Snapshot, number: u32) -> String {
    open_tab(&detail(s, story(number)))
}

/// The number of the first line that has the text.
fn line_of(ui: &Ui, text: &str) -> usize {
    let line = ui.lines().iter().position(|line| line.contains(text));
    line.unwrap_or_else(|| panic!("no {text:?} in\n{}", ui.text()))
}

/// The rows as one text, so that a line break doesn't matter.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '❯'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The same for what is in a frame, without the page behind it.
fn asked_words(ui: &Ui) -> String {
    question(ui).replace("│ ", "")
}

#[test]
fn a_story_opens_on_its_agent_when_its_work_asks() {
    assert_eq!(tab_of(one(|_| {}), 155), "3 Agent");
    assert_eq!(tab_of(one(|x| x.hold = Some(Hold::Paused)), 155), "3 Agent");
    // Even if somebody waits for an answer in its pull request.
    let with_pr = |change: fn(&mut cruisectl::domain::work::WorkView)| {
        one(|x| {
            x.story = StoryKey("PAY-133".into());
            x.phase = Phase::Checking;
            x.pr = Some(pr_id(83));
            change(x);
        })
    };
    assert_eq!(tab_of(with_pr(|_| {}), 133), "5 Review");
    let asks = with_pr(|x| x.hold = Some(asks_about_tests()));
    assert_eq!(tab_of(asks, 133), "3 Agent");
    let stuck = with_pr(|x| x.trouble = Some("The disk is full.".into()));
    assert_eq!(tab_of(stuck, 133), "3 Agent");
}

#[test]
fn a_work_shows_who_does_what_and_where() {
    let s = one(|x| x.since = ago(8));
    let ui = open_work(s, WorkPage::default());

    for text in [
        "claude",
        "● working",
        "8m",
        "shop/billing-api",
        "building the story",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
    assert!(ui.shows("feat/PAY-155"), "{}", ui.text());
}

#[test]
fn a_question_shows_the_whole_reason() {
    let why = format!(
        "The push was refused: {}and that is all.",
        "word ".repeat(40)
    );
    let ui = open_work(one(|x| x.hold = Some(push_failed(&why))), red_page());

    assert!(ui.shows("? asks you"), "{}", ui.text());
    assert!(
        words(&ui).contains("Fix the cause and go on."),
        "{}",
        ui.text()
    );
    assert!(words(&ui).contains("and that is all."), "{}", ui.text());
}

/// Nobody can take back what is pushed, so this has to be there wherever somebody answers.
#[test]
fn a_question_about_changes_in_the_folder_says_in_every_window_that_they_are_pushed() {
    // As the engine asks it.
    let why = "the folder has changes no agent made. Undo them, or tell the agent to add them to \
        the pull request";
    let step = Step::Fix;
    let whose = Need::StepFailed {
        step,
        why: why.into(),
    };
    let again = Need::NoProgress {
        sign: Standstill::NothingChanged,
        open: vec![Open::Wish {
            id: OrderId(1),
            text: "Add them".into(),
        }],
    };
    let told = "What has changed in the folder goes into the pull request, unless you undo it \
        first.";
    for (need, told) in [(whose, why), (again, told)] {
        let mut ui = open_work(one(|x| x.hold = Some(Hold::Needs(need))), red_page());
        // The first is the smallest one that shows anything.
        for size in [(80, 24), (160, 45)] {
            ui.size = size;
            assert!(words(&ui).contains(told), "{size:?}\n{}", ui.text());
            ui.keys("a");
            assert!(asked_words(&ui).contains(told), "{size:?}\n{}", ui.text());
            ui.keys("n");
            ui.keys("C");
            assert!(ui.shows("Answer claude"), "{}", ui.text());
            assert!(words(&ui).contains(told), "{size:?}\n{}", ui.text());
            ui.key(ESC);
        }
    }
}

/// Without its end, nobody could open it.
#[test]
fn a_question_about_another_service_shows_the_whole_address() {
    let page = format!("https://sonar.example/pay/{}/end", "1234567890".repeat(26));
    let need = Need::CheckElsewhere {
        name: "sonar".into(),
        page: Some(page.clone()),
        more: vec!["vercel".into()],
    };
    let mut ui = open_work(one(|x| x.hold = Some(Hold::Needs(need))), red_page());
    for size in [(80, 24), (160, 45)] {
        ui.size = size;
        assert!(without_breaks(&words(&ui)).contains(&page), "{}", ui.text());
        ui.keys("a");
        let asked = asked_words(&ui);
        for part in ["and 1 other check failed", "Go on once all", "\"vercel\""] {
            assert!(asked.contains(part), "{part}\n{}", ui.text());
        }
        assert!(without_breaks(&asked).contains(&page), "{}", ui.text());
        ui.keys("n");
    }
}

fn without_breaks(text: &str) -> String {
    text.split_whitespace().collect()
}

/// The words of a short one are all in the question.
#[test]
fn a_short_reason_is_there_only_once() {
    let ui = open_work(
        one(|x| x.hold = Some(push_failed("The disk is full"))),
        red_page(),
    );

    assert_eq!(ui.places_of("The disk is full").len(), 1, "{}", ui.text());
}

#[test]
fn every_wish_in_a_question_is_whole() {
    let long = |word: &str| format!("{}{word}", "x ".repeat(80));
    let open = |number, text| Open::Wish {
        id: OrderId(number),
        text,
    };
    let open = vec![open(1, long("one")), open(2, long("two"))];
    let hold = Hold::Needs(Need::RoundsUsed(open));
    let ui = open_work(one(|x| x.hold = Some(hold)), red_page());

    assert!(words(&ui).contains("x one"), "{}", ui.text());
    assert!(words(&ui).contains("x two"), "{}", ui.text());
}

#[test]
fn after_three_red_runs_it_says_what_was_kept_from_the_tests() {
    let mut ui = open_work(one(|x| x.hold = Some(asks_about_tests())), red_page());
    ui.size = (80, 24);

    for text in [
        "The tests failed 3 times in a row.",
        "just test",
        "exit code 101",
        "It wanted to reach db.example.com",
    ] {
        assert!(words(&ui).contains(text), "{text}\n{}", ui.text());
    }
    ui.size = (80, 90);
    assert!(ui.shows("error: no route to host"), "{}", ui.text());
    // Before what matters less for the answer.
    assert!(
        line_of(&ui, "Last tests") < line_of(&ui, "Branch"),
        "{}",
        ui.text()
    );
}

/// A page whose last tests wrote so many rows, and began to say in this one what failed.
fn page_with(rows: usize, failed_at: Option<usize>) -> WorkPage {
    let mut page = red_page();
    let tests = page.tests.as_mut().expect("tests");
    let output: Vec<String> = (0..rows).map(|row| format!("row <{row}>")).collect();
    tests.output = output.join("\n") + "\n";
    tests.failed_at = failed_at;
    page
}

fn page_with_rows(rows: usize, failed_at: Option<usize>) -> Ui {
    let mut ui = open_work(one(|_| {}), page_with(rows, failed_at));
    ui.size = (80, 250);
    ui
}

/// Nobody should have to scroll through what the tests built first.
#[test]
fn the_last_tests_open_at_what_failed() {
    let ui = page_with_rows(60, Some(50));

    let order = [
        "Steps",
        "50 lines came before this.",
        "row <50>",
        "row <59>",
        "Plan",
        "Start of the last tests  50 lines",
        "row <0>",
        "row <49>",
    ];
    let rows = order.map(|text| line_of(&ui, text));
    assert!(rows.is_sorted(), "{rows:?}\n{}", ui.text());
    assert_eq!(ui.text().matches("row <").count(), 60, "{}", ui.text());
}

/// The setup stands on the page beside the tests, or in their place if they never ran.
#[test]
fn the_start_of_a_long_setup_is_at_the_end_too() {
    let long = page_with(60, Some(50)).tests.expect("tests");
    let setup = SeenTests {
        is_setup: true,
        ..long
    };
    let beside = WorkPage {
        setup: Some(setup.clone()),
        ..red_page()
    };
    let instead = WorkPage {
        tests: Some(setup),
        ..red_page()
    };
    for (page, title) in [
        (beside, "Start of the setup  50 lines"),
        (instead, "Start of the last setup  50 lines"),
    ] {
        let mut ui = open_work(one(|_| {}), page);
        ui.size = (80, 250);
        let order = [
            "50 lines came before this.",
            "row <50>",
            "Plan",
            title,
            "row <0>",
        ];
        let rows = order.map(|text| line_of(&ui, text));
        assert!(rows.is_sorted(), "{rows:?}\n{}", ui.text());
        assert_eq!(ui.text().matches("row <").count(), 60, "{}", ui.text());
    }
}

#[test]
fn tests_that_name_no_error_open_at_their_end() {
    let ui = page_with_rows(60, None);
    assert!(ui.shows("40 lines came before this."), "{}", ui.text());
    assert!(line_of(&ui, "row <40>") < line_of(&ui, "row <39>"));
    assert_eq!(ui.text().matches("row <").count(), 60, "{}", ui.text());
}

#[test]
fn a_short_output_stays_whole() {
    for (rows, failed_at) in [
        (30, None),
        (60, Some(10)),
        (1, Some(0)),
        (3, Some(9)),
        (30, Some(35)),
    ] {
        let ui = page_with_rows(rows, failed_at);
        let is_split = ui.shows("came before this") || ui.shows("Start of the last tests");
        assert!(!is_split, "{rows} {failed_at:?}\n{}", ui.text());
        assert_eq!(ui.text().matches("row <").count(), rows, "{}", ui.text());
    }
}

#[test]
fn every_end_of_the_tests_has_words() {
    let cases = [
        (TestsEnd::Passed, "✓ passed"),
        (TestsEnd::Code(1), "✗ failed with exit code 1"),
        (TestsEnd::Signal, "✗ were ended from outside"),
        (TestsEnd::TimeUp, "✗ took too long"),
        (TestsEnd::NotRun, "! didn't start"),
        (
            TestsEnd::OutOfMemory(OutOfMemory::Shared),
            "! ran out of memory",
        ),
    ];
    for (how, text) in cases {
        let mut page = red_page();
        page.tests.as_mut().expect("tests").how = how;
        let ui = open_work(one(|_| {}), page);
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

/// Whoever looks for the reason would look for it in the tests.
#[test]
fn a_failed_setup_says_that_the_tests_did_not_run() {
    let raise = "raise \"setup_minutes\" in your settings";
    for (how, result, names_the_limit) in [
        (TestsEnd::Code(1), "✗ failed with exit code 1", false),
        (TestsEnd::Signal, "✗ was ended from outside", false),
        (TestsEnd::TimeUp, "✗ took too long", true),
    ] {
        let mut page = red_page();
        let tests = page.tests.as_mut().expect("tests");
        tests.is_setup = true;
        tests.how = how;
        let ui = open_work(one(|_| {}), page);
        let text = words(&ui);
        assert!(ui.shows(result), "{}", ui.text());
        assert!(
            text.contains("This was the setup, so the tests didn't run."),
            "{}",
            ui.text()
        );
        assert_eq!(text.contains(raise), names_the_limit, "{}", ui.text());
    }
}

/// A comment would seem to hide the lines after it.
#[test]
fn each_line_of_a_command_can_be_told_apart() {
    let mut page = red_page();
    let tests = page.tests.as_mut().expect("tests");
    tests.command = Some("cd web\n# then\nnpm ci\n".into());
    let ui = open_work(one(|_| {}), page);
    let text = words(&ui);
    assert!(
        text.contains("cd web <U+000A> # then <U+000A> npm ci"),
        "{}",
        ui.text()
    );
}

#[test]
fn without_a_command_nobody_has_tested_anything() {
    let mut page = red_page();
    let tests = page.tests.as_mut().expect("tests");
    tests.command = None;
    tests.how = TestsEnd::Passed;
    let ui = open_work(one(|_| {}), page);

    assert!(
        words(&ui).contains("Your settings name no test command"),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("✓ passed"), "{}", ui.text());
}

#[test]
fn the_newest_step_comes_first_with_how_it_ended() {
    let ui = open_work(one(|x| x.hold = Some(asks_about_tests())), red_page());

    let testing = line_of(&ui, "! testing");
    let building = line_of(&ui, "✓ building the story");
    assert!(testing < building, "{}", ui.text());
    assert!(building < line_of(&ui, "✓ planning"), "{}", ui.text());
    let line = &ui.lines()[testing];
    assert!(line.contains("30m") && line.contains("3m 2s"), "{line}");
    assert!(line.contains("$0.20"), "{line}");
    assert!(ui.shows("the tests failed"), "{}", ui.text());
}

#[test]
fn an_end_that_nobody_knows_is_not_called_fine() {
    let page = WorkPage {
        steps: vec![
            past(
                1,
                Step::Folder,
                Some(HowEnded::Failed("no space left".into())),
            ),
            past(2, Step::Push, Some(HowEnded::Unknown)),
            past(3, Step::Build, None),
        ],
        earlier: 12,
        ..WorkPage::default()
    };
    let is_busy = one(|x| x.step = Some(Step::Build));
    let ui = open_work(is_busy, page.clone());
    assert!(ui.shows("● building the story"), "{}", ui.text());
    assert!(ui.shows("~ pushing the branch"), "{}", ui.text());
    assert!(ui.shows("✗ making the work folder"), "{}", ui.text());
    assert!(ui.shows("no space left"), "{}", ui.text());
    assert!(ui.shows("12 earlier steps"), "{}", ui.text());

    // Nothing runs any more.
    let ui = open_work(one(|x| x.hold = Some(asks_about_tests())), page);
    assert!(ui.shows("~ building the story"), "{}", ui.text());
    assert!(!ui.shows("● building"), "{}", ui.text());
}

/// The engine ended in the middle of the first one, and nobody has seen what became of it.
#[test]
fn only_the_newest_step_can_be_the_one_that_runs() {
    let page = WorkPage {
        steps: vec![past(1, Step::Build, None), past(2, Step::Build, None)],
        ..WorkPage::default()
    };
    let ui = open_work(one(|x| x.step = Some(Step::Build)), page);

    let running = line_of(&ui, "● building the story");
    assert!(
        running < line_of(&ui, "~ building the story"),
        "{}",
        ui.text()
    );
    assert_eq!(ui.places_of("● building").len(), 1, "{}", ui.text());
}

#[test]
fn trouble_is_named_on_the_page_of_the_work() {
    let stuck = one(|x| x.trouble = Some("The disk is full.".into()));
    let ui = open_work(stuck, WorkPage::default());
    assert!(ui.shows("! The disk is full."), "{}", ui.text());
}

#[test]
fn a_plan_says_if_the_story_has_changed_since() {
    let mut page = red_page();
    let ui = open_work(one(|_| {}), page.clone());
    assert!(ui.shows("1. Add the amount."), "{}", ui.text());
    assert!(!ui.shows("changed since"), "{}", ui.text());

    page.plan.as_mut().expect("a plan").is_old = true;
    page.story_changed = Some(ago(5));
    let ui = open_work(one(|_| {}), page);
    assert!(ui.shows("The story has changed since."), "{}", ui.text());
    assert!(
        words(&ui).contains("Somebody changed it 5m ago"),
        "{}",
        ui.text()
    );
}

/// Whoever reads the plan can compare it with them.
#[test]
fn the_words_of_the_user_stand_before_the_plan() {
    let page = WorkPage {
        words: Some("Only Visa.\nNo form.".into()),
        ..red_page()
    };
    let ui = open_work(one(|_| {}), page);
    let title = line_of(&ui, "You told the agent");
    assert!(
        ui.lines()[title + 1].contains("│ Only Visa."),
        "{}",
        ui.text()
    );
    assert!(
        ui.lines()[title + 2].contains("│ No form."),
        "{}",
        ui.text()
    );
    assert!(title < line_of(&ui, "Plan"), "{}", ui.text());

    let ui = open_work(one(|_| {}), red_page());
    assert!(!ui.shows("You told the agent"), "{}", ui.text());
}

#[test]
fn a_price_that_is_not_complete_says_so() {
    let used = |price, is_complete| {
        let s = one(|x| x.spent = spent(price, is_complete));
        words(&open_work(s, WorkPage::default()))
    };
    let whole = used(Some(1_234_567), true);
    assert!(whole.contains("22m 5s"), "{whole}");
    assert!(whole.contains("41 turns"), "{whole}");
    assert!(whole.contains("$1.23"), "{whole}");
    assert!(!whole.contains("at least"), "{whole}");
    assert!(used(Some(1_234_567), false).contains("at least $1.23"));
    assert!(used(None, false).contains("price unknown"));
    // They are all that says how much it was then.
    assert!(used(None, false).contains("90,000 tokens counted"));
    assert!(used(Some(1_234_567), false).contains("90,000 tokens counted"));
    assert!(!whole.contains("tokens"), "{whole}");
    // Less than a cent isn't nothing.
    assert!(used(Some(900), true).contains("less than $0.01"));
}

#[test]
fn it_says_what_the_agent_wanted_and_was_not_allowed_to() {
    let s = one(|x| {
        x.last_run = Some(notes(|notes| {
            notes.words = "I need the network.".into();
            notes.refused = vec!["Run curl".into()];
            notes.blocked = vec!["It wanted to reach evil.example.com".into()];
            notes.left_out = vec!["HTTPS_PROXY".into()];
            notes.about_login = Some("Log in for agents again.".into());
            notes.is_memory_open = true;
            notes.out_of_memory = Some(OutOfMemory::Own {
                most_mb: 16 * 1024,
                can_grow: true,
            });
        }));
    });
    let ui = open_work(s, WorkPage::default());

    for text in [
        "I need the network.",
        "Run curl",
        "It wanted to reach evil.example.com",
        "HTTPS_PROXY",
        "Log in for agents again.",
        "Nothing limited its memory",
        "! The memory ran out while it worked. The agent with all that it starts may take 16 GB",
    ] {
        assert!(words(&ui).contains(text), "{text}\n{}", ui.text());
    }
}

/// Also if the agent said nothing about its last run.
#[test]
fn it_says_that_the_memory_of_the_agent_ran_out() {
    let s = one(|x| {
        x.last_run = Some(notes(|notes| {
            notes.words = String::new();
            notes.out_of_memory = Some(OutOfMemory::Shared);
        }));
    });
    let ui = open_work(s, WorkPage::default());

    let text = "The memory ran out while it worked. Too much ran at the same time";
    assert!(words(&ui).contains(text), "{}", ui.text());
}

#[test]
fn a_wait_says_since_when_and_until() {
    let wait = |until| {
        one(|x| {
            x.phase = Phase::Checking;
            x.wait = Some(Waiting {
                why: Why::ChecksRunning,
                since: ago(6),
                until,
            });
        })
    };
    let ui = open_work(wait(None), WorkPage::default());
    assert!(ui.shows("The checks are running"), "{}", ui.text());
    assert!(ui.shows("since 6m"), "{}", ui.text());
    let until = Some(now() + SignedDuration::from_mins(20));
    let ui = open_work(wait(until), WorkPage::default());
    assert!(ui.shows("for 20m more"), "{}", ui.text());
}

#[test]
fn until_the_answer_comes_it_says_that_it_loads() {
    let mut ui = detail(one(|x| x.hold = Some(asks_about_tests())), story(155));
    assert!(ui.shows("Loading..."), "{}", ui.text());
    assert!(ui.shows("The tests failed 3 times"), "{}", ui.text());
    assert_eq!(
        ui.looks_for(now()).expect("a question").1,
        Subject::Work(id(1))
    );
}

#[test]
fn what_cant_be_read_is_not_empty() {
    let mut ui = detail(one(|_| {}), story(155));
    tell_page(&mut ui, Err("The database is locked."));
    assert!(ui.shows("! The database is locked."), "{}", ui.text());
    assert!(!ui.shows("No step"), "{}", ui.text());

    let page = WorkPage {
        unread: vec!["2 steps can't be read any more.".into()],
        ..WorkPage::default()
    };
    let ui = open_work(one(|_| {}), page);
    assert!(
        ui.shows("! 2 steps can't be read any more."),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("No step"), "{}", ui.text());
}

/// Otherwise the page of a work could be 20 seconds older than its question.
#[test]
fn news_about_a_work_are_read_at_once() {
    let mut ui = open_work(one(|_| {}), WorkPage::default());
    assert_eq!(ui.looks_for(now()), None);
    show(&mut ui, one(|_| {}));
    assert_eq!(ui.looks_for(now()), None);

    show(&mut ui, one(|x| x.hold = Some(asks_about_tests())));
    assert!(ui.shows("The tests failed 3 times"), "{}", ui.text());
    tell_page(&mut ui, Ok(red_page()));
    assert!(
        ui.shows("It wanted to reach db.example.com"),
        "{}",
        ui.text()
    );
}

#[test]
fn a_story_can_have_several_works() {
    let mut s = one(|x| x.repo = "shop/api".into());
    let mut other = works_in(&mut s)[0].clone();
    other.id = id(2);
    other.repo = "shop/web".into();
    other.hold = Some(asks_about_tests());
    works_in(&mut s).push(other);
    let mut ui = detail(s, story(155));
    ui.size = (80, 90);
    for _ in 0..2 {
        tell_page(&mut ui, Ok(red_page()));
    }

    assert_eq!(ui.places_of("just test").len(), 2, "{}", ui.text());
    // What needs the user comes first.
    assert!(
        line_of(&ui, "shop/web") < line_of(&ui, "shop/api"),
        "{}",
        ui.text()
    );
}

#[test]
fn the_same_key_of_another_site_is_another_story() {
    let s = one(|x| {
        x.account = Some(JiraAccount {
            site: "other.example.com".into(),
            email: "me@example.com".into(),
            board: BoardId::Jira(1),
        });
    });
    let ui = tab(s, story(155), "3");
    assert!(!ui.shows("building the story"), "{}", ui.text());
    assert!(ui.shows("No agent works on this story."), "{}", ui.text());
}

#[test]
fn a_work_of_a_story_that_isnt_here_opens_from_my_work() {
    let s = one(|x| {
        x.story = StoryKey("PAY-999".into());
        x.hold = Some(push_failed("The disk is full"));
    });
    let mut ui = Ui::showing(s);
    ui.keys("/pay-999");
    ui.key(ENTER);
    ui.key(ENTER);

    assert_eq!(open_tab(&ui), "3 Agent", "{}", ui.text());
    assert!(ui.shows("PAY-999"), "{}", ui.text());
    assert!(ui.shows("The disk is full"), "{}", ui.text());
}

#[test]
fn the_overview_says_whose_turn_it_is() {
    let ui = tab(one(|x| x.step = Some(Step::Build)), story(155), "1");
    let lines = body(&ui).join("\n");
    assert!(lines.contains("claude"), "{lines}");
    assert!(lines.contains("building the story"), "{lines}");

    let ui = tab(one(|x| x.hold = Some(asks_about_tests())), story(155), "1");
    let you = turn(&ui, "You");
    assert!(you.contains("Answer claude"), "{you}");
}

/// They come from stories, agents and GitHub.
#[test]
fn nothing_from_outside_reaches_the_terminal_as_it_is() {
    let bad = "\u{1b}[31m\u{202e}bad\u{7}";
    let s = one(|x| {
        x.branch = bad.into();
        x.agent = Some(bad.into());
        x.trouble = Some(bad.into());
        x.hold = Some(push_failed(bad));
        x.pr = Some(PrId {
            repo: bad.into(),
            number: 7,
        });
        x.last_run = Some(notes(|notes| notes.words = bad.into()));
    });
    let mut page = red_page();
    page.plan.as_mut().expect("a plan").text = bad.into();
    page.tests.as_mut().expect("tests").output = bad.into();
    page.unread = vec![bad.into()];
    let ui = open_work(s, page);

    let text = ui.text();
    assert!(text.contains("bad"), "{text}");
    assert!(!text.contains(['\u{1b}', '\u{202e}', '\u{7}']), "{text:?}");
}

#[test]
fn a_work_fits_into_every_window() {
    let long = "日本語 👨‍👩‍👧‍👦 e\u{301} ".repeat(30);
    let s = one(|x| {
        x.branch = long.clone();
        x.agent = Some(long.clone());
        x.repo = long.clone();
        x.hold = Some(push_failed(&long));
        x.last_run = Some(notes(|notes| notes.blocked = vec![long.clone()]));
    });
    let mut ui = open_work(s, red_page());
    for width in (0..=130).step_by(7) {
        for height in (0..=40).step_by(3) {
            ui.size = (width, height);
            ui.buffer();
        }
    }
}

#[test]
fn how_a_work_looks() {
    for (width, height) in [(80, 24), (160, 45)] {
        let mut ui = open_work(
            one(|x| {
                x.hold = Some(asks_about_tests());
                x.since = ago(27);
                x.spent = spent(Some(1_234_567), true);
            }),
            WorkPage {
                words: Some("Only Visa for now.\nNo new form.".into()),
                ..red_page()
            },
        );
        ui.size = (width, height);
        insta::assert_snapshot!(format!("work_{width}x{height}"), ui.text());
    }
}

#[test]
fn all_that_is_open_is_named() {
    let check = |name: &str| Open::Check {
        name: name.into(),
        run: None,
        job: None,
    };
    let need = Need::RoundsUsed(vec![check("lint"), check("deploy")]);
    let mut ui = open_work(one(|x| x.hold = Some(Hold::Needs(need))), red_page());
    for text in ["the check \"lint\"", "the check \"deploy\""] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
    ui.keys("a");
    assert!(ui.shows("Please confirm"), "{}", ui.text());
    for text in ["the check \"lint\"", "the check \"deploy\""] {
        let rows = ui.below();
        let is_named = |line: &String| line.starts_with(&format!("   - {text}"));
        assert!(rows.iter().any(is_named), "{text}\n{}", ui.text());
    }
}

/// The steps between two tries are many, so whoever decides would have to look for them.
#[test]
fn at_the_end_of_the_rounds_the_question_says_what_was_tried() {
    let after = |number, about: &[&str], fixed, rejected, how| PastStep {
        tried: Some(Tried {
            about: about.iter().map(ToString::to_string).collect(),
            fixed,
            rejected,
        }),
        ..past(number, Step::Fix, Some(how))
    };
    let gave_up = HowEnded::Failed("the agent gave up: Which currency?".into());
    let mut page = red_page();
    let checks = ["the check \"lint\"", "3 comments of AIs"];
    page.steps.push(after(4, &checks, 2, 1, HowEnded::Done));
    page.steps
        .push(after(5, &["the check \"deploy\""], 0, 0, gave_up));
    let check = |name: &str| Open::Check {
        name: name.into(),
        run: None,
        job: None,
    };
    let sign = Standstill::SameFailure;
    let open = vec![check("deploy")];
    let used = Need::RoundsUsed(open.clone());
    for need in [used, Need::NoProgress { sign, open }] {
        let ui = open_work(one(|x| x.hold = Some(Hold::Needs(need))), page.clone());
        let title = line_of(&ui, "What was tried");
        assert!(title < line_of(&ui, "Work folder"), "{}", ui.text());
        let lines = ui.lines();
        let part: Vec<&str> = lines[title..title + 8]
            .iter()
            .map(|line| line.trim())
            .collect();
        let part = part.join("\n");
        let about_new = part.find("It was about the check \"deploy\".");
        let about_old = part.find("It was about the check \"lint\" and 3 comments of AIs.");
        assert!(about_new.is_some() && about_new < about_old, "{part}");
        assert!(part.contains("Which currency?"), "{part}");
        let says = "Of the comments and findings, the agent says that it fixed 2 and rejected 1.";
        assert!(part.contains(says), "{part}");
    }
}

/// It is there for whoever looks later, too.
#[test]
fn each_step_says_what_the_agent_had_to_settle() {
    let mut page = red_page();
    let try_of = |fixed, rejected| Tried {
        about: vec!["a comment of an AI".into()],
        fixed,
        rejected,
    };
    page.steps[1].tried = Some(try_of(0, 1));
    let ui = open_work(one(|_| {}), page.clone());
    assert!(!ui.shows("What was tried"), "{}", ui.text());
    assert!(
        ui.shows("It was about a comment of an AI."),
        "{}",
        ui.text()
    );
    let says = "Of the comments and findings, the agent says that it rejected 1.";
    assert!(ui.shows(says), "{}", ui.text());

    page.steps[1].tried = Some(try_of(1, 0));
    let ui = open_work(one(|_| {}), page.clone());
    let says = "Of the comments and findings, the agent says that it fixed 1.";
    assert!(ui.shows(says), "{}", ui.text());

    // It has answered nothing.
    page.steps[1].tried = Some(try_of(0, 0));
    let ui = open_work(one(|_| {}), page);
    assert!(!ui.shows("the agent says that it"), "{}", ui.text());
}

#[test]
fn a_try_that_runs_is_not_told_as_if_it_was_over() {
    let mut page = red_page();
    let tried = Some(Tried {
        about: vec!["a conflict".into()],
        fixed: 0,
        rejected: 0,
    });
    page.steps.push(PastStep {
        tried,
        ..past(4, Step::Fix, None)
    });
    let runs = one(|x| x.step = Some(Step::Fix));

    let ui = open_work(runs, page.clone());
    assert!(ui.shows("It is about a conflict."), "{}", ui.text());
    let ui = open_work(one(|_| {}), page);
    assert!(ui.shows("It was about a conflict."), "{}", ui.text());
}

/// A user who stopped a step knows how it ended.
#[test]
fn a_step_that_the_user_has_stopped_says_so() {
    let text_of = |steps: &[PastStep], hold, step, was_stopped| {
        let mut page = red_page();
        page.steps.extend_from_slice(steps);
        let change = |x: &mut WorkView| {
            (x.hold, x.step) = (hold, step);
            x.was_stopped = was_stopped;
        };
        words(&open_work(one(change), page))
    };
    let open = past(4, Step::Build, None);
    let text = |hold, step| text_of(std::slice::from_ref(&open), hold, step, true);
    let unseen = "Nobody has seen how it ended.";
    let paused = text(Some(Hold::Paused), None);
    assert!(paused.contains("You paused it."), "{paused}");
    assert!(!paused.contains(unseen), "{paused}");
    let taken = text(Some(Hold::TakenOver), None);
    assert!(
        taken.contains("It was stopped when you took over."),
        "{taken}"
    );
    assert!(!taken.contains(unseen), "{taken}");

    // Its program is still coming to an end.
    let ends = text(Some(Hold::Paused), Some(Step::Build));
    assert!(!ends.contains("You paused it."), "{ends}");
    assert!(text(None, None).contains(unseen));

    // Nobody knew how it ended when the user came.
    for hold in [Hold::Paused, Hold::TakenOver] {
        let doubt = text_of(std::slice::from_ref(&open), Some(hold), None, false);
        assert!(doubt.contains(unseen), "{doubt}");
        assert!(!doubt.contains("You paused it."), "{doubt}");
        assert!(!doubt.contains("when you took over"), "{doubt}");
    }
    // The user has stopped only the newest one.
    let two = [open, past(5, Step::Build, None)];
    for (hold, why) in [
        (Hold::Paused, "You paused it."),
        (Hold::TakenOver, "when you took over"),
    ] {
        let text = text_of(&two, Some(hold), None, true);
        assert_eq!(text.matches(why).count(), 1, "{text}");
        assert_eq!(text.matches(unseen).count(), 1, "{text}");
    }
}

#[test]
fn what_a_try_was_about_reads_as_one_sentence() {
    let mut page = red_page();
    let about = ["the tests that failed", "the check \"c\"", "a conflict"];
    page.steps[1].tried = Some(Tried {
        about: about.iter().map(ToString::to_string).collect(),
        fixed: 0,
        rejected: 0,
    });
    let ui = open_work(one(|_| {}), page);
    let text = "It was about the tests that failed, the check \"c\" and a conflict.";
    assert!(ui.shows(text), "{}", ui.text());
}

#[test]
fn a_question_names_only_the_newest_tries() {
    let mut page = red_page();
    let nth = |number: u128| PastStep {
        tried: Some(Tried {
            about: vec![format!("the check \"c{number}\"")],
            fixed: 0,
            rejected: 0,
        }),
        ..past(3, Step::Fix, Some(HowEnded::Done))
    };
    page.steps = (1..=8).map(nth).collect();
    let need = Need::RoundsUsed(Vec::new());
    let ui = open_work(one(|x| x.hold = Some(Hold::Needs(need))), page);

    assert!(ui.shows("3 earlier tries"), "{}", ui.text());
    // Once at the question and once among the steps.
    assert_eq!(ui.places_of("\"c4\"").len(), 2, "{}", ui.text());
    assert_eq!(ui.places_of("\"c3\"").len(), 1, "{}", ui.text());
}

/// What a program wrote could look like the parts of our page.
#[test]
fn texts_of_others_have_a_bar_on_the_page() {
    let forged = "Reading.\n\nSteps  22m 5s, 41 turns, $1.23\n✓ testing";
    let mut page = red_page();
    page.plan.as_mut().expect("a plan").text = forged.into();
    page.tests.as_mut().expect("tests").output = forged.into();
    page.steps[0].end.as_mut().expect("an end").how = HowEnded::Failed(forged.into());
    let s = one(|x| {
        x.spent = spent(Some(1_234_567), true);
        x.last_run = Some(notes(|notes| notes.words = forged.into()));
    });
    let ui = open_work(s, page);
    let places = |text: &str| {
        let lines = ui.lines().into_iter();
        let lines = lines.map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
        lines.filter(|line| line.contains(text)).count()
    };
    assert_eq!(
        places("│ Steps 22m 5s, 41 turns, $1.23"),
        4,
        "{}",
        ui.text()
    );
    assert_eq!(places("Steps 22m 5s, 41 turns, $1.23"), 5, "{}", ui.text());
}

#[test]
fn a_work_says_where_its_folder_is_and_what_an_ended_one_left_there() {
    let left = LeftOver {
        change: Change::Yes,
        ..LeftOver::default()
    };
    let s = |phase| {
        one(|x| {
            x.phase = phase;
            x.left = Some(left.clone());
        })
    };
    let ui = open_work(s(Phase::Dropped), red_page());
    assert!(
        ui.shows("Left behind: uncommitted changes"),
        "{}",
        ui.text()
    );
    assert!(ui.shows("/home/alex/work/feat-PAY-155"), "{}", ui.text());
    // As long as it goes on, nothing is left behind.
    let ui = open_work(s(Phase::Doing(Step::Build)), red_page());
    assert!(!ui.shows("Left behind"), "{}", ui.text());
    assert!(ui.shows("/home/alex/work/feat-PAY-155"), "{}", ui.text());
}

#[test]
fn as_long_as_nobody_knows_the_works_it_says_so() {
    let mut s = one(|_| {});
    s.works = None;
    let ui = tab(s.clone(), story(155), "3");
    assert!(
        ui.shows("It isn't known yet whether agents work"),
        "{}",
        ui.text()
    );
    let ui = tab(s, story(155), "1");
    assert!(ui.shows("Not known yet"), "{}", ui.text());
}

/// An agent that has built for 52 minutes, and was heard of 3 minutes ago.
fn building(change: impl FnOnce(&mut Running)) -> Snapshot {
    let mut running = Running {
        step: Step::Build,
        began: ago(52),
        limit: Some(2 * 60 * 60),
        heard: Some(ago(3)),
        agent: AgentNow {
            act: Some(Act::Does(Deed::Run)),
            turns: Some(12),
            tokens: None,
            cached: None,
            micro_dollars: None,
        },
    };
    change(&mut running);
    one(|x| {
        x.step = Some(Step::Build);
        x.spent = spent(Some(1_230_000), true);
        x.running = Some(running);
    })
}

/// The first one has 0, but nobody counts like that.
#[test]
fn a_work_that_waits_says_how_many_are_before_it() {
    let s = one(|x| (x.phase, x.hold, x.place) = (Phase::Queued, None, Some(1)));
    let words = words(&open_work(s, red_page()));

    let expected = "Step waits to begin, as number 2";
    assert!(words.contains(expected), "{words}");
}

#[test]
fn a_step_that_runs_says_how_long_and_what_its_agent_does() {
    let ui = open_work(building(|_| {}), red_page());

    let words = words(&ui);
    for text in [
        "Step building the story",
        "Runs for 52m, at most 2h",
        "Agent runs a command, last sign 3m ago",
        "So far 12 turns more is known when the step ends",
        "Steps 22m 5s, 41 turns, $1.23 before this one",
    ] {
        assert!(words.contains(text), "{text}: {}", ui.text());
    }
    insta::assert_snapshot!("work_runs_80x90", ui.text());
}

#[test]
fn what_a_program_counts_meanwhile_is_shown() {
    let s = building(|running| {
        running.agent.act = Some(Act::Did(Deed::Read));
        running.agent.tokens = Some(90_000);
        running.agent.micro_dollars = Some(120_000);
    });
    let words = words(&open_work(s, red_page()));

    assert!(
        words.contains("Agent has read a file, last sign 3m ago"),
        "{words}"
    );
    assert!(
        words.contains("So far 12 turns 90,000 tokens $0.12"),
        "{words}"
    );
    assert!(!words.contains("is known"), "{words}");
}

/// Most of them come from a cache, and those cost far less.
#[test]
fn tokens_from_a_cache_are_told_apart() {
    let s = building(|running| {
        (running.agent.tokens, running.agent.cached) = (Some(90_000), Some(80_000));
    });
    let running = words(&open_work(s, red_page()));

    let expected = "So far 12 turns 10,000 new tokens 80,000 more from a cache price unknown";
    assert!(running.contains(expected), "{running}");

    let used = |cached| {
        let spent = Spent {
            cached,
            ..spent(None, false)
        };
        words(&open_work(one(|x| x.spent = spent), WorkPage::default()))
    };
    let known = used(Some(80_000));
    let expected = "10,000 new tokens counted, 80,000 more from a cache, price unknown";
    assert!(known.contains(expected), "{known}");
    for cached in [None, Some(0), Some(90_001)] {
        let whole = used(cached);
        assert!(
            whole.contains("90,000 tokens counted, price unknown"),
            "{whole}"
        );
    }
}

/// Nobody knows it after the end either.
#[test]
fn a_price_that_no_program_knows_is_not_promised() {
    let s = building(|running| running.agent.tokens = Some(90_000));
    let words = words(&open_work(s, red_page()));

    let expected = "So far 12 turns 90,000 tokens price unknown Steps";
    assert!(words.contains(expected), "{words}");
}

#[test]
fn a_short_limit_is_not_called_less_than_a_minute() {
    let s = building(|running| (running.began, running.limit) = (now(), Some(30)));
    let words = words(&open_work(s, red_page()));

    let expected = "Runs for less than a minute, at most 1m";
    assert!(words.contains(expected), "{words}");
}

#[test]
fn an_agent_that_has_told_nothing_yet_says_so() {
    let s = building(|running| {
        (running.began, running.heard) = (now(), None);
        running.agent = AgentNow::default();
    });
    let words = words(&open_work(s, red_page()));

    assert!(
        words.contains("Runs for less than a minute, at most 2h"),
        "{words}"
    );
    assert!(words.contains("Agent hasn't told anything yet"), "{words}");
    assert!(words.contains("So far known when the step ends"), "{words}");
}

/// Such as the tests of the repo.
#[test]
fn a_step_without_an_agent_only_says_how_long_it_runs() {
    let s = building(|running| {
        (running.step, running.limit, running.heard) = (Step::Test, None, None);
        running.agent = AgentNow::default();
    });
    let mut s = s;
    let work = &mut works_in(&mut s)[0];
    (work.phase, work.step) = (Phase::Doing(Step::Test), Some(Step::Test));
    let ui = open_work(s, red_page());

    let words = words(&ui);
    assert!(words.contains("Runs for 52m "), "{words}");
    assert!(
        !words.contains("at most") && !words.contains("So far"),
        "{words}"
    );
    assert!(!words.contains("told anything"), "{words}");
}

/// The message about it can come before the page knows the step, or after its end.
#[test]
fn how_far_another_step_was_is_not_shown() {
    for step in [None, Some(Step::Test)] {
        let mut s = building(|_| {});
        let work = &mut works_in(&mut s)[0];
        work.step = step;
        let running = (work.id, work.running.take().expect("it runs"));
        let mut ui = open_work(s, red_page());

        ui.app.on_message(ToUi::Running(vec![running]));

        let words = words(&ui);
        assert!(!words.contains("Runs for"), "{words}");
        assert!(
            words.contains("Steps 22m 5s") && !words.contains("before this one"),
            "{words}"
        );
    }
}

#[test]
fn the_page_follows_a_step_that_runs() {
    let mut s = building(|_| {});
    let id = works_in(&mut s)[0].id;
    let running = works_in(&mut s)[0].running.expect("it runs");
    let mut ui = open_work(s, red_page());

    let heard = Some(now());
    let agent = AgentNow {
        act: Some(Act::Thinks),
        turns: Some(13),
        ..running.agent
    };
    let running = Running {
        heard,
        agent,
        ..running
    };
    ui.app.on_message(ToUi::Running(vec![(id, running)]));

    let page = words(&ui);
    assert!(page.contains("Agent thinks, last sign just now"), "{page}");
    assert!(page.contains("So far 13 turns"), "{page}");

    ui.app.on_message(ToUi::Running(Vec::new()));
    let page = words(&ui);
    assert!(!page.contains("Runs for"), "{page}");
}

/// Its parts stand below each other, and what belongs to one stands further in.
#[test]
fn a_list_that_an_agent_answers_keeps_its_order() {
    let words = "criteria:\n- answer: met\n  proof:\n    kind: test";
    let run = notes(|x| x.words = words.into());
    let ui = open_work(one(|x| x.last_run = Some(run)), WorkPage::default());
    for line in ["│ - answer: met", "│   proof:", "│     kind: test"] {
        assert!(ui.shows(line), "{}", ui.text());
    }
}
