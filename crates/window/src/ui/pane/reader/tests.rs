use jiff::Timestamp;

use super::*;
use crate::terminal::Screen;

const SIZE: Size = Size {
    columns: 40,
    rows: 6,
};

/// A program with this output, and a reader of it.
fn reading(output: &str) -> (Screen, Reader) {
    let mut screen = Screen::new(SIZE, 5_000);
    screen.feed(output.replace('\n', "\r\n").as_bytes());
    let reader = Reader::new(&screen.view());
    (screen, reader)
}

fn many(lines: usize) -> String {
    (1..=lines).map(|line| format!("line {line}\n")).collect()
}

/// Lets the engine answer as long as the reader asks. Returns what it told.
fn load(screen: &mut Screen, reader: &mut Reader, search: &str) -> Option<&'static str> {
    let mut told = None;
    while reader.wants_more() {
        let Some((before, count)) = reader.past().ask(Timestamp::UNIX_EPOCH) else {
            break;
        };
        told = reader.take(before, screen.history(before, count), search);
    }
    told
}

fn text_at_cursor(reader: &Reader) -> String {
    reader
        .line(reader.cursor().line)
        .expect("a line")
        .row
        .text()
}

fn run(reader: &mut Reader, cmds: &[Cmd]) {
    for cmd in cmds {
        reader.on_cmd(*cmd, "");
    }
}

#[test]
fn the_cursor_begins_at_the_one_of_the_program() {
    let (_, reader) = reading("one\ntwo");
    assert_eq!(reader.cursor(), Place { line: 1, column: 3 });
}

#[test]
fn older_lines_come_without_moving_the_view() {
    let (mut screen, mut reader) = reading(&many(300));
    let before: Vec<_> = reader.visible().map(|(_, line)| line.row.text()).collect();

    load(&mut screen, &mut reader, "");

    let after: Vec<_> = reader.visible().map(|(_, line)| line.row.text()).collect();
    assert_eq!(after, before);
    run(&mut reader, &[Cmd::MoveUp, Cmd::HalfUp, Cmd::HalfUp]);
    assert_eq!(text_at_cursor(&reader), "line 294");
    assert!(reader.below() > 0);
}

#[test]
fn the_top_is_the_oldest_line() {
    let (mut screen, mut reader) = reading(&many(900));

    run(&mut reader, &[Cmd::Top]);
    assert!(reader.goal.is_some());
    load(&mut screen, &mut reader, "");

    assert_eq!(text_at_cursor(&reader), "line 1");
    assert!(reader.goal.is_none());
}

#[test]
fn a_page_leaves_two_lines_in_view() {
    let (mut screen, mut reader) = reading(&many(300));
    load(&mut screen, &mut reader, "");
    // The line below the output is empty.
    run(&mut reader, &[Cmd::PageUp]);
    let first = |reader: &Reader| reader.visible().next().map(|(_, line)| line.row.text());
    assert_eq!(first(&reader).as_deref(), Some("line 292"));
    assert_eq!(text_at_cursor(&reader), "line 297");

    run(&mut reader, &[Cmd::PageUp, Cmd::PageDown]);
    assert_eq!(text_at_cursor(&reader), "line 297");
}

/// Paragraphs of different lengths, with a match in some lines.
fn paragraphs(count: usize) -> String {
    let lines = |number| many(3 + number * 7 % 90);
    (1..=count).map(|it| lines(it) + "\n").collect()
}

