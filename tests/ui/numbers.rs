//! `:numbers`, how well agents get on with stories by themselves.

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::numbers::{
    Corrected, End, Ending, Filter, Model, NumbersPage, Ran, Stop, StopKind, WorkRecord,
};
use cruisectl::domain::work::{Spent, WorkId};
use cruisectl::domain::{Content, Subject};
use cruisectl::protocol::ToUi;
use cruisectl::ui::signs::LOOK;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::style::Modifier;
use uuid::Uuid;

use super::lists::*;
use super::support::*;

const PAY: &str = "shop/pay";
const WEB: &str = "shop/web";
const DOLLAR: u64 = 1_000_000;

fn time(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

fn ran(agent: &str, model: Model) -> Ran {
    Ran {
        agent: Some(agent.into()),
        model,
    }
}

fn opus() -> Ran {
    ran("claude", Model::Named("opus".into()))
}

/// Merged on this day at noon, five hours after it began, without any trouble.
fn merged(number: u32, day: &str) -> WorkRecord {
    WorkRecord {
        work: WorkId(Uuid::from_u128(number.into())),
        site: Some("example.atlassian.net".into()),
        story: story_key(&format!("PAY-{number}")),
        repo: PAY.into(),
        ran: opus(),
        began: Some(time(&format!("{day}T07:00:00Z"))),
        end: Some(End {
            how: Ending::Merged,
            at: Some(time(&format!("{day}T12:00:00Z"))),
        }),
        stops: Vec::new(),
        has_all_stops: true,
        rounds: Some(1),
        spent: Some(cost(Some(DOLLAR), true)),
        corrected: Corrected::Known {
            commits: 0,
            conversations: 0,
            sent_back: 0,
            is_all: true,
        },
    }
}

fn cost(micro_dollars: Option<u64>, is_price_complete: bool) -> Spent {
    Spent {
        seconds: 2100,
        micro_dollars,
        is_price_complete,
        ..Spent::default()
    }
}

fn ended(record: WorkRecord, how: Ending) -> WorkRecord {
    let end = record.end.map(|end| End { how, ..end });
    WorkRecord { end, ..record }
}

fn stopped(record: WorkRecord, kinds: &[StopKind]) -> WorkRecord {
    let at = record.began.expect("a beginning");
    let stops = kinds.iter().map(|&kind| Stop { kind, at }).collect();
    WorkRecord { stops, ..record }
}

fn in_web(record: WorkRecord) -> WorkRecord {
    WorkRecord {
        repo: WEB.into(),
        ran: ran("codex", Model::ByProgram),
        ..record
    }
}

/// Six stories of one agent in one repo, two of another one in another repo, and some that
/// have no merge.
pub fn team() -> Vec<WorkRecord> {
    let corrected = Corrected::Known {
        commits: 1,
        conversations: 0,
        sent_back: 0,
        is_all: true,
    };
    vec![
        merged(1, "2026-01-12"),
        merged(2, "2026-02-03"),
        stopped(
            WorkRecord {
                corrected,
                rounds: Some(3),
                ..merged(3, "2026-02-10")
            },
            &[StopKind::TestsRed, StopKind::TestsRed],
        ),
        stopped(merged(4, "2026-02-11"), &[StopKind::TestsRed]),
        stopped(merged(5, "2026-02-12"), &[StopKind::LoginMissing]),
        WorkRecord {
            rounds: Some(2),
            ..stopped(merged(6, "2026-03-02"), &[StopKind::Paused])
        },
        in_web(merged(7, "2026-03-03")),
        in_web(merged(8, "2026-03-04")),
        ended(merged(9, "2026-02-13"), Ending::Dropped),
        ended(merged(10, "2026-02-14"), Ending::ClosedWithTeam),
        WorkRecord {
            end: None,
            ..stopped(merged(11, "2026-03-09"), &[StopKind::RoundsUsed])
        },
    ]
}

/// As the engine answers.
#[track_caller]
fn answer(ui: &mut Ui, records: &[WorkRecord], problems: &[&str]) -> Filter {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let Subject::Numbers(filter) = at.clone() else {
        panic!("{at:?}");
    };
    let problems = problems.iter().map(ToString::to_string).collect();
    let page = NumbersPage::new(records, &filter, problems);
    let answer = Ok(Box::new(Content::Numbers(Box::new(page))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
    filter
}

pub fn showing(records: &[WorkRecord]) -> Ui {
    let mut ui = open(":numbers", real_snapshot());
    ui.size = (120, 60);
    answer(&mut ui, records, &[]);
    ui
}

/// All that a row says, by its name.
#[track_caller]
fn row(ui: &Ui, name: &str) -> String {
    let lines = ui.lines().into_iter();
    let mut rows = lines.filter(|line| without_cursor(line).starts_with(name));
    let row = rows.next();
    let row = row.unwrap_or_else(|| panic!("no row {name:?} in\n{}", ui.text()));
    let words: Vec<&str> = without_cursor(&row).split_whitespace().collect();
    words.join(" ")
}

#[track_caller]
fn assert_rows(ui: &Ui, rows: &[&str]) {
    for expected in rows {
        let name: String = expected.split_whitespace().next().expect("a name").into();
        let lines = ui.lines().into_iter();
        let mut said = lines.map(|line| {
            let words: Vec<&str> = without_cursor(&line).split_whitespace().collect();
            words.join(" ")
        });
        assert!(
            said.any(|line| line == *expected),
            "no {expected:?} ({name}) in\n{}",
            ui.text()
        );
    }
}

#[test]
fn the_numbers_of_all_the_time_come_first() {
    let mut ui = open(":numbers", real_snapshot());

    assert_eq!(answer(&mut ui, &team(), &[]), Filter::default());

    insta::assert_snapshot!("numbers_80x24", ui.text());
    ui.size = (80, 60);
    insta::assert_snapshot!("numbers_80x60", ui.text());
    ui.size = (120, 60);
    insta::assert_snapshot!("numbers_120x60", ui.text());
}

#[test]
fn each_figure_says_what_it_counts() {
    let ui = showing(&team());

    assert_rows(
        &ui,
        &[
            "Finished 8 merged",
            "Under way 1",
            "Dropped 1 by you",
            "Closed 1 on GitHub, after the team had it",
            "Cost of all $10.00 of all that is over",
            "Needed you 3 of 8",
            "You stepped in 1 of 8 paused, taken over or a try dropped",
            "Corrected by the team 1 of 8 of those called clean",
            "Rounds of fixes 1",
            "Work 35m 0s of agents and tests, without waiting",
            "Cost $1.00",
            "From start to merge 5h 0m",
        ],
    );
    assert!(ui.shows("the middle one of 8"), "{}", ui.text());
}

/// The most frequent one first, and what the user did isn't one.
#[test]
fn reasons_are_in_the_order_of_how_many_works_they_stopped() {
    let ui = showing(&team());

    assert_order(&ui, &["Tests failed", "Too many rounds"]);
    assert_rows(&ui, &["Tests failed 2 works 3 times"]);
    assert_eq!(row(&ui, "Login missing"), "Login missing 1 work");
    assert!(!ui.shows("Paused"), "{}", ui.text());
}

#[test]
fn a_story_after_another_try_says_so() {
    let again = WorkRecord {
        story: story_key("PAY-9"),
        ..merged(20, "2026-02-20")
    };
    let first = ended(merged(9, "2026-02-13"), Ending::Dropped);

    let ui = showing(&[first, again]);

    assert_eq!(
        row(&ui, "Finished"),
        "Finished 1 merged, 1 of them after another try"
    );
}

#[test]
fn an_unknown_figure_is_no_zero() {
    let unknown = |number| WorkRecord {
        spent: None,
        rounds: None,
        began: None,
        has_all_stops: false,
        corrected: Corrected::Unknown,
        ..merged(number, "2026-02-10")
    };

    let ui = showing(&[unknown(1), unknown(2)]);

    assert_rows(
        &ui,
        &[
            "Cost of all unknown of all that is over",
            "Needed you unknown",
            "You stepped in unknown paused, taken over or a try dropped",
            "Corrected by the team unknown of those called clean",
            "Rounds of fixes unknown",
            "Work unknown of agents and tests, without waiting",
            "Cost unknown",
            "From start to merge unknown",
        ],
    );
    assert!(!ui.shows("$0"), "{}", ui.text());
    // An empty list alone would say that nothing has stopped.
    let nobody = "No work got stuck, as far as anybody noted it.";
    assert!(ui.shows(nobody), "{}", ui.text());
    assert!(!ui.shows("there may be more"), "{}", ui.text());
}

#[test]
fn a_figure_says_how_many_it_knows() {
    let mut records: Vec<_> = (1..=6).map(|number| merged(number, "2026-02-10")).collect();
    records[0].spent = None;
    records[1].spent = Some(cost(Some(3 * DOLLAR), false));
    records[2].corrected = Corrected::Unknown;
    records[3].corrected = Corrected::NeverClean;
    for record in &mut records[..4] {
        record.rounds = None;
    }

    let ui = showing(&records);

    assert_rows(
        &ui,
        &[
            "Cost of all at least $7.00 of all that is over",
            "Cost at least $1.00 known for 5 of 6, 1 cost more",
            "Corrected by the team 0 of 4 known for 4 of 5, too few to compare, of those called clean",
            "Rounds of fixes 1 known for 2 of 6, too few to compare",
        ],
    );
}

#[test]
fn a_story_that_was_never_clean_can_not_be_corrected() {
    let never = WorkRecord {
        corrected: Corrected::NeverClean,
        ..merged(1, "2026-02-10")
    };

    let ui = showing(&[never]);

    assert_eq!(
        row(&ui, "Corrected"),
        "Corrected by the team no case none of them was called clean"
    );
}

#[test]
fn an_even_number_has_two_in_the_middle() {
    let records = [1, 2].map(|number| WorkRecord {
        rounds: Some(number),
        spent: Some(cost(Some(u64::from(number) * DOLLAR), true)),
        ..merged(number, "2026-02-10")
    });

    let ui = showing(&records);

    assert_eq!(row(&ui, "Rounds of fixes"), "Rounds of fixes 1 to 2");
    assert_rows(&ui, &["Cost $1.00 to $2.00", "Needed you 0 of 2"]);
    // One repo alone would say the same again.
    assert!(!ui.shows("Repos"), "{}", ui.text());
}

#[test]
fn a_long_time_is_in_days() {
    let record = WorkRecord {
        began: Some(time("2026-02-07T09:30:00Z")),
        ..merged(1, "2026-02-10")
    };

    let ui = showing(&[record]);

    assert_eq!(row(&ui, "From start to merge"), "From start to merge 3d 2h");
}

#[test]
fn agents_and_models_stand_side_by_side_and_too_few_are_marked() {
    let ui = showing(&team());

    assert_rows(
        &ui,
        &[
            "claude: opus 6 finished 3 of 6 needed you",
            "1 round $1.00 35m 0s",
            "codex, its own model 2 finished too few to compare",
            "shop/pay 6 finished 3 of 6 needed you",
            "shop/web 2 finished too few to compare",
        ],
    );
    // All of them together are few, too, if they are.
    let ui = showing(&team()[..3]);
    assert!(ui.shows("only 3, too few to compare"), "{}", ui.text());
}

/// Fewer cases can be known than are finished.
#[test]
fn a_figure_of_an_agent_that_is_hardly_known_is_not_compared() {
    let mut records: Vec<_> = (1..=5).map(|number| merged(number, "2026-02-10")).collect();
    records[0].spent = None;
    records[1].has_all_stops = false;
    records[2].rounds = None;

    let ui = showing(&records);

    assert_rows(
        &ui,
        &[
            // Nothing stands in brackets that the heading would have to explain.
            "Agents and models the middle one of each: rounds, cost, work",
            "claude: opus 5 finished needed you: 4 known",
            "rounds: 4 known cost: 4 known work: 4 known",
        ],
    );
}

#[test]
fn every_model_has_its_words() {
    let models = [
        (Model::ByProgram, "claude, its own model"),
        (Model::Several, "claude, several models"),
        (Model::Unknown, "claude, unknown model"),
        (Model::Named("so\u{1b}[31mnnet".into()), "claude: so"),
    ];
    let records = (1..).zip(&models).map(|(number, (model, _))| WorkRecord {
        ran: ran("claude", model.clone()),
        ..merged(number, "2026-02-10")
    });
    let nobody = WorkRecord {
        ran: Ran::default(),
        ..merged(9, "2026-02-10")
    };
    let records: Vec<_> = records.chain([nobody]).collect();

    let ui = showing(&records);

    let names = models.iter().map(|(_, name)| *name);
    let names: Vec<_> = names.chain(["unknown agent"]).collect();
    assert_shows(&ui, &names);
    assert!(!ui.text().contains('\u{1b}'));
}

#[test]
fn enter_on_a_repo_shows_only_that_one_and_esc_goes_back() {
    let mut ui = showing(&team());
    assert!(ui.shows("all repos"), "{}", ui.text());
    go_to(&mut ui, WEB);
    assert!(
        ui.hints().contains("Enter Only this repo"),
        "{}",
        ui.hints()
    );

    ui.key(KeyCode::Enter);
    let filter = answer(&mut ui, &team(), &[]);

    assert_eq!(filter.repo.as_deref(), Some(WEB));
    assert_eq!(row(&ui, "Finished"), "Finished 2 merged");
    assert!(!ui.shows("all repos"), "{}", ui.text());
    assert!(ui.lines()[2].contains(WEB), "{}", ui.text());
    assert!(ui.hints().contains("Esc All repos"), "{}", ui.hints());

    ui.key(ESC);

    assert_eq!(row(&ui, "Finished"), "Finished 8 merged");
    assert!(!ui.hints().contains("All repos"), "{}", ui.hints());
}

#[test]
fn a_double_click_on_an_agent_shows_all_of_its_numbers() {
    let mut ui = showing(&team());

    ui.double_click("codex");

    assert_eq!(row(&ui, "Finished"), "Finished 2 merged");
    assert!(
        ui.lines()[2].contains("codex, its own model"),
        "{}",
        ui.text()
    );
    // Its neighbors aren't there any more.
    assert!(!ui.shows("claude"), "{}", ui.text());
    // Those are of all agents.
    assert!(!ui.shows(PAY), "{}", ui.text());
    assert!(ui.hints().contains("Esc All agents"), "{}", ui.hints());

    ui.click("All agents");

    assert_eq!(row(&ui, "Finished"), "Finished 8 merged");
}

/// First the agent, then the repo, and a filter before both.
#[test]
fn esc_goes_back_one_step_at_a_time() {
    let mut ui = showing(&team());
    go_to(&mut ui, PAY);
    ui.key(KeyCode::Enter);
    answer(&mut ui, &team(), &[]);
    go_to(&mut ui, "claude: opus");
    ui.key(KeyCode::Enter);
    ui.keys("/cost");
    ui.key(KeyCode::Enter);
    let head = |ui: &Ui| ui.lines()[2].clone();

    ui.key(ESC);
    assert!(ui.shows("Finished"), "{}", ui.text());
    assert!(head(&ui).contains("claude"), "{}", ui.text());
    ui.key(ESC);
    assert!(!head(&ui).contains("claude"), "{}", ui.text());
    assert!(head(&ui).contains(PAY), "{}", ui.text());
    ui.key(ESC);
    assert!(head(&ui).contains("all repos"), "{}", ui.text());
}

/// Nearly nothing on the next page would match it.
#[test]
fn a_filter_ends_with_the_way_to_one_repo() {
    let mut ui = showing(&team());
    ui.keys("/shop/web");
    ui.key(KeyCode::Enter);

    ui.key(KeyCode::Enter);
    answer(&mut ui, &team(), &[]);

    assert_eq!(row(&ui, "Finished"), "Finished 2 merged");
}

#[test]
fn a_month_is_one_key_away() {
    let mut ui = showing(&team());
    assert!(ui.shows("All the time"), "{}", ui.text());
    assert!(ui.hints().contains("h This month"), "{}", ui.hints());

    ui.keys("h");
    let filter = answer(&mut ui, &team(), &[]);

    let march = time("2026-03-01T00:00:00Z")..time("2026-04-01T00:00:00Z");
    assert_eq!(filter.period, Some(march));
    assert!(ui.shows("March 2026"), "{}", ui.text());
    assert_eq!(row(&ui, "Finished"), "Finished 3 merged");
    assert!(ui.hints().contains("h Earlier month"), "{}", ui.hints());

    ui.keys("h");
    let filter = answer(&mut ui, &team(), &[]);

    let february = time("2026-02-01T00:00:00Z")..time("2026-03-01T00:00:00Z");
    assert_eq!(filter.period, Some(february));
    assert!(ui.shows("February 2026"), "{}", ui.text());
    assert_eq!(row(&ui, "Finished"), "Finished 4 merged");
    assert!(ui.hints().contains("l Later month"), "{}", ui.hints());

    ui.keys("l");
    assert!(ui.shows("March 2026"), "{}", ui.text());
    assert!(ui.hints().contains("l All the time"), "{}", ui.hints());
    ui.keys("l");
    assert!(ui.shows("All the time"), "{}", ui.text());
    ui.keys("l");
    assert!(ui.shows("There is nothing later."), "{}", ui.text());
}

#[test]
fn a_month_begins_where_the_user_lives() {
    let zone = TimeZone::get("Europe/Zurich").expect("a time zone");
    let mut ui = open_in(zone, ":numbers", real_snapshot());
    answer(&mut ui, &team(), &[]);

    ui.keys("h");
    let filter = answer(&mut ui, &team(), &[]);

    // The clocks were changed in between.
    let march = time("2026-02-28T23:00:00Z")..time("2026-03-31T22:00:00Z");
    assert_eq!(filter.period, Some(march));
}

#[test]
fn the_months_end_with_the_first_record() {
    let mut ui = showing(&team());
    for _ in 0..3 {
        ui.keys("h");
        answer(&mut ui, &team(), &[]);
    }
    assert!(ui.shows("January 2026"), "{}", ui.text());
    assert!(!ui.hints().contains("Earlier month"), "{}", ui.hints());

    ui.keys("h");

    assert!(ui.shows("January 2026"), "{}", ui.text());
    assert!(ui.shows("This is the first month."), "{}", ui.text());
}

#[test]
fn d_turns_between_a_month_and_all_the_time() {
    let mut ui = showing(&team());

    ui.keys("d");
    answer(&mut ui, &team(), &[]);
    assert!(ui.shows("March 2026"), "{}", ui.text());
    ui.keys("d");

    assert!(ui.lines()[2].contains("All the time"), "{}", ui.text());
}

/// The repo stays, so that its months can be compared.
#[test]
fn a_month_keeps_the_repo_and_the_agent() {
    let mut ui = showing(&team());
    go_to(&mut ui, PAY);
    ui.key(KeyCode::Enter);
    answer(&mut ui, &team(), &[]);
    go_to(&mut ui, "claude: opus");
    ui.key(KeyCode::Enter);

    ui.keys("h");
    let filter = answer(&mut ui, &team(), &[]);

    assert_eq!(filter.repo.as_deref(), Some(PAY));
    let head = ui.lines()[2].clone();
    assert!(head.contains("March 2026"), "{head}");
    assert!(
        head.contains(PAY) && head.contains("claude: opus"),
        "{head}"
    );
    assert_eq!(row(&ui, "Finished"), "Finished 1 merged");
}

#[test]
fn a_month_without_a_merge_says_so() {
    let records = [
        merged(1, "2026-02-10"),
        WorkRecord {
            end: None,
            ..merged(2, "2026-02-11")
        },
    ];
    let mut ui = showing(&records);
    ui.keys("h");
    answer(&mut ui, &records, &[]);

    assert_rows(&ui, &["Finished 0", "Under way 1"]);
    assert_shows(
        &ui,
        &[
            "No story was merged in this time.",
            "No work got stuck in this time.",
        ],
    );
    assert!(!ui.shows("Cost"), "{}", ui.text());

    ui.keys("h");
    answer(&mut ui, &records, &[]);
    assert_rows(&ui, &["Under way 1 when the month ended"]);
}

/// They would be in no month, and nobody would know.
#[test]
fn a_month_says_what_has_no_date() {
    let mut unknown = merged(1, "2026-03-02");
    unknown.end = Some(End {
        how: Ending::Merged,
        at: None,
    });
    let records = [unknown, merged(2, "2026-03-03")];
    let mut ui = showing(&records);
    assert_eq!(row(&ui, "Finished"), "Finished 2 merged");
    assert!(!ui.shows("Without a date"), "{}", ui.text());

    ui.keys("h");
    answer(&mut ui, &records, &[]);

    assert_rows(
        &ui,
        &[
            "Finished 1 merged",
            "Without a date 1 over, but nobody knows when",
        ],
    );
}

#[test]
fn reasons_say_if_others_may_be_missing() {
    let records = [
        stopped(merged(1, "2026-02-10"), &[StopKind::TestsRed]),
        WorkRecord {
            has_all_stops: false,
            ..merged(2, "2026-02-10")
        },
    ];

    let ui = showing(&records);

    let missing = "there may be more, since 1 work lacks notes";
    assert!(ui.shows(missing), "{}", ui.text());

    // The words also hold for one that is in the list itself.
    let both = records.map(|record| WorkRecord {
        has_all_stops: false,
        ..stopped(record, &[StopKind::TestsRed])
    });
    let ui = showing(&both);
    let missing = "there may be more, since 2 works lack notes";
    assert!(ui.shows(missing), "{}", ui.text());
}

#[test]
fn every_reason_has_its_own_words_that_fit() {
    use StopKind::*;
    let kinds = [
        StoryNotReady,
        StoryNotChecked,
        ChecksNotAgreed,
        ChecksNotSettled,
        GaveUp,
        NothingBuilt,
        NoProgress,
        RoundsUsed,
        TestsRed,
        ChecksNotGreen,
        NotProven,
        WaitedTooLong,
        Unclear,
        WeakenedChecks,
        Disputed,
        NotesRefused,
        Limit,
        UsageLimit,
        PriceUnknown,
        LoginMissing,
        StepFailed,
        Stalled,
        ChangedOutside,
        OpenWithTeam,
        NotReadable,
        Other,
    ];
    let mut ui = showing(&[stopped(merged(1, "2026-02-10"), &kinds)]);
    ui.size = (120, 80);

    let lines = ui.lines().into_iter();
    let from = lines.skip_while(|line| !line.contains("Why works stopped"));
    let rows: Vec<String> = from.skip(1).take(kinds.len()).collect();

    let mut names: Vec<&str> = rows
        .iter()
        .map(|row| row.split("1 work").next().expect("a name").trim())
        .collect();
    assert!(
        rows.iter().all(|row| row.contains("1 work")),
        "{}",
        ui.text()
    );
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), kinds.len(), "{names:?}");
}

#[test]
fn without_any_work_the_page_says_where_numbers_come_from() {
    let mut ui = showing(&[]);

    let text = "There are no numbers yet. They begin with the first story that an agent builds";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("Finished"), "{}", ui.text());
    assert!(!ui.hints().contains("month"), "{}", ui.hints());

    ui.keys("h");
    assert!(ui.shows("No month has numbers yet."), "{}", ui.text());
}

