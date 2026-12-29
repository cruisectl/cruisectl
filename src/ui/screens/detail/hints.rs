//! What an AI told the reviewer, above the files and below the lines that it means. It is no
//! verdict, so nothing here looks like a check that has passed.

use ratatui::text::Span;

use super::Context;
use super::changes::ago;
use super::doc::{About, Doc};
use super::shorten::Long;
use crate::domain::pr_text::span;
use crate::domain::{
    ChangeBody, Changes, CriterionHint, FileChange, HintGap, HintLine, HintPlace, IsThere,
    KnownHints, LineRemark, NoLines, PrId, RiskyPlace, Row, Sha, Side, Subject,
};
use crate::ui::forms::review::SeenHint;
use crate::ui::screens::looks::Looks;
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, pad};

const INDENT: &str = "  ";
/// Of a text below the name of what it is about.
const DEEPER: usize = 4;
/// The columns of what the AI says about a criterion.
const SAYS: usize = 16;
/// In front of a hint between the code.
const MARK: &str = "    AI hint ";
/// So many of the files that the AI didn't get are named. The rest is only counted.
pub const FILES: usize = 10;

const LIMITS: &str =
    "It got only the changed lines and those around them. It can be wrong and miss things.";
const OLDER: &str = "These hints are about an older commit. :hints asks again.";
const NO_PLACE: &str = "It named no risky place. That doesn't mean that there is none.";
const ONE_MADE_UP: &str = "1 more hint was about a file that it didn't get, so it isn't here.";
/// In front of the place of one that the user has put away.
const AWAY: &str = "Put away: ";
const LINE_IS_GONE: &str = "This line can't be found in the new changes. Type :hints to ask again.";
const NOT_SEEN: &str = "It didn't get these, so look at them yourself:";

/// The hints for the pull request in front.
#[derive(Clone, Copy)]
pub struct Hints<'a> {
    known: &'a KnownHints,
    /// Whether they are about the commit on the screen. Its lines have other numbers than
    /// those of an older one.
    is_current: bool,
}

impl<'a> Hints<'a> {
    /// `None` if nobody has asked for some, or as long as the changes aren't here.
    pub fn of(looks: &'a Looks, pr: &PrId) -> Option<Self> {
        let known = looks.hints(pr)?;
        let is_current = looks.changes(pr)?.head == known.head;
        Some(Self { known, is_current })
    }

    pub fn draw(self, doc: &mut Doc, context: &Context) {
        let said = &self.known.said;
        let age = ago(context.now, self.known.at);
        doc.heading(
            &format!("Hints from {}", clean(&self.known.by)),
            &format!("{age}, only you see this"),
        );
        if !self.is_current {
            doc.wrapped(Span::raw(""), OLDER, doc.theme.warning());
        }
        doc.prose_note(LIMITS);
        doc.quoted(INDENT.len(), &said.summary);
        doc.gap();
        if !said.criteria.is_empty() {
            doc.heading("Criteria of the story, as the AI sees them", "");
            said.criteria
                .iter()
                .for_each(|one| draw_criterion(doc, one));
            doc.gap();
        }
        doc.heading("Where to look closely", "");
        if said.places.is_empty() {
            doc.prose_note(NO_PLACE);
        }
        for (index, place) in said.places.iter().enumerate() {
            // Each is a part of its own. Otherwise, the cursor would end up on the next one once
            // this one is put away and has fewer rows.
            doc.part(format!("hint {index}"));
            draw_place(doc, index, place);
        }
        doc.part("after hints");
        match said.made_up {
            0 => {}
            1 => doc.prose_note(ONE_MADE_UP),
            some => doc.prose_note(&format!(
                "{some} more hints were about files that it didn't get, so they aren't here."
            )),
        }
        doc.gap();
        draw_gaps(doc, &said.gaps);
        doc.gap();
    }

    /// What it said about this line. In changes that are only the new ones, removed lines have
    /// the numbers of another version.
    fn below(
        self,
        path: &str,
        row: &Row,
        is_new: bool,
    ) -> impl Iterator<Item = (usize, &'a RiskyPlace)> {
        let places = self.known.said.places.iter().enumerate();
        let places = places.filter(move |(_, place)| self.is_current && !place.is_away);
        places.filter(move |(_, place)| match &place.at {
            HintPlace::Line(of, line) => {
                of == path && line.is_at(row) && !(is_new && line.side == Side::Old)
            }
            _ => false,
        })
    }

