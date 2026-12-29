//! What Vim users type after `:` out of habit. It works, or they hear what to do instead.
//! Nothing offers these words, because each one has a better name here.

use super::{Cmd, PaneCmd, name_in};

/// What a word of Vim does here, if no command of ours does the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimWord {
    /// Counted from 1. `None` is the last one.
    Line(Option<usize>),
    /// Under this name, if there is one.
    Save(Option<String>),
    /// Closes what is on top, but never ends the program.
    Close,
    EndFilter,
    /// An action stands there as `{action}`, for its key.
    Hint(&'static str),
}

/// The command that does the same.
pub(super) fn command(input: &str) -> Option<Cmd> {
    let name = name_in(input);
    let name = name.strip_suffix('!').unwrap_or(&name);
    let cmd = match name {
        "q" | "wq" | "x" | "xit" => Cmd::Close,
        "qa" | "qall" | "quit" | "quita" | "quitall" | "wqa" | "wqall" | "xa" | "xall" | "exit" => {
            Cmd::Quit
        }
        "h" => Cmd::Help,
        "e" | "edit" => Cmd::Edit,
        "u" | "undo" => Cmd::Undo,
        "term" | "terminal" => Cmd::Shell,
        "vsp" => Cmd::Pane(PaneCmd::Split(super::Flow::Row)),
        "tabnew" => Cmd::Pane(PaneCmd::NewTab),
        "tabn" | "tabnext" => Cmd::Pane(PaneCmd::NextTab),
        "tabp" | "tabprevious" => Cmd::Pane(PaneCmd::PreviousTab),
        // Vim takes the start of it too.
        start if start.len() > 3 && "tabedit".starts_with(start) => Cmd::Pane(PaneCmd::NewTab),
        _ => return None,
    };
    Some(cmd)
}

/// `None` if this isn't a word of Vim, or [`command`] knows it.
pub fn read(input: &str) -> Option<VimWord> {
    let name = name_in(input);
    if name == "$" {
        return Some(VimWord::Line(None));
    }
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_digit()) {
        // No list has as many lines as a number that is too large for us.
        return Some(VimWord::Line(name.parse().ok()));
    }
    if name.starts_with('!') {
        return Some(VimWord::Hint("Open a :shell to run other programs."));
    }
    if is_replacement(&name) {
        return Some(VimWord::Hint(
            "Nothing can be replaced from here. Press {edit} on a text to change it.",
        ));
    }
    let (word, rest) = match name.split_once(' ') {
        Some((word, rest)) => (word, Some(rest)),
        None => (name.as_str(), None),
    };
    Some(match word.strip_suffix('!').unwrap_or(word) {
        "w" | "write" | "wa" | "wall" | "up" | "update" => {
            VimWord::Save(rest.map(|_| file_in(input)))
        }
        "clo" | "close" | "bd" | "bdelete" | "bw" | "bwipeout" | "hide" => VimWord::Close,
        "noh" | "nohlsearch" => VimWord::EndFilter,
        "h" | "help" => VimWord::Hint("Press {help} to see all keys."),
        "e" | "edit" => VimWord::Hint("Go to a story and press {edit} to change it."),
        "r" | "read" => VimWord::Hint("Files can't be read in here."),
        "red" | "redo" => VimWord::Hint("There is no redo. Do it again instead."),
        "on" | "only" => {
            VimWord::Hint("Press {full_screen} to see only one pane, and again to go back.")
        }
        "b" | "buffer" | "buffers" | "ls" | "files" | "bn" | "bnext" | "bp" | "bprevious" => {
            VimWord::Hint("Each screen opens by its name, such as :board.")
        }
        "se" | "set" | "map" | "nmap" | "noremap" | "nnoremap" | "colo" | "colorscheme"
        | "syntax" => VimWord::Hint("Keys and all the rest are in your :settings."),
        _ => return None,
    })
}

/// As typed, also with several spaces in it.
fn file_in(input: &str) -> String {
    let input = input.trim_start_matches([':', ' ']).trim_end();
    let name = input.split_once(char::is_whitespace);
    name.map_or(String::new(), |(_, name)| name.trim_start().into())
}

/// Such as `s/old/new/`, `%s#old#new#g` or `3,7s/old/new/`.
fn is_replacement(name: &str) -> bool {
    let name = name.trim_start_matches(|c: char| c.is_ascii_digit() || "%.,$'<>".contains(c));
    let after = name.strip_prefix('s');
    after.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '#', '|', ',', '@']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_name() {
        for (typed, name) in [
            (":w week.md", "week.md"),
            (": w  my  week.md ", "my  week.md"),
            (":w! week.md", "week.md"),
        ] {
            assert_eq!(
                read(typed),
                Some(VimWord::Save(Some(name.into()))),
                "{typed}"
            );
        }
        assert_eq!(read(":w"), Some(VimWord::Save(None)));
    }

    #[test]
    fn replacing_is_told_from_other_words() {
        for typed in [":s", ":s/a/b", ":%s/a/b/g", ":3,7s#a#b#", ":'<,'>s/a/b/"] {
            assert!(matches!(read(typed), Some(VimWord::Hint(_))), "{typed}");
        }
        for typed in [":sy", ":sprint", ":shell", ":stop"] {
            assert_eq!(read(typed), None, "{typed}");
        }
    }

    #[test]
    fn the_start_of_a_long_word_is_enough_for_a_new_tab() {
        let tab = Some(Cmd::Pane(PaneCmd::NewTab));
        for length in 4..="tabedit".len() {
            assert_eq!(command(&"tabedit"[..length]), tab, "{length}");
        }
        assert_eq!(command("tab"), None);
    }

    /// `:edit PAY-1` must not change the story that happens to be chosen.
    #[test]
    fn a_word_with_something_behind_it_runs_nothing() {
        for typed in [":edit PAY-1", ":q all", ":undo 3", ":tabnew x"] {
            assert_eq!(command(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_word_of_vim_never_hides_a_command_of_ours() {
        for ours in super::super::COMMANDS {
            for name in ours.names {
                assert_eq!(command(name).unwrap_or(ours.cmd), ours.cmd, "{name}");
                let read = read(name);
                assert!(matches!(read, None | Some(VimWord::Hint(_))), "{name}");
            }
        }
    }
}
