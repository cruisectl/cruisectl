use super::readable::{contrast, of_index};
use super::schemes::SCHEMES;
use super::*;
use crate::terminal::Colors;
use crate::ui::sources;

const ENOUGH: f64 = 4.5;
const DEPTHS: [Depth; 2] = [Depth::Indexed, Depth::Full];

/// Such as `#ff8080`.
fn rgb(color: &str) -> Rgb {
    let digits = color.strip_prefix('#').expect("a color");
    let number = u32::from_str_radix(digits, 16).expect("a color");
    let [_, r, g, b] = number.to_be_bytes();
    Rgb(r, g, b)
}

/// What a terminal answers that has these colors.
fn answers(text: &str, ground: &str, hues: [&str; 6]) -> Colors {
    Colors {
        foreground: Some(rgb(text)),
        background: Some(rgb(ground)),
        cursor: None,
        indexed: (1..).zip(hues.map(rgb)).collect(),
    }
}

/// The color as this terminal shows it.
fn seen(color: Color, colors: &Colors) -> Rgb {
    let hue = |index: u8| colors.indexed[&index];
    match color {
        Color::Rgb(r, g, b) => Rgb(r, g, b),
        Color::Indexed(index) if index >= 16 => of_index(index),
        Color::Red => hue(1),
        Color::Green => hue(2),
        Color::Yellow => hue(3),
        Color::Magenta => hue(5),
        Color::Cyan => hue(6),
        other => panic!("nobody knows how {other:?} looks"),
    }
}

