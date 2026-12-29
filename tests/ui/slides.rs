//! The slides for the demo of a sprint.

use std::path::PathBuf;

use crossterm::event::KeyCode;
use cruisectl::domain::report::{Missing, Period, ReportOf, StoryLine, Unread, Zone};
use cruisectl::domain::slides::{AgentsOnSlides, DemoMaterial, DemoStory, PrLine, StoryState};
use cruisectl::domain::{Content, PostAnswer, PostKind, PrId, Snapshot, StatusId, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::{
    App, Effect, FileAbout, NewFile, SavedFile, SavedGaps, SlidesFormat, SlidesInFile,
};
use cruisectl::ui::editor::Edited;
use cruisectl::ui::keymap::KeyMap;
use jiff::SignedDuration;
use jiff::tz::TimeZone;

use super::lists::{assert_order, cursor_row, go_to, open, receive, story_key};
use super::support::*;

mod by_ai;
mod edges;
mod endings;

fn sprint(id: u64) -> ReportOf {
    ReportOf::Sprint(id, Zone::of(&TimeZone::UTC))
}

const JIRA: &str = "https://shop.atlassian.net/browse";

fn done(name: &str, title: &str) -> DemoStory {
    DemoStory {
        story: StoryLine {
            key: story_key(name),
            title: Some(title.into()),
            link: Some(format!("{JIRA}/{name}")),
        },
        kind: "Task".into(),
        points: None,
        criteria: Vec::new(),
        epic: None,
        prs: Vec::new(),
        by_agent: false,
        state: StoryState::Done,
    }
}

/// Only PAY-130 and PAY-142 are on the board.
pub fn material() -> DemoMaterial {
    let refund = DemoStory {
        kind: "Story".into(),
        criteria: vec!["A mail says that the money is back".into()],
        ..done("OLD-1", "Refund by mail")
    };
    let pr = PrId {
        repo: "shop/billing-api".into(),
        number: 88,
    };
    let audit = DemoStory {
        by_agent: true,
        prs: vec![PrLine { pr, link: None }],
        ..done("PAY-130", "Audit log endpoint")
    };
    DemoMaterial {
        title: "Sprint 42".into(),
        goal: Some("Exports customers can rely on".into()),
        stories: vec![
            audit,
            refund,
            done("OLD-2", "Tidy the logs"),
            done("OLD-3", "Faster start"),
            DemoStory {
                state: StoryState::Open,
                ..done("PAY-142", "Retry failed webhooks")
            },
        ],
        unread: Vec::new(),
    }
}

/// However far apart the columns stand, and wherever a message goes on in the next line.
#[track_caller]
fn assert_shows(ui: &Ui, texts: &[&str]) {
    let shown = ui.text();
    let shown: Vec<&str> = shown.split_whitespace().collect();
    let shown = shown.join(" ");
    for text in texts {
        let words: Vec<&str> = text.split_whitespace().collect();
        assert!(
            shown.contains(&words.join(" ")),
            "no {text:?} in\n{}",
            ui.text()
        );
    }
}

/// Lets the engine answer the question that is due.
#[track_caller]
fn answer(ui: &mut Ui, answer: Result<DemoMaterial, &str>) -> ReportOf {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let Subject::Slides(of) = at.clone() else {
        panic!("{at:?}")
    };
    let answer = answer.map(|material| Box::new(Content::Slides(Box::new(material))));
    let answer = answer.map_err(Into::into);
    ui.app.on_message(ToUi::Look { ask, at, answer });
    of
}

pub fn showing(material: DemoMaterial) -> Ui {
    let ui = open(":demo", real_snapshot());
    let mut ui = in_folder(ui);
    answer(&mut ui, Ok(material));
    ui
}

fn in_folder(mut ui: Ui) -> Ui {
    let app = std::mem::replace(&mut ui.app, App::new(KeyMap::default()));
    let folders = app.with_folders(Vec::new(), PathBuf::from("/home/alex"));
    ui.app = folders.with_folder(PathBuf::from("/home/alex/work"));
    ui
}

#[track_caller]
fn written(effects: &[Effect]) -> NewFile {
    match effects {
        [Effect::Save(file)] => (**file).clone(),
        other => panic!("{other:?}"),
    }
}

/// Without a word about agents.
#[track_caller]
fn saved(ui: &mut Ui) -> NewFile {
    assert_eq!(ui.command(":demo save demo.md"), []);
    written(&ui.click("Without agents"))
}

/// The titles of the slides, in their order.
fn titles(markdown: &str) -> Vec<&str> {
    let titles = markdown.lines().filter_map(|line| line.strip_prefix("# "));
    titles.collect()
}

/// Lets the user write this into the slide under the cursor.
#[track_caller]
fn write(ui: &mut Ui, was: &str, now: &str) {
    let effects = ui.keys("e");
    let [Effect::EditText(text)] = &effects[..] else {
        panic!("{effects:?}\n{}", ui.text())
    };
    assert!(text.contains(was), "{text}");
    ui.app.on_edited_text(Edited {
        text: Some(text.replace(was, now)),
        ..Edited::default()
    });
}

/// The story is no longer in the last column.
fn opened_again(name: &str) -> Snapshot {
    let mut data = real_snapshot();
    let status = data.stories.iter().find(|x| x.key.0 == "PAY-142");
    let status = status.expect("an open story").status.clone();
    let mut stories = data.stories.iter_mut();
    let story = stories.find(|x| x.key.0 == name).expect("the story");
    story.status = status;
    synced_later(data)
}

/// Somebody else is logged in to Jira.
fn other_login() -> Snapshot {
    let mut other = real_snapshot();
    other.me.id = "somebody".into();
    other
}

/// Newer than what was read.
fn synced_later(data: Snapshot) -> Snapshot {
    Snapshot {
        synced_at: Some(now() + SignedDuration::from_secs(40)),
        ..data
    }
}

#[test]
fn it_suggests_slides_and_says_why() {
    let ui = showing(material());

    assert_shows(
        &ui,
        &[
            "Sprint 42",
            "Exports customers can rely on",
            "1  OLD-1  Refund by mail",
            "A story that users may notice",
            "2  PAY-130  Audit log endpoint",
            "agent",
            "3  OLD-2  Tidy the logs",
            "OLD-3  Faster start",
            "PAY-142  Retry failed webhooks",
        ],
    );
    assert_order(
        &ui,
        &["Slides", "OLD-2", "Finished, without a slide", "OLD-3"],
    );
    assert_order(&ui, &["OLD-3", "Comes next", "PAY-142"]);
    insta::assert_snapshot!("slides_80x24", ui.text());
}

#[test]
fn the_question_is_about_the_active_sprint_or_the_days() {
    let mut ui = open(":demo", real_snapshot());
    assert_shows(&ui, &["The slides aren't here yet."]);
    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_shows(&ui, &["Reading the stories. This can take half a minute."]);
    assert_eq!(at, Subject::Slides(sprint(42)));
    let answer_of = |material| Content::Slides(Box::new(material));
    let answer_now = Ok(Box::new(answer_of(material())));
    ui.app.on_message(ToUi::Look {
        ask,
        at,
        answer: answer_now,
    });
    assert_shows(&ui, &["Sprint 42", "read just now"]);

    let without = Snapshot {
        sprints: Vec::new(),
        ..real_snapshot()
    };
    let mut ui = open(":demo", without);
    let material = DemoMaterial {
        title: String::new(),
        goal: None,
        ..material()
    };
    let of = answer(&mut ui, Ok(material));
    let days = |first: &str, last: &str| {
        let day = |text: &str| text.parse().expect("a day");
        let period = Period::of_days(day(first), day(last), &TimeZone::UTC);
        ReportOf::Days(period.expect("a period"))
    };
    assert_eq!(of, days("2026-02-25", "2026-03-10"));
    // The engine doesn't know the zone of the window.
    assert_shows(&ui, &["25 February to 10 March 2026"]);

    ui.command(":demo 2026-01-05 2026-01-09");
    let of = answer(&mut ui, Err("Jira is down."));
    assert_eq!(of, days("2026-01-05", "2026-01-09"));
    assert_shows(&ui, &["! Jira is down."]);
    ui.command(":demo tomorrow");
    assert_shows(&ui, &["Write a day like 2026-12-01"]);
}

#[test]
fn a_story_is_picked_and_dropped() {
    let mut ui = showing(material());
    go_to(&mut ui, "PAY-130");
    ui.keys("v");
    assert_shows(
        &ui,
        &["PAY-130 has no slide now.", "2  OLD-2  Tidy the logs"],
    );
    // The next one is there for the same key.
    assert!(cursor_row(&ui).contains("OLD-2"), "{}", ui.text());

    go_to(&mut ui, "OLD-3");
    ui.keys("v");
    assert_shows(
        &ui,
        &["OLD-3 is the last slide now.", "3  OLD-3  Faster start"],
    );

    let file = written(&ui.command(":demo save demo.md"));
    let all = titles(&file.text);
    assert_eq!(
        all[..4],
        [
            "Sprint 42",
            "Refund by mail",
            "Tidy the logs",
            "Faster start"
        ]
    );
}

#[test]
fn the_order_of_the_user_stays() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    ui.keys("J");
    assert_shows(&ui, &["1  PAY-130", "2  OLD-1"]);
    assert!(cursor_row(&ui).contains("OLD-1"), "{}", ui.text());
    ui.keys("JJ");
    assert_shows(&ui, &["3  OLD-1", "This is the last slide."]);
    ui.keys("K");

    // Read again, with another order in Jira.
    ui.keys("R");
    let mut newer = material();
    newer.stories.reverse();
    answer(&mut ui, Ok(newer));

    assert_shows(&ui, &["1  PAY-130", "2  OLD-1", "3  OLD-2"]);
    go_to(&mut ui, "PAY-130");
    ui.keys("K");
    assert_shows(&ui, &["This is the first slide."]);
}

