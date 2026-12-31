//! Styles from the terminal's own colors, so that they fit light and dark themes. If the
//! terminal tells how its colors look, those that can't be read get mixed with the color
//! of its text. A color never says anything that the text does not say too.

use ratatui::style::{Color, Modifier, Style};

use self::readable::{LINE, TEXT, nearest, of_index, quiet, readable, usual};
use crate::terminal::{self, Colors, Marks, Rgb, Underline};

mod readable;
#[cfg(test)]
mod schemes;
#[cfg(test)]
mod tests;

/// Which colors the terminal around us can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// Its own 16.
    Sixteen,
    /// Also the 240 that look the same everywhere.
    Indexed,
    /// All.
    Full,
}

/// What a sign says, which decides its color and that of the word beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Nothing to look at.
    Quiet,
    /// Done and fine.
    Good,
    /// Somebody or something is at work.
    Busy,
    /// Needs you.
    Ask,
    /// Failed, or can't be undone.
    Bad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// None if there should be no colors.
    colors: Option<Palette>,
    has_plain_signs: bool,
}

/// The color for each job. Without one, the terminal's own text is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Palette {
    quiet: Option<Color>,
    line: Option<Color>,
    here: Color,
    good: Color,
    busy: Color,
    ask: Color,
    bad: Color,
    /// Text and background.
    pointer: (Color, Color),
}

/// Not yellow for what needs you, which is too bright on light themes.
const SIXTEEN: Palette = Palette {
    quiet: None,
    line: None,
    here: Color::Green,
    good: Color::Green,
    busy: Color::Cyan,
    ask: Color::Magenta,
    bad: Color::Red,
    pointer: (Color::Black, Color::Yellow),
};

impl Default for Theme {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Theme {
    /// Without `colors` only bold, dim, underlined and reversed text is left.
    pub fn new(colors: bool) -> Self {
        Self {
            colors: colors.then_some(SIXTEEN),
            has_plain_signs: false,
        }
    }

    /// For a terminal that can't show our signs, see [`super::signs`].
    #[must_use]
    pub fn with_plain_signs(self, has_plain_signs: bool) -> Self {
        Self {
            has_plain_signs,
            ..self
        }
    }

    pub fn has_plain_signs(self) -> bool {
        self.has_plain_signs
    }

    /// Makes everything readable on the background of a terminal with these colors, as far
    /// as its own text is. Without its answer nothing changes. A color that is fine stays
    /// the terminal's own, so that it follows when the user changes the scheme. One that
    /// the terminal doesn't tell could be too pale, so it gets a fixed look: tmux tells
    /// only its text and background.
    #[must_use]
    pub fn fitted(self, colors: &Colors, depth: Depth) -> Self {
        let asked = (self.colors, colors.foreground, colors.background);
        let (Some(_), Some(text), Some(ground)) = asked else {
            return self;
        };
        if depth == Depth::Sixteen {
            return self;
        }
        let shown = |color: Rgb, ground, least| match depth {
            Depth::Full => rgb(color),
            Depth::Sixteen | Depth::Indexed => Color::Indexed(nearest(color, ground, least)),
        };
        let hue = |index: u8, own: Color| {
            let told = colors.indexed.get(&index).copied();
            let color = told.unwrap_or_else(|| usual(index));
            match (readable(color, text, ground), told) {
                (None, Some(_)) => own,
                (better, _) => shown(better.unwrap_or(color), ground, TEXT),
            }
        };
        // Its text has the color of the background, or the one most like it.
        let under = match depth {
            Depth::Full => ground,
            Depth::Sixteen | Depth::Indexed => of_index(nearest(ground, ground, 1.0)),
        };
        let yellow = colors.indexed.get(&3).copied();
        let yellow = yellow.unwrap_or_else(|| usual(3));
        let yellow = readable(yellow, text, under).unwrap_or(yellow);
        let pointer = (shown(under, under, 1.0), shown(yellow, under, TEXT));
        Self {
            colors: Some(Palette {
                quiet: Some(shown(quiet(text, ground, TEXT), ground, TEXT)),
                line: Some(shown(quiet(text, ground, LINE), ground, LINE)),
                here: hue(2, SIXTEEN.here),
                good: hue(2, SIXTEEN.good),
                busy: hue(6, SIXTEEN.busy),
                ask: hue(5, SIXTEEN.ask),
                bad: hue(1, SIXTEEN.bad),
                pointer,
            }),
            ..self
        }
    }

    /// A sign that says this.
    pub fn sign(self, tone: Tone) -> Style {
        match tone {
            Tone::Quiet => self.dim(),
            Tone::Good => self.good(),
            Tone::Busy => self.active(),
            Tone::Ask => self.warning(),
            Tone::Bad => self.danger(),
        }
    }

    /// The words beside such a sign. If they all had a color, none would stand out.
    pub fn word(self, tone: Tone) -> Style {
        match tone {
            Tone::Good | Tone::Busy => Style::new(),
            Tone::Quiet | Tone::Ask | Tone::Bad => self.sign(tone),
        }
    }

