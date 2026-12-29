//! The rows between the code of a change: the names of the files, where a part begins, and
//! comments that nobody waits for.

use cruisectl::domain::*;

use super::detail_support::*;
use super::hints::{hints, knows, line, place};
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

/// A folded file with so many comments, notes and added lines, and one hint.
fn folded((comments, notes, added): (usize, usize, u32)) -> Ui {
    let path = "web/a/long/way/down/yarn.lock";
    let row = Row {
        kind: RowKind::Same,
        old: Some(39),
        new: Some(39),
        text: "nothing".into(),
        named: None,
    };
    let note = LineRemark::about(path, &[&row], "Why?").expect("a note");
    let s = with(|s| {
        let pr = pr_in(s, 88).clone();
        s.reviews = vec![ReviewDraft {
            given: Vec::new(),
            of: pr.id.into(),
            folder: None,
            head: pr.head,
            verdict: None,
            body: String::new(),
            lines: vec![note.clone(); notes],
            lost: Vec::new(),
            at: now(),
        }];
    });
    let mut known = hints();
    known.said.places = vec![place(line(path, Side::New, 45), "Look here.")];
    let known = knows(&known);
    let mut comment = asked();
    comment.place.as_mut().expect("a place").path = path.into();
    tab_with(s, story(142), "4", move |content| {
        files(|files| {
            files[0].path = path.into();
            files[0].kind = ChangeKind::Renamed;
            (files[0].added, files[0].removed) = (added, 220);
        })(content);
        threads(|all| *all = vec![comment.clone(); comments])(content);
        known(content);
    })
}

/// A size that is cut inside its number says another one.
#[test]
fn whatever_a_folded_file_tells_its_size_stays_whole() {
    let mut ui = folded((1, 1, 1401));
    let all = "   renamed   generated   1 open comment   1 note   1 AI hint   ";
    ui.size.0 = 120;
    let row = heading(&ui, "yarn.lock");
    assert!(row.contains(all) && row.ends_with("+1401 -220"), "{row}");

    // What warns stays longest, and a sign says that there is more.
    ui.size.0 = 80;
    let row = heading(&ui, "yarn.lock");
    let end = "/yarn.lock   renamed   1 open comment   1 note   1 AI hint   …   +1401 -220";
    assert!(row.ends_with(end), "{row}");
}

/// The sign needs room too, or the end of the number is missing.
#[test]
fn the_size_of_a_folded_file_stays_whole_at_every_width() {
    for (many, size) in [
        ((1, 1, 1401), " +1401 -220"),
        ((12, 3, 14010), " +14010 -220"),
    ] {
        let mut ui = folded(many);
        for width in 80..=120 {
            ui.size.0 = width;
            let row = heading(&ui, ".lock");
            assert!(row.ends_with(size), "{width}: {row}");
        }
    }
}

/// Whoever is at the last one would think that they have seen everything.
#[test]
fn no_file_is_the_last_one_if_github_did_not_list_all() {
    let cut = |content: &mut Content| {
        if let Content::Changes(changes) = content {
            changes.is_cut = true;
        }
    };
    let ui = tab_with(snapshot(), story(142), "4", cut);
    let row = heading(&ui, "config/shared.toml");
    assert!(row.ends_with("   file 3 of more than 3, +2 -1"), "{row}");

    let ui = tab_with(snapshot(), story(142), "4", move |content| {
        cut(content);
        files(|files| files.truncate(1))(content);
    });
    let row = heading(&ui, FIRST);
    assert!(row.ends_with("   file 1 of more than 1, +8 -1"), "{row}");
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

#[test]
fn what_is_left_out_stands_in_the_column_of_long_numbers_too() {
    let ui = part_with("@@ -123456,0 +1234567 @@ fn pay()", 1_234_567);
    let below = below(&ui, "▾ src/webhook/retry.rs");
    assert_eq!(below[0], "               …   fn pay()", "{}", ui.text());
    assert_eq!(
        below[1],
        "         1234567 + let paid = true;",
        "{}",
        ui.text()
    );
}

#[test]
fn a_removed_file_has_nothing_left_out_above_its_first_line() {
    let ui = first_file(|file| {
        let row = Row {
            kind: RowKind::Removed,
            old: Some(1),
            new: None,
            text: "let paid = true;".into(),
            named: None,
        };
        file.kind = ChangeKind::Removed;
        file.body = ChangeBody::Rows(vec![Hunk {
            header: "@@ -1 +0,0 @@".into(),
            named: None,
            lines: vec![row],
        }]);
    });
    // The first row counts the comments on lines that are gone.
    let below = below(&ui, "▾ src/webhook/retry.rs");
    assert!(
        below[1].ends_with("1      - let paid = true;"),
        "{}",
        ui.text()
    );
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

#[test]
fn a_comment_that_is_answered_but_not_resolved_says_so() {
    let mut settled = asked();
    settled.remarks[0].open = false;
    let ui = with_threads(vec![settled]);

    let row = &below(&ui, INSIDE)[0];
    assert!(row.starts_with("     ✓ │ Lena, 2h: "), "{row}");
    assert!(row.ends_with("   answered"), "{row}");
}