#[test]
fn only_a_slide_can_be_moved_or_edited() {
    let mut ui = showing(material());
    for (row, keys) in [("OLD-3", "J"), ("OLD-3", "K"), ("OLD-3", "e")] {
        go_to(&mut ui, row);
        assert_eq!(ui.keys(keys), [], "{keys}");
        assert_shows(&ui, &["OLD-3 has no slide. Press v to give it one."]);
    }
    for keys in ["v", "J", "e"] {
        go_to(&mut ui, "PAY-142");
        assert_eq!(ui.keys(keys), [], "{keys}");
        assert_shows(&ui, &["PAY-142 isn't finished, so it gets no slide."]);
    }
}

#[test]
fn the_user_writes_a_slide_in_the_editor() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(
        &mut ui,
        "Refund by mail",
        "Money comes back\nwithout a form",
    );

    assert_shows(&ui, &["OLD-1  Money comes back", "your text"]);
    let text = saved(&mut ui).text;
    assert!(text.contains("# Money comes back"), "{text}");
    assert!(text.contains("without a form"), "{text}");

    // The title of Jira is still what the others have.
    ui.keys("R");
    let mut newer = material();
    newer.stories[1].story.title = Some("Refunds".into());
    newer.stories[2].story.title = Some("Tidy logs".into());
    answer(&mut ui, Ok(newer));
    assert_shows(&ui, &["OLD-1  Money comes back", "OLD-2  Tidy logs"]);
}

