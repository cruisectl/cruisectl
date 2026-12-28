//! The rows of the list, and what is said about each of them.

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::super::list::Entry;
use super::super::looks::place;
use super::super::table::Group;
use super::super::words::age;
use super::super::{PutAway, View};
use crate::domain::noticed::{
    Noticed, NoticedFile, NoticedId, NoticedPage, NoticedPutAway, NoticedStoryGap, Origin,
};
use crate::domain::{FilePlace, Snapshot};
use crate::ui::hits::{NoticedRow, Spot};
use crate::ui::signs::{FOLDED, LOOK, OPEN};
use crate::ui::text::{clean, wrap};
use crate::ui::theme::Theme;

pub(super) struct Row {
    id: NoticedRow,
    sign: &'static str,
    title: String,
    /// How many are in its group, if there are several.
    alike: String,
    file: String,
    at: Option<Timestamp>,
    /// What the filter looks through.
    words: Vec<String>,
}

impl Entry for Row {
    type Id = NoticedRow;

    fn id(&self) -> NoticedRow {
        self.id
    }

    fn spot(&self) -> Spot {
        Spot::Noticed(self.id)
    }

    fn texts(&self) -> Vec<&str> {
        self.words.iter().map(String::as_str).collect()
    }
}

impl Row {
    pub fn cells(&self, now: Timestamp, theme: Theme) -> Vec<Span<'static>> {
        let sign = match self.id {
            NoticedRow::Gap(_) | NoticedRow::Missing(_) => theme.warning(),
            NoticedRow::Group(_) | NoticedRow::One(_) => theme.dim(),
        };
        let age = self.at.map_or_else(String::new, |at| age(now, at));
        vec![
            Span::styled(self.sign, sign),
            Span::raw(self.title.clone()),
            Span::raw(self.alike.clone()),
            Span::styled(self.file.clone(), theme.dim()),
            Span::styled(age, theme.dim()),
        ]
    }

    fn missing(id: NoticedRow, title: String, at: Option<Timestamp>) -> Self {
        Self {
            id,
            sign: LOOK,
            words: vec![title.clone()],
            title,
            alike: String::new(),
            file: String::new(),
            at,
        }
    }

    fn of_group(group: &[Noticed], is_open: bool) -> Option<Self> {
        let (oldest, newest) = (group.first()?, group.last()?);
        let has_several = group.len() > 1;
        Some(Self {
            id: NoticedRow::Group(oldest.id()),
            sign: match (has_several, is_open) {
                (false, _) => "",
                (true, false) => FOLDED,
                (true, true) => OPEN,
            },
            title: clean(oldest.what.as_str()),
            alike: if has_several {
                format!("{} alike", group.len())
            } else {
                String::new()
            },
            file: file_name(oldest),
            at: Some(newest.from.at),
            words: group.iter().flat_map(words).collect(),
        })
    }

    fn of_one(one: &Noticed) -> Self {
        Self {
            id: NoticedRow::One(one.id()),
            sign: "",
            title: format!("  {}", clean(one.what.as_str())),
            alike: String::new(),
            file: file_name(one),
            at: Some(one.from.at),
            words: words(one),
        }
    }
}

fn words(one: &Noticed) -> Vec<String> {
    let why = one.why.as_ref().map(|why| why.as_str().to_owned());
    let path = one.file.place().map(place);
    let texts = [Some(one.what.as_str().to_owned()), why, path];
    let story = Some(one.from.story.0.clone());
    texts.into_iter().chain([story]).flatten().collect()
}

/// Without its folders, which stand below the list.
fn file_name(one: &Noticed) -> String {
    let short = |full: &FilePlace| {
        let name = full.path.rsplit('/').next().unwrap_or(&full.path);
        place(&FilePlace {
            path: name.into(),
            line: full.line,
        })
    };
    one.file.place().map_or_else(String::new, short)
}

fn counted(count: usize) -> String {
    match count {
        1 => "1 note".into(),
        count => format!("{count} notes"),
    }
}

