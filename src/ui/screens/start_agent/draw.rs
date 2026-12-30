//! How the form before the start of an agent looks.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::notes::Detail;
use super::{AgentSheet, Problem, Row};
use crate::clean::{clean_code, in_one_line};
use crate::domain::{AgentKind, CopiedFile, Preparing, Reviewer, with_provider};
use crate::ui::app::{Hint, place};
use crate::ui::forms::fields::{SEND, SendRow, beside_margin, draw_sign};
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::text::{chop, clean, cut_rows, fit, pad, width, wrap};
use crate::ui::theme::Theme;

/// Columns for the names of the rows.
const LABELS: usize = 9;
/// What the last row says.
const START: &str = "Start the agent";
/// Rows of the reason why something isn't possible.
const MOST_REASONS: usize = 6;
/// The least rows of a text: its name and one of its own.
const LEAST_OF_TEXT: usize = 2;
pub(super) const TOO_SMALL: &str = "Make the window larger to see all that you agree to.";
/// In the place of what the user can do besides. Whoever follows only its first half can lose
/// something, so it is there as a whole or not at all.
const CUT: &str = "Make the window larger to see what else you can do.";
/// Before a row of the task in what a click names. The rows of the instructions come
/// before.
const TASK: usize = usize::MAX;
const LIVE: &str = "in a terminal, with you";
const BY_ITSELF: &str = "by itself, and asks you when it needs you";
const NO_CHECKS: &str = "by itself, without planned checks, for small stories";
const WITH_CHECKS: &str = "by itself, with planned checks";
/// In every other place, the checks are those of GitHub.
const WITHOUT: &str = "Without planned checks, the agents don't agree first on how to check each \
    criterion. The tests and the review stay the same.";
const NO_TESTS: &str = "Without a test command in your settings, nobody tests what it builds.";
const ALL_CHANGES: &str = "All changes in its work folder go into the pull request, also your own.";
const COPILOT: &str = " Copilot does too, and each of its reviews can cost money.";
/// For the arrows in a row.
pub(super) const CHANGE: &str = "Change";
const BACK: &str = "back";
const NEXT: &str = "next";
const ROWS: [(Row, &str); 6] = [
    (Row::Repo, "repo"),
    (Row::Agent, "agent"),
    (Row::How, "how"),
    (Row::Setup, "setup"),
    (Row::Move, "move"),
    (Row::Task, "task"),
];

/// What a click on an arrow or a name means: the row, and whether it goes forward.
pub(super) fn of_choice(id: &str) -> Option<(Row, bool)> {
    let (name, way) = id.split_once(' ')?;
    let (row, _) = ROWS.iter().find(|(_, other)| *other == name)?;
    Some((*row, way == NEXT))
}

/// The row of the instructions that was clicked, or `None` for the other text.
pub(super) fn of_field(row: usize) -> Option<usize> {
    (row != TASK).then_some(row)
}

fn choice(row: Row, way: &str) -> Option<Target> {
    let (_, name) = ROWS.iter().find(|(other, _)| *other == row)?;
    Some(Target::Choice(format!("{name} {way}")))
}

/// How much of the way in which an agent works by itself is told.
#[derive(Clone, Copy)]
enum How {
    Whole,
    /// Only when it stops. In a small window, what the user agrees to needs the room.
    Short,
    /// As short, with one row less about the setup too.
    Least,
    Nothing,
}

/// What a row shows, and whether there is something else to choose.
pub(super) struct Value {
    pub row: Row,
    pub name: &'static str,
    /// All of it, since the user agrees to it.
    pub rows: Vec<String>,
    /// Below it, and nothing to choose.
    pub why: Vec<String>,
    pub is_choice: bool,
}

impl Value {
    pub(super) fn height(&self) -> usize {
        self.rows.len() + self.why.len()
    }
}