#[test]
fn an_editor_that_failed_changes_nothing() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    ui.keys("e");
    ui.app
        .on_edited_text(Edited::failed("No editor was found.".into()));

    assert_shows(&ui, &["No editor was found.", "OLD-1  Refund by mail"]);
    assert!(!ui.shows("your text"), "{}", ui.text());
    // A later text is for something else.
    ui.app.on_edited_text(Edited {
        text: Some("Other words".into()),
        ..Edited::default()
    });
    assert!(!ui.shows("Other words"), "{}", ui.text());
}

#[test]
fn a_story_that_was_dropped_keeps_its_text() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    go_to(&mut ui, "OLD-1");
    ui.keys("v");
    assert_shows(&ui, &["OLD-1 has no slide now. Your text stays."]);
    go_to(&mut ui, "OLD-1");
    ui.keys("v");

    assert_shows(&ui, &["3  OLD-1  Money comes back"]);
}

/// The board knows it before anybody reads the sprint again.
#[test]
fn a_story_that_was_opened_again_meanwhile_is_dropped_and_named() {
    let mut ui = showing(material());
    go_to(&mut ui, "PAY-130");
    write(&mut ui, "Audit log endpoint", "Who did what");
    receive(&mut ui, opened_again("PAY-130"));

    assert_shows(&ui, &["Chosen, but not counted as finished now", "PAY-130"]);
    assert_shows(&ui, &["1  OLD-1", "2  OLD-2"]);
    // Nothing here names an agent now, so nobody asks.
    let file = written(&ui.command(":demo save demo.md"));
    assert!(
        !titles(&file.text).contains(&"Who did what"),
        "{}",
        file.text
    );
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert_shows(
        &ui,
        &[
            "Saved /home/alex/work/demo.md",
            "Without a slide, because it doesn't count as finished now: PAY-130.",
        ],
    );

    // It can be finished again until the demo.
    receive(&mut ui, synced_later(real_snapshot()));
    assert_shows(&ui, &["2  PAY-130  Who did what"]);
}