/// A record that can't be read is missing in each of the figures.
#[test]
fn what_could_not_be_read_stands_above_the_numbers() {
    let damaged = "Could not read 1 record of an agent's work, so it was skipped.";
    for records in [team(), Vec::new()] {
        let mut ui = open(":numbers", real_snapshot());
        answer(&mut ui, &records, &[damaged]);

        // Not only by its color.
        assert!(ui.shows(&format!("{LOOK} {damaged}")), "{}", ui.text());
        assert!(!ui.shows("There are no numbers yet."), "{}", ui.text());
    }
}

#[test]
fn a_failure_is_told_and_what_is_there_stays() {
    let mut ui = open(":numbers", real_snapshot());
    assert!(ui.shows("Loading"), "{}", ui.text());
    let fail = |ui: &mut Ui, at| {
        let (ask, at) = ui.looks_for(at).expect("a question");
        let answer = Err("The disk is gone.".into());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    };

    fail(&mut ui, now());
    assert!(ui.shows("The disk is gone."), "{}", ui.text());
    assert!(!ui.shows("Finished"), "{}", ui.text());

    ui.keys("R");
    answer(&mut ui, &team(), &[]);
    fail(&mut ui, now() + jiff::SignedDuration::from_mins(1));
    assert_shows(&ui, &["The disk is gone.", "Finished"]);
}

