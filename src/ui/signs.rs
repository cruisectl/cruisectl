//! The signs on our screens. Each one means one thing, and a word near it says the same.

use std::collections::HashMap;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};

/// The row with the cursor.
pub const CURSOR: &str = "❯";
/// A question that only you can answer.
pub const ASKS: &str = "?";
/// Look at this: an approval waits, something is stuck or over its limit.
pub const LOOK: &str = "!";
/// Failed or wrong.
pub const FAILED: &str = "✗";
/// At work now.
pub const AT_WORK: &str = "●";
/// Waits for others or for its turn.
pub const WAITS: &str = "○";
/// Done and fine.
pub const DONE: &str = "✓";
/// Over without a result, such as cancelled or skipped.
pub const OVER: &str = "–";
/// Stands still and can go on.
pub const PAUSED: &str = "=";
/// Not known, not proven, or a guess.
pub const UNSURE: &str = "~";
/// Held by the mouse, so it isn't really there any more.
pub const HELD: &str = "≡";
/// Selected, together with others.
pub const SELECTED: &str = "■";
pub const FOLDED: &str = "▸";
pub const OPEN: &str = "▾";
/// Part of another story.
pub const PART: &str = "↳";

/// What stands for them in a terminal that has only the simplest characters. Behind our
/// signs come the lines and arrows that we use. The marks around a name stay as they are:
/// `"` could be a part of the name, which then could pass for words of ours.
const PLAIN: [(&str, &str); 41] = [
    (CURSOR, ">"),
    (FAILED, "x"),
    (AT_WORK, "*"),
    (WAITS, "o"),
    (DONE, "v"),
    (OVER, "-"),
    (HELD, "%"),
    (SELECTED, "#"),
    (FOLDED, ">"),
    (OPEN, "v"),
    (PART, "\\"),
    ("│", "|"),
    // Not that of a quotation, because behind this one stands what an edit changes.
    ("┃", ":"),
    ("║", "|"),
    ("─", "-"),
    ("╌", "-"),
    ("━", "="),
    ("═", "="),
    ("┌", "+"),
    ("┐", "+"),
    ("└", "+"),
    ("┘", "+"),
    ("├", "+"),
    ("┤", "+"),
    ("┬", "+"),
    ("┴", "+"),
    ("┼", "+"),
    ("╔", "+"),
    ("╗", "+"),
    ("╚", "+"),
    ("╝", "+"),
    ("╭", "+"),
    ("╮", "+"),
    ("╰", "+"),
    ("╯", "+"),
    ("←", "<"),
    ("→", ">"),
    ("↑", "^"),
    ("↓", "v"),
    // Between two facts.
    ("·", "-"),
    // An entry of a list.
    ("•", "-"),
];
const CUT: &str = "…";

/// Replaces all signs with some that every terminal can show and that are never wider than
/// one column. This happens once at the end of a drawing, so that no screen can forget it.
pub fn make_plain(buffer: &mut Buffer) {
    let table: HashMap<&str, &str> = PLAIN.into_iter().collect();
    for row in buffer.area.rows() {
        for place in row.positions() {
            if let Some(plain) = table.get(buffer[place].symbol()) {
                buffer[place].set_symbol(plain);
            }
        }
        for place in row.positions() {
            if buffer[place].symbol() == CUT {
                draw_dots(buffer, row, place);
            }
        }
    }
}

/// The end of the text before gives way, or the empty place behind. What follows further to
/// the right stays apart. Nobody can tell our own `…` from one that somebody has typed or
/// that a program shows, so there too the last letters can give way, but only on the screen.
fn draw_dots(buffer: &mut Buffer, row: Rect, place: Position) {
    let is_letter = |x: &u16| {
        let symbol = buffer[(*x, place.y)].symbol();
        symbol.len() == 1 && symbol != " "
    };
    let next = place.x + 1;
    if next < row.right() && buffer[(next, place.y)].symbol() != " " {
        // The end wasn't cut, and dots would say something else: `10.20` is one number, and
        // `./retry.rs` a file in another folder.
        let is_inside = place.x > row.x && is_letter(&(place.x - 1));
        buffer[place].set_symbol(if is_inside { "~" } else { "*" });
        return;
    }
    let before = (row.x..place.x).rev().take_while(is_letter).take(2);
    let mut dots: Vec<u16> = before.chain([place.x]).collect();
    let is_free = |x: u16| x >= row.right() || buffer[(x, place.y)].symbol() == " ";
    let behind = (place.x + 1..row.right()).take_while(|x| is_free(*x) && is_free(*x + 1));
    dots.extend(behind.take(3 - dots.len()));
    for x in dots {
        buffer[(x, place.y)].set_symbol(".");
    }
}

