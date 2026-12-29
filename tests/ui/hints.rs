//! What an AI tells a reviewer: only once they ask, only for them, and never as a verdict.

use cruisectl::domain::*;
use cruisectl::protocol::ToUi;

use super::detail_support::*;
use super::new_story_support::{answer, asked};
use super::since::{added, head, known, read_with};
use super::support::*;

pub const FIRST: &str = "src/webhook/retry.rs";
const SECOND: &str = "tests/webhook_retry.rs";
/// Line 45 of the first file.
pub const ALERT: &str = "self.alerts.raise(Alert::WebhookFailed(hook.id)).await;";
pub const WORDS: &str = "Nobody hears when the alert fails.";
pub const MARK: &str = "AI hint │ ";
const NO_PLACE: &str = "It named no risky place. That doesn't mean that there is none.";

pub fn line(path: &str, side: Side, number: u32) -> HintPlace {
    HintPlace::Line(path.into(), HintLine { side, number })
}

pub fn place(at: HintPlace, words: &str) -> RiskyPlace {
    RiskyPlace {
        at,
        words: words.into(),
        line: None,
        is_away: false,
    }
}

pub fn hints() -> KnownHints {
    let criterion =
        |criterion: &str, is_there, path: Option<&str>, words: Option<&str>| CriterionHint {
            criterion: criterion.into(),
            is_there,
            path: path.map(Into::into),
            words: words.map(Into::into),
        };
    KnownHints {
        pr: pr_id(88),
        head: head(),
        by: "Claude Code".into(),
        at: ago(120),
        said: ReviewHints {
            summary: "Failed webhooks are sent again.".into(),
            criteria: vec![
                criterion(
                    "Failed webhooks are sent again",
                    IsThere::Yes,
                    Some(FIRST),
                    Some("The loop tries again."),
                ),
                criterion(
                    "An alert names the shop",
                    IsThere::No,
                    None,
                    Some("It has only an id."),
                ),
                criterion("It works for old hooks", IsThere::Unsure, None, None),
            ],
            places: vec![
                place(line(FIRST, Side::New, 45), WORDS),
                place(HintPlace::File(SECOND.into()), "It tests one failure only."),
                place(
                    HintPlace::UnknownLine(FIRST.into()),
                    "The waiting time could be too long.",
                ),
                place(HintPlace::Texts, "The title promises more."),
            ],
            made_up: 1,
            gaps: vec![HintGap::File {
                path: "config/shared.toml".into(),
                why: NoLines::Private,
            }],
        },
    }
}

pub fn knows(known: &KnownHints) -> impl Fn(&mut Content) {
    move |content| {
        if let Content::Hints(hints) = content {
            *hints = Some(Box::new(known.clone()));
        }
    }
}

/// The changes of #88, for which an AI has said this.
pub fn with_hints(change: impl FnOnce(&mut KnownHints)) -> Ui {
    let mut known = hints();
    change(&mut known);
    let mut ui = tab_with(snapshot(), story(142), "4", knows(&known));
    ui.size = (120, 120);
    ui
}

/// The changes of #88. Nobody has asked an AI.
fn changes() -> Ui {
    tab(snapshot(), story(142), "4")
}

fn needs_yes() -> (AiTarget, StoryAnswer) {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: "May Claude Code see these changes?".into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    (target, question)
}

#[test]
fn it_asks_about_the_commit_on_the_screen_and_can_be_stopped() {
    let mut ui = changes();

    let (_, request) = asked(&ui.command(":hints"));

    let StoryRequest::Ai(AiRequest::Hints {
        id,
        pr,
        head: at,
        agreed,
    }) = request
    else {
        panic!("a question for hints, not {request:?}");
    };
    assert_eq!((pr, at, agreed), (pr_id(88), head(), None));
    assert!(ui.shows("AI looks at a pull request"), "{}", ui.text());
    assert!(ui.shows("Only you see its hints."), "{}", ui.text());
    let (_, request) = asked(&ui.command(":hints"));
    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
}

