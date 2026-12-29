//! The rows between the code of a change: the names of the files, where a part begins, and
//! comments that nobody waits for.

use cruisectl::domain::*;

use super::detail_support::*;
use super::said_in_code::{INSIDE, asked, below, with_threads};
use super::support::*;

const FIRST: &str = "src/webhook/retry.rs";

fn first_file(change: impl Fn(&mut FileChange) + 'static) -> Ui {
    let change = files(move |files| change(&mut files[0]));
    tab_with(snapshot(), story(142), "4", change)
}

/// The row with the name of the file above its lines, without the cursor.
fn heading(ui: &Ui, path: &str) -> String {
    let rows = ui.lines().into_iter();
    let rows = rows.map(|row| row.replacen('❯', " ", 1).trim_end().to_owned());
    let mut rows = rows.filter(|row| row.starts_with([' ']) && row.contains(path));
    let is_heading = |row: &String| row.trim_start().starts_with(['▾', '▸']);
    let row = rows.find(is_heading);
    row.unwrap_or_else(|| panic!("no {path}\n{}", ui.text()))
}

/// The part of the file, with this line at its beginning, and without comments.
fn part_with(header: &'static str, start: u32) -> Ui {
    let change = files(move |files| {
        let file = &mut files[0];
        let row = Row {
            kind: RowKind::Added,
            old: None,
            new: Some(start),
            text: "let paid = true;".into(),
            named: None,
        };
        file.body = ChangeBody::Rows(vec![Hunk {
            header: header.into(),
            named: None,
            lines: vec![row],
        }]);
    });
    tab_with(snapshot(), story(142), "4", move |content| {
        change(content);
        threads(Vec::clear)(content);
    })
}

#[test]
fn each_file_says_at_the_right_end_which_one_it_is_and_how_large() {
    let ui = tab(snapshot(), story(142), "4");
    for (path, end) in [
        (FIRST, "   file 1 of 3, +8 -1"),
        ("tests/webhook_retry.rs", "   file 2 of 3, +7 -0"),
        ("config/shared.toml", "   file 3 of 3, +2 -1"),
    ] {
        let row = heading(&ui, path);
        assert!(row.starts_with(&format!(" ▾ {path}  ")), "{row}");
        assert!(row.ends_with(end), "{row}");
        assert_eq!(row.chars().count(), 79, "{row}");
    }
}

#[test]
fn an_only_file_needs_no_number() {
    let change = files(|files| files.truncate(1));
    let ui = tab_with(snapshot(), story(142), "4", change);
    let row = heading(&ui, FIRST);
    assert!(row.ends_with("   +8 -1"), "{row}");
    assert!(!ui.shows("file 1 of 1"), "{}", ui.text());
}

/// Which one it is says less than its name, and its name less than its size.
#[test]
fn in_a_narrow_row_the_number_gives_way_first() {
    let long = "crates/payments/src/webhook/deliver/with_backoff/retry.rs";
    let ui = first_file(move |file| file.path = long.into());
    let row = heading(&ui, long);
    assert!(row.ends_with("   +8 -1"), "{row}");
    assert!(!row.contains("file 1"), "{row}");

    let longer = format!("crates/another_team_of_partners/{long}");
    let ui = first_file(move |file| file.path.clone_from(&longer));
    let row = heading(&ui, "/retry.rs");
    assert!(row.starts_with(" ▾ …/"), "{row}");
    assert!(row.ends_with("   +8 -1"), "{row}");
}

#[test]
fn a_part_begins_with_where_it_is() {
    let ui = tab(snapshot(), story(142), "4");

    assert!(ui.shows("\n         …   impl Sender {"), "{}", ui.text());
    assert!(!ui.shows("@@"), "{}", ui.text());
}

#[test]
fn a_part_from_the_first_line_has_nothing_left_out_above() {
    let ui = part_with("@@ -0,0 +1,9 @@", 1);
    let below = below(&ui, "▾ src/webhook/retry.rs");
    assert_eq!(below[0], "         1 + let paid = true;", "{}", ui.text());

    // Nobody knows in which function it is, but lines are left out.
    let ui = part_with("@@ -7,0 +8 @@", 8);
    let below = self::below(&ui, "▾ src/webhook/retry.rs");
    assert_eq!(below[0], "         …", "{}", ui.text());
    assert_eq!(below[1], "         8 + let paid = true;", "{}", ui.text());
}

/// It could say anything, so it isn't left out.
#[test]
fn a_start_of_a_part_that_can_not_be_read_is_shown_as_it_is() {
    let ui = part_with("@@ something else", 1);
    assert!(ui.shows("@@ something else"), "{}", ui.text());
}

#[test]
fn the_state_of_a_settled_comment_stays_at_the_right_end() {
    let long = "Why not the backoff of the client, which knows the limits of the shop?";
    let mut settled = asked();
    settled.is_resolved = true;
    settled.remarks[0].open = false;
    settled.remarks[0].text = long.into();
    let ui = with_threads(vec![settled]);

    let row = &below(&ui, INSIDE)[0];
    let start = "     ✓ │ Lena, 2h: Why not the backoff of the client,";
    assert!(row.starts_with(start), "{row}");
    assert!(row.ends_with("…   resolved"), "{row}");
    assert_eq!(row.chars().count(), 79, "{row}");
}
