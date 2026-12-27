//! The last lines of a card: the person and the facts, packed into few lines.

use ratatui::text::{Line, Span};

use super::facts::Fact;
use crate::ui::text::{fit, width, wrap};
use crate::ui::theme::Theme;

const USUAL_LINES: usize = 2;
const MOST_LINES: usize = 3;
const SEPARATOR: &str = " · ";
/// A person's name is never cut to less than this.
const LEAST_NAME_WIDTH: usize = 5;

pub(super) enum Whose {
    /// Nothing says so, because most cards that matter to the user are.
    Mine,
    Of(String),
    Nobodys,
}

/// To save lines, the name is shortened first, and then the reasons lose their age, unless it
/// is a long one. After that the least important facts are shortened and left out, but never
/// one that needs attention: rather than that, the card grows.
pub(super) fn lines(
    whose: &Whose,
    facts: &[Fact],
    theme: Theme,
    room: usize,
) -> Vec<Line<'static>> {
    let names = match whose {
        Whose::Mine => vec![String::new()],
        Whose::Of(person) => {
            let first = person.split(' ').next().unwrap_or_default();
            // Some write "Weber, Maximilian".
            let first = first.trim_end_matches(',');
            vec![
                fit(person, room),
                fit(first, room),
                fit(first, LEAST_NAME_WIDTH.min(room)),
            ]
        }
        Whose::Nobodys => vec![fit("nobody has it", room)],
    };
    let packed = |name: &str, facts: &[Fact]| pack(name, facts, theme, room);
    let fitting = facts.iter().cloned().map(|mut fact| {
        while fact.needs_attention && width(&fact.text) > room && fact.shorten() {}
        fact
    });
    let mut facts: Vec<Fact> = fitting.collect();
    loop {
        let mut brief = facts.clone();
        for reason in brief.iter_mut().filter(|fact| fact.needs_you) {
            reason.shorten();
        }
        for limit in [USUAL_LINES, MOST_LINES] {
            let whole = names.iter().map(|name| packed(name, &facts));
            let brief = names.iter().map(|name| packed(name, &brief));
            let mut options = whole.chain(brief);
            if let Some(lines) = options.find(|lines| lines.len() <= limit) {
                return lines;
            }
        }
        match facts.iter().rposition(|fact| !fact.needs_attention) {
            Some(index) => {
                if !facts[index].shorten() {
                    facts.remove(index);
                }
            }
            None => {
                let shortest = names.last().map(String::as_str).unwrap_or_default();
                return packed(shortest, &facts);
            }
        }
    }
}

/// Puts each fact on the first line with room for it, but none before a reason that needs
/// the user. One that is wider than the card gets lines of its own, which it shares with no
/// other fact.
fn pack(name: &str, facts: &[Fact], theme: Theme, room: usize) -> Vec<Line<'static>> {
    // The lines, and whether they may take another fact.
    let mut lines = Vec::new();
    if !name.is_empty() {
        let name = Span::styled(name.to_string(), theme.dim());
        lines.push((Line::from(name), true));
    }
    let mut line_of_reason = 0;
    for fact in facts {
        let from = if fact.needs_you { 0 } else { line_of_reason };
        let needed = width(SEPARATOR) + width(&fact.text);
        let has_room = |line: &Line| line.width() + needed <= room;
        let mut places = lines.iter_mut().enumerate().skip(from);
        let place = places.find(|(_, (line, is_open))| *is_open && has_room(line));
        let index = match place {
            Some((index, (line, _))) => {
                line.push_span(Span::styled(SEPARATOR, theme.dim()));
                line.push_span(Span::styled(fact.text.clone(), fact.style));
                index
            }
            None => {
                let parts = wrap(&fact.text, room);
                let is_whole = parts.len() == 1;
                let line = |part| (Line::from(Span::styled(part, fact.style)), is_whole);
                lines.extend(parts.into_iter().map(line));
                lines.len().saturating_sub(1)
            }
        };
        if fact.needs_you {
            line_of_reason = line_of_reason.max(index);
        }
    }
    lines.into_iter().map(|(line, _)| line).collect()
}