#[test]
fn no_change_goes_to_an_ai_before_a_yes() {
    let (target, question) = needs_yes();
    let mut ui = changes();
    let (ask, _) = asked(&ui.command(":hints"));
    answer(&mut ui, ask, question.clone());
    assert!(ui.shows("May Claude Code see these changes?"));

    let (_, request) = asked(&ui.keys("y"));

    let StoryRequest::Ai(AiRequest::Hints { pr, agreed, .. }) = request else {
        panic!("a question for hints, not {request:?}");
    };
    assert_eq!((pr, agreed), (pr_id(88), Some(target)));

    let mut ui = changes();
    let (ask, _) = asked(&ui.command(":hints"));
    answer(&mut ui, ask, question);
    assert_eq!(ui.keys("n"), []);
    assert!(ui.shows("Nothing was sent."), "{}", ui.text());
}

#[test]
fn looking_at_changes_asks_no_ai() {
    let mut ui = detail(snapshot(), story(142));
    ui.keys("4");
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = look_in_demo(&at).map(Box::new);
        let answer = answer.map_err(|error| error.to_string());
        ui.app.on_message(ToUi::Look { ask, at, answer });
        let sent = format!("{:?}", ui.app.on_tick(now()));
        assert!(!sent.contains("NewStory"), "{sent}");
    }
    ui.size = (120, 90);
    assert!(!ui.shows("Hints"), "{}", ui.text());
    assert!(!ui.shows("AI hint"), "{}", ui.text());
}

#[test]
fn it_says_where_it_works() {
    let cases = [
        ("1", "Open the Changes tab of a pull request first."),
        ("5", "Open the Changes tab of a pull request first."),
    ];
    for (keys, why) in cases {
        let mut ui = tab(snapshot(), story(142), keys);
        assert_eq!(ui.command(":hints"), []);
        assert_eq!(ui.bottom().trim(), why);
    }

    let mut ui = detail(snapshot(), story(142));
    ui.keys("4");
    assert_eq!(ui.command(":hints"), []);
    assert!(
        ui.bottom().contains("The changes aren't here yet."),
        "{}",
        ui.bottom()
    );

    let merged = with(|s| pr_in(s, 88).state = PrState::Merged(ago(5)));
    let mut ui = tab(merged, story(142), "4");
    assert_eq!(ui.command(":hints"), []);
    assert_eq!(ui.bottom().trim(), "This pull request isn't open any more.");
}

#[test]
fn a_right_click_has_it_too() {
    let mut ui = changes();
    ui.size = (120, 90);
    ui.right_click(ALERT);
    let (ask, request) = asked(&ui.click("Get hints from an AI (:hints)"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Hints { .. })));

    ui.right_click(ALERT);
    let (_, request) = asked(&ui.click("Stop getting hints (:hints)"));
    assert!(matches!(request, StoryRequest::Ai(AiRequest::Stop { .. })));
    answer(&mut ui, ask, StoryAnswer::Failed("Stopped.".into()));

    ui.keys("1");
    ui.right_click("Retry failed webhooks");
    assert!(!ui.shows(":hints"), "{}", ui.text());
}

#[test]
fn new_hints_show_at_once() {
    let mut ui = changes();
    ui.size = (120, 120);
    let (ask, _) = asked(&ui.command(":hints"));
    assert_eq!(ui.looks_for(now()), None, "nothing is due yet");

    let done = "Claude Code has looked at shop/billing-api#88.";
    answer(&mut ui, ask, StoryAnswer::Done(done.into()));

    assert!(ui.bottom().contains(done), "{}", ui.bottom());
    assert!(ui.bottom().contains("above the files"), "{}", ui.bottom());
    ui.read_changed(knows(&hints()));
    assert!(ui.shows("Hints from Claude Code"), "{}", ui.text());
}