    pub fn draw_below(self, doc: &mut Doc, path: &str, row: &Row, is_new: bool) {
        for (index, place) in self.below(path, row, is_new) {
            let first = doc.rows.len();
            let lead = Span::styled(MARK, doc.theme.warning());
            doc.quoted_behind(lead, &one_line(&place.words));
            for row in &mut doc.rows[first..] {
                row.hint = Some(index);
            }
        }
    }

    /// How many hints stand below the lines of this file.
    pub fn count_below(self, file: &FileChange, is_new: bool) -> usize {
        let ChangeBody::Rows(hunks) = &file.body else {
            return 0;
        };
        let rows = hunks.iter().flat_map(|hunk| &hunk.lines);
        rows.map(|row| self.below(&file.path, row, is_new).count())
            .sum()
    }

    /// No hint at a file that the AI didn't get says nothing about it.
    pub fn missing(self, path: &str) -> Option<Missing> {
        let mut gaps = self.known.said.gaps.iter().filter(|_| self.is_current);
        gaps.find_map(|gap| match gap {
            HintGap::File { path: of, .. } if of == path => Some(Missing::All),
            HintGap::PartOfFile { path: of } if of == path => Some(Missing::Part),
            _ => None,
        })
    }

    pub fn draw_missing(self, doc: &mut Doc, path: &str) {
        let text = match self.missing(path) {
            Some(Missing::All) => "No hints here: the AI got none of its lines.",
            Some(Missing::Part) => "The AI got only a part of its lines.",
            None => return,
        };
        doc.wrapped(Span::raw(" ".repeat(DEEPER)), text, doc.theme.dim());
    }

    /// The place with its commit.
    pub fn risky(self, index: usize) -> Option<(&'a Sha, &'a RiskyPlace)> {
        Some((&self.known.head, self.known.said.places.get(index)?))
    }

    /// What a note from this hint is about in these changes, or why there can be none.
    pub fn seen(
        self,
        index: usize,
        changes: &Changes,
    ) -> Option<(Result<LineRemark, &'static str>, SeenHint)> {
        let place = self.known.said.places.get(index)?;
        let words = one_line(&clean(&place.words));
        let (path, line) = match &place.at {
            HintPlace::Texts => (None, None),
            HintPlace::File(path) | HintPlace::UnknownLine(path) => (Some(path), None),
            HintPlace::Line(path, line) => (None, Some((path, *line))),
        };
        let now = line.and_then(|(path, line)| {
            if !self.is_current {
                return place.line.as_ref()?.now_in(changes);
            }
            let mut files = changes.files.iter();
            line.remark(files.find(|file| file.path == *path)?)
        });
        let hint = SeenHint {
            words: path.map_or_else(|| words.clone(), |path| format!("{}: {words}", span(path))),
            is_for_text: line.is_none(),
            is_older: !self.is_current,
        };
        Some((now.ok_or(LINE_IS_GONE), hint))
    }

    /// The file of a place, and the line if it can be found.
    pub fn place(self, index: usize) -> Option<(&'a str, Option<HintLine>)> {
        match &self.known.said.places.get(index)?.at {
            HintPlace::Texts => None,
            HintPlace::File(path) | HintPlace::UnknownLine(path) => Some((path, None)),
            HintPlace::Line(path, line) => Some((path, self.is_current.then_some(*line))),
        }
    }
}

/// What the AI didn't get of a file.
#[derive(Clone, Copy)]
pub enum Missing {
    All,
    Part,
}

impl Missing {
    /// Behind the name of a file whose lines aren't shown.
    pub fn short(self) -> &'static str {
        match self {
            Self::All => "the AI got none of it",
            Self::Part => "the AI got a part of it",
        }
    }
}