/// Those of another month under its name would be wrong.
#[test]
fn a_month_that_is_still_read_shows_no_other_numbers() {
    let mut ui = showing(&team());

    ui.keys("h");

    assert_shows(&ui, &["March 2026", "Loading"]);
    assert!(!ui.shows("Finished"), "{}", ui.text());
    // But one can go on at once.
    ui.keys("h");
    assert!(ui.shows("February 2026"), "{}", ui.text());
}

#[test]
fn enter_on_a_figure_opens_nothing() {
    let mut ui = showing(&team());
    assert!(!ui.hints().contains("Enter"), "{}", ui.hints());

    assert_eq!(ui.key(KeyCode::Enter), []);

    assert!(ui.shows("Finished"), "{}", ui.text());
}

#[test]
fn a_demo_has_no_numbers_and_says_so() {
    let mut ui = Ui::demo();
    ui.command(":numbers");

    let text = "In a demo, no agent builds a story by itself.";
    assert!(ui.shows(text), "{}", ui.text());
    assert_eq!(ui.looks_for(now()), None);
}

/// The whole text of a row is there under the cursor, however small the window is.
#[test]
fn a_small_window_shows_the_whole_row_under_the_cursor() {
    let mut ui = showing(&team());
    ui.size = (80, 24);

    go_to(&mut ui, "claude: opus");

    let text = ui.text();
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = words.join(" ");
    for part in ["3 of 6 needed you", "1 round", "$1.00", "35m 0s"] {
        assert!(words.contains(part), "no {part} in\n{text}");
    }
}