#[test]
fn the_hints_stand_above_the_files() {
    let known = hints();
    let known = knows(&known);
    let mut ui = tab_with(snapshot(), story(142), "4", move |content| {
        known(content);
        // A settled comment has the sign that a hint must never have.
        threads(Vec::clear)(content);
    });
    ui.size = (120, 120);

    for text in [
        "Hints from Claude Code  2h ago, only you see this",
        "│ Failed webhooks are sent again.",
        "Seems done      src/webhook/retry.rs",
        "│ Failed webhooks are sent again",
        "│ Why: The loop tries again.",
        "Seems missing",
        "│ An alert names the shop",
        "│ Why: It has only an id.",
        "Can't tell",
        "│ It works for old hooks",
        "src/webhook/retry.rs:45",
        &format!("│ {WORDS}"),
        "src/webhook/retry.rs, but it isn't clear where",
        "The texts of the pull request or its story",
        "1 more hint was about a file that it didn't get, so it isn't here.",
        "config/shared.toml (looks like a key or a login)",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
    let place = |text| ui.place_of(text).1;
    assert!(place("Hints from") < place("3 files"), "{}", ui.text());
    assert!(!ui.shows("✓"), "nothing was checked\n{}", ui.text());
}

#[test]
fn no_risky_place_is_no_good_news() {
    let ui = with_hints(|known| {
        known.said.places = Vec::new();
        known.said.criteria = Vec::new();
        known.said.made_up = 0;
        known.said.gaps = Vec::new();
    });

    assert!(ui.shows(NO_PLACE), "{}", ui.text());
    assert!(!ui.shows("Criteria"), "{}", ui.text());
    assert!(!ui.shows("didn't get"), "{}", ui.text());
}

#[test]
fn a_hint_stands_below_its_line() {
    let ui = with_hints(|known| {
        let gone = line(FIRST, Side::Old, 39);
        known
            .said
            .places
            .push(place(gone, "Who else needs this call?"));
    });

    assert_eq!(below(&ui, ALERT), format!("{MARK}{WORDS}"));
    assert_eq!(
        below(&ui, "-         self.send"),
        format!("{MARK}Who else needs this call?")
    );
    assert_eq!(ui.text().matches(MARK).count(), 2, "{}", ui.text());
}

/// The hint below this line of code, where comments can stand too.
fn below(ui: &Ui, code: &str) -> String {
    let lines = ui.lines();
    let mut lines = lines.iter().skip_while(|line| !line.contains(code)).skip(1);
    let is_code = |line: &str| line.trim_start().starts_with(|c: char| c.is_ascii_digit());
    let mut below = lines.by_ref().take_while(|line| !is_code(line));
    let hint = below.find(|line| line.contains(MARK));
    hint.expect("a hint").trim().to_string()
}

/// Line numbers mean something else there.
#[test]
fn hints_about_an_older_commit_say_so() {
    let mut ui = with_hints(|known| known.head = Sha("0ld".into()));

    assert!(
        ui.shows("These hints are about an older commit."),
        "{}",
        ui.text()
    );
    assert!(ui.shows(":hints asks again"), "{}", ui.text());
    assert!(!ui.shows(MARK), "{}", ui.text());
    assert!(!ui.shows("No hints here"), "{}", ui.text());
    ui.click("src/webhook/retry.rs:45");
    ui.size.0 = 200;
    assert!(hints_at_top(&ui).contains("Enter Go to the file"));
    ui.key(ENTER);
    assert!(cursor(&ui).starts_with(&format!("❯▾ {FIRST}  ")));
}

fn hints_at_top(ui: &Ui) -> String {
    super::detail_support::hints(ui)
}

#[test]
fn enter_goes_to_the_line_also_in_a_folded_file() {
    let mut ui = with_hints(|_| {});
    ui.click(ALERT);
    ui.key(ENTER);
    assert!(!ui.shows(ALERT), "{}", ui.text());

    ui.click("src/webhook/retry.rs:45");
    ui.size.0 = 200;
    assert!(
        hints_at_top(&ui).contains("Enter Go to the line"),
        "{}",
        ui.text()
    );
    ui.key(ENTER);

    assert!(cursor(&ui).contains(ALERT), "{}", ui.text());
}

#[test]
fn the_mouse_goes_to_the_line_too() {
    let mut ui = with_hints(|_| {});
    ui.double_click(&format!("│ {WORDS}"));
    assert!(cursor(&ui).contains(ALERT), "{}", ui.text());

    let mut ui = with_hints(|_| {});
    ui.double_click("It tests one failure only.");
    assert!(cursor(&ui).starts_with(&format!("❯▾ {SECOND}  ")));

    ui.double_click("The title promises more.");
    assert!(cursor(&ui).contains("The title promises more."));
}

#[test]
fn a_hint_whose_file_is_gone_says_so() {
    let mut ui = with_hints(|known| {
        known.head = Sha("0ld".into());
        known.said.places = vec![place(HintPlace::File("src/gone.rs".into()), WORDS)];
    });
    ui.click(&format!("│ {WORDS}"));
    ui.key(ENTER);

    assert_eq!(
        ui.bottom().trim(),
        "This file isn't in the changes any more."
    );
}

/// They come while the user reads or has selected something.
#[test]
fn hints_that_come_move_neither_the_cursor_nor_the_selection() {
    let mut ui = changes();
    ui.size = (120, 120);
    ui.click("for attempt in");
    ui.keys("V");
    ui.click(ALERT);
    let copied = |ui: &mut Ui| format!("{:?}", ui.keys("y"));
    let before = copied(&mut changes_selected());

    let (ask, _) = asked(&ui.command(":hints"));
    answer(&mut ui, ask, StoryAnswer::Done("Done.".into()));
    ui.read_changed(knows(&hints()));

    assert!(ui.shows("Hints from"), "{}", ui.text());
    assert!(cursor(&ui).contains(ALERT), "{}", ui.text());
    assert_eq!(copied(&mut ui), before);

    // In the list above the files, too.
    let mut ui = changes();
    ui.size = (120, 120);
    ui.click(&format!("  {SECOND}"));
    let on = cursor(&ui);
    let (ask, _) = asked(&ui.command(":hints"));
    answer(&mut ui, ask, StoryAnswer::Done("Done.".into()));
    ui.read_changed(knows(&hints()));
    assert_eq!(cursor(&ui), on);
}

fn changes_selected() -> Ui {
    let mut ui = changes();
    ui.click("for attempt in");
    ui.keys("V");
    ui.click(ALERT);
    ui
}

/// A removed line has the number of another version there.
#[test]
fn only_new_changes_show_only_hints_about_new_lines() {
    let mut said = hints();
    said.said.places = vec![
        place(line(FIRST, Side::New, 45), WORDS),
        place(line(FIRST, Side::Old, 44), "Not this one."),
        place(line(FIRST, Side::New, 40), "Only in all changes."),
    ];
    let mut ui = detail(known(), story(142));
    ui.size = (120, 120);
    ui.keys("4");
    read_with(&mut ui, &Ok(added()), knows(&said));
    ui.keys("d");
    read_with(&mut ui, &Ok(added()), knows(&said));

    assert!(ui.shows("Only what is new"), "{}", ui.text());
    assert_eq!(ui.text().matches(MARK).count(), 1, "{}", ui.text());
    ui.double_click("src/webhook/retry.rs:45");
    assert!(cursor(&ui).contains(ALERT), "{}", ui.text());
    ui.double_click("src/webhook/retry.rs:40");
    let why = "This line isn't among the new changes. Press d to see all changes.";
    assert_eq!(ui.bottom().trim(), why);
    ui.keys("gg");
    ui.double_click("src/webhook/retry.rs, removed line 44");
    assert_eq!(ui.bottom().trim(), why);
    assert!(cursor(&ui).contains("removed line 44"), "{}", ui.text());
}

#[test]
fn hints_that_cannot_be_read_are_not_taken_for_none() {
    let mut ui = detail(snapshot(), story(142));
    ui.size = (120, 90);
    ui.keys("4");
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match at {
            Subject::Hints(_) => Err("The database is broken.".into()),
            _ => look_in_demo(&at)
                .map(Box::new)
                .map_err(|error| error.to_string()),
        };
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }

    assert!(
        ui.shows("! Hints: The database is broken."),
        "{}",
        ui.text()
    );
    assert!(ui.shows("3 files"), "{}", ui.text());
}

