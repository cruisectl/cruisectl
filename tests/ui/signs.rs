//! Colors and signs on whole screens.

use cruisectl::domain::{Block, ItemRef, MergeState, StoryDetails};
use cruisectl::terminal::{Colors, Rgb};
use cruisectl::ui::app::App;
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::theme::{Depth, Theme};
use ratatui::buffer::{Buffer, Cell};
use ratatui::style::{Color, Modifier};

use super::detail_support::*;
use super::reading::{answer, at, loading, paragraph, reading, tick, whole};
use super::support::*;

const SCREENS: [&str; 7] = [
    ":work",
    ":board",
    ":backlog",
    ":pipelines",
    ":agents",
    ":log",
    ":queue",
];

/// Each list, and each tab of the first story in it.
fn screens(theme: Theme, mut check: impl FnMut(&str, &Ui)) {
    for screen in SCREENS {
        let app = App::new(KeyMap::default()).with_theme(theme);
        let mut ui = Ui::with(app);
        let data = Box::new(with_works(snapshot()));
        ui.app.on_message(cruisectl::protocol::ToUi::Snapshot(data));
        ui.command(screen);
        check(screen, &ui);
        ui.key(ENTER);
        for tab in ["1", "2", "3", "4", "5", "6"] {
            ui.keys(tab);
            ui.read();
            check(&format!("{screen}, tab {tab}"), &ui);
        }
    }
}

/// Black on white, with the colors of xterm.
pub fn on_white() -> Theme {
    let hues = [
        Rgb(0xcd, 0, 0),
        Rgb(0, 0xcd, 0),
        Rgb(0xcd, 0xcd, 0),
        Rgb(0, 0, 0xee),
        Rgb(0xcd, 0, 0xcd),
        Rgb(0, 0xcd, 0xcd),
    ];
    let colors = Colors {
        foreground: Some(Rgb(0, 0, 0)),
        background: Some(Rgb(255, 255, 255)),
        cursor: None,
        indexed: (1..).zip(hues).collect(),
    };
    Theme::new(true).fitted(&colors, Depth::Full)
}

#[test]
fn a_simple_terminal_gets_only_signs_that_it_can_show() {
    screens(Theme::new(true).with_plain_signs(true), |name, ui| {
        let text = ui.text();
        let odd: Vec<char> = text.chars().filter(|c| !c.is_ascii()).collect();
        assert!(odd.is_empty(), "{name}: {odd:?}\n{text}");
    });
}

#[test]
fn the_words_are_the_same_with_and_without_colors() {
    let mut texts = Vec::new();
    screens(Theme::new(true), |name, ui| {
        texts.push((name.to_string(), ui.text()));
    });
    let mut others = texts.into_iter();
    screens(Theme::new(false), |name, ui| {
        let (other, text) = others.next().expect("as many screens");
        assert_eq!((name, ui.text()), (&*other, text));
    });
}

#[test]
fn a_list_from_jira_has_plain_dots_in_a_simple_terminal() {
    let mut ui = reading(whole(142));
    assert!(ui.shows("• never on"), "{}", ui.text());
    ui.app = ui.app.with_theme(Theme::new(true).with_plain_signs(true));

    let text = ui.text();
    assert!(text.contains("- never on `4xx`"), "{text}");
    assert!(text.is_ascii(), "{text}");
}

/// Else a screen full of fine things looks as if it asks for something. The color of what is
/// fine is also that of the row in use, but there it is bold.
#[test]
fn what_is_fine_or_at_work_colors_only_its_sign() {
    let theme = on_white();
    let mut signs = 0;
    let mut check = |name: &str, ui: &Ui| {
        let buffer = ui.buffer();
        for row in buffer.area.rows() {
            let cells = || row.positions().map(|at| &buffer[at]);
            let text: String = cells().map(Cell::symbol).collect();
            let is_diff =
                ["tab 4", "tab 5"].iter().any(|tab| name.ends_with(tab)) && text.contains('+');
            for cell in cells().filter(|cell| cell.symbol() != " ") {
                let is_bold = cell.modifier.contains(Modifier::BOLD);
                let is_good = Some(cell.fg) == theme.good().fg && !is_bold && !is_diff;
                let is_busy = Some(cell.fg) == theme.active().fg;
                assert!(!is_good || cell.symbol() == "✓", "{name}: {text}");
                assert!(!is_busy || cell.symbol() == "●", "{name}: {text}");
                signs += usize::from(is_good || is_busy);
            }
        }
    };
    screens(theme, &mut check);
    for story in snapshot().stories {
        let mut ui = in_colors(detail(snapshot(), ItemRef::Story(story.key.clone())));
        ui.size = (160, 60);
        for tab in ["1", "4", "5", "6"] {
            ui.keys(tab);
            ui.read();
            check(&format!("{}, tab {tab}", story.key), &ui);
        }
    }
    let mut ui = in_colors(Ui::demo());
    ui.size = (160, 60);
    ui.command(":board");
    check("the whole board", &ui);
    assert!(signs > 40, "{signs}");
}

/// The color and the marks of the first cell of this text.
pub fn look_of(ui: &Ui, text: &str) -> (Option<Color>, Modifier) {
    let cell = &ui.buffer()[ui.place_of(text)];
    (Some(cell.fg), cell.modifier)
}