/// Reading it again would say the same once more.
#[test]
fn nobody_is_told_to_read_again_for_nothing() {
    let mut unsure = material();
    let mut stories = unsure.stories.iter_mut();
    let audit = stories.find(|x| x.story.key.0 == "PAY-130");
    audit.expect("the story").state = StoryState::Unknown;

    // It was finished after the end of the sprint.
    let mut ui = showing(unsure.clone());
    let mut closed = synced_later(real_snapshot());
    closed.sprints.retain(|sprint| sprint.id != 42);
    receive(&mut ui, closed);
    assert!(!ui.shows("finished since"), "{}", ui.text());

    // Jira still has to take the change.
    let mut ui = showing(unsure);
    let mut pending = synced_later(real_snapshot());
    pending.pending.push(story_key("PAY-130"));
    receive(&mut ui, pending);
    assert!(!ui.shows("finished since"), "{}", ui.text());

    receive(&mut ui, synced_later(real_snapshot()));
    assert!(ui.shows("finished since"), "{}", ui.text());
}

#[test]
fn a_story_that_was_finished_since_is_no_surprise() {
    let mut newer = material();
    newer.stories[0].state = StoryState::Open;
    let mut ui = showing(newer);
    // This board is older than what was read.
    assert!(!ui.shows("finished since"), "{}", ui.text());
    receive(&mut ui, synced_later(real_snapshot()));
    assert_shows(&ui, &["Some stories were finished since this was read."]);

    ui.keys("R");
    answer(&mut ui, Ok(material()));
    assert!(!ui.shows("finished since"), "{}", ui.text());
}

#[test]
fn nothing_picked_can_not_be_saved() {
    let mut ui = showing(material());
    for _ in 0..3 {
        go_to(&mut ui, "1  ");
        ui.keys("v");
    }
    assert_shows(&ui, &["No story has a slide yet. Pick one below."]);
    for typed in [":demo save", ":demo save demo.md"] {
        assert_eq!(ui.command(typed), [], "{typed}");
        assert_shows(&ui, &["Pick a story first, with v."]);
    }
    assert_eq!(ui.keys("y"), []);
    assert_shows(&ui, &["Pick a story first, with v."]);
}

#[test]
fn a_sprint_without_a_finished_story_says_so() {
    let mut ui = showing(DemoMaterial {
        stories: vec![DemoStory {
            state: StoryState::Open,
            ..done("PAY-142", "Retry failed webhooks")
        }],
        ..material()
    });
    assert_shows(&ui, &["No story is finished yet."]);
    assert_eq!(ui.command(":demo save demo.md"), []);
    assert_shows(
        &ui,
        &["No story is finished yet, so there is nothing to save."],
    );
}

#[test]
fn the_user_decides_whether_agents_are_named() {
    let mut ui = showing(material());
    assert_eq!(ui.command(":demo save"), []);
    assert_shows(
        &ui,
        &[
            "Save in /home/alex/work",
            "1  demo-sprint-42.md (text)",
            "2  demo-sprint-42.pptx (PowerPoint)",
        ],
    );
    assert_eq!(ui.keys("1"), []);
    assert_shows(
        &ui,
        &[
            "Save as /home/alex/work/demo-sprint-42.md",
            "1  Say where agents worked",
            "2  Without agents",
        ],
    );
    let named = written(&ui.keys("1"));
    assert_eq!(
        named.path,
        PathBuf::from("/home/alex/work/demo-sprint-42.md")
    );
    assert!(named.text.contains("Built with a coding agent"));

    ui.command(":demo save");
    ui.click("demo-sprint-42.md");
    let without = written(&ui.click("Without agents"));
    assert_eq!(without.path, named.path);
    assert!(!without.text.contains("agent"), "{}", without.text);

    assert_eq!(ui.keys("y"), []);
    assert_shows(&ui, &["Copy the slides", "2  Without agents"]);
    let copied = ui.click("Without agents");
    assert_eq!(copied, [Effect::Copy(without.text)]);
    assert_shows(&ui, &["Copied 3 slides as Markdown."]);
}

/// Whoever knows of no agent needn't decide anything.
#[test]
fn without_agents_nobody_asks_about_them() {
    let mut without = material();
    without.stories[0].by_agent = false;
    let mut ui = showing(without);

    let file = written(&ui.command(":demo save ~/demo.md"));
    assert_eq!(file.path, PathBuf::from("/home/alex/demo.md"));
    assert!(matches!(&ui.keys("y")[..], [Effect::Copy(_)]));
    // Only the name is still to be seen.
    assert_eq!(ui.command(":demo save"), []);
    written(&ui.click("demo-sprint-42.md"));
}

#[test]
fn the_name_says_what_the_slides_are_written_as() {
    let mut ui = showing(material());
    for name in [
        "demo",
        "demo.csv",
        "demo.ppt",
        ".md",
        "demo.md/",
        "demo.pptx/",
    ] {
        assert_eq!(ui.command(&format!(":demo save {name}")), [], "{name}");
        assert_shows(&ui, &["The name has to end with .md or .pptx"]);
    }
}