/// What is missing, and then the groups of each repo, the one with the newest note first.
pub(super) fn groups(page: &NoticedPage, open: &[NoticedId]) -> Vec<Group<Row>> {
    let mut all: Vec<Group<Row>> = Vec::new();
    let missing = missing(page);
    if !missing.is_empty() {
        all.push(Group {
            name: "Not complete".into(),
            note: String::new(),
            entries: missing,
            empty: "",
        });
    }
    let mut repos: Vec<(&str, usize, Vec<Row>)> = Vec::new();
    for group in &page.groups {
        let Some(oldest) = group.first() else {
            continue;
        };
        let is_open = open.contains(&oldest.id());
        let repo = oldest.from.repo.as_str();
        let index = repos.iter().position(|(name, ..)| *name == repo);
        let index = index.unwrap_or_else(|| {
            repos.push((repo, 0, Vec::new()));
            repos.len() - 1
        });
        let (_, count, rows) = &mut repos[index];
        *count += group.len();
        rows.extend(Row::of_group(group, is_open));
        if is_open && group.len() > 1 {
            rows.extend(group.iter().map(Row::of_one));
        }
    }
    all.extend(repos.into_iter().map(|(name, count, entries)| Group {
        name: clean(name),
        note: counted(count),
        entries,
        empty: "",
    }));
    all
}

fn missing(page: &NoticedPage) -> Vec<Row> {
    let gaps = page.gaps.iter().filter_map(|gap| {
        let id = NoticedRow::Gap(*gap.steps.first()?);
        Some(Row::missing(id, what_is_missing(gap), Some(gap.at)))
    });
    let older = match page.older {
        0 => None,
        1 => Some("1 older note isn't here. Put others away to see it.".into()),
        count => Some(format!(
            "{count} older notes aren't here. Put others away to see them."
        )),
    };
    let others = older
        .into_iter()
        .chain(page.problems.iter().map(|x| clean(x)));
    let others = others.enumerate();
    let others = others.map(|(nth, text)| Row::missing(NoticedRow::Missing(nth), text, None));
    gaps.chain(others).collect()
}

fn what_is_missing(gap: &NoticedStoryGap) -> String {
    let story = clean(&gap.story.0);
    let notes = match gap.left_out {
        0 => return format!("{story}: nobody could read what an agent noticed"),
        1 => "1 more note is",
        count => &format!("{count} more notes are"),
    };
    let least = if gap.may_be_more { "at least " } else { "" };
    format!("{story}: {least}{notes} missing")
}

/// Every row that there can be.
pub(super) fn all(page: &NoticedPage) -> Vec<NoticedRow> {
    let open: Vec<_> = page
        .groups
        .iter()
        .filter_map(|group| group.first())
        .collect();
    let open: Vec<_> = open.into_iter().map(Noticed::id).collect();
    let rows = groups(page, &open)
        .into_iter()
        .flat_map(|group| group.entries);
    rows.map(|row| row.id).collect()
}

/// Those that a row is about, the oldest one first.
pub(super) fn notes(page: &NoticedPage, row: NoticedRow) -> &[Noticed] {
    let all = page.groups.iter();
    let found = match row {
        NoticedRow::Group(id) => {
            let is_it = |group: &&Vec<Noticed>| group.first().is_some_and(|one| one.id() == id);
            all.clone().find(is_it).map(Vec::as_slice)
        }
        NoticedRow::One(id) => all
            .clone()
            .flat_map(|group| group.chunks(1))
            .find(|one| one[0].id() == id),
        NoticedRow::Gap(_) | NoticedRow::Missing(_) => None,
    };
    found.unwrap_or_default()
}

fn gap_of(page: &NoticedPage, row: NoticedRow) -> Option<&NoticedStoryGap> {
    let NoticedRow::Gap(step) = row else {
        return None;
    };
    page.gaps
        .iter()
        .find(|gap| gap.steps.first() == Some(&step))
}

/// As an [`Origin`] has it.
pub(super) fn site_of(snapshot: &Snapshot) -> Option<String> {
    let account = snapshot.account.as_ref();
    account.map(|account| account.site.to_ascii_lowercase())
}

/// How many rows its text needs at most. The age gets longer while the list stays the same.
pub(super) fn height(page: &NoticedPage, row: NoticedRow, view: &View, columns: usize) -> usize {
    let longest = |_| "9999d ago".to_owned();
    lines(page, row, view, columns, longest).len()
}