    /// Headings and names.
    pub fn title(self) -> Style {
        Style::new().bold()
    }

    /// A key to press, or the name of a thing.
    pub fn key(self) -> Style {
        Style::new().bold()
    }

    /// Hints, ages and whatever matters less. Never the terminal's dim text, which is too
    /// pale to read in many themes.
    pub fn dim(self) -> Style {
        self.color(|palette| palette.quiet)
    }

    /// Lines between things. A word in it needs a style of its own.
    pub fn line(self) -> Style {
        match self.colors.and_then(|palette| palette.line) {
            Some(color) => Style::new().fg(color),
            None => Style::new().dim(),
        }
    }

    /// The sign of the cursor, and what is in use.
    pub fn here(self) -> Style {
        self.color(|palette| Some(palette.here)).bold()
    }

    /// The name of a field in a form. The sign of the cursor stands before the one that has the
    /// keys.
    pub fn label(self, has_focus: bool) -> Style {
        if has_focus { self.here() } else { self.dim() }
    }

    /// A text in the row under the cursor. The sign of the cursor stands before it, and
    /// nothing in it is pale.
    pub fn chosen(self, style: Style) -> Style {
        let is_pale = style == self.dim();
        if is_pale { Style::new() } else { style }.bold()
    }

    /// The open tab of an item, or a choice in a menu or a form. For the name of a field, see
    /// [`Theme::label`].
    pub fn selected(self) -> Style {
        Style::new().bold().reversed()
    }

    /// The open screen. The brackets around it say the same.
    pub fn tab(self) -> Style {
        match self.colors {
            Some(_) => self.here(),
            None => self.selected(),
        }
    }

    /// Done and fine. Only for signs, see [`Theme::word`].
    pub fn good(self) -> Style {
        self.color(|palette| Some(palette.good))
    }

    /// At work. Only for signs, see [`Theme::word`].
    pub fn active(self) -> Style {
        self.color(|palette| Some(palette.busy))
    }

    /// What needs you.
    pub fn warning(self) -> Style {
        self.color(|palette| Some(palette.ask))
    }

    pub fn danger(self) -> Style {
        self.color(|palette| Some(palette.bad)).bold()
    }

    /// A few words that nobody may miss, such as `ENDED`.
    pub fn badge(self) -> Style {
        self.warning().bold().reversed()
    }

    /// The sign of a pane that the user has chosen for typing into several at once.
    pub fn together(self) -> Style {
        self.typing()
    }

    /// The sign that keys go to a program and not to us.
    pub fn typing(self) -> Style {
        self.here().reversed()
    }

    /// The cursor of the user in the text of a program, which can have any color.
    pub fn pointer(self) -> Style {
        let style = Style::new().remove_modifier(Modifier::REVERSED);
        match self.colors {
            Some(palette) => style.fg(palette.pointer.0).bg(palette.pointer.1),
            None => style.bold().underlined(),
        }
    }

    /// Text that a search has found.
    pub fn found(self) -> Style {
        match self.colors {
            Some(_) => Style::new().underlined().reversed(),
            None => Style::new().bold().underlined(),
        }
    }

    /// Rows that the user has selected. Their text keeps its colors.
    pub fn marked(self) -> Style {
        Style::new().reversed()
    }

    /// A text that stands in a line. The line can be pale, and a sign such as `NEEDS YOU` must
    /// not become that too.
    pub fn in_line(self, style: Style) -> Style {
        Style::new().fg(Color::Reset).not_dim().patch(style)
    }

    /// How a program wants its text to look.
    pub fn of_program(self, look: terminal::Style) -> Style {
        let marks = [
            (Marks::BOLD, Modifier::BOLD),
            (Marks::DIM, Modifier::DIM),
            (Marks::ITALIC, Modifier::ITALIC),
            (Marks::REVERSE, Modifier::REVERSED),
            (Marks::HIDDEN, Modifier::HIDDEN),
            (Marks::STRUCK, Modifier::CROSSED_OUT),
        ];
        let marks = marks.into_iter().filter(|(mark, _)| look.marks.has(*mark));
        let marks = marks.map(|(_, modifier)| modifier).collect::<Modifier>();
        let is_underlined = look.underline != Underline::None;
        let underline = if is_underlined {
            Modifier::UNDERLINED
        } else {
            Modifier::empty()
        };
        let style = Style::new().add_modifier(marks | underline);
        if self.colors.is_none() {
            return style;
        }
        let color = |color| match color {
            terminal::Color::Default => Color::Reset,
            terminal::Color::Indexed(index) => Color::Indexed(index),
            terminal::Color::Rgb(color) => rgb(color),
        };
        style.fg(color(look.foreground)).bg(color(look.background))
    }

    fn color(self, choose: impl Fn(Palette) -> Option<Color>) -> Style {
        let color = self.colors.and_then(choose);
        color.map_or(Style::new(), |color| Style::new().fg(color))
    }
}

fn rgb(Rgb(r, g, b): Rgb) -> Color {
    Color::Rgb(r, g, b)
}