/// What the slides in a file are made of.
#[track_caller]
fn slides_in(file: &NewFile) -> &SlidesInFile {
    match &file.about {
        FileAbout::Slides(slides) => slides,
        FileAbout::Report { .. } | FileAbout::ReportText { .. } => panic!("a report"),
    }
}

fn with_template(mut ui: Ui) -> Ui {
    let app = std::mem::replace(&mut ui.app, App::new(KeyMap::default()));
    ui.app = app.with_demo_template(Some("/srv/look.potx".into()));
    ui
}

#[test]
fn slides_are_saved_as_powerpoint_in_the_look_of_the_template() {
    let mut ui = with_template(showing(material()));
    assert_eq!(ui.command(":demo save ~/Demo.PPTX"), []);
    assert_shows(&ui, &["Save as /home/alex/Demo.PPTX"]);
    let typed = written(&ui.click("Without agents"));
    assert_eq!(typed.path, PathBuf::from("/home/alex/Demo.PPTX"));
    let slides = slides_in(&typed);
    assert_eq!(slides.format, SlidesFormat::PowerPoint);
    assert_eq!(slides.agents, AgentsOnSlides::LeftOut);
    assert_eq!(slides.template, Some("/srv/look.potx".into()));
    assert_eq!(slides.deck.slides.len(), 3);
    // It can take a moment.
    assert_shows(&ui, &["Making the presentation..."]);

    ui.command(":demo save");
    ui.keys("2");
    let picked = written(&ui.click("Say where agents worked"));
    let expected = PathBuf::from("/home/alex/work/demo-sprint-42.pptx");
    assert_eq!(picked.path, expected);
    assert_eq!(slides_in(&picked).agents, AgentsOnSlides::Named);
    assert_eq!(slides_in(&picked).format, SlidesFormat::PowerPoint);

    ui.app.on_saved(picked, Ok(SavedFile::Done));
    assert_shows(&ui, &["Saved /home/alex/work/demo-sprint-42.pptx"]);
}

#[test]
fn what_a_presentation_lacks_is_said() {
    let mut ui = showing(material());
    ui.size = (160, 40);
    ui.command(":demo save demo.pptx");
    let file = written(&ui.click("Without agents"));
    let gaps = |layouts: &[&'static str]| SavedGaps {
        missing: Vec::new(),
        unfit: vec!["/home/alex/a.svg".into(), "/home/alex/b.webp".into()],
        layouts: layouts.to_vec(),
    };
    let one = gaps(&["Two Content"]);
    ui.app.on_saved(file.clone(), Ok(SavedFile::WithGaps(one)));
    assert_shows(
        &ui,
        &[
            "Saved /home/alex/work/demo.pptx.",
            "These pictures are left out, since they aren't PNG, JPEG or GIF files",
            "/home/alex/a.svg and /home/alex/b.webp",
            "Your template has no layout \"Two Content\"",
        ],
    );
    let both = gaps(&["Title and Content", "Two Content"]);
    ui.app.on_saved(file, Ok(SavedFile::WithGaps(both)));
    assert_shows(
        &ui,
        &["Your template has no layouts \"Title and Content\" and \"Two Content\""],
    );
}

/// The line of the message goes to the terminal as it is.
#[test]
fn names_of_files_are_made_safe() {
    let mut ui = showing(material());
    ui.size = (160, 40);
    ui.command(":demo save demo.pptx");
    let mut file = written(&ui.click("Without agents"));
    let gaps = SavedGaps {
        unfit: vec!["/home/alex/a\u{202e}b.svg".into()],
        ..SavedGaps::default()
    };
    ui.app.on_saved(file.clone(), Ok(SavedFile::WithGaps(gaps)));
    assert_shows(&ui, &["can be read: /home/alex/ab.svg"]);

    file.path = "/home/alex/x\ny.pptx".into();
    ui.app.on_saved(file, Ok(needs_pandoc()));
    assert_shows(&ui, &["1  Save x y.md instead (text)"]);
}

fn needs_pandoc() -> SavedFile {
    SavedFile::NeedsPandoc("PowerPoint needs Pandoc, and it isn't installed".into())
}

const MAKING: &str = "Making the presentation...";

fn making() -> (Ui, NewFile) {
    let mut ui = showing(material());
    ui.command(":demo save demo.pptx");
    let file = written(&ui.click("Without agents"));
    assert_shows(&ui, &[MAKING]);
    (ui, file)
}

