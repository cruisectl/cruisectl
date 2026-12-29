//! What Vim users type after `:` out of habit. It works, or they hear what to do instead.
//! Nothing offers these words, because each one has a better name here.

use super::{Cmd, PaneCmd, name_in};

/// What a word of Vim does here, if no command of ours does the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimWord {
    /// Counted from 1. `None` is the last one.
    Line(Option<usize>),
    /// So many lines further down.
    Down(usize),
    Up(usize),
    /// Under this name, if there is one.
    Save(Option<String>),
    /// This command, unless something here has to be saved first.
    SaveAnd(Cmd),
    /// Closes what is on top, but never ends the program.
    Close,
    EndFilter,
    /// An action stands there as `{action}`, for its key.
    Hint(&'static str),
}

const NO_FILES: &str = "No files open here. :vs and :sp alone split the pane.";
const NOT_FOR_TEXTS: &str = "That word of Vim has no use here. Press {menu} for all you can do.";

/// The command that does the same.
pub(super) fn command(input: &str) -> Option<Cmd> {
    let name = name_in(input);
    let name = name.strip_suffix('!').unwrap_or(&name);
    let cmd = match name {
        "q" | "qui" | "quit" => Cmd::Close,
        "qa" | "qall" | "quita" | "quitall" | "cq" | "cquit" => Cmd::Quit,
        "h" => Cmd::Help,
        "e" | "edit" => Cmd::Edit,
        "u" | "undo" => Cmd::Undo,
        "term" | "terminal" => Cmd::Shell,
        "vsp" | "vne" | "vnew" => Cmd::Pane(PaneCmd::Split(super::Flow::Row)),
        "tabnew" => Cmd::Pane(PaneCmd::NewTab),
        "tabn" | "tabnext" => Cmd::Pane(PaneCmd::NextTab),
        "tabp" | "tabprevious" | "tabN" | "tabNext" => Cmd::Pane(PaneCmd::PreviousTab),
        // Vim takes the start of it too.
        start if start.len() > 3 && "tabedit".starts_with(start) => Cmd::Pane(PaneCmd::NewTab),
        _ => return None,
    };
    Some(cmd)
}

/// `None` if this isn't a word of Vim, or [`command`] knows it.
pub fn read(input: &str) -> Option<VimWord> {
    let name = name_in(input);
    if let Some(place) = place(&name) {
        return Some(place);
    }
    if name.starts_with('!') {
        return Some(VimWord::Hint("Open a :shell to run other programs."));
    }
    // What stands before a command says for which lines it is.
    let word = name.trim_start_matches(|c: char| c.is_ascii_digit() || "%.,$'<>+-".contains(c));
    if is_replacement(word) {
        return Some(VimWord::Hint(
            "Nothing can be replaced from here. Press {edit} on a text to change it.",
        ));
    }
    if word.len() < name.len() || is_for_matches(word) {
        return Some(VimWord::Hint(NOT_FOR_TEXTS));
    }
    let (word, rest) = match name.split_once(' ') {
        Some((word, rest)) => (word, Some(rest)),
        None => (name.as_str(), None),
    };
    let word = word.strip_suffix('!').unwrap_or(word);
    // Shift is often still down from the colon.
    let word = match word {
        "W" => "w",
        "Wq" | "WQ" => "wq",
        "Wa" | "WA" => "wa",
        "Wqa" | "WQa" | "WQA" => "wqa",
        word => word,
    };
    // `b2` is the same as `b 2`.
    let word = match word.strip_prefix('b') {
        Some(number) if number.chars().all(|c| c.is_ascii_digit()) => "b",
        _ => word,
    };
    Some(match word {
        "w" | "write" | "wa" | "wall" | "up" | "update" | "saveas" => {
            VimWord::Save(rest.map(|_| file_in(input)))
        }
        // Closing is only right once the file is there, and saving it can fail.
        "wq" | "x" | "xit" | "exi" | "exit" | "wqa" | "wqall" | "xa" | "xall" if rest.is_some() => {
            VimWord::Save(Some(file_in(input)))
        }
        // In Vim, `:exit` is another name for `:x`.
        "wq" | "x" | "xit" | "exi" | "exit" => VimWord::SaveAnd(Cmd::Close),
        "wqa" | "wqall" | "xa" | "xall" => VimWord::SaveAnd(Cmd::Quit),
        "clo" | "close" | "bd" | "bdelete" | "bw" | "bwipeout" | "hide" => VimWord::Close,
        start if start.len() > 2 && "nohlsearch".starts_with(start) => VimWord::EndFilter,
        "h" | "help" => VimWord::Hint("Press {help} to see all keys."),
        "e" | "edit" => VimWord::Hint("Go to a story and press {edit} to change it."),
        "sp" | "split" | "vs" | "vsp" | "vsplit" | "vne" | "vnew" | "tabnew" | "tabedit" | "sv"
        | "sview" | "ene" | "enew" | "new" | "vie" | "view" | "r" | "read" | "fin" | "find" => {
            VimWord::Hint(NO_FILES)
        }
        start if start.len() > 3 && "tabedit".starts_with(start) => VimWord::Hint(NO_FILES),
        "red" | "redo" => VimWord::Hint("There is no redo. Do it again instead."),
        "on" | "only" => {
            VimWord::Hint("Press {full_screen} to see only one pane, and again to go back.")
        }
        "tabc" | "tabclose" | "tabo" | "tabonly" => {
            VimWord::Hint("Press {close_pane} for each pane. A tab closes with its last one.")
        }
        "res" | "resize" | "winc" | "wincmd" => {
            VimWord::Hint("Panes have the keys of Vim, such as {wider} for a wider one.")
        }
        "b" | "buffer" | "buffers" | "ls" | "files" | "bn" | "bnext" | "bp" | "bprevious"
        | "bf" | "bfirst" | "bl" | "blast" => {
            VimWord::Hint("Each screen opens by its name, such as :board.")
        }
        "se" | "set" | "setl" | "setlocal" | "let" | "map" | "nmap" | "vmap" | "imap"
        | "noremap" | "nnoremap" | "colo" | "colorscheme" | "sy" | "syntax" | "so" | "source" => {
            VimWord::Hint("Keys and all the rest are in your :settings.")
        }
        "vim" | "vimgrep" | "gr" | "grep" => VimWord::Hint("Press {filter} to search here."),
        "d" | "delete" | "y" | "yank" | "pu" | "put" | "m" | "move" | "t" | "copy" | "j"
        | "join" | "norm" | "normal" | "sor" | "sort" | "reg" | "registers" | "di" | "display"
        | "marks" | "ju" | "jumps" | "changes" | "make" | "cd" | "pwd" | "lcd" | "cn" | "cnext"
        | "cp" | "cprevious" | "cope" | "copen" | "cclose" | "args" | "ar" | "f" | "file"
        | "ec" | "echo" | "cal" | "call" | "lua" | "exe" | "execute" | "au" | "autocmd" | "his"
        | "history" | "ve" | "version" | "mes" | "messages" | "k" | "mark" | "tag" | "tags"
        | "diffthis" | "bufdo" | "tabdo" | "ret" | "retab" | "fold" => VimWord::Hint(NOT_FOR_TEXTS),
        _ => return None,
    })
}