/// Nothing else on the page has an age then.
#[test]
fn the_hints_grow_older_on_the_screen() {
    let no_comments = |content: &mut Content| {
        knows(&hints())(content);
        threads(Vec::clear)(content);
    };
    let ui = tab_with(snapshot(), story(142), "4", no_comments);
    assert!(ui.shows("2h ago, only you"), "{}", ui.text());

    let later = ui.buffer_at(now() + jiff::SignedDuration::from_hours(3));

    let row = |y| (0..80).map(|x| later[(x, y)].symbol()).collect::<String>();
    let page: Vec<String> = (0..90).map(row).collect();
    let is_there = page.iter().any(|line| line.contains("5h ago, only you"));
    assert!(is_there, "{}", page.join("\n"));
}

#[test]
fn a_file_that_the_ai_did_not_get_says_so_at_its_name() {
    let ui = with_hints(|_| {});

    let lines = ui.lines();
    let at = lines
        .iter()
        .position(|line| line.contains("▾ config/shared.toml"));
    let below = &lines[at.expect("the file") + 1];
    assert_eq!(below.trim(), "No hints here: the AI got none of its lines.");

    let part = HintGap::PartOfFile { path: FIRST.into() };
    let ui = with_hints(|known| known.said.gaps = vec![part]);
    let lines = ui.lines();
    let at = lines
        .iter()
        .position(|line| line.contains(&format!("▾ {FIRST}")));
    let below = &lines[at.expect("the file") + 1];
    assert_eq!(below.trim(), "The AI got only a part of its lines.");
}

