//! Draws the title, the tabs and the text of the open one.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::doc::{About, Doc, GAP};
use super::pager::Pager;
use super::reading::Reading;
use super::shorten::{LEAST, Long, fit_line, fit_path, fit_with, name};
use super::subject::Subject;
use super::{Context, Detail, PageKeys, Tab, View, agent, search, words};
use crate::domain::{ItemRef, Run, Snapshot, StoryKey};
use crate::ui::Cmd;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::text::{clean, fit, width, wrap};
use crate::ui::theme::Theme;
use crate::ui::unsaved::{edit_mark, key_text};

/// Between the keys that switch the pull request, and what follows them.
const BETWEEN_KEYS: &str = "/";
const TO_SWITCH: &str = " to switch";
/// Rows for what is wrong with the text.
const MAX_STATE: usize = 3;

/// Where the parts of a page go.
pub(in crate::ui) struct PagePlaces {
    pub title: Rect,
    pub tabs: Rect,
    pub text: Rect,
}

impl PagePlaces {
    /// In a pane, with an empty row between the tabs and the text.
    fn in_pane(area: Rect) -> Self {
        let row = |index: u16| {
            let row = Rect {
                y: area.y.saturating_add(index),
                height: 1,
                ..area
            };
            row.intersection(area)
        };
        let above = area.height.min(3);
        Self {
            title: row(0),
            tabs: row(1),
            text: Rect {
                y: area.y + above,
                height: area.height - above,
                ..area
            },
        }
    }
}

/// What the row with the title has on both sides of it.
#[derive(Default)]
pub(in crate::ui) struct PageEdges {
    /// Where `Esc` leads in the end, and what a click on that does. It gives way to the name
    /// of the open item.
    pub way_back: Option<(String, Target)>,
    /// Behind the state, each with the gap before it.
    pub marks: Vec<PageMark>,
    /// Behind those, if the title doesn't need the room.
    pub extra: Option<PageMark>,
}

pub(in crate::ui) struct PageMark {
    pub gap: usize,
    pub text: Span<'static>,
    pub target: Option<Target>,
}

impl PageMark {
    fn columns(&self) -> usize {
        self.gap + self.text.width()
    }
}

impl PageEdges {
    /// Between the way back and the title.
    const BETWEEN: &str = " / ";

    /// The name of the way back in at most `room` columns, but never nothing.
    fn way_back_in(&self, room: usize) -> Option<String> {
        let (name, _) = self.way_back.as_ref()?;
        let room = room.saturating_sub(width(Self::BETWEEN)).max(1);
        Some(fit_name(name, room))
    }

    fn place(&self, hits: &Hits, row: Rect, drawn: &TitleRow) {
        let target = self.way_back.as_ref().map(|(_, target)| target.clone());
        hits.add_row(row, [(drawn.way_back, target)]);
        let marks = &drawn.marks;
        let taken: usize = marks.iter().map(|mark| mark.columns()).sum();
        let before = usize::from(row.width).saturating_sub(taken);
        let parts = marks
            .iter()
            .flat_map(|mark| [(mark.gap, None), (mark.text.width(), mark.target.clone())]);
        hits.add_row(row, [(before, None)].into_iter().chain(parts));
    }
}

impl Detail {
    /// In a pane, which has a title of its own.
    pub(in crate::ui) fn draw(&self, frame: &mut Frame, area: Rect, view: &View, keys: PageKeys) {
        let edges = PageEdges::default();
        self.draw_parts(frame, &PagePlaces::in_pane(area), view, (keys, &edges));
    }