/// Such as after the clock of the computer was wrong for a while.
#[test]
fn a_record_from_the_future_does_not_hide_the_month() {
    let records = [merged(1, "2026-05-10")];
    let mut ui = showing(&records);

    ui.keys("h");
    answer(&mut ui, &records, &[]);
    assert!(ui.shows("March 2026"), "{}", ui.text());
    ui.keys("h");

    assert!(ui.shows("This is the first month."), "{}", ui.text());
}

/// So the same figure can be compared from month to month.
#[test]
fn a_month_keeps_the_filter() {
    let mut ui = showing(&team());
    ui.keys("/rounds of");
    ui.key(KeyCode::Enter);

    ui.keys("h");
    answer(&mut ui, &team(), &[]);

    assert!(ui.shows("Rounds of fixes"), "{}", ui.text());
    assert!(!ui.shows("Finished"), "{}", ui.text());
}

#[test]
fn each_way_out_stands_in_the_last_line_once() {
    let mut ui = showing(&team());
    assert!(!ui.hints().contains("d All the time"), "{}", ui.hints());
    go_to(&mut ui, PAY);
    ui.key(KeyCode::Enter);
    answer(&mut ui, &team(), &[]);
    for _ in 0..2 {
        ui.keys("h");
        answer(&mut ui, &team(), &[]);
    }
    assert!(ui.hints().contains("d All the time"), "{}", ui.hints());

    ui.keys("/cost");
    ui.key(KeyCode::Enter);

    assert_eq!(ui.hints().matches("Esc ").count(), 1, "{}", ui.hints());
}