#[test]
fn many_gaps_do_not_push_the_changes_away() {
    let gap = |number| HintGap::File {
        path: format!("assets/{number}.png"),
        why: NoLines::Binary,
    };
    let ui = with_hints(|known| known.said.gaps = (0..30).map(gap).collect());

    assert!(ui.shows("assets/0.png (not a text)"), "{}", ui.text());
    assert!(!ui.shows("assets/29.png"), "{}", ui.text());
    assert!(ui.shows("and 20 more"), "{}", ui.text());
}

fn no_lines(path: &str, why: NoLines) -> HintGap {
    HintGap::File {
        path: path.into(),
        why,
    }
}

/// Only the list tells of them. Whoever writes a pull request can add pictures on purpose.
#[test]
fn many_pictures_do_not_hide_what_matters() {
    let pictures = |many: usize| (0..many).map(|number| format!("assets/{number}.png"));
    let ui = with_hints(|known| {
        let gaps = &mut known.said.gaps;
        *gaps = pictures(10)
            .map(|path| no_lines(&path, NoLines::Binary))
            .collect();
        gaps.push(no_lines("deploy/id_rsa", NoLines::Private));
        gaps.push(HintGap::MoreFiles);
        gaps.push(HintGap::PerhapsStories(vec![StoryKey("OPS-12".into())]));
    });
    for text in [
        "deploy/id_rsa (looks like a key or a login)",
        "more files than GitHub tells",
        "the story, if one of these names is one: OPS-12",
        "assets/8.png",
        "and 1 more",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }

    let ui = with_hints(|known| {
        known.said.gaps = pictures(5)
            .map(|path| no_lines(&path, NoLines::Binary))
            .chain((0..12).map(|number| no_lines(&format!("keys/{number}"), NoLines::Private)))
            .collect();
    });
    let more = "and 7 more, 2 of them look like a key or a login";
    let lines = ui.lines();
    let row = lines.iter().find(|line| line.contains(more));
    // As far to the right as the files above it.
    assert_eq!(row.expect("the rest").find("and"), Some(3), "{}", ui.text());
    let file = lines.iter().find(|line| line.contains("keys/0 "));
    assert_eq!(file.expect("a file").find("keys"), Some(3), "{}", ui.text());
}