/// While a program is followed, only what is in view is there, so the first key asks for
/// the rest.
#[test]
fn what_goes_up_lands_the_same_place_before_the_older_lines_are_here() {
    let output = paragraphs(20);
    for (cmd, count) in [
        (Cmd::MoveUp, 9),
        (Cmd::ScrollUp, 9),
        (Cmd::HalfUp, 1),
        (Cmd::HalfUp, 5),
        (Cmd::PageUp, 1),
        (Cmd::PageUp, 3),
        // Over several pages of the engine, and to the oldest line.
        (Cmd::PageUp, 70),
        (Cmd::PageUp, 999),
        (Cmd::PreviousBlock, 2),
        (Cmd::PreviousBlock, 12),
        (Cmd::PreviousBlock, 99),
        (Cmd::PreviousMatch, 2),
        (Cmd::PreviousMatch, 30),
        (Cmd::PreviousMatch, 90),
    ] {
        // Also from a place where some lines above are here already.
        for start in [0, 60] {
            let land = |has_pauses| {
                let (mut screen, mut reader) = reading(&output);
                for _ in 0..start {
                    reader.on_cmd(Cmd::MoveUp, "");
                    load(&mut screen, &mut reader, "line 1");
                }
                for _ in 0..count {
                    reader.on_cmd(cmd, "line 1");
                    if has_pauses {
                        load(&mut screen, &mut reader, "line 1");
                    }
                }
                load(&mut screen, &mut reader, "line 1");
                assert!(reader.goal.is_none(), "{cmd:?}");
                let Place { line, column } = reader.cursor();
                (reader.number_of(line), column, reader.number_of(reader.top))
            };
            assert_eq!(land(false), land(true), "{count} {cmd:?} from {start}");
        }
    }
}

#[test]
fn a_page_up_from_the_end_shows_older_lines() {
    let (mut screen, mut reader) = reading(&many(300));
    run(&mut reader, &[Cmd::PageUp]);
    load(&mut screen, &mut reader, "");
    let first = reader.visible().next().map(|(_, line)| line.row.text());
    assert_eq!(first.as_deref(), Some("line 292"));
    assert_eq!(text_at_cursor(&reader), "line 297");
}

/// Otherwise it would load all that the terminal has.
#[test]
fn whoever_is_where_they_wanted_waits_for_nothing() {
    let (mut screen, mut reader) = reading(&many(900));
    load(&mut screen, &mut reader, "");
    for cmd in [Cmd::MoveUp, Cmd::ScrollUp, Cmd::HalfUp, Cmd::PageUp] {
        run(&mut reader, &[cmd]);
        assert!(reader.past.has_more());
        assert!(reader.goal.is_none(), "{cmd:?}");
    }
}

#[test]
fn the_wheel_goes_as_far_before_the_older_lines_are_here() {
    let (mut screen, mut reader) = reading(&many(300));
    reader.scroll(-3);
    reader.scroll(-3);
    load(&mut screen, &mut reader, "");
    assert_eq!(reader.below(), 6);
}

#[test]
fn another_step_gives_up_what_waits_for_older_lines() {
    type Other = fn(&mut Reader);
    let others: [Other; 6] = [
        |reader| run(reader, &[Cmd::MoveDown]),
        |reader| run(reader, &[Cmd::MoveUp]),
        |reader| run(reader, &[Cmd::Select]),
        |reader| reader.scroll(1),
        |reader| reader.clear_selection(),
        |reader| reader.select(Place::default(), Place { line: 2, column: 1 }),
    ];
    for (index, other) in others.into_iter().enumerate() {
        for cmd in [Cmd::PageUp, Cmd::Top, Cmd::PreviousBlock] {
            let (mut screen, mut reader) = reading(&many(300));
            run(&mut reader, &[cmd, cmd]);
            assert!(reader.goal.is_some());
            other(&mut reader);
            load(&mut screen, &mut reader, "");
            assert!(reader.below() < 3, "{index} {cmd:?}: {}", reader.below());
        }
    }
}