/// However many there are, some rows stay.
#[test]
fn many_problems_leave_room_for_the_numbers() {
    let mut ui = open(":numbers", real_snapshot());
    let problems: Vec<String> = (1..=30).map(|n| format!("Problem {n}.")).collect();
    let problems: Vec<&str> = problems.iter().map(String::as_str).collect();

    answer(&mut ui, &team(), &problems);

    assert_shows(&ui, &["Problem 1.", "Finished"]);
}

#[test]
fn a_price_that_is_hardly_known_is_no_zero() {
    let record = WorkRecord {
        spent: Some(cost(Some(5_000), false)),
        ..merged(1, "2026-02-10")
    };

    let ui = showing(&[record]);

    assert_eq!(
        row(&ui, "Cost of all"),
        "Cost of all unknown of all that is over"
    );
    assert_rows(&ui, &["Cost unknown 1 cost more"]);
}

#[test]
fn text_from_the_records_can_not_change_the_terminal() {
    let odd = "shop/\u{202e}r\ned";
    let of = |number, repo: &str| WorkRecord {
        repo: repo.into(),
        ran: ran("cl\u{202e}aude", Model::Named("op\u{202e}us".into())),
        ..merged(number, "2026-02-10")
    };
    let records = [of(1, odd), of(2, PAY)];
    let mut ui = open(":numbers", real_snapshot());
    ui.size = (120, 60);
    answer(&mut ui, &records, &["Bad\nrecord."]);
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());

    assert!(ui.shows("Bad record."), "{}", ui.text());

    go_to(&mut ui, "shop/r ed");
    ui.key(KeyCode::Enter);
    answer(&mut ui, &records, &[]);

    assert!(ui.lines()[2].contains("shop/r ed"), "{}", ui.text());
    assert_eq!(row(&ui, "Finished"), "Finished 1 merged");
}