/// Says why something of an AI that may be there isn't shown. That it is on its way isn't worth a
/// word, because mostly there is nothing.
pub fn draw_problem(doc: &mut Doc, looks: &Looks, at: &Subject, context: &Context) {
    let what = match at {
        Subject::Replies(_) => "Answers",
        Subject::Split(_) => "Split",
        _ => "Hints",
    };
    let state = looks.state(at, context.now, context.theme);
    let problem =
        state.and_then(|(text, style)| Some((text.strip_prefix(LOOK)?.to_owned(), style)));
    if let Some((why, style)) = problem {
        doc.wrapped(Span::raw(""), &format!("{LOOK} {what}:{why}"), style);
        doc.gap();
    }
}

/// No sign and no color: nobody has checked it.
fn draw_criterion(doc: &mut Doc, hint: &CriterionHint) {
    let says = match hint.is_there {
        IsThere::Yes => "Seems done",
        IsThere::No => "Seems missing",
        IsThere::Unsure => "Can't tell",
    };
    let says = Span::raw(format!("{INDENT}{}", pad(says, SAYS)));
    let path = clean(hint.path.as_deref().unwrap_or_default());
    doc.line_with(vec![says], Long::path(doc.dim(path)), Vec::new());
    doc.quoted(DEEPER, &hint.criterion);
    if let Some(words) = &hint.words {
        doc.quoted(DEEPER, &format!("Why: {}", one_line(words)));
    }
}

fn draw_place(doc: &mut Doc, index: usize, place: &RiskyPlace) {
    let first = doc.rows.len();
    let (path, after) = match &place.at {
        HintPlace::Texts => ("The texts of the pull request or its story", String::new()),
        HintPlace::File(path) => (path.as_str(), String::new()),
        HintPlace::UnknownLine(path) => (path.as_str(), ", but it isn't clear where".into()),
        HintPlace::Line(path, line) => (
            path.as_str(),
            match line.side {
                Side::New => format!(":{}", line.number),
                Side::Old => format!(", removed line {}", line.number),
            },
        ),
    };
    if place.is_away {
        // It can come back, so it still has a row.
        let (lead, after) = (doc.dim(format!("{INDENT}{AWAY}")), doc.dim(after));
        doc.line_with(vec![lead], Long::path(doc.dim(clean(path))), vec![after]);
    } else {
        let long = Long::path(Span::raw(clean(path)));
        doc.line_with(vec![Span::raw(INDENT)], long, vec![Span::raw(after)]);
        doc.quoted(DEEPER, &place.words);
    }
    for row in &mut doc.rows[first..] {
        row.about = Some(About::Hint(index));
    }
}

pub fn draw_gaps(doc: &mut Doc, gaps: &[HintGap]) {
    if gaps.is_empty() {
        return;
    }
    doc.prose_note(NOT_SEEN);
    let is_file = |gap: &&HintGap| matches!(gap, HintGap::File { .. } | HintGap::PartOfFile { .. });
    let (mut files, others): (Vec<_>, Vec<_>) = gaps.iter().partition(is_file);
    // Nothing else on the page tells of them.
    for gap in others {
        doc.wrapped(Span::raw(INDENT), &gap.words(), doc.theme.dim());
    }
    files.sort_by_key(|gap| !is_private(gap));
    let (named, more) = files.split_at(files.len().min(FILES));
    for gap in named {
        draw_file_gap(doc, gap);
    }
    if more.is_empty() {
        return;
    }
    let private = match more.iter().filter(|gap| is_private(gap)).count() {
        0 => String::new(),
        1 => ", 1 of them looks like a key or a login".into(),
        some => format!(", {some} of them look like a key or a login"),
    };
    let text = format!("and {} more{private}", more.len());
    doc.wrapped(Span::raw(INDENT), &text, doc.theme.dim());
}

fn is_private(gap: &HintGap) -> bool {
    let why = match gap {
        HintGap::File { why, .. } => Some(why),
        _ => None,
    };
    why == Some(&NoLines::Private)
}

/// In one row, since a name can hold spaces and would pass for another gap in the next one.
fn draw_file_gap(doc: &mut Doc, gap: &HintGap) {
    let (before, path, after) = match gap {
        HintGap::File { path, why } => ("", path, format!(" ({})", why.words())),
        HintGap::PartOfFile { path } => ("a part of ", path, String::new()),
        _ => return,
    };
    let before = doc.dim(format!("{INDENT}{before}"));
    let path = Long::path(doc.dim(clean(path)));
    let after = doc.dim(after);
    doc.line_with(vec![before], path, vec![after]);
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
