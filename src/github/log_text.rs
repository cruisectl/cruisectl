//! Reads the log of a job or a step.

use std::borrow::Cow;

use jiff::Timestamp;

use crate::clean::{clean, clean_but_tabs, show_hidden, show_misleading, without_codes};
use crate::domain::{LineKind, LogLine, Row};

#[cfg(test)]
mod tests;

const MAX_LINES: usize = 100_000;
/// Of a line that is shown.
const MAX_CHARS: usize = 4_000;
/// Of a line that is looked at. Most of it can be escape codes.
const MAX_BYTES: usize = 64 * 1024;
/// The longest time that is still read.
const MAX_TIME: usize = 40;
/// Of a text that keeps its lines.
const MAX_TEXT_LINES: usize = 100;
const CUT_MARK: &str = LogLine::CUT;
const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";

/// All lines, or the last [`MAX_LINES`]: a job ends soon after it failed.
pub fn log_lines(raw: &[u8]) -> Vec<LogLine> {
    let raw = raw.strip_prefix(BYTE_ORDER_MARK).unwrap_or(raw);
    if raw.is_empty() {
        return Vec::new();
    }
    let raw = raw.strip_suffix(b"\n").unwrap_or(raw);
    let count = raw.split(|byte| *byte == b'\n').count();
    let left_out = count.saturating_sub(MAX_LINES);
    let note = (left_out > 0).then(|| LogLine {
        at: None,
        kind: LineKind::Cut,
        text: format!("The first {left_out} lines are left out."),
    });
    let lines = raw.split(|byte| *byte == b'\n').skip(left_out);
    note.into_iter().chain(lines.map(line)).collect()
}

fn line(raw: &[u8]) -> LogLine {
    let (at, raw) = time(raw);
    let mut parts = raw.split(|byte| *byte == b'\r');
    let (kind, first) = kind(tidy(&start_of_bytes(parts.next().unwrap_or_default())));
    // A terminal shows only what was written last.
    let last = parts.rfind(|part| !part.trim_ascii().is_empty());
    let text = last.map_or(first, |last| tidy(&start_of_bytes(last)));
    LogLine { at, kind, text }
}

/// One byte more than allowed shows `tidy` that the text is too long.
fn start_of_bytes(raw: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(&raw[..raw.len().min(MAX_BYTES + 1)])
}

/// Splits `2026-12-22T19:51:43.6841990Z text`.
fn time(line: &[u8]) -> (Option<Timestamp>, &[u8]) {
    let head = &line[..line.len().min(MAX_TIME + 1)];
    let end = head.iter().position(u8::is_ascii_whitespace);
    let end = end.unwrap_or(line.len()).min(line.len());
    let time = str::from_utf8(&line[..end]).ok();
    let time =
        time.filter(|time| time.len() <= MAX_TIME && time.contains('T') && time.ends_with('Z'));
    match time.and_then(|time| time.parse().ok()) {
        Some(at) => (
            Some(at),
            line[end..].strip_prefix(b" ").unwrap_or(&line[end..]),
        ),
        None => (None, line),
    }
}

/// Splits `##[error]text`.
fn kind(text: String) -> (LineKind, String) {
    let Some((name, rest)) = text.strip_prefix("##[").and_then(|t| t.split_once(']')) else {
        return (LineKind::Plain, text);
    };
    let kind = match name {
        "group" => LineKind::Group,
        "endgroup" => LineKind::GroupEnd,
        "command" => LineKind::Command,
        "debug" => LineKind::Debug,
        "notice" => LineKind::Notice,
        "warning" => LineKind::Warning,
        "error" => LineKind::Error,
        _ if name.starts_with("start-action") || name.starts_with("end-action") => {
            return (LineKind::Action, name.to_string());
        }
        _ => return (LineKind::Plain, text),
    };
    (kind, rest.to_string())
}

/// One line, safe to show and not too long. Tabs become four spaces, since
/// they are the indentation of some languages.
pub(super) fn tidy(line: &str) -> String {
    shown(line, |line| {
        clean(&without_codes(line).replace('\t', "    "))
    })
}

/// At most [`MAX_CHARS`] of what `safe` makes of a line, with a mark if there is more.
fn shown(line: &str, safe: impl Fn(&str) -> String) -> String {
    let part = start_of(line, MAX_BYTES);
    let text = safe(part);
    let end = text.char_indices().nth(MAX_CHARS).map(|(at, _)| at);
    match end {
        Some(end) => text[..end].to_string() + CUT_MARK,
        None if part.len() < line.len() => text + CUT_MARK,
        None => text,
    }
}

/// The same for a line of code, which keeps its tabs. It is cut only after
/// [`Row::MOST`] characters, so that the mark can be told from code.
pub(crate) fn tidy_code(line: &str) -> String {
    let mut text = clean_but_tabs(&without_codes(line));
    if let Some((end, _)) = text.char_indices().nth(Row::MOST) {
        text.truncate(end);
        text.push_str(CUT_MARK);
    }
    text
}

/// The same as [`tidy`] for a text of several lines, which stay separate.
pub(super) fn tidy_lines(text: &str) -> String {
    let (text, is_cut) = first_lines(text);
    text + if is_cut { CUT_MARK } else { "" }
}

/// The same without a mark, but it says whether the text goes on.
pub(super) fn first_lines(text: &str) -> (String, bool) {
    let mut lines = text.split('\n');
    let shown: Vec<String> = lines.by_ref().take(MAX_TEXT_LINES).map(tidy).collect();
    (shown.join("\n"), lines.next().is_some())
}

/// The same for a comment in Markdown. What could mislead whoever reads it has a name there,
/// such as `<U+202E>`. In a block of code, that is everything that is hidden: somebody may
/// take the code over.
pub(super) fn first_lines_of_comment(text: &str) -> (String, bool) {
    let mut fence = None;
    let mut lines = text.split('\n');
    let safe = |line: &str| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let is_code = fence.is_some();
        fence = fence_after(fence, line);
        shown(line, |line| {
            let named = if is_code && fence.is_some() {
                show_hidden(line).replace('\r', "<U+000D>")
            } else {
                show_misleading(line)
            };
            named.replace('\t', "    ")
        })
    };
    let shown: Vec<String> = lines.by_ref().take(MAX_TEXT_LINES).map(safe).collect();
    (shown.join("\n"), lines.next().is_some())
}

/// The sign and the length of the mark that has begun the block of code around the next line,
/// if there is one.
fn fence_after(open: Option<(char, usize)>, line: &str) -> Option<(char, usize)> {
    // A comment can quote one.
    let line = line.trim_start_matches([' ', '\t', '>']);
    let sign = line.chars().next().filter(|sign| matches!(sign, '`' | '~'));
    let rest = line.trim_start_matches(|c| Some(c) == sign);
    let mark = sign.map(|sign| (sign, line.len() - rest.len()));
    let mark = mark.filter(|(_, length)| *length >= 3);
    match (open, mark) {
        (Some((sign, length)), Some((other, longer)))
            if sign == other && longer >= length && rest.trim().is_empty() =>
        {
            None
        }
        (Some(_), _) => open,
        (None, Some(('`', _))) if rest.contains('`') => None,
        (None, mark) => mark,
    }
}

/// At most `bytes` of the text, without splitting a character.
fn start_of(text: &str, bytes: usize) -> &str {
    let end = (0..=bytes.min(text.len())).rev();
    let end = end.into_iter().find(|at| text.is_char_boundary(*at));
    &text[..end.unwrap_or(0)]
}