#[test]
fn a_price_of_an_agent_that_is_hardly_known_says_so() {
    let records: Vec<_> = (1..=5)
        .map(|number| WorkRecord {
            spent: Some(cost(Some(5_000), false)),
            ..merged(number, "2026-02-10")
        })
        .collect();

    let ui = showing(&records);

    assert_rows(&ui, &["1 round cost unknown 35m 0s"]);
}

/// All of them are known, but there are fewer than finished stories.
#[test]
fn few_that_were_called_clean_are_marked() {
    let mut records: Vec<_> = (1..=6).map(|number| merged(number, "2026-02-10")).collect();
    for record in &mut records[..3] {
        record.corrected = Corrected::NeverClean;
    }

    let ui = showing(&records);

    assert_rows(
        &ui,
        &["Corrected by the team 0 of 3 too few to compare, of those called clean"],
    );
}

/// A price below a cent says nothing, but each round and each minute does.
#[test]
fn rounds_and_times_that_lack_a_part_are_at_least_that_much() {
    let records = (1..=5).flat_map(|number| {
        let first = WorkRecord {
            began: None,
            rounds: None,
            spent: None,
            ..ended(merged(number, "2026-02-09"), Ending::Dropped)
        };
        let second = WorkRecord {
            work: WorkId(Uuid::from_u128(u128::from(number) + 100)),
            rounds: Some(3),
            ..merged(number, "2026-02-10")
        };
        [first, second]
    });
    let records: Vec<_> = records.collect();

    let ui = showing(&records);

    assert_rows(
        &ui,
        &[
            "Rounds of fixes at least 3 5 had more",
            "Work at least 35m 0s 5 took longer, of agents and tests, without waiting",
            "Cost at least $1.00 5 cost more",
            "From start to merge at least 5h 0m 5 took longer",
        ],
    );
    assert_rows(&ui, &["at least 3 rounds at least $1.00 at least 35m 0s"]);
}

/// Five of twenty would look like all of them.
#[test]
fn an_agent_s_row_says_of_how_many_a_figure_is_known() {
    let records: Vec<_> = (1..=20)
        .map(|number| {
            let record = merged(number, "2026-02-10");
            if number <= 5 {
                return record;
            }
            WorkRecord {
                rounds: None,
                spent: None,
                ..record
            }
        })
        .collect();

    let ui = showing(&records);

    assert_rows(
        &ui,
        &[
            "Agents and models the middle one of each: rounds, cost, work (how many known)",
            "claude: opus 20 finished 0 of 20 needed you",
            "1 round (5) $1.00 (5) 35m 0s (5)",
        ],
    );
}

/// Twenty stories of one agent, of which only some are known, and ten of another one whose
/// middle lies between two that differ.
fn two_agents() -> Vec<WorkRecord> {
    let first = (1..=20).map(|number| {
        let record = merged(number, "2026-02-10");
        let (rounds, spent) = (record.rounds, record.spent);
        WorkRecord {
            rounds: rounds.filter(|_| number <= 16),
            spent: spent.filter(|_| number <= 5),
            ..record
        }
    });
    let second = (31..=40).map(|number| WorkRecord {
        ran: ran("codex", Model::Named("gpt-5-codex-high".into())),
        rounds: Some(if number <= 35 { 12 } else { 13 }),
        spent: Some(Spent {
            seconds: if number <= 35 { 3700 } else { 7300 },
            ..cost(Some(u64::from(number / 36 + 1) * 100 * DOLLAR), true)
        }),
        ..merged(number, "2026-02-10")
    });
    first.chain(second).collect()
}

#[test]
fn two_agents_can_be_compared_in_a_small_window() {
    let mut ui = showing(&two_agents());
    ui.size = (80, 40);

    assert_rows(
        &ui,
        &[
            "Agents and models the middle one of each: rounds, cost, work (how many known)",
            "claude: opus 20 finished 0 of 20 needed you",
            "1 round (16) $1.00 (5) 35m 0s (5)",
            "codex: gpt-5-codex-high 10 finished 0 of 10 needed you",
            "12 to 13 rounds $100.00 to $200.00 1h 1m to 2h 1m",
        ],
    );
    insta::assert_snapshot!("numbers_side_by_side", ui.text());
}

/// Five finished stories or more, with their rounds and prices. Of those that are "at least",
/// an earlier try has left neither.
fn with_figures(all: &[(u32, u64, bool)]) -> Vec<WorkRecord> {
    let tries = (1..)
        .zip(all)
        .flat_map(|(number, &(rounds, price, is_all))| {
            let first = WorkRecord {
                rounds: None,
                spent: None,
                ..ended(merged(number, "2026-02-09"), Ending::Dropped)
            };
            let second = WorkRecord {
                work: WorkId(Uuid::from_u128(u128::from(number) + 100)),
                rounds: Some(rounds),
                spent: Some(cost(Some(price), true)),
                ..merged(number, "2026-02-10")
            };
            [(!is_all).then_some(first), Some(second)]
        });
    tries.flatten().collect()
}