#[test]
fn nothing_is_made_while_a_question_is_open() {
    let (mut ui, file) = making();
    ui.app.on_saved(file, Ok(SavedFile::IsThere(None)));
    assert_shows(&ui, &["Replace it?"]);
    assert!(!ui.shows(MAKING), "{}", ui.text());
    // Only now does Pandoc run.
    let wanted = written(&ui.keys("y"));
    assert!(wanted.replaces);
    assert_shows(&ui, &[MAKING]);
    ui.app.on_saved(wanted, Ok(SavedFile::Done));
    assert_shows(&ui, &["Saved /home/alex/work/demo.pptx"]);

    let (mut ui, file) = making();
    ui.app.on_saved(file, Ok(needs_pandoc()));
    assert_shows(&ui, &["PowerPoint needs Pandoc"]);
    assert!(!ui.shows(MAKING), "{}", ui.text());
}

#[test]
fn nothing_is_made_after_a_failure() {
    let mut ui = showing(material());
    ui.command(":demo save demo.pptx");
    let file = written(&ui.click("Without agents"));
    // Before the next frame, so nobody has seen that it was being made.
    ui.app.on_saved(file, Err("Pandoc took too long.".into()));
    assert_shows(&ui, &["Pandoc took too long."]);
    ui.key(KeyCode::Down);
    assert!(!ui.shows("Pandoc took too long."), "{}", ui.text());
    assert!(!ui.shows(MAKING), "{}", ui.text());
}

/// Half of a version would be another one.
#[test]
fn why_pandoc_does_not_fit_has_room() {
    for why in [
        "PowerPoint needs Pandoc 2.17 or newer, not 2.16.99.99",
        "PowerPoint needs Pandoc 2.17, and yours may be older",
    ] {
        let (mut ui, file) = making();
        ui.size = (80, 24);
        ui.app
            .on_saved(file, Ok(SavedFile::NeedsPandoc(why.into())));
        assert_shows(&ui, &[why, "1  Save demo.md instead (text)"]);
    }
}

/// A text is there at once.
#[test]
fn only_a_presentation_is_made() {
    let mut ui = showing(material());
    ui.command(":demo save demo.md");
    written(&ui.click("Without agents"));
    assert!(!ui.shows(MAKING), "{}", ui.text());
}

/// Whoever has chosen about agents isn't asked again.
#[test]
fn without_pandoc_markdown_is_offered() {
    let mut ui = showing(material());
    ui.command(":demo save ~/demo.v2.pptx");
    let file = written(&ui.click("Without agents"));
    ui.app.on_saved(file.clone(), Ok(needs_pandoc()));
    assert_shows(
        &ui,
        &[
            "PowerPoint needs Pandoc, and it isn't installed",
            "1  Save demo.v2.md instead (text)",
        ],
    );
    let text = written(&ui.keys("1"));
    assert_eq!(text.path, PathBuf::from("/home/alex/demo.v2.md"));
    assert!(text.text.starts_with("# "), "{}", text.text);
    assert!(!text.text.contains("agent"), "{}", text.text);

    // Nothing was written, so the text is still at risk.
    ui.command(":demo save demo.pptx");
    let file = written(&ui.click("Without agents"));
    ui.app.on_saved(file, Ok(needs_pandoc()));
    assert_eq!(ui.key(KeyCode::Esc), []);
    assert!(!ui.shows("Pandoc"), "{}", ui.text());
}

#[test]
fn an_existing_file_is_asked_about() {
    let mut ui = showing(material());
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::IsThere(None)));
    assert_shows(&ui, &["demo.md is there already.", "Replace it?"]);
    assert!(written(&ui.keys("y")).replaces);
}

/// What a file has is safe, and nothing else.
#[test]
fn leaving_with_changed_text_asks() {
    let mut ui = showing(material());
    assert!(ui.command(":q").contains(&Effect::Quit));

    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    assert_eq!(ui.command(":q"), []);
    assert_shows(
        &ui,
        &["Your text for OLD-1 is in no file yet.", "Quit anyway?"],
    );
    ui.keys("n");

    let file = saved(&mut ui);
    assert_eq!(ui.command(":q"), []);
    assert_shows(
        &ui,
        &["A file is still being saved. Your text for OLD-1 is in"],
    );
    ui.keys("n");
    ui.app
        .on_saved(file.clone(), Err("The disk is full.".into()));
    assert_eq!(ui.command(":q"), []);
    ui.keys("n");
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert!(ui.command(":q").contains(&Effect::Quit));

    write(&mut ui, "Money comes back", "Money is back");
    assert_eq!(ui.command(":q"), []);
    assert!(ui.keys("y").contains(&Effect::Quit));
}

#[test]
fn other_days_and_other_screens_keep_the_text() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    ui.command(":board");
    ui.command(":demo 2026-01-05 2026-01-09");
    answer(
        &mut ui,
        Ok(DemoMaterial {
            stories: Vec::new(),
            ..material()
        }),
    );
    assert_eq!(ui.command(":q"), []);
    ui.keys("n");

    ui.command(":demo");
    // It was read before, and still it can be old.
    answer(&mut ui, Ok(material()));
    assert_shows(&ui, &["OLD-1  Money comes back"]);
}

