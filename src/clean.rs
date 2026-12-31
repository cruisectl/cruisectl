//! Makes text from outside safe for the terminal. Names of folders, stories and
//! branches may hold anything, also codes that a terminal obeys.

use std::ops::ControlFlow;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::columns::is_printable_ascii;

/// The flags of England, Scotland and Wales: a black flag, the region in tag
/// characters and the end tag. These are all that Unicode recommends. Any other
/// tags could hide a text.
const FLAGS: [&str; 3] = [
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f3f4}\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
];
/// Choose between the look of a text and of an emoji.
const TEXT_LOOK: char = '\u{fe0e}';
const EMOJI_LOOK: char = '\u{fe0f}';
/// Keep two letters apart, or join them.
const NON_JOINER: char = '\u{200c}';
const JOINER: char = '\u{200d}';
/// Makes a key of the digit before it.
const KEYCAP: char = '\u{20e3}';

/// They look like the one on a keyboard, and programs like to write them.
pub const HYPHENS: [char; 6] = [
    '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2212}', '\u{fe63}',
];

/// What to do with a part of a text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Stay,
    /// Become a space.
    Space,
    Go,
}

/// The text in one line, without anything that could control the terminal or
/// hide and reorder what is shown.
pub fn clean(text: &str) -> String {
    if is_printable_ascii(text) {
        return text.into();
    }
    let text = text.replace("\r\n", "\n");
    let mut out = String::with_capacity(text.len());
    each(&text, |part, fate| match fate {
        Fate::Stay => out.push_str(part),
        Fate::Space => out.push(' '),
        Fate::Go => {}
    });
    out
}