/// The line that a command names which has nothing else in it.
fn place(name: &str) -> Option<VimWord> {
    let number = |text: &str| match text {
        "" => Some(1),
        // No list has as many lines as a number that is too large for us.
        text if text.bytes().all(|b| b.is_ascii_digit()) => {
            Some(text.parse().unwrap_or(usize::MAX))
        }
        _ => None,
    };
    if let Some(further) = name.strip_prefix('+') {
        return number(further).map(VimWord::Down);
    }
    if let Some(back) = name.strip_prefix('-') {
        return number(back).map(VimWord::Up);
    }
    // Of several lines, Vim goes to the last one.
    match name.rsplit_once(',').map_or(name, |(_, last)| last) {
        "$" | "%" => Some(VimWord::Line(None)),
        "." => Some(VimWord::Down(0)),
        "" => None,
        line => number(line).map(|line| VimWord::Line(Some(line))),
    }
}

/// `g/word/d` and the like, which do something to all lines with the word.
fn is_for_matches(word: &str) -> bool {
    let rest = word.strip_prefix(['g', 'v']);
    rest.is_some_and(|rest| rest.trim_start_matches('!').starts_with(['/', '#']))
}

/// As typed, also with several spaces in it.
fn file_in(input: &str) -> String {
    let input = input.trim_start_matches([':', ' ']).trim_end();
    let name = input.split_once(char::is_whitespace);
    name.map_or(String::new(), |(_, name)| name.trim_start().into())
}

/// Such as `s/old/new/` or `s#old#new#g`.
fn is_replacement(word: &str) -> bool {
    let after = word.strip_prefix('s');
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
        for typed in [":st", ":sprint", ":shell", ":stop"] {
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

    #[test]
    fn a_place_is_a_line_or_a_step() {
        for (typed, place) in [
            (":12", VimWord::Line(Some(12))),
            (":5,10", VimWord::Line(Some(10))),
            (":1,$", VimWord::Line(None)),
            (":%", VimWord::Line(None)),
            (":+5", VimWord::Down(5)),
            (":+", VimWord::Down(1)),
            (":-3", VimWord::Up(3)),
            (":.", VimWord::Down(0)),
        ] {
            assert_eq!(read(typed), Some(place), "{typed}");
        }
        for typed in [
            ":5d", ":5,10d", ":d", ":g/x/d", ":v/x/d", ":%!sort", ":.,$y",
        ] {
            assert_eq!(read(typed), Some(VimWord::Hint(NOT_FOR_TEXTS)), "{typed}");
        }
        for typed in [":", ":,", ":3x4", ":goo", ":voo"] {
            let is_place = matches!(read(typed), Some(VimWord::Line(_) | VimWord::Down(_)));
            assert!(!is_place, "{typed}");
        }
    }

    #[test]
    fn a_capital_letter_from_the_colon_does_not_matter() {
        assert_eq!(read(":W a.md"), read(":w a.md"));
        assert_eq!(read(":Wq"), Some(VimWord::SaveAnd(Cmd::Close)));
        assert_eq!(read(":WQ!"), Some(VimWord::SaveAnd(Cmd::Close)));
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
