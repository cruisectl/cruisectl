//! Files that show only their names at first.

use cruisectl::domain::*;

use super::detail_support::*;
use super::support::*;

const FIRST: &str = "src/webhook/retry.rs";
const INSIDE: &str = "for attempt in";

/// The changes of #88, where the first file has this path.
fn named(path: &str) -> Ui {
    let path = path.to_owned();
    let change = files(move |files| files[0].path.clone_from(&path));
    let mut ui = tab_with(snapshot(), story(142), "4", change);
    ui.size.0 = 100;
    ui
}

fn large() -> Ui {
    let line = |number| Row {
        kind: RowKind::Added,
        old: None,
        new: Some(number),
        text: format!("let x{number} = {number};"),
        named: None,
    };
    let change = files(move |files| {
        files[0].added = 401;
        files[0].removed = 0;
        files[0].body = ChangeBody::Rows(vec![Hunk {
            named: None,
            header: "@@ -0,0 +1,401 @@".into(),
            lines: (1..=401).map(line).collect(),
        }]);
    });
    tab_with(snapshot(), story(142), "4", change)
}

#[test]
fn a_generated_file_shows_its_name_and_why() {
    let mut ui = named("web/yarn.lock");

    assert!(!ui.shows(INSIDE), "{}", ui.text());
    let name = "▸ web/yarn.lock   +8 -1   generated";
    assert!(ui.shows(name), "{}", ui.text());
    assert!(ui.shows("async fn a_failed_webhook"), "the others stay");

    ui.click(name);
    ui.key(ENTER);
    assert!(ui.shows(INSIDE), "{}", ui.text());
    assert_eq!(cursor(&ui), "❯▾ web/yarn.lock");
    ui.key(ENTER);
    assert!(!ui.shows(INSIDE), "{}", ui.text());
}

#[test]
fn a_large_file_shows_its_name_and_why() {
    let mut ui = large();

    assert!(!ui.shows("let x1 = 1;"), "{}", ui.text());
    let name = format!("▸ {FIRST}   +401 -0   large");
    assert!(ui.shows(&name), "{}", ui.text());

    ui.double_click(&name);
    assert!(ui.shows("let x1 = 1;"), "{}", ui.text());
}

#[test]
fn what_the_user_opened_stays_open_with_new_data() {
    let mut ui = named("web/yarn.lock");
    ui.double_click("▸ web/yarn.lock");
    read_later(&mut ui, 20, |changes| {
        changes.files[0].path = "web/yarn.lock".into();
        changes.files[1].added = 99;
    });

    assert!(ui.shows("+99") && ui.shows(INSIDE), "{}", ui.text());
}

#[test]
fn a_search_also_opens_what_nobody_folded() {
    let mut ui = named("web/yarn.lock");

    ui.keys("/for attempt");
    ui.key(ENTER);

    assert!(cursor(&ui).contains(INSIDE), "{}", ui.text());
    assert!(ui.shows("1 of 1"), "{}", ui.text());
}

#[test]
fn a_folded_file_says_that_it_has_notes_of_the_user() {
    let s = with(|s| {
        let pr = pr_in(s, 88).clone();
        let row = Row {
            kind: RowKind::Same,
            old: Some(39),
            new: Some(39),
            text: "nothing".into(),
            named: None,
        };
        let note = LineRemark::about("web/yarn.lock", &[&row], "Why?").expect("a note");
        s.reviews = vec![ReviewDraft {
            given: Vec::new(),
            folder: None,
            of: pr.id.into(),
            head: pr.head,
            verdict: None,
            body: String::new(),
            lines: vec![note],
            lost: Vec::new(),
            at: now(),
        }];
    });
    let change = files(|files| files[0].path = "web/yarn.lock".into());
    let mut ui = tab_with(s, story(142), "4", change);
    ui.size.0 = 100;

    let name = "▸ web/yarn.lock   +8 -1   generated   1 note";
    assert!(ui.shows(name), "{}", ui.text());
}