    /// How the item before the open one is called there. Of an issue of the same repo, the
    /// number is enough.
    pub(in crate::ui) fn name_of_before(&self, before: &Self, s: &Snapshot) -> String {
        let repo_of = |item: &ItemRef| match item {
            ItemRef::Story(key) => key.issue().map(|(repo, _)| repo.to_string()),
            _ => None,
        };
        let repo = repo_of(&self.item);
        let of_story = |key: &StoryKey| match key.issue() {
            Some((of, number)) if repo.as_deref() == Some(of) => format!("#{number}"),
            _ => clean(key_text(key, s)),
        };
        let found = Subject::find(&before.item, s);
        let work = found.as_ref().and_then(|found| found.works.first());
        let run = found.as_ref().and_then(|found| found.run);
        match (&before.item, work, run) {
            (ItemRef::Story(key), ..) => of_story(key),
            (ItemRef::Work(_), Some(work), _) if work.story.own_task().is_some() => {
                name(&work.branch)
            }
            (ItemRef::Work(_), Some(work), _) => of_story(&work.story),
            (ItemRef::Run(_), _, Some(run)) => name(&run.workflow),
            _ => before.name(),
        }
    }

    pub(in crate::ui) fn draw_parts(
        &self,
        frame: &mut Frame,
        places: &PagePlaces,
        view: &View,
        (keys, edges): (PageKeys, &PageEdges),
    ) {
        let PageKeys { switch, steps } = keys;
        self.steps.replace(steps);
        let Some(subject) = Subject::find(&self.item, view.snapshot) else {
            return;
        };
        let context = Context {
            width: usize::from(places.text.width),
            now: view.now,
            too_long_ago: view.too_long_ago(),
            theme: view.theme,
        };
        self.drawn.set(context);
        let row = title(&subject, &context, edges);
        edges.place(view.hits, places.title, &row);
        frame.render_widget(row.line, places.title);
        self.draw_tabs(frame, places.tabs, &subject, view);

        let area = places.text;
        let keys: Vec<&str> = switch.iter().map(|(key, _)| key.as_str()).collect();
        let keys = keys.join(BETWEEN_KEYS);
        let pinned = self.pinned(&subject, &context, &keys);
        if let (Some(line), Some(row)) = (pinned.first(), area.rows().next()) {
            place_switch(view.hits, row, line, &switch);
        }
        let height = u16::try_from(pinned.len()).unwrap_or(area.height);
        for (line, row) in pinned.into_iter().zip(area.rows()) {
            frame.render_widget(line, row);
        }
        let below = Rect {
            y: area.y + height.min(area.height),
            height: area.height.saturating_sub(height),
            ..area
        };
        let doc = self.prepared_text(&subject, &context);
        self.draw_text(frame, below, &doc, view.hits);
    }

    /// The text, and below it the search and the place if there is a need.
    fn draw_text(&self, frame: &mut Frame, area: Rect, doc: &Doc, hits: &Hits) {
        let is_cut = doc.rows.len() > usize::from(area.height);
        let selection = self.selection(doc);
        let has_footer = is_cut || !self.search.is_empty() || selection.is_some();
        let text = Rect {
            height: area.height.saturating_sub(u16::from(has_footer)),
            ..area
        };
        let matches = self.prepared.matches(doc, &self.search);
        let pager = &self.pagers[self.tab.index()];
        let text = with_margin(text);
        let (top, bottom) = pager.draw(frame, text, doc, (true, &matches));
        hits.add(text, Target::Pane(Pane::Text));
        hits.choose(pager.cursor_in(text));
        Pager::place(hits, text, doc, (top, bottom), Target::Row);
        let selected = |row: usize| selection.as_ref().is_some_and(|rows| rows.contains(&row));
        for (index, row) in (top..bottom).zip(text.rows()) {
            if selected(index) {
                let style = Style::new().reversed();
                frame.buffer_mut().set_style(row, style);
            }
        }
        let Some(footer) = area.rows().next_back().filter(|_| has_footer) else {
            return;
        };
        let place = if is_cut {
            format!("{}-{bottom} of {}", top + 1, doc.rows.len())
        } else {
            String::new()
        };
        let room = usize::from(area.width).saturating_sub(width(&place) + 2);
        if let Some(rows) = selection {
            let rows = doc.rows.get(rows).unwrap_or_default();
            let lines = rows.iter().filter_map(|row| row.about);
            let mut lines: Vec<_> = lines.filter(|x| matches!(x, About::Line { .. })).collect();
            // What stands below a line isn't one more.
            lines.dedup();
            let lines = words::count(lines.len(), "line", "lines");
            let text = format!("{lines} selected");
            frame.render_widget(Line::styled(text, doc.theme.dim()), footer);
        } else if !self.search.is_empty() {
            let rows = search::starts(&matches);
            let found = found(&rows, pager.index(doc));
            let found = match self.folded_count() {
                0 => found,
                1 => format!("{found}, 1 file is folded"),
                more => format!("{found}, {more} files are folded"),
            };
            let name = clean(&self.search);
            let name = fit(&name, room.saturating_sub(width(&found) + 11));
            let text = format!("Search: {name}   {found}");
            frame.render_widget(Line::styled(text, doc.theme.dim()), footer);
        }
        let place = Line::styled(place, doc.theme.dim());
        frame.render_widget(place.right_aligned(), footer);
    }