/// What lacks a part is never zero, so all of that lies above it.
#[test]
fn a_middle_of_zero_is_exactly_zero() {
    let none = (0, 0, true);
    let ui = showing(&with_figures(&[
        none,
        none,
        none,
        none,
        none,
        (1, DOLLAR, false),
    ]));

    assert_rows(
        &ui,
        &[
            "Rounds of fixes 0 1 had more",
            "Cost $0.00 1 cost more",
            "0 rounds $0.00 at least 35m 0s",
        ],
    );
}

#[test]
fn a_middle_between_zero_and_more_says_which_one_is_at_least() {
    let (none, more) = ((0, 0, true), (1, DOLLAR, false));
    let ui = showing(&with_figures(&[none, none, none, more, more, more]));

    assert_rows(
        &ui,
        &[
            "Rounds of fixes 0 to at least 1 3 had more",
            "Cost $0.00 to at least $1.00 3 cost more",
            "0 to at least 1 round $0.00 to at least $1.00 at least 35m 0s",
        ],
    );

    // At least less than a cent says nothing.
    let more = (3, 5_000, false);
    let ui = showing(&with_figures(&[none, none, none, more, more, more]));
    assert_rows(
        &ui,
        &[
            "Cost unknown 3 cost more",
            "0 to at least 3 rounds cost unknown at least 35m 0s",
        ],
    );
}

#[test]
fn the_figures_of_an_agent_say_if_they_are_cut() {
    let records: Vec<_> = (1..=6u32)
        .map(|number| WorkRecord {
            rounds: Some(1_000_000 * number.div_ceil(3)),
            spent: Some(Spent {
                seconds: 36_000_000 * u64::from(number.div_ceil(3)),
                ..cost(
                    Some(u64::from(number.div_ceil(3)) * 10_000_000 * DOLLAR),
                    true,
                )
            }),
            ..merged(number, "2026-02-10")
        })
        .collect();
    let mut ui = showing(&records);
    let line = |ui: &Ui| {
        ui.lines()
            .swap_remove(line_of(ui, "1000000 to 2000000 rounds"))
    };
    let whole = line(&ui);
    // It fits without the space in front of it, but not with that.
    assert!((80..=83).contains(&whole.chars().count()), "{whole:?}");

    ui.size = (80, 60);

    let cut = line(&ui);
    assert!(cut.ends_with('…') && cut.chars().count() <= 80, "{cut:?}");
}

/// Both ends together would leave no room for the others, and the higher one says less.
#[test]
fn side_by_side_at_least_names_only_the_lower_one() {
    let (low, high) = ((1, DOLLAR, false), (2, 2 * DOLLAR, false));
    let records = with_figures(&[low, low, low, high, high, high]);

    let ui = showing(&records);

    assert_rows(&ui, &["at least 1 round at least $1.00 at least 35m 0s"]);
}

#[test]
fn a_click_on_the_figures_of_an_agent_is_one_on_its_row() {
    let mut ui = showing(&two_agents());

    ui.click("12 to 13 rounds");

    assert!(cursor_row(&ui).contains("codex: gpt-5-codex-high"));
    let is_bold = |text: &str| {
        let style = ui.buffer()[ui.place_of(text)].style();
        style.add_modifier.contains(Modifier::BOLD)
    };
    assert!(is_bold("12 to 13 rounds") && !is_bold("1 round (16)"));
}

#[test]
fn the_filter_finds_the_figures_of_an_agent() {
    let mut ui = showing(&two_agents());

    ui.keys("/12 to 13");
    ui.key(KeyCode::Enter);

    assert!(cursor_row(&ui).contains("codex: gpt-5-codex-high"));
    assert!(ui.shows("12 to 13 rounds") && !ui.shows("claude: opus"));
}

#[test]
fn the_figures_of_the_chosen_agent_are_in_view() {
    let mut ui = showing(&two_agents());
    ui.size = (80, 24);

    // From above, so that they come into view as the last ones.
    for (name, figures) in [("claude", "1 round (16)"), ("codex", "12 to 13 rounds")] {
        go_to(&mut ui, name);
        assert!(ui.shows(figures), "{}", ui.text());
    }
}

/// The cursor goes to a row that is in view with both of its lines, or the view would jump back.
#[test]
fn the_wheel_can_leave_the_figures_of_the_chosen_agent_behind() {
    let mut ui = showing(&two_agents());
    ui.size = (80, 24);
    ui.keys("Gk");
    let line = |ui: &Ui| line_of(ui, "From start to merge");
    let before = line(&ui);

    ui.mouse(MouseEventKind::ScrollUp, (10, 8));

    assert_eq!(line(&ui), before + 3, "{}", ui.text());
    assert!(cursor_row(&ui).contains("From start"), "{}", ui.text());
}

/// The wheel moves the view by lines, so the second line of a row can be the first in view.
#[test]
fn the_wheel_goes_past_rows_of_two_lines() {
    let mut ui = showing(&two_agents());
    ui.size = (80, 24);
    ui.keys("G");
    let last = ui.text();
    let mut seen = vec![last.clone()];
    for direction in [MouseEventKind::ScrollUp, MouseEventKind::ScrollDown] {
        for _ in 0..12 {
            ui.mouse(direction, (10, 8));
            let text = ui.text();
            assert!(!cursor_row(&ui).is_empty(), "{text}");
            if seen.last() != Some(&text) {
                seen.push(text);
            }
        }
        let end = seen.last().expect("a text");
        let name = if direction == MouseEventKind::ScrollUp {
            "Stories"
        } else {
            "12 to 13"
        };
        assert!(end.contains(name), "{end}");
    }
}

