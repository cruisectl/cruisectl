//! Which colors and signs fit the terminal around us, from the variables of the
//! environment and its own answers.

use crate::terminal::Colors;
use crate::ui::theme::{Depth, Theme};

/// Terminals that show all colors but don't say so over SSH, where only `TERM` arrives.
const ALL_COLORS: [&str; 6] = [
    "alacritty",
    "contour",
    "foot",
    "xterm-ghostty",
    "xterm-kitty",
    "wezterm",
];

/// `variable` gives the value of a variable, and `colors` are the answers of the terminal.
pub fn theme(variable: impl Fn(&str) -> Option<String>, colors: &Colors) -> Theme {
    // An empty value doesn't count, see <https://no-color.org> and the manual of `locale`.
    let set = |name: &str| variable(name).filter(|value| !value.is_empty());
    let term = set("TERM").unwrap_or_default();
    let has_colors = set("NO_COLOR").is_none() && term != "dumb";
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(set);
    // Without any, nobody knows, and nearly every terminal can show them.
    let is_simple = locale.is_some_and(|locale| !has_utf8(&locale));
    let depth = depth(&term, set("COLORTERM").as_deref());
    Theme::new(has_colors)
        .with_plain_signs(is_simple || matches!(&*term, "linux" | "dumb"))
        .fitted(colors, depth)
}

/// Whether an `Esc` and a letter soon after it can arrive as `Alt` with that letter. tmux and
/// GNU Screen wait a moment after an `Esc`, as more of a key could follow. A slow connection
/// can bring both at once.
pub fn joins_escape(variable: impl Fn(&str) -> Option<String>) -> bool {
    let term = variable("TERM").unwrap_or_default();
    // From a tmux or Screen at the other end of SSH, only `TERM` arrives.
    let is_inside = |name: &str| variable(name).is_some_and(|value| !value.is_empty());
    is_over_ssh(&variable)
        || ["TMUX", "STY"].into_iter().any(is_inside)
        || ["tmux", "screen"].iter().any(|name| term.starts_with(name))
}

/// Whether the user sits at another computer.
pub fn is_over_ssh(variable: impl Fn(&str) -> Option<String>) -> bool {
    let is_set = |name: &str| variable(name).is_some_and(|value| !value.is_empty());
    ["SSH_TTY", "SSH_CONNECTION"].into_iter().any(is_set)
}

/// Such as `de_CH.UTF-8`, `C.utf8` or only `UTF-8` on a Mac.
fn has_utf8(locale: &str) -> bool {
    let locale = locale.to_ascii_lowercase();
    locale.contains("utf-8") || locale.contains("utf8")
}

fn depth(term: &str, color_term: Option<&str>) -> Depth {
    // GNU Screen keeps the variable of the terminal around it, but takes no such colors.
    let is_screen = term.starts_with("screen");
    let says_all = matches!(color_term, Some("truecolor" | "24bit"));
    let has_all = says_all || ALL_COLORS.contains(&term) || term.ends_with("-direct");
    if has_all && !is_screen {
        Depth::Full
    } else if term.contains("256color") {
        Depth::Indexed
    } else {
        Depth::Sixteen
    }
}

#[cfg(test)]
mod tests {
    use ratatui::style::{Color, Style};

    use super::*;
    use crate::terminal::Rgb;

    /// Black on white, so that every color of ours needs another one there.
    fn white() -> Colors {
        Colors {
            foreground: Some(Rgb(0, 0, 0)),
            background: Some(Rgb(255, 255, 255)),
            ..Colors::default()
        }
    }

    fn with(variables: &[(&str, &str)]) -> Theme {
        let variable = |name: &str| {
            let found = variables.iter().find(|(other, _)| *other == name);
            found.map(|(_, value)| (*value).to_string())
        };
        theme(variable, &white())
    }

    #[test]
    fn no_color_turns_colors_off() {
        let plain = |variables: &[(&str, &str)]| with(variables).good() == Style::new();

        assert!(plain(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")]));
        assert!(plain(&[("TERM", "dumb")]));
        assert!(!plain(&[]));
        assert!(!plain(&[("NO_COLOR", "")]), "empty counts as not set");
    }

    #[test]
    fn inside_of_tmux_and_screen_and_over_ssh_an_escape_can_join_the_next_key() {
        let joins = |name: &'static str, value: &'static str| {
            joins_escape(|other| (other == name).then(|| value.to_string()))
        };
        assert!(joins("TMUX", "/run/tmux/1") && joins("STY", "1.pts"));
        assert!(joins("TERM", "tmux-256color") && joins("TERM", "screen.xterm"));
        assert!(joins("SSH_TTY", "/dev/pts/1") && joins("SSH_CONNECTION", "::1 1 ::1 22"));
        assert!(!joins("TERM", "xterm-256color") && !joins("TMUX", "") && !joins("SSH_TTY", ""));
    }

    #[test]
    fn colors_that_a_terminal_does_not_know_are_never_sent() {
        let gray = |variables: &[(&str, &str)]| with(variables).dim().fg;
        let term = |term| gray(&[("TERM", term)]);

        for all in ["xterm-kitty", "foot", "alacritty", "xterm-direct"] {
            assert!(matches!(term(all), Some(Color::Rgb(..))), "{all}");
        }
        for some in ["xterm-256color", "tmux-256color", "screen-256color"] {
            assert!(matches!(term(some), Some(Color::Indexed(16..))), "{some}");
        }
        for few in ["xterm", "linux", "screen", "vt100"] {
            assert_eq!(term(few), None, "{few}");
        }
        assert_eq!(gray(&[]), None);
        for value in ["truecolor", "24bit"] {
            let seen = |term| gray(&[("TERM", term), ("COLORTERM", value)]);
            assert!(matches!(seen("xterm-256color"), Some(Color::Rgb(..))));
            let of_screen = seen("screen.xterm-256color");
            assert!(
                matches!(of_screen, Some(Color::Indexed(_))),
                "{of_screen:?}"
            );
        }
    }

    #[test]
    fn plain_signs_are_for_terminals_that_lack_the_others() {
        let plain = |variables: &[(&str, &str)]| with(variables).has_plain_signs();

        assert!(plain(&[("TERM", "linux"), ("LANG", "de_CH.UTF-8")]));
        assert!(plain(&[("TERM", "dumb")]));
        for locale in ["C", "POSIX", "de_CH.ISO-8859-1", "en_US"] {
            assert!(plain(&[("LANG", locale)]), "{locale}");
        }
        for locale in ["de_CH.UTF-8", "C.utf8", "UTF-8"] {
            assert!(!plain(&[("LANG", locale)]), "{locale}");
        }
        assert!(!plain(&[]), "nobody knows");
    }

    /// The order of the C library.
    #[test]
    fn the_strongest_variable_of_the_language_counts() {
        let plain = |variables: &[(&str, &str)]| with(variables).has_plain_signs();
        let (utf8, c) = ("C.UTF-8", "C");

        assert!(!plain(&[("LC_ALL", utf8), ("LC_CTYPE", c), ("LANG", c)]));
        assert!(!plain(&[("LC_CTYPE", utf8), ("LANG", c)]));
        assert!(plain(&[("LC_CTYPE", c), ("LANG", utf8)]));
        assert!(!plain(&[("LC_ALL", ""), ("LANG", utf8)]));
    }
}