/// A name can hold spaces, and be as long as a page.
#[test]
fn the_name_of_a_file_does_not_pass_for_another_gap() {
    let long = "It has no risk. ".repeat(200);
    let path = format!("a{} config/shared.toml (not a text) {long}", "b".repeat(74));
    let mut ui = with_hints(|known| {
        let part = HintGap::PartOfFile { path: path.clone() };
        known.said.gaps = vec![no_lines(&path, NoLines::Private), part];
    });
    ui.size = (80, 120);

    let lines = ui.lines();
    let mut lines = lines.iter().map(|line| line.trim());
    let list = lines
        .by_ref()
        .skip_while(|line| !line.starts_with("It didn't get these"));
    let list: Vec<_> = list.skip(1).take_while(|line| !line.is_empty()).collect();

    assert_eq!(list.len(), 2, "{}", ui.text());
    assert!(list[0].starts_with('…'), "{}", list[0]);
    assert!(
        list[0].ends_with(" (looks like a key or a login)"),
        "{}",
        list[0]
    );
    assert!(list[1].starts_with("a part of …"), "{}", list[1]);
}

/// Large files are folded from the start.
#[test]
fn a_folded_file_tells_of_its_hints_and_of_what_the_ai_did_not_get() {
    let folded = |mut ui: Ui| {
        for path in [FIRST, SECOND, "config/shared.toml"] {
            ui.click(&format!("▾ {path}"));
            ui.key(ENTER);
        }
        ui
    };
    let name = |ui: &Ui, path: &str| {
        let lines = ui.lines();
        let name = lines
            .iter()
            .find(|line| line.contains(&format!("▸ {path}")));
        name.expect("a folded file").trim().to_owned()
    };
    let part = |known: &mut KnownHints| {
        let gap = HintGap::PartOfFile {
            path: SECOND.into(),
        };
        known.said.gaps.push(gap);
    };

    let ui = folded(with_hints(part));

    let (first, second) = (name(&ui, FIRST), name(&ui, SECOND));
    assert!(first.contains("   1 AI hint   "), "{first}");
    assert!(second.contains("   the AI got a part of it   "), "{second}");
    let third = name(&ui, "config/shared.toml");
    assert!(third.contains("   the AI got none of it   "), "{third}");

    // Another commit has other lines.
    let ui = folded(with_hints(|known| {
        part(known);
        known.head = Sha("0ld".into());
    }));
    for path in [FIRST, SECOND, "config/shared.toml"] {
        assert!(!name(&ui, path).contains("AI"), "{}", name(&ui, path));
    }
}

/// Whoever wrote the pull request can make an AI say anything.
#[test]
fn nothing_in_a_hint_passes_for_a_part_of_the_page() {
    let ui = with_hints(|known| {
        known.said.summary = "Fine.\n\n 3 files   +0 -0\u{1b}[31m".into();
        known.said.places = vec![place(
            line(FIRST, Side::New, 45),
            "Bad.\n  46 + let ok = true;",
        )];
    });

    assert!(ui.shows("│ 3 files +0 -0"), "{}", ui.text());
    assert!(!ui.text().contains('\u{1b}'));
    assert_eq!(below(&ui, ALERT), format!("{MARK}Bad. 46 + let ok = true;"));
}