#[test]
fn agents_side_by_side_say_what_their_figures_are() {
    let ui = showing(&team());
    let heading = "Agents and models the middle one of each: rounds, cost, work";
    assert_rows(&ui, &[heading]);

    // There is nothing to explain.
    let ui = showing(&team()[..3]);
    assert!(!ui.shows("the middle one of each"), "{}", ui.text());
}

#[test]
fn a_work_that_only_the_user_stopped_did_not_get_stuck() {
    let ui = showing(&[
        stopped(merged(1, "2026-02-10"), &[StopKind::Paused]),
        stopped(merged(2, "2026-02-10"), &[StopKind::AsksToPush]),
    ]);

    assert_shows(&ui, &["1 of 2", "No work got stuck in this time."]);
}

/// It was handed over before anybody kept records, so nobody knows when.
#[test]
fn works_without_any_time_are_not_nothing() {
    let under_way = WorkRecord {
        began: None,
        end: None,
        ..merged(1, "2026-02-10")
    };
    let undated = WorkRecord {
        began: None,
        end: Some(End {
            how: Ending::Merged,
            at: None,
        }),
        ..merged(2, "2026-02-10")
    };
    for (record, expected) in [(under_way, "Under way 1"), (undated, "Finished 1 merged")] {
        let mut ui = showing(&[record]);

        assert_rows(&ui, &[expected]);
        assert!(!ui.shows("There are no numbers yet."), "{}", ui.text());
        ui.keys("h");
        assert!(ui.shows("No month has numbers yet."), "{}", ui.text());
    }
}

/// The story costs more than the month then.
#[test]
fn a_month_says_what_its_costs_are_about() {
    let first = WorkRecord {
        spent: Some(cost(Some(4 * DOLLAR), true)),
        ..ended(merged(1, "2026-02-20"), Ending::Dropped)
    };
    let second = WorkRecord {
        work: WorkId(Uuid::from_u128(100)),
        ..merged(1, "2026-03-03")
    };
    let records = [first, second];
    let mut ui = showing(&records);
    assert_eq!(
        row(&ui, "Cost of all"),
        "Cost of all $5.00 of all that is over"
    );

    ui.keys("h");
    answer(&mut ui, &records, &[]);

    assert_rows(
        &ui,
        &[
            "Cost of all $1.00 of all that ended in this month",
            "Cost $5.00",
            "Each finished story only 1, too few to compare, with its earlier tries",
        ],
    );
    let ui = showing(&team());
    assert!(!ui.shows("earlier tries"), "{}", ui.text());
}

/// The lower one of the two may have cost less than a cent, or a lot more.
#[test]
fn a_middle_that_begins_below_a_cent_and_lacks_a_part_is_unknown() {
    let of = |number, price, is_complete| WorkRecord {
        spent: Some(cost(Some(price), is_complete)),
        ..merged(number, "2026-02-10")
    };

    let ui = showing(&[of(1, 5_000, true), of(2, 500_000, false)]);
    assert_rows(&ui, &["Cost unknown 1 cost more"]);

    let ui = showing(&[of(1, 10_000, true), of(2, 500_000, false)]);
    assert_rows(&ui, &["Cost at least $0.01 to $0.50 1 cost more"]);
}

#[test]
fn the_head_never_cuts_whose_numbers_these_are() {
    let head = |repo: &str| {
        let mut records = team();
        for record in &mut records[..6] {
            record.repo = repo.into();
        }
        let mut ui = showing(&records);
        for name in [repo, "claude: opus"] {
            // The list may cut or wrap it.
            go_to(&mut ui, &name[..name.len().min(30)]);
            ui.key(KeyCode::Enter);
            if name == repo {
                answer(&mut ui, &records, &[]);
            }
        }
        ui.size = (80, 40);
        ui.lines()[2..5].join("\n")
    };
    let clock = "read just now";

    let short = head("shop/pay-by-card");
    assert!(
        short.contains("claude: opus") && short.contains(clock),
        "{short}"
    );
    let long = "a-rather-long-owner/with-a-long-repo-name";
    let cut = head(long);
    let first = cut.lines().next().expect("a row").trim_end();
    assert!(
        first.contains(long) && first.ends_with("claude: opus"),
        "{cut}"
    );
    let longest = format!("{long}-that-goes-on-and-on");
    let rows = head(&longest);
    let has_both = rows.contains(&longest) && rows.contains("claude: opus");
    assert!(has_both && rows.contains(clock), "{rows}");

    // More than one row of their own.
    let words = ["owner/repo", "with", "a", "name"].join("-");
    let over = format!("{}{}", words.repeat(4), "x".repeat(20));
    let rows = head(&over);
    let without_breaks: String = rows.split_whitespace().collect();
    assert!(
        without_breaks.contains(&format!("{over}claude:opus")),
        "{rows}"
    );
    assert!(rows.contains(clock), "{rows}");

    // Of 78 columns, "All the time" and a gap take 14, the agent and a gap 15, and the clock
    // with a gap another 15.
    let first = |length: usize| {
        let repo = "r".repeat(length);
        let rows = head(&repo);
        let first = rows.lines().next().expect("a row").to_owned();
        (first.contains(&repo), first.contains(clock))
    };
    assert_eq!(first(34), (true, true));
    assert_eq!(first(35), (true, false));
    assert_eq!(first(49), (true, false));
    assert_eq!(first(50), (false, true));
}

#[test]
fn exactly_one_day_is_a_day() {
    let record = WorkRecord {
        began: Some(time("2026-02-09T12:00:00Z")),
        ..merged(1, "2026-02-10")
    };

    let ui = showing(&[record]);

    assert_eq!(row(&ui, "From start to merge"), "From start to merge 1d 0h");
}