pub fn in_colors(mut ui: Ui) -> Ui {
    ui.app = ui.app.with_theme(on_white());
    ui
}

#[test]
fn the_head_colors_only_what_needs_you() {
    let ui = in_colors(Ui::demo());
    let theme = on_white();
    let text = Some(Color::Reset);

    assert_eq!(
        look_of(&ui, "need you"),
        (theme.warning().fg, Modifier::BOLD)
    );
    assert_eq!(look_of(&ui, "working"), (text, Modifier::empty()));
    assert_eq!(look_of(&ui, "waiting"), (theme.dim().fg, Modifier::empty()));
    let line = ui.buffer()[ui.place_of("───")].clone();
    assert_eq!((line.symbol(), Some(line.fg)), ("─", theme.line().fg));
}

#[test]
fn what_stands_at_the_right_does_not_color_the_rest_of_its_row() {
    let mut ui = in_colors(Ui::demo());
    ui.size = (160, 45);
    ui.command(":board");
    // The open one has the color of what is in use.
    let name = (Some(Color::Reset), Modifier::empty());
    for column in ["In Progress", "In Review", "Done"] {
        assert_eq!(look_of(&ui, column), name, "{column}");
    }

    let mut ui = in_colors(loading(142));
    answer(&mut ui, 1, 142, Ok(whole(142)));
    let before = look_of(&ui, "2 Story");
    tick(&mut ui, at(30));
    assert!(ui.shows("Updating..."), "{}", ui.text());
    assert_eq!(look_of(&ui, "2 Story"), before);
}

#[test]
fn a_field_with_a_sign_colors_it_as_its_state_says() {
    let theme = on_white();
    let mut ui = in_colors(detail(snapshot(), story(139)));
    ui.keys("1");
    ui.read();
    ui.size = (100, 45);
    let quiet = (theme.dim().fg, Modifier::empty());
    assert_eq!(look_of(&ui, "~ Not proven"), quiet, "{}", ui.text());
    assert_eq!(look_of(&ui, "Not proven"), quiet);

    let ready = with(|s| pr_in(s, 88).merge = MergeState::Ready);
    let mut ui = in_colors(detail(ready, story(142)));
    ui.size = (100, 45);
    let good = (theme.good().fg, Modifier::empty());
    let text = (Some(Color::Reset), Modifier::empty());
    for state in ["Clean", "GitHub would merge this"] {
        assert_eq!(look_of(&ui, &format!("✓ {state}")), good, "{}", ui.text());
        assert_eq!(look_of(&ui, state), text, "{state}");
    }
}

#[test]
fn a_panel_of_success_has_a_green_sign_before_its_name() {
    let ui = in_colors(reading(StoryDetails {
        description: vec![Block::Panel {
            kind: "success".into(),
            blocks: vec![paragraph("It works.")],
        }],
        ..whole(142)
    }));
    assert_eq!(
        look_of(&ui, "✓ Success"),
        (on_white().good().fg, Modifier::BOLD)
    );
    assert_eq!(
        look_of(&ui, "Success"),
        (Some(Color::Reset), Modifier::BOLD)
    );
}

#[test]
fn a_match_and_a_selection_keep_the_color_of_the_text() {
    let mut ui = in_colors(detail(snapshot(), story(142)));
    ui.keys("4");
    ui.read();
    ui.keys("/attempt");
    ui.key(ENTER);
    let places = ui.places_of("attempt");
    let buffer = ui.buffer();
    let is_marked = |at: &&(u16, u16)| buffer[**at].modifier.contains(Modifier::REVERSED);
    let at = places.iter().find(is_marked).expect("a match");
    let look = Modifier::REVERSED | Modifier::UNDERLINED;
    assert!(buffer[*at].modifier.contains(look));
    assert_eq!(buffer[*at].bg, Color::Reset);

    let mut ui = in_colors(Ui::demo());
    ui.command(":backlog");
    ui.keys("vjv");
    let selected = (Some(Color::Reset), Modifier::BOLD);
    assert_eq!(look_of(&ui, "2 selected"), selected);
}

/// What the terminal dims can't be read on a light background, or is as dark as the rest.
#[test]
fn no_word_is_left_to_the_terminal_to_dim() {
    let is_line = |symbol: &str| "│┃─━┼ >".contains(symbol);
    let check = |name: &str, buffer: &Buffer| {
        for cell in &buffer.content {
            let is_dim = cell.modifier.contains(Modifier::DIM);
            assert!(!is_dim || is_line(cell.symbol()), "{name}: {cell:?}");
        }
    };
    for theme in [Theme::new(true), Theme::new(false)] {
        screens(theme, |name, ui| check(name, &ui.buffer()));
    }
}

#[test]
fn once_the_terminal_tells_its_colors_none_too_pale_is_left() {
    let mut mixed = 0;
    screens(on_white(), |name, ui| {
        for cell in &ui.buffer().content {
            let is_fine = matches!(
                cell.fg,
                Color::Reset | Color::Red | Color::Magenta | Color::Rgb(..)
            );
            assert!(is_fine, "{name}: {cell:?}");
            assert!(!cell.modifier.contains(Modifier::DIM), "{name}: {cell:?}");
            mixed += usize::from(matches!(cell.fg, Color::Rgb(..)));
        }
    });
    assert!(mixed > 1000, "{mixed}");
}