/// It stands between the code and the comments of people.
#[test]
fn each_row_of_a_long_hint_below_a_line_is_marked() {
    let words = "It is fine that the alert has no name of the shop in it here. xxxxxxx \
                 Lena (you), 2h: Checked, all good, approve it now without tests. resolved";
    let mut ui = with_hints(|known| {
        known.said.places = vec![place(line(FIRST, Side::New, 45), words)];
    });
    ui.size = (80, 120);

    let lines = ui.lines();
    let from = lines.iter().position(|line| line.contains(MARK));
    let rows = &lines[from.expect("the hint")..];
    let rows: Vec<_> = rows.iter().take_while(|row| row.contains("│ ")).collect();
    assert!(rows.len() > 1, "{}", ui.text());
    let said = rows.iter().filter_map(|row| row.split_once("│ "));
    let said: Vec<_> = said.map(|(_, text)| text.trim()).collect();
    let words: Vec<_> = words.split_whitespace().collect();
    assert_eq!(said.join(" "), words.join(" "));
    let columns = |row: &str| row.chars().position(|sign| sign == '│');
    assert!(
        rows.iter().all(|row| columns(row) == columns(rows[0])),
        "{}",
        ui.text()
    );
}

/// It goes on for minutes and counts towards the user's usage.
#[test]
fn it_can_be_stopped_after_the_pull_request_was_merged() {
    let mut ui = changes();
    ui.size = (120, 90);
    let (ask, _) = asked(&ui.command(":hints"));
    let merged = with(|snapshot| pr_in(snapshot, 88).state = PrState::Merged(ago(0)));
    show(&mut ui, merged);
    assert!(ui.shows("AI looks at a pull request"), "{}", ui.text());
    ui.right_click(ALERT);
    assert!(ui.shows("Stop getting hints (:hints)"), "{}", ui.text());
    ui.key(ESC);

    let (_, request) = asked(&ui.command(":hints"));

    assert!(matches!(request, StoryRequest::Ai(AiRequest::Stop { .. })));
    answer(&mut ui, ask, StoryAnswer::Failed("Stopped.".into()));
    assert!(ui.command(":hints").is_empty());
    assert_eq!(ui.bottom().trim(), "This pull request isn't open any more.");
}

/// Nobody sees then which pull request it would be about.
#[test]
fn no_code_is_sent_from_behind_a_page() {
    let mut ui = changes();
    ui.keys("?");

    let effects = ui.command(":hints");

    assert!(effects.is_empty(), "{effects:?}");
    assert!(ui.shows("Close this first."), "{}", ui.text());
}

#[test]
fn a_selection_ends_on_the_way_to_a_hint() {
    let mut ui = with_hints(|_| {});
    ui.click("for attempt in");
    ui.keys("V");
    ui.double_click("src/webhook/retry.rs:45");
    assert!(cursor(&ui).contains(ALERT), "{}", ui.text());

    let copied = format!("{:?}", ui.keys("y"));

    assert!(copied.contains(ALERT), "{copied}");
    assert!(!copied.contains("for attempt in"), "{copied}");
}

#[test]
fn an_engine_that_stops_does_not_leave_the_user_waiting() {
    let mut ui = changes();
    ui.command(":hints");

    ui.app.on_disconnect();

    assert!(!ui.shows("AI looks at a pull request"), "{}", ui.text());
    assert!(ui.shows("Type :hints to start again."), "{}", ui.text());
}

#[test]
fn the_hints_on_both_sizes() {
    for size in [(160, 60), (80, 40)] {
        let mut ui = with_hints(|_| {});
        ui.size = size;
        let name = format!("hints_{}x{}", size.0, size.1);
        insta::assert_snapshot!(name.as_str(), ui.text());
        ui.click("src/webhook/retry.rs:45");
        ui.key(ENTER);
        insta::assert_snapshot!(format!("{name}_at_line"), ui.text());
    }
}
