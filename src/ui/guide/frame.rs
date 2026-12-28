//! Draws the guide: the steps above, one question below, and the ways on.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};

use super::progress::SetupProgress;
use super::question::{BACK, GO_ON, GuideAnswer, GuideQuestion, OneOf, SKIP, Several};
use super::room::GuideRooms;
use super::said::{GuideSayings, SaidRow};
use crate::config::setup::Wait;
use crate::ui::app::hints::{Hint, place};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::screens::detail::shorten::fit_path;
use crate::ui::screens::prompt::input::Input;
use crate::ui::signs::{self, CURSOR};
use crate::ui::text::{clean, fit, width, wrap};
use crate::ui::theme::Theme;

const NAME: &str = "cruisectl";
const STEPS: &str = " Set up";
const SAVED: &str = "What you have set up so far is saved.";
/// Stands for each character of a token.
const DOT: &str = "•";
/// Before an answer, with the cursor or without it.
const EDGE: usize = 3;
/// The box of a tick with the gap behind it.
const BOX: usize = 4;
/// Between the two texts of an answer.
const GAP: usize = 3;
/// With fewer columns, the second text of an answer says nothing.
const LEAST_NOTE: usize = 10;
pub(super) const STOP: KeyEvent = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);

/// What stands below the steps.
pub(super) enum GuideBelow<'a> {
    Question(&'a GuideQuestion),
    /// The user waits for this and can leave it.
    Waiting(Wait),
    /// Something that ends soon by itself.
    Busy,
}

/// All that is on the screen.
pub(super) struct GuideView<'a> {
    pub progress: &'a SetupProgress,
    pub said: &'a GuideSayings,
    pub below: GuideBelow<'a>,
    pub theme: Theme,
    pub hits: &'a Hits,
    /// How many rows of what was said go on with one key.
    pub page: &'a Cell<usize>,
}

/// One row of the screen.
#[derive(Default)]
struct GuideRow {
    line: Line<'static>,
    /// What a click anywhere in it does.
    whole: Vec<Target>,
    /// What a click on each part does, with its columns.
    targets: Vec<(usize, Option<Target>)>,
    is_chosen: bool,
    /// Where the user types.
    cursor: Option<usize>,
}

impl GuideRow {
    fn of(line: impl Into<Line<'static>>) -> Self {
        Self {
            line: line.into(),
            ..Self::default()
        }
    }

    /// What was there before lies behind it.
    fn with(mut self, target: Target) -> Self {
        self.whole.push(target);
        self
    }
}

