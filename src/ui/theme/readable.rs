//! Makes colors readable on a background, by mixing them with that of the text.

use crate::terminal::Rgb;

/// The least contrast of text, as WCAG 2 asks for it.
pub const TEXT: f64 = 4.5;
/// The least contrast of lines that show where something ends.
pub const LINE: f64 = 3.0;

/// From 1 for the same brightness to 21 for black on white, as WCAG 2 defines it.
pub fn contrast(one: Rgb, other: Rgb) -> f64 {
    let [one, other] = [one, other].map(luminance);
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn luminance(Rgb(r, g, b): Rgb) -> f64 {
    let [r, g, b] = [r, g, b].map(|part| {
        let part = f64::from(part) / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// `percent` of the first color, the rest is the other one.
fn mixed(one: Rgb, other: Rgb, percent: u32) -> Rgb {
    let part = |one: u8, other: u8| {
        let sum = u32::from(one) * percent + u32::from(other) * (100 - percent);
        u8::try_from((sum + 50) / 100).unwrap_or(u8::MAX)
    };
    Rgb(
        part(one.0, other.0),
        part(one.1, other.1),
        part(one.2, other.2),
    )
}

/// With as little of the color of the text as it needs. `None` if it needs nothing.
pub fn readable(color: Rgb, text: Rgb, ground: Rgb) -> Option<Rgb> {
    if contrast(color, ground) >= TEXT {
        return None;
    }
    let mut steps = (5..100).step_by(5).map(|part| mixed(text, color, part));
    let enough = steps.find(|mixed| contrast(*mixed, ground) >= TEXT);
    Some(enough.unwrap_or(text))
}

/// The palest mix of text and background that has this contrast.
pub fn quiet(text: Rgb, ground: Rgb, least: f64) -> Rgb {
    let mut steps = (30..100).step_by(2).map(|part| mixed(text, ground, part));
    let enough = steps.find(|mixed| contrast(*mixed, ground) >= least);
    enough.unwrap_or(text)
}

/// The most similar one of the 240 colors that look the same in every terminal, among
/// those that are as readable.
pub fn nearest(color: Rgb, ground: Rgb, least: f64) -> u8 {
    let least = contrast(color, ground).min(least);
    let distance = |index: &u8| {
        let Rgb(r, g, b) = of_index(*index);
        let parts = [(r, color.0), (g, color.1), (b, color.2)];
        let parts = parts.map(|(one, other)| u32::from(one.abs_diff(other)).pow(2));
        parts.iter().sum::<u32>()
    };
    let all = (16..=u8::MAX).filter(|index| contrast(of_index(*index), ground) >= least);
    // White or black always has enough.
    all.min_by_key(distance).unwrap_or(16)
}

/// How xterm draws the first 7 colors, for a terminal that doesn't tell.
const XTERM: [Rgb; 7] = [
    Rgb(0, 0, 0),
    Rgb(205, 0, 0),
    Rgb(0, 205, 0),
    Rgb(205, 205, 0),
    Rgb(0, 0, 238),
    Rgb(205, 0, 205),
    Rgb(0, 205, 205),
];

/// The usual look of red (1), green, yellow, blue, magenta or cyan (6).
pub fn usual(index: u8) -> Rgb {
    XTERM[usize::from(index) % XTERM.len()]
}

/// How a color from 16 on looks: a cube of 6 by 6 by 6, then shades of gray.
pub fn of_index(index: u8) -> Rgb {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |index: u8| LEVELS[usize::from(index % 6)];
    match index.saturating_sub(16) {
        gray @ 216.. => {
            let level = 8 + 10 * (gray - 216);
            Rgb(level, level, level)
        }
        index => Rgb(level(index / 36), level(index / 6), level(index)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = Rgb(255, 255, 255);
    const BLACK: Rgb = Rgb(0, 0, 0);

    #[test]
    fn contrast_is_that_of_wcag() {
        let near = |one, other, wanted: f64| (contrast(one, other) - wanted).abs() < 0.01;
        assert!(near(WHITE, BLACK, 21.0) && near(BLACK, WHITE, 21.0));
        assert!(near(WHITE, WHITE, 1.0));
        assert!(near(Rgb(0x77, 0x77, 0x77), WHITE, 4.48));
        assert!(near(Rgb(255, 0, 0), WHITE, 4.0));
    }

    #[test]
    fn a_color_keeps_as_much_of_its_hue_as_it_can() {
        assert_eq!(readable(Rgb(170, 0, 0), BLACK, WHITE), None);
        let Rgb(r, g, b) = readable(Rgb(255, 0, 255), BLACK, WHITE).expect("too pale");
        assert!(r > 200 && g == 0 && b == r, "{r} {g} {b}");
    }

    #[test]
    fn nothing_gets_clearer_than_the_text() {
        let gray = Rgb(0xaa, 0xaa, 0xaa);
        assert_eq!(readable(Rgb(255, 255, 0), gray, WHITE), Some(gray));
        assert_eq!(quiet(gray, WHITE, TEXT), gray);
    }

    #[test]
    fn the_fixed_colors_are_those_of_xterm() {
        assert_eq!(of_index(16), BLACK);
        assert_eq!(of_index(110), Rgb(135, 175, 215));
        assert_eq!(of_index(231), WHITE);
        assert_eq!(of_index(232), Rgb(8, 8, 8));
        assert_eq!(of_index(255), Rgb(238, 238, 238));
    }
}