impl AgentSheet {
    /// `doing` stands in the place of the keys while the user waits. `gaps` is what the repo
    /// lacks, if somebody knows that already.
    pub fn draw(
        &self,
        frame: &mut Frame,
        body: Rect,
        theme: Theme,
        hits: &Hits,
        (doing, gaps): (Option<&str>, Option<&str>),
    ) {
        let inside = below_title(frame, body, (theme, hits), &self.offer.story.0);
        if self.is_asking() {
            self.draw_question(frame, inside, theme, hits, doing);
        } else {
            self.draw_form(frame, inside, theme, hits, (doing, gaps));
        }
    }

    fn draw_form(
        &self,
        frame: &mut Frame,
        inside: Rect,
        theme: Theme,
        hits: &Hits,
        (doing, gaps): (Option<&str>, Option<&str>),
    ) {
        let [_, inner] = beside_margin(inside);
        let columns = usize::from(inner.width);
        let values = self.values(columns);
        let values_height = values.iter().map(Value::height).sum();
        let reasons = self.reasons(columns);
        let last = 1 + usize::from(self.has_send());
        let texts = LEAST_OF_TEXT + self.least_of_task();
        let below_values = self.facts(columns);
        let fixed = last + values_height + below_values.len() + texts;
        let height = usize::from(inside.height);
        let about = self.about_in(columns, height.saturating_sub(fixed), reasons.len());
        let used = fixed + about.len();
        let asked = self.asked(columns);
        let must = asked.len().max(usize::from(!reasons.is_empty()));
        let free = height.checked_sub(used + must);
        self.is_cut.set(free.is_none());
        let Some(free) = free else {
            return draw_alone(frame, inside, hits, (TOO_SMALL, theme.warning()), theme);
        };
        let room = must + free;
        let reasons = if !asked.is_empty() && reasons.len() > room {
            asked
        } else {
            cut_rows(reasons, room, columns)
        };
        // A reason needs the row more.
        let spare = room - reasons.len();
        let gap = usize::from(spare > 0);
        // An empty row is worth less than one of the texts.
        let for_texts = texts + spare - gap;
        let below_title = usize::from(for_texts > self.rows_of_texts(columns));
        let height = |lines: usize| Constraint::Length(u16::try_from(lines).unwrap_or(0));
        let [_, top, facts, between, above, told, task, below, send, keys] = Layout::vertical([
            height(below_title),
            height(values_height),
            height(below_values.len()),
            height(gap),
            height(about.len()),
            Constraint::Fill(1),
            height(self.rows_of_task(for_texts - below_title)),
            height(reasons.len()),
            height(last - 1),
            height(1),
        ])
        .areas(inside);
        let mut rows = top.rows();
        for value in &values {
            self.draw_value(frame, &mut rows, value, theme, hits);
        }
        draw_facts(frame, facts, below_values, theme);
        // It comes later than the rest, so it takes a row that is empty without it. Otherwise
        // a click could meet something else.
        if let Some(gaps) = gaps {
            let name = Span::styled(pad("Check", LABELS), theme.dim());
            let text = fit(gaps, columns.saturating_sub(LABELS));
            let [_, between] = beside_margin(between);
            frame.render_widget(Line::from(vec![name, Span::raw(text)]), between);
        }
        let about: Vec<Line> = about.into_iter().map(Line::raw).collect();
        frame.render_widget(Paragraph::new(about), beside_margin(above)[1]);
        self.draw_told(frame, told, theme, hits);
        self.draw_task(frame, task, theme, hits);
        let reasons: Vec<Line> = reasons
            .into_iter()
            .map(|row| Line::styled(row, theme.danger()))
            .collect();
        frame.render_widget(Paragraph::new(reasons), beside_margin(below)[1]);
        if doing.is_none() && self.has_send() {
            self.send_row().draw(frame, send, theme, hits);
        }
        self.draw_keys(frame, (inside, keys), doing, theme, hits);
    }