/// Pandoc looks for it from wherever it is started.
#[test]
fn a_picture_needs_its_whole_path_and_has_to_be_there() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    let name = "# Picture: the whole path of its file\n";
    write(&mut ui, name, &format!("{name}refund.png\n"));
    assert_shows(&ui, &["its picture needs the whole path"]);
    write(&mut ui, "refund.png", "/home/alex/refund.png");
    assert!(!ui.shows("whole path"), "{}", ui.text());

    let file = saved(&mut ui);
    let gaps = SavedGaps {
        missing: vec!["/home/alex/refund.png".into()],
        ..SavedGaps::default()
    };
    ui.app.on_saved(file, Ok(SavedFile::WithGaps(gaps)));
    assert_shows(
        &ui,
        &[
            "Saved /home/alex/work/demo.md",
            "This picture isn't there: /home/alex/refund.png",
        ],
    );
    // The words are in the file all the same.
    assert!(ui.command(":q").contains(&Effect::Quit));
}

fn with_gaps() -> DemoMaterial {
    let unread = |what, place: Option<&str>, why: &str| Unread {
        what,
        place: place.map(Into::into),
        why: why.into(),
    };
    let mut material = material();
    material.stories.push(DemoStory {
        state: StoryState::Unknown,
        ..done("OLD-9", "Card logos")
    });
    material.unread = vec![
        unread(Missing::Criteria, Some("OLD-1"), "Jira took too long."),
        unread(Missing::WhoDidIt, None, "The log is damaged."),
        unread(
            Missing::Finished,
            None,
            "The board has no column for the status of OLD-9.",
        ),
    ];
    material
}

#[test]
fn what_could_not_be_read_is_there_before_anything_is_saved() {
    let mut ui = showing(with_gaps());
    ui.size = (120, 40);
    assert_shows(
        &ui,
        &[
            "! Not everything could be read.",
            "! Acceptance criteria in OLD-1 Jira took too long.",
            "! What was done by agents and what by you The log is damaged.",
            "! Whether stories are finished The board has no column for the status of OLD-9.",
            "Not counted as finished",
            "OLD-9  Card logos",
        ],
    );
    go_to(&mut ui, "Card logos");
    ui.keys("v");
    assert_shows(
        &ui,
        &["OLD-9 doesn't count as finished. The top of the list says why."],
    );
}

#[test]
fn every_key_has_its_click() {
    let mut ui = showing(material());
    ui.size = (170, 40);
    go_to(&mut ui, "OLD-1");
    ui.click("Move down");
    assert_shows(&ui, &["2  OLD-1"]);
    ui.click("Move up");
    assert_shows(&ui, &["1  OLD-1"]);
    assert!(matches!(&ui.click("Edit slide")[..], [Effect::EditText(_)]));
    ui.app.on_edited_text(Edited::default());
    ui.click("No slide");
    assert_shows(&ui, &["OLD-1 has no slide now."]);
    go_to(&mut ui, "OLD-1");
    ui.click("Give it a slide");
    assert_shows(&ui, &["3  OLD-1"]);
    ui.click("Copy slides");
    assert_shows(&ui, &["Without agents"]);
    ui.key(ESC);
    ui.click("Read it again");
    answer(&mut ui, Ok(material()));
    ui.click("OLD-3");
    assert!(cursor_row(&ui).contains("OLD-3"), "{}", ui.text());
    ui.double_click("PAY-142");
    assert_shows(&ui, &["Overview"]);
}

#[test]
fn its_keys_work_without_the_engine() {
    let mut ui = showing(material());
    ui.app.on_disconnect();
    go_to(&mut ui, "OLD-1");
    ui.keys("J");
    assert_shows(&ui, &["2  OLD-1"]);
    write(&mut ui, "Refund by mail", "Money comes back");
    saved(&mut ui);
}

#[test]
fn nothing_is_saved_before_the_stories_are_there() {
    let mut ui = in_folder(open(":demo", real_snapshot()));
    assert_eq!(ui.keys("y"), []);
    assert_shows(&ui, &["The slides aren't here yet."]);
    for typed in [":demo save", ":demo save demo.md"] {
        assert_eq!(ui.command(typed), [], "{typed}");
        assert_shows(&ui, &["The slides aren't here yet."]);
    }
    let mut ui = in_folder(Ui::real());
    for typed in [":demo save", ":demo save demo.md"] {
        assert_eq!(ui.command(typed), [], "{typed}");
        assert_shows(&ui, &["Open the slides first, with :demo."]);
    }
    ui.click(":demo");
    answer(&mut ui, Ok(material()));
}