/// All that is known about it, for below the list.
pub(super) fn text(
    page: &NoticedPage,
    row: NoticedRow,
    view: &View,
    columns: usize,
) -> Vec<Line<'static>> {
    let ago = |at| match age(view.now, at).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    };
    lines(page, row, view, columns, ago)
}

fn lines(
    page: &NoticedPage,
    row: NoticedRow,
    view: &View,
    columns: usize,
    ago: impl Fn(Timestamp) -> String,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut say = |text: &str, style: Style| {
        let rows = wrap(text, columns).into_iter();
        lines.extend(rows.map(|row| Line::styled(row, style)));
    };
    let dim = view.theme.dim();
    if let Some(gap) = gap_of(page, row) {
        say(&what_is_missing(gap), Style::new().bold());
        say(
            "cruisectl keeps up to five notes of each step, and none that it can't read.",
            Style::new(),
        );
        say(
            &source(
                gap.site.as_deref(),
                &gap.repo,
                &gap.story.0,
                &ago(gap.at),
                view,
            ),
            dim,
        );
        return lines;
    }
    let notes = notes(page, row);
    let Some(one) = notes.first() else {
        // Too long for its row, perhaps.
        let mut rows = missing(page).into_iter();
        if let Some(row) = rows.find(|other| other.id == row) {
            say(&row.title, Style::new());
        }
        return lines;
    };
    say(&clean(one.what.as_str()), Style::new().bold());
    match &one.why {
        Some(why) => say(
            &format!("Why it matters: {}", clean(why.as_str())),
            Style::new(),
        ),
        None => say("The agent didn't say why it matters.", dim),
    }
    match &one.file {
        NoticedFile::There(file) => say(&place(file), Style::new()),
        NoticedFile::Unread(file) => say(
            &format!(
                "{}, but nobody could look whether it is there.",
                place(file)
            ),
            Style::new(),
        ),
        NoticedFile::NotThere => say("The agent named a file that isn't there.", dim),
        NoticedFile::NotNamed => say("The agent named no file.", dim),
    }
    let Origin {
        site,
        repo,
        story,
        at,
        ..
    } = &one.from;
    say(
        &source(site.as_deref(), repo, &story.0, &ago(*at), view),
        dim,
    );
    match notes.len() {
        0 | 1 => {}
        2 => say(
            "1 more is about the same file or says nearly the same.",
            dim,
        ),
        count => say(
            &format!(
                "{} more are about the same file or say nearly the same.",
                count - 1
            ),
            dim,
        ),
    }
    lines
}

/// Where it comes from. The site only stands there if it is another one than on the board.
fn source(site: Option<&str>, repo: &str, story: &str, ago: &str, view: &View) -> String {
    let here = site_of(view.snapshot);
    let site = site.filter(|site| Some(*site) != here.as_deref());
    let site = site.map_or_else(String::new, |site| format!(" at {}", clean(site)));
    format!("From {}{site} in {}, {ago}", clean(story), clean(repo))
}

/// What the row stands for, all of it, and the question.
pub(super) fn put_away(page: &NoticedPage, row: NoticedRow) -> Option<PutAway> {
    if let Some(gap) = gap_of(page, row) {
        return Some(PutAway {
            question: vec![
                "Hide this for good?".into(),
                String::new(),
                what_is_missing(gap),
                String::new(),
                "Nothing else is lost, because cruisectl doesn't have these notes.".into(),
            ],
            what: NoticedPutAway {
                noticed: Vec::new(),
                gaps: gap.steps.clone(),
            },
        });
    }
    let notes = notes(page, row);
    let (first, last) = match notes.len() {
        0 => return None,
        1 => ("Delete this note?".into(), "Nothing can bring it back."),
        count => (
            format!("Delete these {count} notes?"),
            "Nothing can bring them back.",
        ),
    };
    // All of them: some can have come after the user looked, and a yes counts only once the
    // end of the question was on the screen.
    let named = notes.iter();
    let named = named.map(|one| format!("- {}", clean(one.what.as_str())));
    let head = [first, String::new()].into_iter();
    let end = [String::new(), last.into()];
    Some(PutAway {
        question: head.chain(named).chain(end).collect(),
        what: NoticedPutAway {
            noticed: notes.iter().map(Noticed::id).collect(),
            gaps: Vec::new(),
        },
    })
}