    fn draw_keys(
        &self,
        frame: &mut Frame,
        (inside, keys): (Rect, Rect),
        doing: Option<&str>,
        theme: Theme,
        hits: &Hits,
    ) {
        let hints = self.hints(doing.is_some());
        let mut line = Line::default();
        let mut used = 0;
        if let Some(doing) = doing {
            // Until there is an answer, a click on the form does nothing.
            hits.add(inside, Target::Nothing);
            let close: usize = hints.iter().map(|hint| hint.width() + 3).sum();
            let text = fit(doing, usize::from(keys.width).saturating_sub(close)) + "   ";
            used = width(&text);
            line.push_span(Span::styled(text, Style::new()));
        }
        line.extend(hints.iter().flat_map(|hint| hint.draw(theme)));
        frame.render_widget(line, keys);
        let used = u16::try_from(used).unwrap_or(0).min(keys.width);
        let keys = Rect {
            x: keys.x + used,
            width: keys.width - used,
            ..keys
        };
        place(hits, keys, &hints);
    }

    fn send_row(&self) -> SendRow {
        SendRow {
            what: START,
            has_focus: self.focus == Row::Send,
            is_typed_beside: self.focus == Row::Send && self.is_typed_beside,
        }
    }

    /// The rows of the rules and the story, if both texts have so many. The one with the keys
    /// gets more of them, and the other one still shows a row of its own.
    fn rows_of_task(&self, all: usize) -> usize {
        let least = self.least_of_task();
        if self.is_alone || !self.reader().is_open() {
            return least;
        }
        let wanted = match self.focus {
            Row::Told => all / 3,
            Row::Task => all * 2 / 3,
            _ => all / 2,
        };
        wanted.clamp(least, all.saturating_sub(LEAST_OF_TEXT).max(least))
    }

    /// The rows that both texts need to be there as a whole, with their names.
    fn rows_of_texts(&self, columns: usize) -> usize {
        // The cursor behind the last letter needs a column too.
        let told = self.told.area(self.is_alone);
        let told = 1 + told.count_rows(columns.saturating_sub(1));
        let reader = self.reader();
        if self.is_alone || !reader.is_open() {
            told + self.least_of_task()
        } else {
            told + 1 + reader.count(columns)
        }
    }

    /// The rows that the rules and the story need, with their name.
    fn least_of_task(&self) -> usize {
        match (self.is_alone, self.reader().is_open()) {
            (true, _) => 0,
            (false, false) => 1,
            (false, true) => LEAST_OF_TEXT,
        }
    }

    pub(super) fn values(&self, columns: usize) -> Vec<Value> {
        // With room for the arrows.
        let rows = |text: &str| wrap(text, columns.saturating_sub(LABELS + 4));
        let counted = |text: String, at: usize, all: usize| {
            if all > 1 {
                rows(&format!("{text} ({} of {all})", at + 1))
            } else {
                rows(&text)
            }
        };
        let repo = self.repo().map_or("None".into(), |repo| clean(&repo.name));
        let model = |agent: &AgentKind| match &agent.by_itself {
            Ok(alone) if self.is_alone => alone.model.clone(),
            Err(_) if self.is_alone => None,
            _ => agent.model.clone(),
        };
        let agent = self
            .agent()
            .map(|agent| named(&agent.name, model(agent).as_deref()));
        let why_first = self.repo().and_then(|repo| repo.why_first.as_deref());
        let repo = Value {
            row: Row::Repo,
            name: "Repo",
            rows: counted(repo, self.repo, self.repos()),
            why: why_first.map_or_else(Vec::new, |why| rows(&clean(why))),
            is_choice: self.repos() > 1,
        };
        if self.is_asking() {
            return vec![repo, self.value_to_allow(rows)];
        }
        let mut values = vec![
            repo,
            Value {
                row: Row::Agent,
                name: "Agent",
                rows: counted(
                    agent.unwrap_or_else(|| "None".into()),
                    self.agent,
                    self.agents(),
                ),
                why: Vec::new(),
                is_choice: self.agents() > 1,
            },
        ];
        if self.offer.by_itself.is_some() {
            values.push(Value {
                row: Row::How,
                name: "Works",
                rows: rows(self.about_how()),
                why: Vec::new(),
                is_choice: true,
            });
        }
        if let Some(text) = self.about_setup() {
            values.push(Value {
                row: Row::Setup,
                name: "Setup",
                rows: rows(&text),
                why: Vec::new(),
                is_choice: self.suggested().is_some(),
            });
        }
        if let Some(way) = &self.way {
            let text = if self.is_moved {
                format!("goes from {} to {}", clean(&way.from), clean(&way.to))
            } else {
                format!("stays in {}", clean(&way.from))
            };
            values.push(Value {
                row: Row::Move,
                name: "Story",
                rows: rows(&text),
                why: Vec::new(),
                is_choice: true,
            });
        } else if let Some(why) = self.rests {
            values.push(Value {
                row: Row::Move,
                name: "Story",
                rows: rows(&format!("stays in the backlog, {why}")),
                why: Vec::new(),
                is_choice: false,
            });
        } else if let Some(column) = &self.moved_to {
            values.push(Value {
                row: Row::Move,
                name: "Story",
                rows: rows(&format!("is in {} now, so it stays there", clean(column))),
                why: Vec::new(),
                is_choice: false,
            });
        }
        values
    }