    fn draw_tabs(&self, frame: &mut Frame, row: Rect, subject: &Subject, view: &View) {
        // The names of the tabs bring their own padding, as those of the screens do.
        let row = with_margin(row);
        let tabs = subject.tabs();
        let names = |is_short: bool| -> Vec<String> {
            let name = |tab: &Tab| tab_text(*tab, *tab == self.tab, is_short);
            tabs.iter().map(name).collect()
        };
        let mut texts = names(false);
        let columns: usize = texts.iter().map(|text| width(text) + 1).sum();
        // The last one needs no gap behind it.
        let is_short = columns > usize::from(row.width) + 1;
        if is_short {
            texts = names(true);
        }
        let gap = usize::from(!is_short);
        let mut spans = Vec::new();
        let mut parts = Vec::new();
        for (tab, text) in tabs.iter().zip(texts) {
            let number = u8::try_from(tab.index() + 1).ok();
            let target = number.map(|number| Target::Cmd(Cmd::Tab(number)));
            parts.extend([(width(&text), target), (gap, None)]);
            let style = if *tab == self.tab {
                view.theme.tab()
            } else {
                Style::new()
            };
            spans.extend([Span::styled(text, style), Span::raw(" ".repeat(gap))]);
        }
        view.hits.add_row(row, parts);
        frame.render_widget(Line::from(spans), row);
        if self.tab == Tab::Story && self.reading().is_some_and(Reading::is_updating) {
            // The style of a whole line would also dim the names of the tabs.
            let note = Line::from(Span::styled("Updating...", view.theme.dim()));
            frame.render_widget(note.right_aligned(), row);
        }
    }

    /// Says that the text is still loading or old, and why.
    fn state_of_story(&self, context: &Context) -> Vec<Line<'static>> {
        let state = self
            .reading()
            .and_then(|r| r.state(context.now, context.theme));
        let Some((text, style)) = state else {
            return Vec::new();
        };
        let rows = wrap(&text, context.width).into_iter().take(MAX_STATE);
        let rows = rows.map(|row| Line::styled(row, style));
        rows.chain([Line::default()]).collect()
    }

    /// What stays above the text while it scrolls.
    fn pinned(&self, subject: &Subject, context: &Context, switch: &str) -> Vec<Line<'static>> {
        if self.tab == Tab::Story {
            return self.state_of_story(context);
        }
        // The questions of works are in the text, since there can be several.
        if self.tab == Tab::Agent && !subject.works.is_empty() {
            return Vec::new();
        }
        if self.tab == Tab::Agent {
            let newest = subject.newest_session();
            return newest.map_or(Vec::new(), |newest| agent::pinned(newest, context));
        }
        // Without a story the pull request is in the title already.
        let place = |index: usize, all: usize| match all {
            1 => String::new(),
            all if switch.is_empty() => format!("{GAP}{} of {all}", index + 1),
            all => format!("{GAP}{} of {all}, {switch}{TO_SWITCH}", index + 1),
        };
        let Some((index, pr)) = self.shown_pr(subject) else {
            return self.pinned_folder(subject, context, place);
        };
        let is_alone = self.in_turn(subject).len() == 1;
        if !self.tab.is_for_pr() || (subject.story.is_none() && is_alone) {
            return Vec::new();
        }
        let place = place(index, self.in_turn(subject).len());
        let state = format!("   {}{place}", words::pr_state(pr));
        let title = format!("#{} {}", pr.id.number, clean(&pr.title));
        let title = Long::text(Span::styled(title, context.theme.title()));
        let state = Span::styled(state, context.theme.dim());
        let (line, _) = fit_with(Vec::new(), title, vec![state], context.width);
        vec![line, Line::default()]
    }
}