/// Its stories can have the same keys, so the texts would be about something else.
#[test]
fn another_login_starts_anew_and_says_so() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    let file = saved(&mut ui);
    ui.app.on_saved(file, Ok(SavedFile::IsThere(None)));
    ui.keys("n");
    ui.command(":demo save");

    receive(&mut ui, other_login());

    for gone in ["OLD-1", "Faster start", "Without agents"] {
        assert!(!ui.shows(gone), "{gone}\n{}", ui.text());
    }
    assert_shows(
        &ui,
        &["The login changed, so your texts for the slides are gone."],
    );
    answer(&mut ui, Ok(material()));
    assert_shows(&ui, &["OLD-1  Refund by mail"]);
    assert!(ui.command(":q").contains(&Effect::Quit));
}

/// Reading it asks Jira for every finished story.
#[test]
fn it_isnt_read_again_by_itself() {
    let mut ui = showing(material());
    for minutes in [1, 60, 24 * 60] {
        let later = now() + SignedDuration::from_mins(minutes);
        assert_eq!(ui.looks_for(later), None, "after {minutes} minutes");
    }
    let sent = ui.app.on_tick(now());
    let is_look = |x: &Effect| matches!(x, Effect::Send(ToEngine::Look { .. }));
    assert!(!sent.iter().any(is_look), "{sent:?}");
}

#[test]
fn what_others_wrote_is_only_text() {
    let evil = "\u{1b}[31mred\u{202e}\nnext";
    let mut material = with_gaps();
    material.title = evil.into();
    material.goal = Some(evil.into());
    material.unread[0].why = evil.into();
    for candidate in &mut material.stories {
        candidate.story.title = Some(evil.into());
        candidate.kind = evil.into();
    }
    material.stories[2].story.key = story_key(evil);
    let mut ui = showing(material);
    ui.size = (120, 45);
    assert_shows(&ui, &["[31mred"]);
    let is_clean = |text: &str| !text.contains('\u{1b}') && !text.contains('\u{202e}');
    assert!(is_clean(&ui.text()), "{}", ui.text());
    // Nor does it get into the name of a file.
    ui.command(":demo save");
    assert_shows(&ui, &["demo-31mred-next.md"]);
}

#[test]
fn every_size_draws() {
    let mut material = with_gaps();
    for candidate in &mut material.stories {
        candidate.story.title = Some("日本語 👨‍👩‍👧‍👦 e\u{301}".repeat(9));
    }
    let mut ui = showing(material);
    for keys in ["", "j", "G"] {
        ui.keys(keys);
        for width in (80..=170).step_by(7) {
            for height in [24, 25, 30, 45] {
                ui.size = (width, height);
                ui.buffer();
            }
        }
    }
}

/// The list can be open when its story leaves the board.
#[test]
fn a_choice_still_counts_after_the_board_has_changed() {
    let mut ui = showing(material());
    go_to(&mut ui, "PAY-130");
    ui.command(":demo save");
    let mut data = real_snapshot();
    data.stories.retain(|story| story.key.0 != "PAY-130");
    receive(&mut ui, data);

    ui.click("demo-sprint-42.md");
    written(&ui.click("Without agents"));
}

#[test]
fn unknown_status_of_the_board_changes_nothing() {
    let mut data = real_snapshot();
    let mut stories = data.stories.iter_mut();
    let story = stories.find(|x| x.key.0 == "PAY-130").expect("the story");
    story.status.id = StatusId("somewhere".into());
    let mut ui = showing(material());
    receive(&mut ui, synced_later(data));

    assert_shows(&ui, &["2  PAY-130"]);
}

/// Whoever says yes would lose the hours without knowing it.
#[test]
fn leaving_names_the_slides_and_the_hours() {
    use super::posts_support::{answer as answer_post, asked, page};
    let mut ui = super::report::showing(super::report::facts());
    go_to(&mut ui, "Merged");
    let (ask, _) = asked(&ui.keys("T"));
    let mut form = page(PostKind::Time);
    form.input.started = "2026-03-10 13:00".into();
    answer_post(&mut ui, ask, PostAnswer::Page(Box::new(form)));
    ui.keys("2h");
    ui.ctrl('o');
    ui.command(":demo");
    answer(&mut ui, Ok(material()));
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    assert_eq!(ui.command(":q"), []);
    assert_shows(
        &ui,
        &[
            "Your text for OLD-1 is in no file yet. Your hours for",
            "PAY-142 are in no file yet.",
        ],
    );
}