    fn about_how(&self) -> &'static str {
        match (self.how(), self.plans_checks()) {
            (0, _) => LIVE,
            (_, false) => NO_CHECKS,
            (1, true) => BY_ITSELF,
            (_, true) => WITH_CHECKS,
        }
    }

    /// The longest text that has room in so many rows, with so many rows of reasons below it.
    fn about_in(&self, columns: usize, room: usize, reasons: usize) -> Vec<String> {
        let ways: &[_] = if reasons == 0 {
            &[
                (How::Whole, Detail::Whole),
                (How::Short, Detail::Whole),
                (How::Short, Detail::Short),
                (How::Short, Detail::Needs),
                (How::Short, Detail::Nothing),
                (How::Least, Detail::Nothing),
            ]
        } else {
            // The user has read all of it before there was a reason.
            &[(How::Whole, Detail::Whole), (How::Nothing, Detail::Nothing)]
        };
        let mut about = Vec::new();
        for (how, detail) in ways {
            about = self.about(columns, *how, *detail);
            if about.len() + reasons <= room {
                break;
            }
        }
        about
    }

    /// What the user agrees to besides the rows above: how an agent works by itself, who gets
    /// the code, and what happens in the folder before.
    fn about(&self, columns: usize, how: How, detail: Detail) -> Vec<String> {
        let wrapped = |texts: Vec<String>| -> Vec<String> {
            texts.iter().flat_map(|text| wrap(text, columns)).collect()
        };
        let of_agent = self.about_agent(detail);
        let Some(limits) = self.offer.by_itself.filter(|_| self.is_alone) else {
            let who = self.who_gets_code().into_iter().collect();
            let mut rows = wrapped([of_agent, who, self.about_models()].concat());
            // They have agreed to the setup already, and now what it wrote needs the room.
            if !self.is_alone && !self.has_written() {
                rows.extend(before(&self.preparing(), None, columns, how));
            }
            return rows;
        };
        let (limits, uncounted) = self.limits(limits);
        let about_steps = match how {
            How::Whole => Some(format!(
                "It plans, builds, tests and commits the story step by step. It asks you before \
                 it goes on after {limits} of work, as set under [loop]. {uncounted} If others \
                 are at work, it waits. :queue shows how far it is."
            )),
            How::Short | How::Least => Some(format!(
                "It asks you before it goes on after {limits} of work. {uncounted}"
            )),
            How::Nothing => None,
        };
        // It only explains the row above, so it gives way to what the user agrees to.
        let has_room = matches!(detail, Detail::Whole);
        let without = (has_room && !self.plans_checks()).then(|| WITHOUT.into());
        let mut rows = wrapped(about_steps.into_iter().chain(without).collect());
        let prepare = self.preparing();
        let by_itself = self.agent().and_then(|agent| agent.by_itself.as_ref().ok());
        let second = by_itself.filter(|_| prepare.tries_app);
        let second = second.map(|alone| &alone.reviewer);
        let second = second.map(|agent| with_provider(&agent.name, agent.model.as_deref()));
        rows.extend(before(&prepare, second.as_deref(), columns, how));
        let mut texts = Vec::new();
        texts.push(ALL_CHANGES.into());
        if let Some(Ok(alone)) = self.agent().map(|agent| &agent.by_itself) {
            let Reviewer { id, name, model } = &alone.reviewer;
            let is_same = model.is_some() && *model == alone.model;
            let is_same = is_same && self.agent().is_some_and(|agent| agent.id == *id);
            // The name of the model is above, and a small window has no room for it twice.
            let reviewer = if is_same {
                format!("{} with the same model", clean(name))
            } else {
                named(name, model.as_deref())
            };
            let copilot = if self.repo().is_some_and(|repo| repo.asks_copilot) {
                COPILOT
            } else {
                ""
            };
            let does = if prepare.tries_app {
                "reviews it and tries the app"
            } else {
                "reviews it"
            };
            texts.push(format!("Then a second agent {does}: {reviewer}.{copilot}"));
        }
        texts.extend(of_agent);
        // In one text, since a small window can have only one row for both.
        let me = self.me.as_ref();
        let me = me.map(|me| format!("On GitHub, it acts as {}.", clean(me)));
        let both: Vec<_> = self.who_gets_code().into_iter().chain(me).collect();
        texts.push(both.join(" "));
        texts.extend(self.about_models());
        if self.repo().is_some_and(|repo| !repo.has_tests) {
            texts.push(NO_TESTS.into());
        }
        rows.extend(wrapped(texts));
        rows
    }

    pub(super) fn draw_value(
        &self,
        frame: &mut Frame,
        rows: &mut impl Iterator<Item = Rect>,
        value: &Value,
        theme: Theme,
        hits: &Hits,
    ) {
        let last = value.rows.len().saturating_sub(1);
        for ((at, text), row) in value.rows.iter().enumerate().zip(&mut *rows) {
            let [margin, row] = beside_margin(row);
            let has_focus = at == 0 && self.focus == value.row;
            draw_sign(frame, margin, has_focus, theme, hits);
            let label = [if at == 0 {
                self.label(value.row, value.name, theme)
            } else {
                Span::raw(pad("", LABELS))
            }];
            let sign = |sign: &'static str, is_there: bool| {
                let sign = if is_there { sign } else { "  " };
                Span::styled(sign, theme.key())
            };
            let text_of_row = Span::raw(text.clone());
            if !value.is_choice {
                let line: Line = label.into_iter().chain([text_of_row]).collect();
                frame.render_widget(line, row);
                continue;
            }
            let shown = [
                sign("\u{2190} ", at == 0),
                text_of_row,
                sign(" \u{2192}", at == last),
            ];
            frame.render_widget(label.into_iter().chain(shown).collect::<Line>(), row);
            let parts = [
                (LABELS, None),
                (2, choice(value.row, if at == 0 { BACK } else { NEXT })),
                (width(text) + 2, choice(value.row, NEXT)),
            ];
            hits.add_row(row, parts);
        }
        for (text, row) in value.why.iter().zip(rows) {
            let [_, row] = beside_margin(row);
            let line = pad("", LABELS) + text;
            frame.render_widget(Line::raw(line), row);
        }
    }

    fn label(&self, row: Row, name: &str, theme: Theme) -> Span<'static> {
        let has_focus = self.focus == row;
        let style = if has_focus { theme.here() } else { theme.dim() };
        Span::styled(pad(name, LABELS), style)
    }

    /// Where the work goes and whom its commits name, as rows with the name of each before its
    /// first one. All of it, since the user agrees to it.
    fn facts(&self, columns: usize) -> Vec<(&'static str, String)> {
        let Some((repo, branch)) = self
            .repo()
            .and_then(|repo| Some((repo, repo.branch.as_ref().ok()?)))
        else {
            return Vec::new();
        };
        let who = match &repo.commits_as {
            Ok(who) => clean(who),
            Err(why) => clean(why),
        };
        let facts = [("Branch", clean(branch)), ("Commits", who)];
        let rows = |(name, text): (&'static str, String)| {
            let rows = wrap(&text, columns.saturating_sub(LABELS));
            let names = std::iter::once(name).chain(std::iter::repeat(""));
            names.zip(rows).collect::<Vec<_>>()
        };
        facts.into_iter().flat_map(rows).collect()
    }

    fn draw_name(&self, frame: &mut Frame, area: Rect, row: Row, name: &str, theme: Theme) {
        let has_focus = self.focus == row;
        let style = if has_focus { theme.here() } else { theme.dim() };
        frame.render_widget(Line::styled(fit(name, area.width.into()), style), area);
    }

    /// Its name says whether there is more than what is visible.
    fn draw_told(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        let [margin, area] = beside_margin(area);
        let [name, area] = below_name(area);
        // The cursor behind the last letter needs a column too.
        let columns = usize::from(area.width).saturating_sub(1);
        let text = self.told.area(self.is_alone);
        let visible = text.view(columns, usize::from(area.height));
        let rows = text.rows();
        let field = |row| Target::Field {
            row,
            limit: columns,
        };
        hits.add(area, field(rows.len().saturating_sub(1)));
        for (at, row) in visible.clone().zip(area.rows()) {
            frame.render_widget(Line::raw(text.shown(&rows[at])), row);
            hits.add(row, field(at));
        }
        if self.focus == Row::Told {
            let place = text.place();
            let y = area.y + small(place.row.saturating_sub(visible.start));
            let x = (area.x + small(place.column)).min(area.right().saturating_sub(1));
            frame.set_cursor_position(Position::new(x, y));
            let beside = Rect {
                y,
                height: 1,
                ..margin
            };
            draw_sign(frame, beside, true, theme, hits);
        }
        let place = [visible.start + 1, visible.end, rows.len()];
        let is_optional = self.is_alone && text.text().trim().is_empty();
        let title = if is_optional {
            "You can tell the agent more"
        } else {
            "You tell the agent"
        };
        let title = titled(title, visible.len(), place);
        self.draw_name(frame, name, Row::Told, &title, theme);
    }

    /// What the agent gets besides, or what the setup wrote. It is one row until somebody
    /// opens it.
    fn draw_task(&self, frame: &mut Frame, area: Rect, theme: Theme, hits: &Hits) {
        if area.is_empty() {
            return;
        }
        let [margin, area] = beside_margin(area);
        let [name, area] = below_name(area);
        let columns = usize::from(area.width);
        let reader = self.reader();
        let title = if reader.is_open() {
            let (rows, place) = reader.view(columns, usize::from(area.height));
            let title = if self.has_written() {
                "The setup wrote this"
            } else {
                "It also gets this"
            };
            let title = titled(title, rows.len(), place);
            let rows: Vec<Line> = rows.into_iter().map(Line::raw).collect();
            frame.render_widget(Paragraph::new(rows).style(theme.dim()), area);
            let (row, limit) = (TASK, columns);
            hits.add(area, Target::Field { row, limit });
            title
        } else {
            let title = if self.has_written() {
                "The setup wrote something"
            } else {
                "It also gets the rules and the story"
            };
            match reader.count(columns) {
                1 => format!("{title} (1 row)"),
                count => format!("{title} ({count} rows)"),
            }
        };
        self.draw_name(frame, name, Row::Task, &title, theme);
        hits.add_row(name, [(width(&title), choice(Row::Task, NEXT))]);
        draw_sign(frame, margin, self.focus == Row::Task, theme, hits);
    }

    /// Whether the user decides about a fresh Git folder.
    pub(super) fn is_asked(&self) -> bool {
        let problem = self.problem.as_ref();
        problem.is_some_and(|problem| problem.fresh.is_some())
    }

    /// The question about a fresh Git folder, if there is one. All of it has to be there, since
    /// the user agrees to it.
    fn asked(&self, columns: usize) -> Vec<String> {
        let problem = self.problem.as_ref().filter(|x| x.fresh.is_some());
        let Some(problem) = problem else {
            return Vec::new();
        };
        let mut rows = self.why(columns);
        if !problem.more.is_empty() {
            rows.extend(wrap(CUT, columns));
        }
        rows
    }

    fn why(&self, columns: usize) -> Vec<String> {
        let problem = self.problem.as_ref();
        let why = problem.map(|problem| &*problem.why).or(self.why_not());
        why.map_or_else(Vec::new, |why| wrap(&clean(why), columns))
    }

    fn reasons(&self, columns: usize) -> Vec<String> {
        let problem = self.problem.as_ref();
        let rows = self.why(columns);
        let must_read =
            |x: &&Problem| x.command.is_some() || x.fresh.is_some() || x.written.is_some();
        let Some(problem) = problem.filter(must_read) else {
            return cut_rows(rows, MOST_REASONS, columns);
        };
        // All of it, for those who can't copy it. So it comes before the rest, which is cut
        // first.
        let command = problem.command.as_ref();
        let command = command.map_or_else(Vec::new, |command| wrap(&clean(&command.text), columns));
        let more = Some(clean(&problem.more)).filter(|more| !more.is_empty());
        let more = more.map_or_else(Vec::new, |more| wrap(&more, columns));
        rows.into_iter().chain(command).chain(more).collect()
    }

    fn hints(&self, is_waiting: bool) -> Vec<Hint> {
        let key = |keys: &str, what, code| Hint::new(keys, what, Target::key(code));
        if is_waiting {
            return vec![key("Esc", "Close", KeyCode::Esc)];
        }
        let is_choice = matches!(
            self.focus,
            Row::Repo | Row::Agent | Row::How | Row::Setup | Row::Move
        );
        let start = self.can_start().then(|| {
            let key = if self.starts_with_enter() {
                "Enter"
            } else {
                "Ctrl+s"
            };
            Hint::new(key, "Start", Target::Key(SEND))
        });
        let fold = match (self.focus, self.reader().is_open()) {
            (Row::Task, true) => Some(key("\u{2190}", "Fold", KeyCode::Left)),
            (Row::Task, false) => Some(key("\u{2192}", "Unfold", KeyCode::Right)),
            _ => None,
        };
        let problem = self.problem.as_ref();
        let has_command = problem.is_some_and(|problem| problem.command.is_some());
        let is_asked = self.is_asked();
        let others = [
            is_asked.then(|| with_ctrl('f', "Start fresh")),
            has_command.then(|| with_ctrl('y', "Copy command")),
            Some(key("Tab", "Next", KeyCode::Tab)),
            // Together they would be too wide for a small window.
            (is_choice && !is_asked).then(|| key("\u{2192}", CHANGE, KeyCode::Right)),
            fold.filter(|_| !is_asked),
            Some(with_ctrl('e', "Editor")),
            Some(key("Esc", "Cancel", KeyCode::Esc)),
        ];
        start
            .into_iter()
            .chain(others.into_iter().flatten())
            .collect()
    }
}