/// In little room, only the open tab says more than its key.
fn tab_text(tab: Tab, is_open: bool, is_short: bool) -> String {
    let key = tab.index() + 1;
    if is_open {
        format!("[{key} {}]", tab.name())
    } else if is_short {
        format!(" {key} ")
    } else {
        format!(" {key} {} ", tab.name())
    }
}

/// Makes the keys clickable that stand at the end of the line, if they are not
/// cut off.
fn place_switch(hits: &Hits, row: Rect, line: &Line, switch: &[(String, Cmd)]) {
    let keys: Vec<&str> = switch.iter().map(|(key, _)| key.as_str()).collect();
    let end = keys.join(BETWEEN_KEYS) + TO_SWITCH;
    if switch.is_empty() || !line.to_string().ends_with(&format!(", {end}")) {
        return;
    }
    let before = (line.width() - width(&end), None);
    let keys = switch.iter().flat_map(|(key, cmd)| {
        let key = (width(key), Some(Target::Cmd(*cmd)));
        [key, (BETWEEN_KEYS.len(), None)]
    });
    hits.add_row(row, [before].into_iter().chain(keys));
}

/// A name in at most `room` columns. An issue keeps its number and loses the owner of its
/// repo first.
fn fit_name(name: &str, room: usize) -> String {
    if name.contains('/') && name.contains('#') {
        fit_path(name, room)
    } else {
        fit(name, room)
    }
}

/// The first row, and what of the edges had room.
#[derive(Default)]
struct TitleRow<'a> {
    line: Line<'static>,
    /// The columns of the name that leads back.
    way_back: usize,
    marks: Vec<&'a PageMark>,
}

/// The name of the item on the left and its state on the right, between the edges.
fn title<'a>(subject: &Subject, context: &Context, edges: &'a PageEdges) -> TitleRow<'a> {
    let theme = context.theme;
    let (name, text, state) = if let Some(story) = subject.story {
        let name = words::story_key(&story.key, subject.snapshot);
        let parent = story.sub_task_of.as_ref();
        let parent = parent.map(|key| format!("Sub-task of {}: ", clean(&key.0)));
        (
            name,
            parent.unwrap_or_default() + &clean(&story.title),
            vec![Span::raw(match edit_mark(story, subject.snapshot) {
                Some(mark) => format!("{mark} · {}", clean(&story.status.name)),
                None => clean(&story.status.name),
            })],
        )
    } else if let Some(pr) = subject.prs.first() {
        let name = format!("#{}", pr.id.number);
        (name, clean(&pr.title), vec![Span::raw(words::pr_state(pr))])
    } else if let Some(run) = subject.run {
        let state = words::run_mark(run.state, theme).spans().into();
        let least = width(&name(&run.workflow)) + LEAST;
        return with_state(context, state, (edges, least), |room| {
            run_title(run, theme, room)
        });
    } else if let Some(work) = subject.works.first() {
        let story = subject.snapshot.story_of_work(work);
        let state = words::work_mark(work, theme).spans().into();
        (clean(&story), clean(&work.branch), state)
    } else {
        return TitleRow::default();
    };
    let gap = "  ";
    let least = width(&name) + gap.len() + width(&text).min(LEAST);
    let text = Span::styled(text, theme.title());
    with_state(context, state, (edges, least), |room| {
        let name = fit_name(&name, room.saturating_sub(gap.len() + 1));
        let name = Span::styled(name + gap, theme.key());
        fit_line(vec![name, text], room).0
    })
}

