//! Colors and signs on whole screens.

use cruisectl::terminal::{Colors, Rgb};
use cruisectl::ui::app::App;
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::theme::{Depth, Theme};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

use super::support::*;

const SCREENS: [&str; 6] = [
    ":work",
    ":board",
    ":backlog",
    ":pipelines",
    ":agents",
    ":log",
];

/// Each list, and each tab of the first story in it.
fn screens(theme: Theme, mut check: impl FnMut(&str, &Ui)) {
    for screen in SCREENS {
        let app = App::new(KeyMap::default()).with_theme(theme);
        let mut ui = Ui::with(app);
        let data = Box::new(snapshot());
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