impl GuideView<'_> {
    /// Returns the place of what is chosen.
    pub fn draw(&self, frame: &mut Frame) -> Option<Position> {
        self.hits.clear();
        let window = frame.area();
        let columns = usize::from(window.width);
        let said_limit = columns.saturating_sub(2);
        let said = self.said.rows(said_limit);
        let (question, meaning) = self.question_lines(columns.saturating_sub(2));
        let answers = self.answers(columns);
        let ways = self.ways(columns);
        let has_saved = self.progress.has_done() && !matches!(self.below, GuideBelow::Busy);
        let steps = self.progress.count();
        let mut rooms = GuideRooms {
            head: 1,
            line: 1,
            // The heading counts too.
            steps: if steps == 0 { 0 } else { steps + 1 },
            said: said.len(),
            question: question.len(),
            meaning: meaning.len(),
            answers: answers.len(),
            ways: ways.len(),
            saved: usize::from(has_saved),
            hints: 1,
            gaps: 0,
        };
        let parts = [
            rooms.steps,
            rooms.said,
            rooms.question,
            rooms.answers,
            rooms.ways,
        ];
        rooms.gaps = parts.iter().filter(|rows| **rows > 0).count();
        let rooms = rooms.fitted(window.height.into());

        let mut rows: Vec<GuideRow> = Vec::new();
        let mut gaps = rooms.gaps;
        let mut add = |part: Vec<GuideRow>, has_gap: bool| {
            let is_empty = part.is_empty();
            rows.extend(part);
            if has_gap && !is_empty && gaps > 0 {
                gaps -= 1;
                rows.push(GuideRow::default());
            }
        };
        add(
            self.head(columns).into_iter().take(rooms.head).collect(),
            false,
        );
        let line = Line::styled("─".repeat(columns), self.theme.line());
        add(
            [GuideRow::of(line)].into_iter().take(rooms.line).collect(),
            false,
        );
        add(self.steps(rooms.steps, columns), true);
        add(self.said_rows(&said, said_limit, rooms.said), true);
        let list = question.into_iter().take(rooms.question);
        let mut list: Vec<_> = list.map(GuideRow::of).collect();
        self.add_count(&mut list, answers.len(), rooms.answers, columns);
        list.extend(meaning.into_iter().take(rooms.meaning).map(GuideRow::of));
        add(list, true);
        add(self.visible(answers, rooms.answers), true);
        add(ways.into_iter().take(rooms.ways).collect(), true);
        let saved = Line::styled(format!(" {SAVED}"), self.theme.dim());
        add(
            [GuideRow::of(saved)]
                .into_iter()
                .take(rooms.saved)
                .collect(),
            false,
        );

        let last = usize::from(window.height).saturating_sub(rooms.hints);
        for (row, area) in rows.into_iter().zip(window.rows()).take(last) {
            self.draw_row(frame, row, area);
        }
        if let Some(area) = window.rows().next_back().filter(|_| rooms.hints > 0) {
            self.draw_hints(frame, area);
        }
        if self.theme.has_plain_signs() {
            signs::make_plain(frame.buffer_mut());
        }
        self.hits.chosen().map(Rect::as_position)
    }

    fn draw_row(&self, frame: &mut Frame, row: GuideRow, area: Rect) {
        frame.render_widget(row.line, area);
        for target in row.whole {
            self.hits.add(area, target);
        }
        self.hits.add_row(area, row.targets);
        if row.is_chosen {
            self.hits.choose(area);
        }
        if let Some(column) = row.cursor {
            let column = u16::try_from(column).unwrap_or(u16::MAX);
            let last = area.width.saturating_sub(1);
            frame.set_cursor_position(Position::new(area.x + column.min(last), area.y));
        }
    }

    fn head(&self, columns: usize) -> Vec<GuideRow> {
        let place = self.progress.place();
        let title = format!("  {}", self.progress.title);
        let left = 1 + width(NAME) + width(&title);
        let gap = columns.saturating_sub(left + width(&place) + 1);
        vec![GuideRow::of(vec![
            Span::raw(" "),
            Span::styled(NAME, self.theme.title()),
            Span::raw(title),
            Span::raw(" ".repeat(gap)),
            Span::raw(if gap == 0 { String::new() } else { place }),
        ])]
    }

    fn steps(&self, rows: usize, columns: usize) -> Vec<GuideRow> {
        match rows {
            0 => Vec::new(),
            1 => vec![GuideRow::of(self.progress.in_one_line())],
            _ => {
                let is_waiting = !matches!(self.below, GuideBelow::Question(_));
                let heading = Line::styled(STEPS, self.theme.title());
                let lines = self.progress.lines(is_waiting, columns, self.theme);
                [heading]
                    .into_iter()
                    .chain(lines)
                    .map(GuideRow::of)
                    .collect()
            }
        }
    }

    /// As many of them as have room. If there are more, the last row says how to get there.
    fn said_rows(&self, all: &[SaidRow], limit: usize, rows: usize) -> Vec<GuideRow> {
        let count = all.len();
        let is_all = count <= rows;
        let page = if is_all { rows } else { rows.saturating_sub(1) };
        let first = self.said.first(all, page);
        let is_at_end = first + page >= count;
        let shown = &all[first..count.min(first + page)];
        self.page.set(page);
        // Everything else can be gone in a moment.
        if matches!(self.below, GuideBelow::Question(_)) {
            self.said.on_shown(all, shown, limit);
        }
        let scrolls = |row: GuideRow| {
            if is_all {
                row
            } else {
                row.with(Target::Pane(Pane::Text))
            }
        };
        let row = |row: &SaidRow| scrolls(GuideRow::of(format!(" {}", row.text)));
        let mut shown: Vec<_> = shown.iter().map(row).collect();
        if !is_all && rows > 0 {
            let (code, key, what) = if is_at_end {
                (KeyCode::PageUp, "PgUp", "Back")
            } else {
                (KeyCode::PageDown, "PgDn", "More")
            };
            let hint = Hint::new(key, what, Target::key(code));
            let mut spans = vec![Span::raw(" ")];
            spans.extend(hint.draw(self.theme));
            shown.push(scrolls(GuideRow::of(spans)).with(Target::key(code)));
        }
        shown
    }

    fn question_lines(&self, limit: usize) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
        let (text, meaning) = match &self.below {
            GuideBelow::Question(question) => (&*question.text, &*question.meaning),
            GuideBelow::Waiting(wait) => (wait.text(), ""),
            GuideBelow::Busy => ("One moment...", ""),
        };
        let bold = self.theme.title();
        let text = wrap(&clean(text), limit).into_iter();
        let meaning = wrap(&clean(meaning), limit).into_iter();
        (
            text.map(|line| Line::styled(format!(" {line}"), bold))
                .collect(),
            meaning.map(|line| Line::raw(format!(" {line}"))).collect(),
        )
    }

    /// Which of the answers are on the screen, if that aren't all.
    fn add_count(&self, question: &mut [GuideRow], answers: usize, rows: usize, columns: usize) {
        let GuideBelow::Question(GuideQuestion { first, .. }) = &self.below else {
            return;
        };
        if answers <= rows {
            return;
        }
        let first = self.first(first, answers, rows);
        let count = format!("{} to {} of {answers}", first + 1, first + rows);
        let gap = |row: &GuideRow| columns.saturating_sub(row.line.width() + width(&count) + 1);
        // A long question can have room only in its last row.
        if let Some(row) = question.iter_mut().find(|row| gap(row) >= GAP) {
            let gap = gap(row);
            row.line.push_span(Span::raw(" ".repeat(gap)));
            row.line.push_span(Span::styled(count, self.theme.dim()));
        }
    }

    /// The first answer on the screen, so that the one with the cursor is there too.
    fn first(&self, first: &Cell<usize>, answers: usize, rows: usize) -> usize {
        let at = match &self.below {
            GuideBelow::Question(question) => match &question.answer {
                GuideAnswer::One(one) => one.at,
                GuideAnswer::Several(several) => several.at,
                GuideAnswer::Line(_) | GuideAnswer::Hidden(_) => 0,
            },
            GuideBelow::Waiting(_) | GuideBelow::Busy => 0,
        };
        let least = (at + 1).saturating_sub(rows);
        let most = at.min(answers.saturating_sub(rows));
        first.set(first.get().clamp(least.min(most), most));
        first.get()
    }

    fn visible(&self, answers: Vec<GuideRow>, rows: usize) -> Vec<GuideRow> {
        let GuideBelow::Question(question) = &self.below else {
            return answers;
        };
        let first = self.first(&question.first, answers.len(), rows);
        answers.into_iter().skip(first).take(rows).collect()
    }

    fn answers(&self, columns: usize) -> Vec<GuideRow> {
        let GuideBelow::Question(question) = &self.below else {
            return Vec::new();
        };
        match &question.answer {
            GuideAnswer::Line(input) => vec![self.field(Vec::new(), input, columns)],
            GuideAnswer::Hidden(field) => {
                // The cursor needs a column too.
                let room = columns.saturating_sub(EDGE + 1);
                let dots = field.count().min(room);
                vec![GuideRow {
                    cursor: Some(EDGE + dots),
                    ..GuideRow::of(vec![self.edge(true), Span::raw(DOT.repeat(dots))])
                }]
            }
            GuideAnswer::One(one) => self.one(one, columns),
            GuideAnswer::Several(several) => self.several(several, columns),
        }
    }

    /// The column with the cursor.
    fn edge(&self, has_cursor: bool) -> Span<'static> {
        if has_cursor {
            Span::styled(format!(" {CURSOR} "), self.theme.here())
        } else {
            Span::raw(" ".repeat(EDGE))
        }
    }

    fn field(&self, before: Vec<Span<'static>>, input: &Input, columns: usize) -> GuideRow {
        let mut spans = vec![self.edge(true)];
        spans.extend(before);
        let used: usize = spans.iter().map(Span::width).sum();
        let limit = columns.saturating_sub(used + 1);
        let (left, right) = input.visible(limit);
        let cursor = used + width(left);
        spans.push(Span::raw(format!("{left}{right}")));
        let text = input.text().into();
        let target = Target::Input { text, limit };
        GuideRow {
            targets: vec![(used, None), (limit + 1, Some(target))],
            cursor: Some(cursor),
            ..GuideRow::of(spans)
        }
    }

    fn one(&self, one: &OneOf, columns: usize) -> Vec<GuideRow> {
        let options = one.options.iter().enumerate();
        let row = |(at, option): (usize, &String)| {
            let is_chosen = at == one.at;
            let text = fit(&clean(option), columns.saturating_sub(EDGE + 1));
            let row = GuideRow {
                is_chosen,
                ..GuideRow::of(vec![self.edge(is_chosen), Span::raw(text)])
            };
            row.with(Target::Choice(at.to_string()))
        };
        options.map(row).collect()
    }

    fn several(&self, several: &Several, columns: usize) -> Vec<GuideRow> {
        let room = columns.saturating_sub(EDGE + BOX + 1);
        let texts: Vec<_> = several.options.iter().map(|it| clean(&it.text)).collect();
        let notes: Vec<_> = several.options.iter().map(|it| clean(&it.note)).collect();
        let longest = |texts: &[String]| texts.iter().map(|text| width(text)).max().unwrap_or(0);
        // The first text has all it needs before the second one gets a column.
        let texts_need = longest(&texts).min(room);
        let left = room.saturating_sub(texts_need + GAP);
        let notes_have = if left < LEAST_NOTE.min(longest(&notes)) {
            0
        } else {
            left
        };
        let mut rows = Vec::new();
        for (at, option) in several.options.iter().enumerate() {
            let is_chosen = at == several.at;
            let sign = if option.is_ticked { "[x] " } else { "[ ] " };
            // Paths differ at their end.
            let text = fit_path(&texts[at], room);
            let gap = (texts_need + GAP).saturating_sub(width(&text));
            let mut spans = vec![self.edge(is_chosen), Span::raw(sign), Span::raw(text)];
            if notes_have > 0 {
                spans.push(Span::raw(" ".repeat(gap)));
                let note = fit(&notes[at], notes_have);
                spans.push(Span::styled(note, self.theme.dim()));
            }
            let row = GuideRow {
                is_chosen,
                ..GuideRow::of(spans)
            };
            rows.push(row.with(Target::Choice(at.to_string())));
        }
        if !several.other.is_empty() {
            rows.push(self.other(several, columns));
        }
        rows
    }

    /// The row for one that isn't in the list.
    fn other(&self, several: &Several, columns: usize) -> GuideRow {
        let name = format!("{}{}", " ".repeat(BOX), several.other);
        if several.is_typing {
            let before = vec![Span::raw(format!("{name}  "))];
            return self.field(before, &several.field, columns);
        }
        let is_chosen = several.is_at_other();
        let typed = fit(
            &format!("{name}  {}", several.field.text()),
            columns.saturating_sub(EDGE),
        );
        let row = GuideRow {
            is_chosen,
            ..GuideRow::of(vec![
                self.edge(is_chosen),
                Span::raw(typed.trim_end().to_string()),
            ])
        };
        row.with(Target::Choice(several.options.len().to_string()))
    }

    /// The last rows: how to go on, each with its key.
    fn ways(&self, columns: usize) -> Vec<GuideRow> {
        let leave = |text: &str| (text.to_string(), "Esc", Target::key(KeyCode::Esc));
        let (indent, ways) = match &self.below {
            GuideBelow::Busy => return Vec::new(),
            GuideBelow::Waiting(Wait::OtherFolder) => (EDGE, vec![leave(BACK)]),
            GuideBelow::Waiting(_) => (EDGE, vec![leave(SKIP)]),
            GuideBelow::Question(question) => {
                let go_on = Target::Choice(GO_ON.into());
                match &question.answer {
                    GuideAnswer::Several(several) if several.is_typing => {
                        let add = ("Add it".to_string(), "Enter", Target::key(KeyCode::Enter));
                        (EDGE + BOX, vec![add, leave(BACK)])
                    }
                    GuideAnswer::Several(several) => {
                        // There it opens the field.
                        let key = if several.is_at_other() { "" } else { "Enter" };
                        (
                            EDGE + BOX,
                            vec![(go_on_with(several), key, go_on), leave(question.skip)],
                        )
                    }
                    answer => {
                        let is_empty = match answer {
                            GuideAnswer::Line(input) => input.text().trim().is_empty(),
                            _ => false,
                        };
                        let text = if is_empty && question.can_be_empty {
                            "Go on without one"
                        } else {
                            "Go on"
                        };
                        (
                            EDGE,
                            vec![(text.into(), "Enter", go_on), leave(question.skip)],
                        )
                    }
                }
            }
        };
        let row = |(text, key, target): (String, &'static str, Target)| {
            let room = columns.saturating_sub(indent + width(key) + 2);
            let text = fit(&text, room);
            let gap = room.saturating_sub(width(&text)) + 1;
            let line = Line::from(vec![
                Span::raw(" ".repeat(indent)),
                Span::raw(text),
                Span::raw(" ".repeat(gap)),
                Span::styled(key, self.theme.key()),
            ]);
            GuideRow::of(line).with(target)
        };
        ways.into_iter().map(row).collect()
    }

    fn draw_hints(&self, frame: &mut Frame, area: Rect) {
        let row = Rect {
            x: area.x + 1.min(area.width),
            width: area.width.saturating_sub(2),
            ..area
        };
        let hints = self.hints(row.width.into());
        let spans: Vec<_> = hints
            .iter()
            .flat_map(|hint| hint.draw(self.theme))
            .collect();
        frame.render_widget(Line::from(spans), row);
        place(self.hits, row, &hints);
    }

    /// Those give way that the rows above say too. How to stop always stays.
    fn hints(&self, room: usize) -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        let ticks = matches!(
            &self.below,
            GuideBelow::Question(GuideQuestion { answer: GuideAnswer::Several(several), .. })
                if !several.is_typing && !several.is_at_other()
        );
        let mut hints = match &self.below {
            GuideBelow::Busy => return Vec::new(),
            GuideBelow::Waiting(Wait::OtherFolder) => vec![key("Esc", "Back", KeyCode::Esc)],
            GuideBelow::Waiting(_) => vec![key("Esc", "Skip", KeyCode::Esc)],
            GuideBelow::Question(question) => match &question.answer {
                GuideAnswer::Several(several) if several.is_typing => vec![
                    key("Enter", "Add it", KeyCode::Enter),
                    key("Esc", "Back", KeyCode::Esc),
                ],
                GuideAnswer::Several(several) if several.is_at_other() => vec![
                    key("Enter", "Type it", KeyCode::Enter),
                    key("Esc", "Skip", KeyCode::Esc),
                ],
                _ => {
                    let tick = ticks.then(|| key("Space", "Tick", KeyCode::Char(' ')));
                    let rest = [
                        key("Enter", "Go on", KeyCode::Enter),
                        key("Esc", "Skip", KeyCode::Esc),
                    ];
                    tick.into_iter().chain(rest).collect()
                }
            },
        };
        let stop = |what| Hint::new("Ctrl+c", what, Target::Key(STOP));
        let columns =
            |hints: &[Hint]| -> usize { hints.iter().map(|hint| hint.width() + GAP).sum() };
        hints.push(stop("Stop, and go on later"));
        if columns(&hints) > room + GAP {
            hints.pop();
            hints.push(stop("Stop"));
        }
        while hints.len() > 1 && columns(&hints) > room + GAP {
            // Only the hint says how to tick.
            hints.remove(usize::from(ticks && hints.len() > 2));
        }
        hints
    }
}

fn go_on_with(several: &Several) -> String {
    if several.named().is_some() {
        return "Add what you typed".into();
    }
    match (several.ticked().len(), several.noun) {
        (0, _) => "Go on without any".into(),
        (count, "") => format!("Go on with {count}"),
        (1, noun) => format!("Go on with 1 {noun}"),
        (count, noun) => format!("Go on with {count} {noun}s"),
    }
}
