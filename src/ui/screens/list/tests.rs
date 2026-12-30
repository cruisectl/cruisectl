use super::*;

/// A story with its ID, title and person.
struct Item(&'static str, &'static str, &'static str);

impl Entry for Item {
    type Id = &'static str;

    fn id(&self) -> Self::Id {
        self.0
    }

    fn spot(&self) -> Spot {
        Spot::Session(uuid::Uuid::nil())
    }

    fn texts(&self) -> Vec<&str> {
        vec![self.0, self.1, self.2]
    }
}

fn items(ids: &[&'static str]) -> Vec<Item> {
    ids.iter().map(|id| Item(id, "", "")).collect()
}

fn list_of(ids: &[&'static str]) -> ListState<&'static str> {
    let list = ListState::new();
    list.update(&items(ids));
    list
}

#[test]
fn it_starts_at_the_top() {
    assert_eq!(list_of(&["a", "b"]).current(), Some("a"));
    assert_eq!(list_of(&[]).current(), None);
}

#[test]
fn moving_stops_at_both_ends() {
    let mut list = list_of(&["a", "b", "c"]);

    list.move_by(-1);
    assert_eq!(list.current(), Some("a"));
    list.move_by(2);
    assert_eq!(list.current(), Some("c"));
    list.move_by(5);
    assert_eq!(list.current(), Some("c"));
    list.top();
    assert_eq!(list.current(), Some("a"));
    list.bottom();
    assert_eq!(list.current(), Some("c"));
}

#[test]
fn an_empty_list_survives_every_command() {
    let mut list = list_of(&[]);

    for cmd in [Cmd::MoveDown, Cmd::MoveUp, Cmd::Top, Cmd::Bottom] {
        assert!(list.on_cmd(cmd));
        assert_eq!(list.current(), None);
    }
    list.toggle_select();
    assert_eq!(list.selected(), [""; 0]);
}

#[test]
fn half_a_page_goes_by_the_visible_rows() {
    let mut list = list_of(&["a", "b", "c", "d", "e", "f"]);
    list.scroll(0..1, 0..1, 6, 4);

    list.half_page(1);
    assert_eq!(list.current(), Some("c"));
    list.half_page(-1);
    assert_eq!(list.current(), Some("a"));

    list.scroll(0..1, 0..1, 6, 1);
    list.half_page(1);
    assert_eq!(list.current(), Some("b"), "at least one row");
}

/// Two rows stay in view, so that the eye finds its place again.
/// Groups with a heading and a gap between them. The row under the cursor takes more lines.
struct Tall {
    list: ListState<&'static str>,
    ids: Vec<&'static str>,
    lines: Vec<usize>,
    total: usize,
    extra: usize,
    height: usize,
}

impl Tall {
    fn new(groups: &[usize], extra: usize, height: usize) -> Self {
        const IDS: &str = "a b c d e f g h i j k l m n o p q r s t u v w x y z";
        let mut lines = Vec::new();
        let mut total = 0;
        for (number, count) in groups.iter().enumerate() {
            total += usize::from(number > 0) + 1;
            lines.extend(total..total + count);
            total += count;
        }
        let ids: Vec<_> = IDS.split(' ').take(lines.len()).collect();
        let list = list_of(&ids);
        Self {
            list,
            ids,
            lines,
            total,
            extra,
            height,
        }
    }

    /// The items in view.
    fn draw(&self) -> Vec<&'static str> {
        self.list.set_lines(self.lines.clone());
        let current = self.list.current();
        let row = self.ids.iter().position(|id| Some(*id) == current);
        let row = row.expect("a cursor");
        let at = self.lines[row];
        let above = row.checked_sub(1).map_or(0, |above| self.lines[above] + 1);
        let is_last = row + 1 == self.ids.len();
        let end = if is_last { self.total } else { at + 1 };
        let see = above..end + self.extra;
        let cursor = at..at + 1 + self.extra;
        let first = self
            .list
            .scroll(see, cursor, self.total + self.extra, self.height);
        let places = self.lines.iter().map(|line| match line {
            line if *line > at => line + self.extra,
            line => *line,
        });
        let view = first..first + self.height;
        assert!(at < view.end && at + self.extra >= view.start);
        let items = places.zip(&self.ids);
        items
            .filter(|(place, _)| view.contains(place))
            .map(|(_, id)| *id)
            .collect()
    }
}

#[test]
fn whoever_turns_the_pages_sees_every_item() {
    for groups in [
        &[26][..],
        &[1; 12],
        &[2, 1, 5, 1, 1, 9, 2],
        &[7, 1, 1, 1, 1, 7],
        &[1, 20, 1],
    ] {
        for extra in 0..12 {
            for height in 1..14 {
                let mut tall = Tall::new(groups, extra, height);
                for cmd in [Cmd::PageDown, Cmd::PageUp] {
                    let mut seen = tall.draw();
                    let (ids, state) = (tall.ids.clone(), format!("{groups:?} {extra} {height}"));
                    let wanted = match cmd {
                        Cmd::PageDown => ids.last(),
                        _ => ids.first(),
                    };
                    let mut pages = 0;
                    while tall.list.current().as_ref() != wanted {
                        assert!(tall.list.on_cmd(cmd));
                        seen.extend(tall.draw());
                        pages += 1;
                        assert!(pages < 400, "{cmd:?} never ends: {state}");
                    }
                    let missed: Vec<_> = ids.iter().filter(|id| !seen.contains(id)).collect();
                    assert!(missed.is_empty(), "{cmd:?} {state}: {missed:?}");
                }
            }
        }
    }
}

#[test]
fn a_page_leaves_two_rows_in_view() {
    let mut tall = Tall::new(&[26], 0, 8);
    let mut after = |cmd| {
        assert!(tall.list.on_cmd(cmd));
        let view = tall.draw();
        (view[0], view[view.len() - 1], tall.list.current())
    };
    after(Cmd::Top);
    assert_eq!(after(Cmd::PageDown), ("f", "m", Some("f")));
    assert_eq!(after(Cmd::PageDown), ("l", "s", Some("l")));
    assert_eq!(after(Cmd::PageUp), ("f", "m", Some("m")));
    assert_eq!(after(Cmd::PageUp), ("a", "g", Some("g")));
    assert_eq!(after(Cmd::PageUp), ("a", "g", Some("a")));
}

/// Several keys can come before the next drawing.
#[test]
fn pages_can_be_turned_before_anything_is_drawn() {
    for (first, second) in [(Cmd::PageDown, Cmd::PageUp), (Cmd::PageUp, Cmd::PageDown)] {
        let (mut one, mut both) = (Tall::new(&[26], 0, 6), Tall::new(&[26], 0, 6));
        for tall in [&mut one, &mut both] {
            tall.list.move_by(12);
            tall.draw();
        }
        for cmd in [first, first, second] {
            one.list.on_cmd(cmd);
            one.draw();
            both.list.on_cmd(cmd);
        }
        assert_eq!(both.draw(), one.draw());
        assert_eq!(both.list.current(), one.list.current());
    }
}

/// Its further lines are gone once the cursor is elsewhere.
#[test]
fn pages_after_a_tall_row_go_on_before_anything_is_drawn() {
    for extra in 0..20 {
        for (cmd, end, step) in [(Cmd::PageDown, 25, 1), (Cmd::PageUp, 0, -1)] {
            let mut tall = Tall::new(&[26], extra, 6);
            tall.list.move_by(12);
            tall.draw();
            // The first ones go through the tall row.
            let place = |tall: &Tall| tall.list.position().expect("a cursor").0 - 1;
            while place(&tall) == 12 {
                tall.list.on_cmd(cmd);
            }
            while place(&tall) != end {
                let before = place(&tall).cast_signed();
                tall.list.on_cmd(cmd);
                let moved = (place(&tall).cast_signed() - before) * step;
                assert!(moved > 0, "{cmd:?} {extra} from {before}: {moved}");
            }
        }
    }
}

#[test]
fn the_next_group_begins_with_its_first_item() {
    let mut list = list_of(&["a", "b", "c", "d", "e", "f"]);
    list.set_groups(vec!["a", "c", "e"]);

    let mut after = |cmd| {
        assert!(list.on_cmd(cmd), "{cmd:?}");
        list.current()
    };
    assert_eq!(after(Cmd::NextBlock), Some("c"));
    after(Cmd::MoveDown);
    assert_eq!(after(Cmd::PreviousBlock), Some("c"), "its own group first");
    assert_eq!(after(Cmd::PreviousBlock), Some("a"));
    assert_eq!(after(Cmd::PreviousBlock), Some("a"));
    after(Cmd::NextBlock);
    assert_eq!(after(Cmd::NextBlock), Some("e"));
    assert_eq!(after(Cmd::NextBlock), Some("f"), "the end");
}

#[test]
fn the_row_of_the_cursor_goes_to_the_middle_as_far_as_the_list_goes() {
    let mut list = list_of(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]);
    let mut center = |row: usize| {
        assert!(list.on_cmd(Cmd::Center));
        list.scroll(row..row + 1, row..row + 1, 10, 5)
    };

    assert_eq!(center(5), 3);
    assert_eq!(center(1), 0);
    assert_eq!(center(9), 5);
    // It stays there with the next frame.
    assert_eq!(list.scroll(7..8, 7..8, 10, 5), 5);
}

#[test]
fn the_cursor_stays_on_its_item_when_others_come_first() {
    let mut list = list_of(&["a", "b", "c"]);
    list.move_by(1);

    list.update(&items(&["x", "y", "a", "b", "c"]));

    assert_eq!(list.current(), Some("b"));
}

#[test]
fn the_cursor_goes_to_the_nearest_row_when_its_item_disappears() {
    let cases: [(&[&'static str], &str); 4] = [
        (&["a", "c", "d"], "c"),
        (&["x", "y", "a", "c"], "c"),
        (&["x", "a"], "a"),
        (&["x"], "x"),
    ];
    for (left, expected) in cases {
        let mut list = list_of(&["a", "b", "c", "d"]);
        list.move_by(1);

        list.update(&items(left));

        assert_eq!(list.current(), Some(expected), "{left:?}");
    }
}

#[test]
fn the_filter_matches_any_text_without_regard_to_case() {
    let all = [
        Item("PAY-1", "Pay by card", "Lena"),
        Item("PAY-2", "ÜBERSICHT\tzeigen", "Jonas"),
    ];
    let cases = [
        ("pay-1", vec!["PAY-1"]),
        ("CARD", vec!["PAY-1"]),
        ("jonas", vec!["PAY-2"]),
        ("übersicht zeigen", vec!["PAY-2"]),
        (" lena ", vec!["PAY-1"]),
        ("pay", vec!["PAY-1", "PAY-2"]),
        ("", vec!["PAY-1", "PAY-2"]),
        ("nobody", vec![]),
    ];
    for (filter, expected) in cases {
        let mut list = ListState::new();
        list.set_filter(filter);
        let matching = all.iter().filter(|item| list.matches(*item));
        let ids: Vec<_> = matching.map(Entry::id).collect();
        assert_eq!(ids, expected, "{filter}");
    }
}

#[test]
fn a_filter_moves_the_cursor_to_a_match_and_leaves_it_there() {
    let all = items(&["a1", "b1", "a2", "b2"]);
    let mut list = ListState::new();
    list.update(&all);
    list.move_by(1);

    list.set_filter("a");
    list.update(&all);
    assert_eq!(list.current(), Some("a2"));
    assert_eq!(list.position(), Some((2, 2)));

    list.set_filter("");
    list.update(&all);
    assert_eq!(list.current(), Some("a2"));
}

#[test]
fn a_filter_without_matches_does_not_lose_the_place() {
    let all = items(&["a", "b", "c"]);
    let mut list = ListState::new();
    list.update(&all);
    list.bottom();

    list.set_filter("zzz");
    list.update(&all);
    assert_eq!(list.current(), None);

    list.set_filter("");
    list.update(&all);
    assert_eq!(list.current(), Some("c"));
}

#[test]
fn next_and_previous_match_need_a_filter() {
    let all = items(&["a1", "b", "a2"]);
    let mut list = ListState::new();
    list.update(&all);

    list.on_cmd(Cmd::NextMatch);
    assert_eq!(list.current(), Some("a1"));

    list.set_filter("a");
    list.update(&all);
    list.on_cmd(Cmd::NextMatch);
    assert_eq!(list.current(), Some("a2"));
    list.on_cmd(Cmd::PreviousMatch);
    assert_eq!(list.current(), Some("a1"));
}

#[test]
fn the_selection_keeps_the_order_of_the_list() {
    let mut list = list_of(&["a", "b", "c"]);
    list.bottom();
    list.toggle_select();
    list.top();
    list.toggle_select();
    list.update(&items(&["a", "b", "c"]));
    assert_eq!(list.selected(), ["a", "c"]);

    list.toggle_select();
    assert_eq!(list.selected(), ["c"]);
}

#[test]
fn hidden_items_stay_selected_but_deleted_ones_do_not() {
    let mut list = list_of(&["a", "b"]);
    list.toggle_select();
    list.move_by(1);
    list.toggle_select();

    list.set_filter("b");
    list.update(&items(&["a", "b"]));
    assert_eq!(list.selected(), ["a", "b"]);

    list.update(&items(&["b"]));
    assert_eq!(list.selected(), ["b"]);
}

#[test]
fn back_clears_the_selection_then_the_filter_then_goes_back() {
    let mut list = list_of(&["a", "b"]);
    list.toggle_select();
    list.set_filter("a");

    assert!(list.on_cmd(Cmd::Back));
    assert_eq!((list.selected().len(), list.filter()), (0, "a"));
    assert!(list.on_cmd(Cmd::Back));
    assert_eq!(list.filter(), "");
    assert!(!list.on_cmd(Cmd::Back), "nothing is left to clear");
}

#[test]
fn scrolling_shows_the_cursor_with_its_heading() {
    let list = list_of(&["a"]);

    assert_eq!(list.scroll(0..2, 1..2, 20, 5), 0);
    // Down: the row comes in at the bottom.
    assert_eq!(list.scroll(6..7, 6..7, 20, 5), 2);
    // Inside the visible part nothing moves.
    assert_eq!(list.scroll(3..4, 3..4, 20, 5), 2);
    // Up: the heading above the row comes in as well.
    assert_eq!(list.scroll(0..2, 1..2, 20, 5), 0);
    // The end stays at the bottom when rows disappear.
    assert_eq!(list.scroll(18..20, 18..19, 20, 5), 15);
    assert_eq!(list.scroll(5..6, 5..6, 8, 5), 3);
    // More than fits: the row itself counts.
    assert_eq!(list.scroll(0..12, 11..12, 20, 5), 7);
}

#[test]
fn half_pages_go_through_an_item_taller_than_the_screen() {
    let mut list = list_of(&["a", "b"]);
    let draw = |list: &ListState<&str>, height| list.scroll(0..12, 2..12, 14, height);
    assert_eq!(draw(&list, 4), 0, "the heading comes first");

    let mut offsets = Vec::new();
    while list.current() == Some("a") {
        list.half_page(1);
        offsets.push(draw(&list, 4));
    }
    assert_eq!(offsets[..4], [2, 4, 6, 8], "12 lines, the last 4 in view");
    assert_eq!(offsets.len(), 5, "then the next item");

    list.move_by(-1);
    assert_eq!(draw(&list, 4), 0, "it starts again at its start");
    list.bottom();
    list.top();
    list.half_page(1);
    list.top();
    assert_eq!(draw(&list, 4), 0);
    // A larger window has less to scroll.
    list.half_page(1);
    assert_eq!(draw(&list, 11), 1);
}

#[test]
fn a_newer_item_does_not_interrupt_reading_a_tall_one() {
    let mut list = ListState::following_first();
    list.update(&items(&["b", "a"]));
    list.scroll(0..12, 2..12, 14, 4);
    list.half_page(1);
    list.update(&items(&["c", "b", "a"]));
    assert_eq!(list.current(), Some("b"));
}
