//! Opening a file of a pull request in the user's own editor.

use cruisectl::domain::*;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use cruisectl::ui::editor::Edited;

use super::detail_support::*;
use super::support::*;

const OPENING: &str = " Opening src/webhook/retry.rs in your editor.";
const COPY: &str = "This is a read-only copy of commit 4b1d90c, because your folder is elsewhere.";

fn changes() -> Ui {
    let mut ui = tab(snapshot(), story(142), "4");
    ui.size = (100, 90);
    ui
}

fn wish(effects: Vec<Effect>) -> Option<(u64, FileWish)> {
    effects.into_iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::OpenFile { ask, wish }) => Some((ask, *wish)),
        _ => None,
    })
}

/// Clicks on the text and presses the key.
fn wish_at(ui: &mut Ui, text: &str) -> (u64, FileWish) {
    ui.click(text);
    let effects = ui.keys("e");
    wish(effects).unwrap_or_else(|| panic!("no wish\n{}", ui.text()))
}

fn found(copy: Option<&str>) -> FoundFile {
    FoundFile {
        path: "/work/retry.rs".into(),
        line: 39,
        copy: copy.map(Into::into),
    }
}

fn answer(ui: &mut Ui, ask: u64, answer: Result<FoundFile, String>) {
    ui.app.on_message(ToUi::File { ask, answer });
}

/// The files that the editor should open now.
fn viewed(ui: &mut Ui) -> Vec<FoundFile> {
    let effects = ui.app.on_tick(now()).into_iter();
    let viewed = effects.filter_map(|effect| match effect {
        Effect::View(file) => Some(file),
        _ => None,
    });
    viewed.collect()
}

#[test]
fn the_line_under_the_cursor_is_asked_for() {
    let mut ui = changes();
    let (_, wish) = wish_at(&mut ui, "for attempt in");

    assert_eq!(
        (wish.pr.number, wish.path.as_str()),
        (88, "src/webhook/retry.rs")
    );
    assert_eq!(wish.line, 39);
    let text = "        for attempt in 0..self.max_retries {";
    assert_eq!(wish.text.as_deref(), Some(text));
    assert_eq!(wish.head, pr_in(&mut snapshot(), 88).head);
    assert_eq!(ui.bottom(), OPENING);
}

#[test]
fn the_mouse_opens_it_as_well() {
    let mut ui = changes();
    ui.click("for attempt in");
    assert!(hints(&ui).contains("e Open in editor"), "{}", hints(&ui));
    let effects = ui.click("e Open in editor");
    assert_eq!(wish(effects).expect("a wish").1.line, 39);
}

/// It isn't in the file any more.
#[test]
fn a_removed_line_opens_the_next_one_and_a_name_the_first_change() {
    let mut ui = changes();
    let (_, wish) = wish_at(&mut ui, "self.send(&hook).await");
    assert_eq!(wish.line, 39);

    ui.keys("gg");
    let (_, wish) = wish_at(&mut ui, "config/shared.toml");
    assert_eq!((wish.path.as_str(), wish.line), ("config/shared.toml", 4));
}

#[test]
fn a_deleted_file_can_not_be_opened() {
    let mut ui = detail(snapshot(), story(142));
    ui.size = (100, 90);
    ui.keys("4");
    ui.read_changed(|content| {
        if let Content::Changes(changes) = content {
            changes.files[0].kind = ChangeKind::Removed;
        }
    });
    ui.click("for attempt in");
    assert!(!hints(&ui).contains("Open in editor"));
    assert_eq!(wish(ui.keys("e")), None);
    let why = " The pull request deletes this file, so there is nothing to open.";
    assert_eq!(ui.bottom(), why);
}

/// It would be another file with nearly the same name.
#[test]
fn a_file_with_hidden_signs_in_its_name_can_not_be_opened() {
    let mut ui = detail(snapshot(), story(142));
    ui.size = (100, 90);
    ui.keys("4");
    ui.read_changed(|content| {
        if let Content::Changes(changes) = content {
            changes.files[0].has_odd_path = true;
        }
    });
    ui.click("for attempt in");
    assert_eq!(wish(ui.keys("e")), None);
    let why = " This file has signs in its name that can't be shown, so it can't be opened";
    assert!(ui.bottom().starts_with(why), "{}", ui.bottom());
}

#[test]
fn without_a_file_the_key_says_what_to_do() {
    let mut ui = detail(snapshot(), story(142));
    ui.keys("4e");
    let text = " The changes aren't here yet. Try again in a moment.";
    assert_eq!(ui.bottom(), text);

    let mut ui = changes();
    ui.keys("gge");
    assert_eq!(ui.bottom(), " Go to a file or a line first.");
}

#[test]
fn the_editor_opens_once_and_a_copy_is_told_afterwards() {
    let mut ui = changes();
    let (ask, _) = wish_at(&mut ui, "for attempt in");
    assert_eq!(viewed(&mut ui), []);
    let copy = found(Some(COPY));
    answer(&mut ui, ask, Ok(copy.clone()));

    assert_eq!(viewed(&mut ui), std::slice::from_ref(&copy));
    assert_eq!(viewed(&mut ui), []);
    ui.app.on_viewed(&copy, &Edited::default());
    assert!(ui.shows(COPY), "{}", ui.text());
}

#[test]
fn a_file_that_could_not_be_read_says_why() {
    let mut ui = changes();
    let (ask, _) = wish_at(&mut ui, "for attempt in");
    answer(&mut ui, ask, Err("You're offline.".into()));
    assert_eq!(viewed(&mut ui), []);
    assert!(ui.bottom().contains("You're offline."), "{}", ui.bottom());
}

/// An editor would take the keys that are meant for something else.
#[test]
fn a_late_file_does_not_interrupt_the_user() {
    for keys in ["5", "/", "?", "<Esc>"] {
        let mut ui = changes();
        let (ask, _) = wish_at(&mut ui, "for attempt in");
        ui.keys(keys);
        answer(&mut ui, ask, Ok(found(None)));
        assert_eq!(viewed(&mut ui), [], "{keys}");
        assert_eq!(viewed(&mut ui), [], "{keys}");
    }
    let mut ui = changes();
    let (first, _) = wish_at(&mut ui, "for attempt in");
    assert_eq!(wish(ui.keys("e")), None, "the same one is on its way");
    let (second, _) = wish_at(&mut ui, "sleep(self.backoff(attempt))");
    answer(&mut ui, first, Ok(found(None)));
    assert_eq!(viewed(&mut ui), [], "only the last wish counts");
    answer(&mut ui, second, Ok(found(None)));
    assert_eq!(viewed(&mut ui).len(), 1);
}

#[test]
fn without_an_engine_nothing_is_awaited() {
    let mut ui = changes();
    let (ask, _) = wish_at(&mut ui, "for attempt in");
    ui.app.on_disconnect();
    answer(&mut ui, ask, Ok(found(None)));
    assert_eq!(viewed(&mut ui), []);
    ui.click("for attempt in");
    assert_eq!(wish(ui.keys("e")), None);
}