/// What [`clean`] gives, with one space between two words however many there were.
pub fn one_line(text: &str) -> String {
    let words = clean(text);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What stands for the rest of a text that was cut.
const CUT: &str = "…";

/// The text, or its first `most` characters with `…` behind them if it is longer.
pub fn cut_after(text: &str, most: usize) -> String {
    match first(text, most) {
        Some(start) => format!("{start}{CUT}"),
        None => text.into(),
    }
}

/// The same, but `…` counts too, so that it never has more than `most` characters.
pub fn cut_to(text: &str, most: usize) -> String {
    cut_with(text, most, CUT).0
}

/// The same with another mark, and whether the text was longer. If `most` has no room
/// for the mark, the whole mark is all that is left, so that nobody misses the cut.
pub fn cut_with(text: &str, most: usize, mark: &str) -> (String, bool) {
    if first(text, most).is_none() {
        return (text.into(), false);
    }
    let room = most.saturating_sub(mark.chars().count());
    let start = first(text, room).unwrap_or(text);
    (format!("{start}{mark}"), true)
}

/// The first characters, or `None` if there are no more than these.
fn first(text: &str, most: usize) -> Option<&str> {
    let (end, _) = text.char_indices().nth(most)?;
    Some(&text[..end])
}

/// The start of what [`clean`] gives, for a text that may be long while nobody
/// needs all of it. If there is more, it has at least `chars` characters without
/// the spaces around it.
pub fn clean_start(text: &str, chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut is_return = false;
    each_until(text, stays_away, |part, fate| {
        // Both together are one line break.
        let is_second = is_return && part == "\n";
        is_return = part == "\r";
        let part = match fate {
            Fate::Stay => part,
            Fate::Space if !is_second => " ",
            Fate::Space | Fate::Go => return ControlFlow::Continue(()),
        };
        out.push_str(part);
        let is_space = part.chars().all(char::is_whitespace);
        if count > 0 || !is_space {
            count += part.chars().count();
        }
        if count >= chars && !is_space {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    out
}

/// The same for text of several lines, which stay separate.
pub fn clean_lines(text: &str) -> String {
    text.split('\n').map(clean).collect::<Vec<_>>().join("\n")
}

/// The same with the tabs, for a text that is read before it is shown.
pub fn clean_but_tabs(text: &str) -> String {
    let parts = |line: &str| line.split('\t').map(clean).collect::<Vec<_>>().join("\t");
    let text = text.replace("\r\n", "\n");
    text.split('\n').map(parts).collect::<Vec<_>>().join("\n")
}

/// The text without what [`clean`] leaves of codes for colors, such as `[31m`, and of those
/// that programs write beside them. Only for a look at what stands around them: `[main]`
/// loses two letters here.
pub(crate) fn without_colors(cleaned: &str) -> String {
    let mut parts = cleaned.split('[');
    let mut plain = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let end = part.trim_start_matches(|c: char| c.is_ascii_digit() || ";:".contains(c));
        if let Some(rest) = end.strip_prefix(['m', 'K']) {
            // From the code for the usual letters.
            let before = plain.strip_suffix("(B").unwrap_or(&plain).len();
            plain.truncate(before);
            plain += rest;
        } else {
            plain.push('[');
            plain += part;
        }
    }
    plain
}

/// What `hide` leaves of a cleaned text, also where the rest of a code for a color parts what
/// it looks for: programs color a part of a word. All such rests are gone then.
pub(crate) fn hidden_behind_colors(cleaned: &str, hide: impl Fn(&str) -> String) -> String {
    let safe = hide(cleaned);
    let plain = without_colors(&safe);
    if plain == safe {
        return safe;
    }
    let safe_plain = hide(&plain);
    if safe_plain == plain {
        safe
    } else {
        safe_plain
    }
}

/// The same for a text that the user goes on writing. Tabs become spaces, since
/// nobody would see where they end.
pub fn clean_draft(text: &str) -> String {
    clean_lines(&text.replace("\r\n", "\n").replace('\t', "    "))
}

/// The text with a name such as `<U+202E>` for all that [`clean`] would hide,
/// so that a user can judge it. Tabs and line breaks stay.
pub fn show_hidden(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    each_until(
        text,
        |_| NAMED,
        |part, fate| {
            if fate == Fate::Stay || matches!(part, "\t" | "\n" | "\r") {
                out.push_str(part);
            } else {
                push_names(&mut out, part);
            }
            ControlFlow::Continue(())
        },
    );
    out
}

/// The same for one line of code, where a carriage return is hidden too, and where each blank
/// has a name that only looks like a space: a command can mean something else with it. `None`
/// if nothing in the whole line has one. It ends early, but not before it has `chars`
/// characters.
pub fn name_hidden(line: &str, chars: usize) -> Option<String> {
    let mut out = String::new();
    let (mut count, mut has_hidden) = (0, false);
    each_until(
        line,
        |_| NAMED,
        |part, fate| {
            let stays = (fate == Fate::Stay && !part.contains(is_odd_space)) || part == "\t";
            has_hidden |= !stays;
            if count < chars {
                let start = out.len();
                if stays {
                    out.push_str(part);
                } else {
                    push_names(&mut out, part);
                }
                count += out[start..].chars().count();
            } else if has_hidden {
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        },
    );
    has_hidden.then_some(out)
}

/// The same for a line of a comment, where only what can mislead has a name: many texts have
/// other hidden characters, which do no harm there. Where `is_code` says so, all have one.
pub fn name_misleading(line: &str, is_code: impl Fn(usize) -> bool) -> Option<String> {
    let mut out = String::with_capacity(line.len());
    let mut has_names = false;
    let mut start = 0;
    let instead = |at: usize| NAMED.filter(|_| is_code(at) || misleads(line, at));
    each_until(line, instead, |part, fate| {
        let at = start;
        start += part.len();
        let is_hidden = match fate {
            Fate::Go => instead(at).is_some(),
            Fate::Stay => part.contains(is_odd_space) && is_code(at),
            Fate::Space => part != "\t" && is_code(at),
        };
        has_names |= is_hidden;
        match fate {
            _ if is_hidden => push_names(&mut out, part),
            Fate::Space if part != "\t" => out.push(' '),
            Fate::Stay | Fate::Space => out.push_str(part),
            Fate::Go => {}
        }
        ControlFlow::Continue(())
    });
    has_names.then_some(out)
}

/// Whether the hidden character here can make a text look different from what it is, or hide
/// a text of its own: codes for the terminal, those that turn the direction, letters that
/// nobody sees, and more than one choice of a look in a row. The marks for the direction of
/// Hebrew and Arabic texts are left out, since these are full of them.
fn misleads(line: &str, at: usize) -> bool {
    let is_look = |c: char| matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}');
    let mut after = line[at..].chars();
    match after.next() {
        Some(c) if is_look(c) => after.next().is_some_and(is_look) || line[..at].ends_with(is_look),
        Some(c) => {
            c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                || matches!(c, '\u{e0000}'..='\u{e007f}')
        }
        None => false,
    }
}

/// Whether it looks like a space and is none. Also between the words of French and Japanese
/// texts, since a change from a usual space to it would read as no change.
pub fn is_odd_space(c: char) -> bool {
    /// Braille without any dots.
    const NO_DOTS: char = '\u{2800}';
    c != ' ' && (c.is_whitespace() || c == NO_DOTS)
}

fn push_names(out: &mut String, part: &str) {
    let name = |c| format!("<U+{:04X}>", u32::from(c));
    out.extend(part.chars().map(name));
}

/// The text of a file as it is, for a user who judges it. All that [`clean`] would hide has
/// a name, as in [`show_hidden`]. Lines stay separate, and a tab becomes four spaces.
pub fn clean_code(text: &str) -> String {
    let text = show_hidden(&text.replace("\r\n", "\n"));
    clean_lines(&text.replace('\r', "<U+000D>").replace('\t', "    "))
}

/// The same for a line that somebody compares with what is in the file: a tab stays one.
pub fn clean_code_line(text: &str) -> String {
    let parts = text.split('\t').map(clean_code);
    parts.collect::<Vec<_>>().join("\t")
}

/// The same for a name or a command that has only one line of room. A line break has a name
/// there too.
pub fn in_one_line(text: &str) -> String {
    clean_code(text.trim_end_matches('\n')).replace('\n', " <U+000A> ")
}

/// Whether a character can stay in some text. The rest depends on the
/// characters around it, so [`clean`] has to see them together.
pub fn can_stay(c: char) -> bool {
    let depends = matches!(c, TEXT_LOOK | EMOJI_LOOK | NON_JOINER | JOINER)
        || matches!(c, '\u{e0020}'..='\u{e007f}');
    depends || fate(c, None, None) == Fate::Stay
}

fn each(text: &str, mut take: impl FnMut(&str, Fate)) {
    each_until(text, stays_away, |part, fate| {
        take(part, fate);
        ControlFlow::Continue(())
    });
}

/// Nothing stands there instead of what goes.
fn stays_away(_: usize) -> Option<char> {
    None
}

/// The end of a name, which stands there instead of what goes.
const NAMED: Option<char> = Some('>');

/// Ends early if `take` breaks. `instead` is the last character of what `take` puts where
/// something goes, by its place, since the next one depends on it.
fn each_until(
    text: &str,
    instead: impl Fn(usize) -> Option<char>,
    mut take: impl FnMut(&str, Fate) -> ControlFlow<()>,
) {
    let mut rest = text;
    let mut before = None;
    while let Some(c) = rest.chars().next() {
        let flag = FLAGS.iter().find(|flag| rest.starts_with(**flag));
        let (part, after) = rest.split_at(flag.map_or(c.len_utf8(), |flag| flag.len()));
        let fate = match flag {
            Some(_) => Fate::Stay,
            None => fate(c, before, after.chars().next()),
        };
        if take(part, fate).is_break() {
            return;
        }
        before = match fate {
            Fate::Go => instead(text.len() - rest.len()).or(before),
            Fate::Stay | Fate::Space => Some(c),
        };
        rest = after;
    }
}

/// `before` is the last character that stayed.
fn fate(c: char, before: Option<char>, after: Option<char>) -> Fate {
    let stays = match c {
        '\t' | '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => return Fate::Space,
        TEXT_LOOK | EMOJI_LOOK => before.is_some_and(|before| has_looks(before, after)),
        JOINER if before.is_some_and(|c| is_emoji(c) || c == EMOJI_LOOK) => {
            after.is_some_and(is_emoji)
        }
        NON_JOINER | JOINER => before.is_some_and(is_joined_script),
        _ => !c.is_control() && !is_ignorable(c),
    };
    if stays { Fate::Stay } else { Fate::Go }
}

/// Whether one can choose between two looks of a character.
fn has_looks(c: char, after: Option<char>) -> bool {
    if c.is_ascii() {
        return after == Some(KEYCAP) && matches!(c, '0'..='9' | '#' | '*');
    }
    is_emoji(c) && (c.width() == Some(2) || format!("{c}{EMOJI_LOOK}").width() == 2)
}

/// The blocks where Unicode has its emoji, and the few that are elsewhere.
fn is_emoji(c: char) -> bool {
    matches!(
        c,
        '\u{a9}' | '\u{ae}'
            | '\u{203c}' | '\u{2049}'
            | '\u{2122}' | '\u{2139}'
            | '\u{2190}'..='\u{21ff}'
            | '\u{2300}'..='\u{23ff}'
            | '\u{24c2}'
            | '\u{25a0}'..='\u{27bf}'
            | '\u{2900}'..='\u{297f}'
            | '\u{2b00}'..='\u{2bff}'
            | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}'
            | '\u{1f000}'..='\u{1faff}'
    )
}

/// Scripts that need a joiner for their spelling, such as Persian and Sinhala:
/// from Arabic to Thaana, those of India, of Myanmar, and Khmer and Mongolian.
fn is_joined_script(c: char) -> bool {
    matches!(
        c,
        '\u{600}'..='\u{8ff}'
            | '\u{900}'..='\u{dff}'
            | '\u{1000}'..='\u{109f}'
            | '\u{1780}'..='\u{18af}'
    ) && !is_ignorable(c)
}

/// Characters that look like nothing or change the direction of text. These
/// are Unicode 18's `Default_Ignorable_Code_Point` and the three marks for
/// notes between the lines.
fn is_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            // Hangul fillers are letters, but blank ones.
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

#[cfg(test)]
mod tests;