#[cfg(test)]
mod tests {
    use ratatui::style::Style;

    use super::*;

    /// The rows as they look in a terminal without our signs.
    fn plain(rows: &[&str]) -> Vec<String> {
        let mut buffer = Buffer::with_lines(rows.iter().copied());
        make_plain(&mut buffer);
        let Rect { width, height, .. } = buffer.area;
        let row = |y| (0..width).map(move |x| (x, y));
        let row = |y| row(y).map(|at| buffer[at].symbol()).collect::<String>();
        (0..height).map(|y| row(y).trim_end().to_string()).collect()
    }

    #[test]
    fn each_sign_has_a_plain_one() {
        let signs = [
            CURSOR, ASKS, LOOK, FAILED, AT_WORK, WAITS, DONE, OVER, PAUSED, UNSURE, HELD, SELECTED,
            FOLDED, OPEN, PART,
        ];
        assert_eq!(plain(&[&signs.concat()]), [r">?!x*ov-=~%#>v\"]);
        assert_eq!(plain(&["┌─╮ ═╌━ │┃║ ┼"]), ["+-+ =-= |:| +"]);
    }

    /// Nobody can end a quotation from within.
    #[test]
    fn a_name_can_not_leave_its_quotation() {
        assert_eq!(plain(&["“Pay\" by card”"]), ["“Pay\" by card”"]);
    }

    #[test]
    fn other_letters_stay() {
        assert_eq!(plain(&["Zoë 日本 ñ"]), ["Zoë 日 本  ñ"]);
    }

    /// One dot would look like the end of a sentence.
    #[test]
    fn a_text_that_is_cut_ends_with_three_dots() {
        assert_eq!(plain(&["Add rate…"]), ["Add ra..."]);
        assert_eq!(plain(&["Add rate…  5d"]), ["Add ra...  5d"]);
        assert_eq!(plain(&["…"]), ["."]);
        assert_eq!(plain(&["saving …          6h"]), ["saving ...        6h"]);
        assert_eq!(plain(&["a …  6h"]), ["a .. 6h"]);
        assert_eq!(plain(&["日…     x"]), ["日 ...   x"]);
    }

    /// With a dot, it would be another file.
    #[test]
    fn a_path_without_its_start_does_not_become_another_path() {
        assert_eq!(plain(&["…/retry.rs"]), ["*/retry.rs"]);
        assert_eq!(plain(&["In …web.rs"]), ["In *web.rs"]);
    }

    /// With dots, it would lose the 10. With one dot, it would be 10.20.
    #[test]
    fn dots_inside_a_text_take_nothing_from_it() {
        assert_eq!(plain(&["Retry 10…20 times"]), ["Retry 10~20 times"]);
        assert_eq!(plain(&["10…日本"]), ["10~日 本"]);
    }

    /// Otherwise two screens could use one sign for two things again. The simplest signs are
    /// also ordinary characters, so they only count at the start of a text, with a space
    /// behind. It leaves out `–`, which also stands for a story without an estimate.
    #[test]
    fn no_screen_writes_a_sign_by_itself() {
        let ui = concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui");
        let mut folders = vec![std::path::PathBuf::from(ui)];
        let mut looked_at = 0;
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = path.to_string_lossy().replace('\\', "/");
                if name.contains("tests") || name.ends_with("/signs.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).expect("a source file");
                let code = text.split("#[cfg(test)]\nmod tests {").next();
                let signs = [
                    CURSOR, FAILED, AT_WORK, WAITS, DONE, HELD, SELECTED, FOLDED, OPEN, PART,
                ];
                for sign in signs {
                    let has_it = code.is_some_and(|code| code.contains(sign));
                    assert!(!has_it, "{name} has {sign}, take it from ui::signs");
                }
                for sign in [ASKS, LOOK, PAUSED, UNSURE] {
                    let start = format!("\"{sign} ");
                    let has_it = code.is_some_and(|code| code.contains(&start));
                    assert!(!has_it, "{name} has {start}, take it from ui::signs");
                }
                looked_at += 1;
            }
        }
        assert!(looked_at > 100, "{looked_at}");
    }

    #[test]
    fn a_sign_keeps_its_color() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
        buffer.set_string(0, 0, "✗ a", Style::new().red());
        make_plain(&mut buffer);
        assert_eq!(buffer[(0, 0)].style().fg, Style::new().red().fg);
    }
}
