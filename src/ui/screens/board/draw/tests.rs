//! Turning the pages of a column, also with cards that fill it.

use super::*;

/// Draws a column whose cards have these heights. The last row says how many are hidden.
fn draw(scroll: &Scroll, sizes: &[usize], height: usize, row: usize) -> Range<usize> {
    let size = |index: usize| sizes[index];
    let (count, first) = (sizes.len(), scroll.first_card(0));
    let visible = window(count, size, CARD_GAP, height - 1, first, Some(row));
    assert!(visible.contains(&row));
    scroll.set_first_card(0, visible.start);
    scroll.set_page(&visible, size, height);
    visible
}

fn columns() -> impl Iterator<Item = (Vec<usize>, usize)> {
    let sizes = [
        vec![3; 20],
        vec![9; 20],
        (0..20).map(|index| 2 + index * 5 % 9).collect(),
        (0..20)
            .map(|index| if index % 4 == 1 { 9 } else { 2 })
            .collect(),
    ];
    let each = |sizes: Vec<usize>| (5..24).map(move |height| (sizes.clone(), height));
    sizes.into_iter().flat_map(each)
}

#[test]
fn whoever_turns_the_pages_sees_every_card_and_always_gets_on() {
    for (sizes, height) in columns() {
        let scroll = Scroll::default();
        let count = sizes.len();
        let mut visible = draw(&scroll, &sizes, height, 0);
        while visible.end < count {
            let row = scroll.turn_page(0, count, true);
            let next = draw(&scroll, &sizes, height, row);
            assert!(
                next.start <= visible.end,
                "{height} {sizes:?}: {visible:?} {next:?}"
            );
            assert!(
                next.start > visible.start,
                "{height} {sizes:?}: {visible:?}"
            );
            visible = next;
        }
        assert_eq!(
            scroll.turn_page(0, count, true),
            count,
            "behind the last card"
        );
        draw(&scroll, &sizes, height, count - 1);
        while visible.start > 0 {
            let row = scroll.turn_page(0, count, false);
            let next = draw(&scroll, &sizes, height, row);
            assert!(
                next.end >= visible.start,
                "{height} {sizes:?}: {visible:?} {next:?}"
            );
            assert!(
                next.start < visible.start,
                "{height} {sizes:?}: {visible:?}"
            );
            visible = next;
        }
        assert_eq!(scroll.turn_page(0, count, false), 0);
    }
}

/// Several keys can come before the next drawing.
#[test]
fn pages_can_be_turned_before_anything_is_drawn() {
    for (first, second) in [(true, false), (false, true)] {
        let (one, both) = (Scroll::default(), Scroll::default());
        let sizes = [2; 60];
        let pages = [&one, &both].map(|scroll| draw(scroll, &sizes, 12, 30));
        assert_eq!(pages[0], pages[1]);
        for is_down in [first, first, second] {
            let row = one.turn_page(0, 60, is_down);
            let visible = draw(&one, &sizes, 12, row);
            let row = both.turn_page(0, 60, is_down);
            assert!(visible.contains(&row), "{is_down}: {visible:?} {row}");
        }
    }
}