/// A title in the room that the state on the right leaves. The way back leaves it at least
/// that many columns.
fn with_state<'a>(
    context: &Context,
    state: Vec<Span<'static>>,
    (edges, least): (&'a PageEdges, usize),
    title: impl FnOnce(usize) -> Line<'static>,
) -> TitleRow<'a> {
    let (mut right, _) = fit_line(state, context.width / 3);
    let of_marks: usize = edges.marks.iter().map(PageMark::columns).sum();
    let room = context.width.saturating_sub(right.width() + of_marks + 2);
    let name = edges.way_back_in(room.saturating_sub(least));
    let way_back = name.as_deref().map_or(0, width);
    let before = name.map(|name| name + PageEdges::BETWEEN);
    let mut left = Line::from(before.unwrap_or_default());
    left.extend(title(room.saturating_sub(left.width())));
    let free = context
        .width
        .saturating_sub(left.width() + right.width() + of_marks);

    let extra = edges.extra.iter();
    let extra = extra.filter(|extra| extra.columns() + 2 <= free);
    let marks: Vec<&PageMark> = edges.marks.iter().chain(extra).collect();
    for mark in &marks {
        let gap = Span::raw(" ".repeat(mark.gap));
        right.spans.extend([gap, mark.text.clone()]);
    }
    let gap = context.width.saturating_sub(left.width() + right.width());
    left.push_span(" ".repeat(gap));
    left.extend(right);
    TitleRow {
        line: left,
        way_back,
        marks,
    }
}

/// The workflow, repo and branch of a run. The repo gives way first, then the
/// workflow, because the branch can be the version that is deployed.
fn run_title(run: &Run, theme: Theme, room: usize) -> Line<'static> {
    let repo = clean(&run.repo);
    let branch = format!("  {}", clean(&run.branch));
    let others = width("  ") + width(&repo).min(LEAST) + width(&branch);
    let workflow = fit(
        &clean(&run.workflow),
        room.saturating_sub(others).max(LEAST),
    );
    let workflow = Span::styled(format!("{workflow}  "), theme.key());
    let repo = Long::text(Span::styled(repo, theme.title()));
    let branch = Span::styled(branch, theme.title());
    fit_with(vec![workflow], repo, vec![branch], room).0
}

/// Which of the rows with a match has the cursor.
fn found(rows: &[usize], at: usize) -> String {
    match rows.iter().position(|row| *row == at) {
        _ if rows.is_empty() => "no match".into(),
        Some(index) => format!("{} of {}", index + 1, rows.len()),
        None => format!("{} found", rows.len()),
    }
}

/// The area with the empty column on its left, which is there for the cursor.
pub fn with_margin(area: Rect) -> Rect {
    let left = area.x.saturating_sub(1);
    Rect {
        x: left,
        width: area.right() - left,
        ..area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pane can be as small as that in a small window with many of them.
    #[test]
    fn a_pane_with_few_rows_has_the_title_first() {
        for height in 0..=4 {
            let area = Rect::new(3, 5, 40, height);
            let places = PagePlaces::in_pane(area);
            let rows = [places.title, places.tabs, places.text].map(|part| part.height);
            let text = height.saturating_sub(3);
            assert_eq!(rows, [height.min(1), u16::from(height > 1), text]);
            for part in [places.title, places.tabs, places.text] {
                assert_eq!(part.intersection(area), part, "{height}: {part}");
            }
        }
    }
}