#[test]
fn scrolling_leaves_the_cursor_on_its_line_as_long_as_that_is_in_view() {
    let (mut screen, mut reader) = reading(&many(300));
    load(&mut screen, &mut reader, "");
    run(&mut reader, &[Cmd::MoveUp, Cmd::MoveUp]);
    assert_eq!(text_at_cursor(&reader), "line 299");

    run(&mut reader, &[Cmd::ScrollUp]);
    assert_eq!(text_at_cursor(&reader), "line 299");
    run(&mut reader, &[Cmd::ScrollUp, Cmd::ScrollUp]);
    assert_eq!(text_at_cursor(&reader), "line 298");
    run(&mut reader, &[Cmd::ScrollDown]);
    assert_eq!(reader.below(), 2);
}

#[test]
fn the_line_of_the_cursor_goes_to_the_middle() {
    let (mut screen, mut reader) = reading(&many(300));
    load(&mut screen, &mut reader, "");
    run(&mut reader, &[Cmd::PageUp, Cmd::PageUp]);
    let line = text_at_cursor(&reader);

    run(&mut reader, &[Cmd::Center]);

    assert_eq!(text_at_cursor(&reader), line);
    assert_eq!(reader.cursor_in_view().1, SIZE.rows / 2);
}

/// As in Vim, so that `V}` selects a paragraph and nothing of the next one.
#[test]
fn paragraphs_end_at_the_empty_lines() {
    let (mut screen, mut reader) = reading("a\nb\n\u{1b}[41m  \u{1b}[0m\n\nc\nd");
    load(&mut screen, &mut reader, "");
    let mut after = |cmd| {
        run(&mut reader, &[cmd]);
        (reader.cursor().line, reader.cursor().column)
    };
    assert_eq!(after(Cmd::PreviousBlock), (3, 0));
    assert_eq!(after(Cmd::PreviousBlock), (0, 0));
    assert_eq!(after(Cmd::NextBlock), (2, 0));
    assert_eq!(after(Cmd::NextBlock).0, 5);
}

/// The older lines come in pages, and none of these begins the paragraph.
#[test]
fn a_long_paragraph_is_followed_to_its_start() {
    let (mut screen, mut reader) = reading(&format!("first\n\n{}", many(2_000)));
    assert_eq!(reader.on_cmd(Cmd::PreviousBlock, ""), Did::Moved);
    load(&mut screen, &mut reader, "");
    assert_eq!(text_at_cursor(&reader), "");
    assert_eq!(reader.number_of(reader.cursor().line), 1);

    run(&mut reader, &[Cmd::PreviousBlock]);
    load(&mut screen, &mut reader, "");
    assert_eq!(text_at_cursor(&reader), "first");
}

#[test]
fn what_cannot_scroll_says_why() {
    let (mut screen, mut reader) = reading(&many(300));
    assert_eq!(reader.on_cmd(Cmd::ScrollDown, ""), Did::Said(AT_THE_END));
    assert_eq!(reader.on_cmd(Cmd::Center, ""), Did::Said(NOT_FURTHER));
    load(&mut screen, &mut reader, "");
    assert_eq!(reader.on_cmd(Cmd::Center, ""), Did::Said(NOT_FURTHER));
    assert_eq!(reader.below(), 0);
    assert_eq!(reader.on_cmd(Cmd::ScrollUp, ""), Did::Moved);
    assert_eq!(reader.on_cmd(Cmd::ScrollDown, ""), Did::Moved);
    run(&mut reader, &[Cmd::Top]);
    load(&mut screen, &mut reader, "");
    assert_eq!(reader.on_cmd(Cmd::ScrollUp, ""), Did::Said(NOT_FURTHER));

    let (mut screen, mut reader) = reading("one\ntwo");
    reader.on_cmd(Cmd::ScrollUp, "");
    load(&mut screen, &mut reader, "");
    for cmd in [Cmd::ScrollDown, Cmd::ScrollUp, Cmd::Center] {
        assert_eq!(reader.on_cmd(cmd, ""), Did::Said(ALL_IN_VIEW), "{cmd:?}");
    }
}