/// All styles for words and signs, by name.
fn of_words(theme: Theme) -> [(&'static str, Style); 7] {
    [
        ("dim", theme.dim()),
        ("here", theme.here()),
        ("good", theme.good()),
        ("active", theme.active()),
        ("warning", theme.warning()),
        ("danger", theme.danger()),
        ("typing", theme.typing()),
    ]
}

#[test]
fn everything_can_be_read_in_the_schemes_that_people_use() {
    for (name, text, ground, hues) in SCHEMES {
        let colors = answers(text, ground, hues);
        // Nothing gets clearer than the text that the user has chosen.
        let least = contrast(rgb(text), rgb(ground)).min(ENOUGH);
        for depth in DEPTHS {
            let theme = Theme::new(true).fitted(&colors, depth);
            for (what, style) in of_words(theme) {
                let color = seen(style.fg.expect("a color"), &colors);
                let found = contrast(color, rgb(ground));
                assert!(found >= least, "{name}, {depth:?}, {what}: {found:.2}");
            }
        }
    }
}

#[test]
fn the_cursor_in_the_text_of_a_program_can_be_read_too() {
    for (name, text, ground, hues) in SCHEMES {
        let colors = answers(text, ground, hues);
        let least = contrast(rgb(text), rgb(ground)).min(ENOUGH);
        for depth in DEPTHS {
            let style = Theme::new(true).fitted(&colors, depth).pointer();
            let [fg, bg] = [style.fg, style.bg].map(|x| seen(x.expect("a color"), &colors));
            assert!(contrast(fg, bg) >= least, "{name}, {depth:?}");
        }
    }
}

#[test]
fn what_matters_less_is_paler_than_the_text() {
    for (name, text, ground, hues) in SCHEMES {
        let of_text = contrast(rgb(text), rgb(ground));
        if of_text < 7.0 {
            continue;
        }
        let colors = answers(text, ground, hues);
        for depth in DEPTHS {
            let style = Theme::new(true).fitted(&colors, depth).dim();
            let found = contrast(seen(style.fg.expect("a color"), &colors), rgb(ground));
            assert!(found < of_text * 0.85, "{name}, {depth:?}: {found:.2}");
        }
    }
}

#[test]
fn lines_are_paler_than_words_but_can_be_seen() {
    for (name, text, ground, hues) in SCHEMES {
        let colors = answers(text, ground, hues);
        for depth in DEPTHS {
            let theme = Theme::new(true).fitted(&colors, depth);
            let of = |style: Style| {
                let color = seen(style.fg.expect("a color"), &colors);
                contrast(color, rgb(ground))
            };
            assert!(of(theme.line()) >= 3.0, "{name}, {depth:?}");
            assert!(of(theme.line()) < of(theme.dim()), "{name}, {depth:?}");
        }
    }
}

/// So it also changes with the colors of the terminal.
#[test]
fn a_color_that_can_be_read_stays_that_of_the_terminal() {
    let colors = answers(
        "#ffffff",
        "#000000",
        [
            "#ff8080", "#80ff80", "#ffff80", "#8080ff", "#ff80ff", "#80ffff",
        ],
    );
    for depth in DEPTHS {
        let theme = Theme::new(true).fitted(&colors, depth);
        assert_eq!(theme.warning(), Theme::new(true).warning(), "{depth:?}");
        assert_eq!(theme.danger(), Theme::new(true).danger(), "{depth:?}");
        assert_eq!(theme.good(), Theme::new(true).good(), "{depth:?}");
    }
}

/// The first 16 can look like anything.
#[test]
fn without_all_colors_only_those_with_a_fixed_look_are_used() {
    for (name, text, ground, hues) in SCHEMES {
        let colors = answers(text, ground, hues);
        let theme = Theme::new(true).fitted(&colors, Depth::Indexed);
        for (what, style) in of_words(theme) {
            let color = style.fg.expect("a color");
            let is_fixed = matches!(color, Color::Indexed(16..));
            let is_own = [Color::Red, Color::Green, Color::Magenta, Color::Cyan].contains(&color);
            assert!(is_fixed || is_own, "{name}, {what}: {color:?}");
        }
        let pointer = theme.pointer();
        for color in [pointer.fg, pointer.bg] {
            let is_fixed = matches!(color, Some(Color::Indexed(16..)));
            assert!(is_fixed, "{name}, the pointer: {color:?}");
        }
    }
}

#[test]
fn without_an_answer_the_colors_of_the_terminal_stay_as_they_are() {
    let whole = answers("#000000", "#ffffff", ["#ffff00"; 6]);
    let without = |change: fn(&mut Colors)| {
        let mut colors = whole.clone();
        change(&mut colors);
        colors
    };
    let usual = Theme::new(true);
    for colors in [
        Colors::default(),
        without(|colors| colors.foreground = None),
        without(|colors| colors.background = None),
    ] {
        assert_eq!(usual.fitted(&colors, Depth::Full), usual, "{colors:?}");
    }
    assert_eq!(usual.fitted(&whole, Depth::Sixteen), usual);
}

/// As tmux does. Its red could be any red, so only a fixed one is known to be readable.
#[test]
fn colors_that_the_terminal_does_not_tell_get_a_fixed_look() {
    for (name, text, ground, hues) in SCHEMES {
        let mut colors = answers(text, ground, hues);
        colors.indexed.clear();
        let least = contrast(rgb(text), rgb(ground)).min(ENOUGH);
        for depth in DEPTHS {
            let theme = Theme::new(true).fitted(&colors, depth);
            let fixed = |what: &str, color: Option<Color>| match color {
                Some(Color::Rgb(r, g, b)) => Rgb(r, g, b),
                Some(Color::Indexed(index @ 16..)) => of_index(index),
                other => panic!("{name}, {depth:?}, {what}: {other:?} isn't fixed"),
            };
            for (what, style) in of_words(theme) {
                let found = contrast(fixed(what, style.fg), rgb(ground));
                assert!(found >= least, "{name}, {depth:?}, {what}: {found:.2}");
            }
            let pointer = theme.pointer();
            let [fg, bg] = [pointer.fg, pointer.bg].map(|color| fixed("pointer", color));
            assert!(contrast(fg, bg) >= least, "{name}, {depth:?}, pointer");
        }
    }
}

/// Terminals draw dim text too pale to read on a light background, or as dark as the rest.
#[test]
fn only_lines_are_left_to_the_terminal_to_dim() {
    for theme in [Theme::new(true), Theme::new(false)] {
        assert_eq!(theme.line(), Style::new().dim());
        for (what, style) in of_words(theme) {
            assert!(!style.add_modifier.contains(Modifier::DIM), "{what}");
        }
    }
}

#[test]
fn without_colors_none_is_used_whatever_the_terminal_says() {
    let colors = answers("#000000", "#ffffff", ["#ffff00"; 6]);
    let theme = Theme::new(false).fitted(&colors, Depth::Full);

    assert_eq!(theme, Theme::new(false));
    let others = [theme.line(), theme.found(), theme.pointer(), theme.key()];
    for style in of_words(theme)
        .map(|(_, style)| style)
        .iter()
        .chain(&others)
    {
        assert_eq!((style.fg, style.bg), (None, None));
    }
}

#[test]
fn only_what_needs_you_or_is_broken_colors_its_words() {
    let theme = Theme::new(true);
    for (tone, sign, word) in [
        (Tone::Quiet, theme.dim(), theme.dim()),
        (Tone::Good, theme.good(), Style::new()),
        (Tone::Busy, theme.active(), Style::new()),
        (Tone::Ask, theme.warning(), theme.warning()),
        (Tone::Bad, theme.danger(), theme.danger()),
    ] {
        assert_eq!(theme.sign(tone), sign, "{tone:?}");
        assert_eq!(theme.word(tone), word, "{tone:?}");
    }
}

/// Otherwise nobody could change a look in one place, and a color that a screen chooses by
/// itself isn't made readable.
#[test]
fn no_screen_makes_a_color_by_itself() {
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "gray", "white",
    ];
    let kinds = ["", "light_", "dark_"];
    let colors = names
        .iter()
        .flat_map(|name| kinds.map(|kind| format!("{kind}{name}()")))
        .flat_map(|color| [format!(".{color}"), format!(".on_{color}")]);
    let others = ["Color::", "Modifier::", ".fg(", ".bg(", ".reversed()"];
    let own: Vec<String> = others.map(Into::into).into_iter().chain(colors).collect();
    // What is quiet is pale too, and only the theme knows how pale can still be read.
    let pale = ".dim()";
    sources::each(|name, code| {
        if name.contains("/theme") {
            return;
        }
        let code: String = code.split_whitespace().collect();
        for look in &own {
            let has_it = code.contains(look);
            assert!(!has_it, "{name} has {look}, give it a name in ui::theme");
        }
        for (at, _) in code.match_indices(pale) {
            let is_of_theme = code[..at].ends_with("theme");
            assert!(is_of_theme, "{name} has {pale}, take it from the theme");
        }
    });
}
