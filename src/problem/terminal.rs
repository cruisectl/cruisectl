//! The terminal that the report is made in, by its variables.

use super::{Part, Sources, Words, known};

pub(super) const TITLE: &str = "Terminal";

const TERMS: [&str; 22] = [
    "alacritty",
    "dumb",
    "foot",
    "foot-extra",
    "konsole",
    "konsole-256color",
    "linux",
    "rxvt-unicode",
    "rxvt-unicode-256color",
    "screen",
    "screen-256color",
    "st-256color",
    "tmux",
    "tmux-256color",
    "vt100",
    "vt220",
    "vte-256color",
    "wezterm",
    "xterm",
    "xterm-256color",
    "xterm-ghostty",
    "xterm-kitty",
];
const PROGRAMS: [&str; 10] = [
    "Apple_Terminal",
    "Hyper",
    "WarpTerminal",
    "WezTerm",
    "ghostty",
    "iTerm.app",
    "rio",
    "tmux",
    "vscode",
    "zed",
];
/// What some terminals set for the programs in them.
const SIGNS: [(&str, &str); 5] = [
    ("KITTY_WINDOW_ID", "kitty"),
    ("KONSOLE_VERSION", "Konsole"),
    ("VTE_VERSION", "VTE such as GNOME Terminal"),
    ("WT_SESSION", "Windows Terminal"),
    ("ALACRITTY_WINDOW_ID", "Alacritty"),
];
const AROUND: [(&str, &str); 4] = [
    ("TMUX", "tmux"),
    ("STY", "screen"),
    ("ZELLIJ", "Zellij"),
    ("SSH_CONNECTION", "SSH"),
];

pub(super) fn part(sources: &Sources) -> Part {
    let mut part = Part::new(TITLE);
    let set = |name: &str| (sources.variables)(name).filter(|value| !value.is_empty());
    let name = |variable, list| set(variable).map_or("not set", |value| known(&value, list));
    part.say("TERM", name("TERM", &TERMS));
    part.say("TERM_PROGRAM", name("TERM_PROGRAM", &PROGRAMS));
    let found = |signs: &[(&str, &'static str)]| {
        let signs = signs.iter().filter(|(variable, _)| set(variable).is_some());
        let names: Vec<Words> = signs.map(|(_, name)| (*name).into()).collect();
        if names.is_empty() {
            return "none that we know".into();
        }
        Words::list(&names)
    };
    part.say("Signs of", found(&SIGNS));
    part.say("Inside of", found(&AROUND));
    let size = sources.size.map_or("not known".into(), |(columns, rows)| {
        Words::of(&[&columns, &"x", &rows])
    });
    part.say("Size", size);
    let language = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(set);
    let is_utf8 = language.is_some_and(|language| {
        let language = language.to_ascii_lowercase();
        language.contains("utf-8") || language.contains("utf8")
    });
    part.say("UTF-8", Words::yes_or_no(is_utf8));
    let colors = set("COLORTERM");
    let has_all = colors.is_some_and(|colors| colors == "truecolor" || colors == "24bit");
    part.say("All colors", Words::yes_or_no(has_all));
    part
}

#[cfg(test)]
mod tests {
    use super::super::tests::sources_with;
    use super::*;

    fn lines(variables: &[(&str, &str)], size: Option<(u16, u16)>) -> Vec<String> {
        let mut sources = sources_with(variables);
        sources.size = size;
        let part = part(&sources);
        part.lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_terminal_is_told_by_what_we_know() {
        let variables = [
            ("TERM", "tmux-256color"),
            ("TERM_PROGRAM", "ghostty"),
            ("COLORTERM", "truecolor"),
            ("KITTY_WINDOW_ID", "1"),
            ("VTE_VERSION", "7600"),
            ("TMUX", "/tmp/secret"),
            ("SSH_CONNECTION", "secret"),
            ("LC_ALL", ""),
            ("LANG", "de_CH.utf8"),
        ];
        assert_eq!(
            lines(&variables, Some((80, 24))),
            [
                "TERM: tmux-256color",
                "TERM_PROGRAM: ghostty",
                "Signs of: kitty, VTE such as GNOME Terminal",
                "Inside of: tmux, SSH",
                "Size: 80x24",
                "UTF-8: yes",
                "All colors: yes",
            ]
        );
    }

    #[test]
    fn what_is_not_set_or_not_known_is_said() {
        assert_eq!(
            lines(&[], None),
            [
                "TERM: not set",
                "TERM_PROGRAM: not set",
                "Signs of: none that we know",
                "Inside of: none that we know",
                "Size: not known",
                "UTF-8: no",
                "All colors: no",
            ]
        );
        let odd = [
            ("TERM", "secret"),
            ("TERM_PROGRAM", "secret"),
            // The first one that is set counts.
            ("LC_ALL", "C"),
            ("LANG", "en_US.UTF-8"),
        ];
        let lines = lines(&odd, None);
        assert_eq!(lines[0], "TERM: another one");
        assert_eq!(lines[1], "TERM_PROGRAM: another one");
        assert_eq!(lines[5], "UTF-8: no");
    }
}