/// With the first and the last visible row and the number of all, if some are hidden.
fn titled(name: &str, visible: usize, [first, last, all]: [usize; 3]) -> String {
    if visible < all {
        format!("{name} (rows {first} to {last} of {all}):")
    } else {
        format!("{name}:")
    }
}

/// What happens in the folder before the first agent starts, in rows. The user agrees to
/// all of it, so nothing of it may look like something else. `second` is the agent that tries
/// the app.
fn before(prepare: &Preparing, second: Option<&str>, columns: usize, how: How) -> Vec<String> {
    let mut rows = Vec::new();
    if let Some(setup) = &prepare.setup {
        let minutes = match prepare.minutes {
            1 => "1 minute".into(),
            minutes => format!("{minutes} minutes"),
        };
        let text = if matches!(how, How::Least) {
            format!("First, your setup runs in its folder, for up to {minutes}:")
        } else {
            format!(
                "First, your setup runs in its folder, unless it has worked there before. It may \
                 take up to {minutes}:"
            )
        };
        rows.extend(wrap(&text, columns));
        let setup = clean_code(setup);
        for line in setup.lines().filter(|line| !line.trim().is_empty()) {
            rows.extend(of_command(line, columns));
        }
    }
    let names = |all: Vec<&CopiedFile>| {
        let names: Vec<String> = all.iter().map(|file| in_one_line(&file.path)).collect();
        names.join(", ")
    };
    if !prepare.files.is_empty() {
        let all = names(prepare.files.iter().collect());
        let text = format!("It gets copies of these files of yours: {all}");
        rows.extend(wrap(&text, columns));
    }
    let secret = prepare.files.iter().filter(|file| file.may_be_secret);
    let secret: Vec<&CopiedFile> = secret.collect();
    if !secret.is_empty() {
        let text = format!(
            "The agent can read {}, which may hold secrets.",
            names(secret)
        );
        rows.extend(wrap(&text, columns));
        if let Some(second) = second {
            let second = clean(second);
            let text = format!("The second agent, {second}, can too when it tries the app.");
            rows.extend(wrap(&text, columns));
        }
    }
    rows
}