#[test]
fn a_selection_to_the_last_paragraph_has_all_of_its_last_line() {
    let (mut screen, mut reader) = reading("a\nb\nc\nd\ne\nlast one");
    load(&mut screen, &mut reader, "");
    run(&mut reader, &[Cmd::Top, Cmd::Select, Cmd::NextBlock]);
    assert_eq!(reader.copied(), "a\nb\nc\nd\ne\nlast one");
}

#[test]
fn a_search_goes_to_the_newest_match_and_on_to_older_ones() {
    let (mut screen, mut reader) = reading(&many(900));

    reader.look_for("line 45");
    assert_eq!(load(&mut screen, &mut reader, "line 45"), None);
    assert_eq!(text_at_cursor(&reader), "line 459");

    assert_eq!(reader.on_cmd(Cmd::PreviousMatch, "line 45"), Did::Moved);
    assert_eq!(text_at_cursor(&reader), "line 458");
    reader.on_cmd(Cmd::NextMatch, "line 45");
    assert_eq!(text_at_cursor(&reader), "line 459");
    assert_eq!(
        reader.on_cmd(Cmd::NextMatch, "line 45"),
        Did::Said(NO_NEWER)
    );
}

#[test]
fn a_search_without_a_match_ends_with_the_oldest_line() {
    let (mut screen, mut reader) = reading(&many(900));

    reader.look_for("nowhere");

    let told = load(&mut screen, &mut reader, "nowhere");
    assert_eq!(told, Some(NO_OLDER));
    assert!(reader.goal.is_none());
    assert_eq!(text_at_cursor(&reader), "", "the cursor stays");
}

#[test]
fn a_selection_has_the_characters_between_its_ends() {
    let (_, mut reader) = reading("one two\na日b\nthree");
    reader.go_to(Place { line: 0, column: 4 });

    run(&mut reader, &[Cmd::Select, Cmd::MoveDown]);
    // The column 4 of the second line is behind its text.
    assert_eq!(reader.copied(), "two\na日b");
    run(&mut reader, &[Cmd::MoveLeft, Cmd::MoveLeft]);
    assert_eq!(reader.cursor().column, 1, "never inside of a character");
    assert_eq!(reader.copied(), "two\na日");
    assert_eq!(reader.selected_in(1), Some((0, 2)));

    run(&mut reader, &[Cmd::SelectLines]);
    assert_eq!(reader.copied(), "one two\na日b");
    run(&mut reader, &[Cmd::SelectLines]);
    assert!(!reader.has_selection());
    assert_eq!(reader.copied(), "a日b", "the line of the cursor");
}

/// Else a long command would break when it is pasted.
#[test]
fn a_line_that_was_wrapped_is_copied_as_one() {
    let long = "word ".repeat(12);
    let (_, mut reader) = reading(&format!("{long}end\nnext"));
    reader.go_to(Place::default());

    run(
        &mut reader,
        &[Cmd::SelectLines, Cmd::MoveDown, Cmd::MoveDown],
    );

    assert_eq!(reader.copied(), format!("{long}end\nnext"));
}

/// The last column stays free if a wide character doesn't fit into it.
#[test]
fn a_wrap_before_a_wide_character_adds_no_space() {
    let long = format!("{}日本", "x".repeat(39));
    let (_, mut reader) = reading(&long);
    reader.go_to(Place::default());

    run(&mut reader, &[Cmd::SelectLines, Cmd::MoveDown]);

    assert_eq!(reader.copied(), long);
}

#[test]
fn links_are_found_at_the_cursor() {
    let link = "see \x1b]8;;https://shop.example/a\x1b\\here\x1b]8;;\x1b\\ now";
    let (_, reader) = reading(link);

    let at = |column| reader.link_at(Place { line: 0, column });
    assert_eq!(at(3), None);
    assert_eq!(at(4).as_deref(), Some("https://shop.example/a"));
    assert_eq!(at(8), None);
    assert_eq!(reader.link_in(0).as_deref(), Some("https://shop.example/a"));
}