/// A line of the setup as it is. What doesn't fit goes on further to the right, or it could
/// pass for a line of its own.
fn of_command(line: &str, columns: usize) -> Vec<String> {
    let rows = chop(line, columns.saturating_sub(4));
    let rows = rows.iter().enumerate();
    rows.map(|(at, row)| format!("{}{row}", if at == 0 { "  " } else { "    " }))
        .collect()
}

/// An agent with its model, if it has to use one.
pub(super) fn named(agent: &str, model: Option<&str>) -> String {
    match model {
        Some(model) => clean(&format!("{agent}, model {model}")),
        None => clean(agent),
    }
}

/// Clears the place of the form and writes its title. Returns the rest.
fn below_title(frame: &mut Frame, body: Rect, (theme, hits): (Theme, &Hits), story: &str) -> Rect {
    frame.render_widget(Clear, body);
    hits.add(body, Target::Pane(Pane::Dialog));
    let [title, rest] = below_name(body);
    let text = format!("Start an agent for {}", clean(story));
    let text = fit(&text, title.width.into());
    frame.render_widget(Line::styled(text, theme.title()), title);
    rest
}

/// The first row, and the rest.
fn below_name(area: Rect) -> [Rect; 2] {
    Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area)
}

/// Before anything is known about the story.
pub(in crate::ui) fn draw_waiting(
    frame: &mut Frame,
    body: Rect,
    theme: Theme,
    hits: &Hits,
    (story, text): (&str, &str),
) {
    let inside = below_title(frame, body, (theme, hits), story);
    draw_alone(frame, inside, hits, (text, Style::new()), theme);
}

pub(super) fn with_ctrl(letter: char, what: &'static str) -> Hint {
    let event = KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL);
    Hint::new(format!("Ctrl+{letter}"), what, Target::Key(event))
}

/// Only a text and the way out.
pub(super) fn draw_alone(
    frame: &mut Frame,
    inside: Rect,
    hits: &Hits,
    (text, style): (&str, Style),
    theme: Theme,
) {
    frame.render_widget(Line::styled(text.to_string(), style), inside);
    let close = [Hint::new("Esc", "Close", Target::key(KeyCode::Esc))];
    if let Some(row) = inside.rows().next_back() {
        let line: Line = close.iter().flat_map(|hint| hint.draw(theme)).collect();
        frame.render_widget(line, row);
        place(hits, row, &close);
    }
}

fn small(number: usize) -> u16 {
    u16::try_from(number).unwrap_or(0)
}

fn draw_facts(frame: &mut Frame, area: Rect, facts: Vec<(&str, String)>, theme: Theme) {
    let [_, area] = beside_margin(area);
    for ((name, text), row) in facts.into_iter().zip(area.rows()) {
        let name = Span::styled(pad(name, LABELS), theme.dim());
        frame.render_widget(Line::from(vec![name, Span::raw(text)]), row);
    }
}
