//! The changed files of a pull request.

use crate::ui::signs::{self, LOOK};
use std::collections::BTreeMap;

use jiff::Timestamp;
use ratatui::text::Span;

use super::Context;
use super::diff::{self, Below, ReadFrom};
use super::doc::{About, Doc, GAP, removed};
use super::hints::{self, Hints, Missing};
use super::said::{self, ByFile, Said};
use super::shorten::{LEAST, Long, fit_path};
use super::since::{Lost, Shown};
use super::split;
use super::words::{age, count};
use crate::domain::{
    ChangeBody, ChangeKind, Changes, FileChange, LineRemark, Person, Pr, ReviewDraft, SeenCommit,
    Side, Skipped, Subject, Talk,
};
use crate::ui::screens::looks::Looks;
use crate::ui::text::{clean, width};

const INDENT: &str = "  ";

const LOST: &str = "These notes of yours have no line here any more. Your next review can take \
                    them into its text.";
const SOME_COMMENTS: &str = "Not all comments are here. The Review tab says why.";

/// Which files the user folded or unfolded, by their paths.
pub type Folds = BTreeMap<String, bool>;

/// The words of the hint that leads there.
const NOT_ALL_NEW: &str = "GitHub doesn't list all that is new here. \"All changes\" shows \
                           everything.";
const NOT_ALL_ANYWHERE: &str = "GitHub doesn't list all that is new here. The browser shows \
                                everything.";

/// What is the user's own in here.
pub struct Reader<'a> {
    pub me: Option<&'a Person>,
    pub folds: Option<&'a Folds>,
    /// The notes that nobody else has seen.
    pub draft: Option<&'a ReviewDraft>,
}

/// Which of the changes to draw, and why these.
pub struct State<'a> {
    pub shown: Option<Shown<'a>>,
    /// What was asked for to show only the new ones.
    pub since: Option<Subject>,
    /// The last commit that the user saw before this one.
    pub seen: Option<&'a SeenCommit>,
}

pub fn draw(
    doc: &mut Doc,
    (pr, state): (&Pr, &State),
    looks: &Looks,
    reader: &Reader,
    context: &Context,
) {
    let at = Subject::Changes(pr.id.clone());
    if let Some((state, style)) = looks.state(&at, context.now, context.theme) {
        doc.wrapped(Span::raw(""), &state, style);
        doc.gap();
    }
    let Some(shown) = &state.shown else {
        return;
    };
    draw_what_it_is(doc, state, shown, looks, context);
    let Some(changes) = shown.changes() else {
        return;
    };
    let talk = looks.talk(&pr.id);
    draw_state_of_talk(doc, pr, looks, context);
    hints::draw_problem(doc, looks, &Subject::Hints(pr.id.clone()), context);
    hints::draw_problem(doc, looks, &Subject::Split(pr.id.clone()), context);
    let all = match shown {
        Shown::Only { all, .. } => all,
        _ => changes,
    };
    // They may be about an older commit.
    let draft = reader.draft.cloned().map(|draft| draft.moved_to(all));
    let (mut notes, lost) = draft
        .map(|draft| (draft.lines, draft.lost))
        .unwrap_or_default();
    draw_lost(doc, &lost, LOST);
    let is_new = matches!(shown, Shown::Only { .. });
    if is_new {
        let before = notes.len();
        notes.retain(|note| has_line_of(changes, note));
        draw_hidden_notes(doc, before - notes.len());
    }
    let hints = Hints::of(looks, &pr.id);
    if let Some(hints) = hints {
        doc.part("hints");
        hints.draw(doc, context);
    }
    split::draw(doc, looks, &pr.id, context);
    // Always, so that the cursor stays on its file when hints come above it.
    doc.part("files");
    let beside = Beside {
        from: ReadFrom::GitHub,
        hints,
        notes: &notes,
        talk,
        folds: reader.folds,
        is_new,
        reader: said::Reader {
            me: reader.me,
            now: context.now,
        },
    };
    draw_files(doc, (changes, shown), &beside);
}

/// Those of a work folder. Only the user has said something about them.
pub fn draw_folder(
    doc: &mut Doc,
    changes: &Changes,
    (folds, notes): (Option<&Folds>, &[LineRemark]),
    context: &Context,
) {
    let beside = Beside {
        from: ReadFrom::Folder,
        hints: None,
        notes,
        talk: None,
        folds,
        is_new: false,
        reader: said::Reader {
            me: None,
            now: context.now,
        },
    };
    draw_files(doc, (changes, &Shown::All(changes)), &beside);
}

pub fn ago(now: Timestamp, at: Timestamp) -> String {
    match age(now, at).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

/// Says that there is something new, or why this isn't the whole pull request.
fn draw_what_it_is(doc: &mut Doc, state: &State, shown: &Shown, looks: &Looks, context: &Context) {
    let ago = |seen: &SeenCommit| ago(context.now, seen.at);
    let warning = context.theme.warning();
    let (text, style) = match shown {
        Shown::All(_) => {
            let Some(seen) = state.seen else {
                return;
            };
            let text = format!("New commits came since you last looked, {}.", ago(seen));
            (text, context.theme.key())
        }
        Shown::AllSince(_, seen, lost) => {
            let what = match lost {
                Lost::Rewritten => "Somebody has rewritten the branch",
                Lost::Gone => "GitHub no longer has the commit that you saw",
            };
            let text = format!(
                "{what} since you last looked, {}. So nobody can tell what is new, and these \
                 are all changes.",
                ago(seen)
            );
            (text, warning)
        }
        Shown::Only { since, .. } | Shown::Missing(since) => {
            let text = format!("Only what is new since you last looked, {}.", ago(since));
            (text, context.theme.key())
        }
    };
    doc.wrapped(Span::raw(""), &text, style);
    doc.gap();
    let missing = matches!(shown, Shown::Missing(_));
    let state = state.since.as_ref().filter(|_| missing);
    let state = state.and_then(|at| looks.state(at, context.now, context.theme));
    if let Some((text, style)) = state {
        doc.wrapped(Span::raw(""), &text, style);
        doc.gap();
    }
}

/// What stands beside the changes themselves.
struct Beside<'a> {
    from: ReadFrom,
    hints: Option<Hints<'a>>,
    notes: &'a [LineRemark],
    talk: Option<&'a Talk>,
    folds: Option<&'a Folds>,
    /// Whether only the new changes are here.
    is_new: bool,
    reader: said::Reader<'a>,
}

/// The user must not take comments that didn't come for none.
fn draw_state_of_talk(doc: &mut Doc, pr: &Pr, looks: &Looks, context: &Context) {
    let at = Subject::Talk(pr.id.clone());
    if let Some((state, style)) = looks.state(&at, context.now, context.theme) {
        let text = match state.strip_prefix(LOOK) {
            Some(why) => format!("{LOOK} Comments:{why}"),
            None => format!("Comments: {state}"),
        };
        doc.wrapped(Span::raw(""), &text, style);
        doc.gap();
    }
    if looks.talk(&pr.id).is_some_and(|talk| talk.is_cut) {
        doc.wrapped(Span::raw(""), SOME_COMMENTS, context.theme.warning());
        doc.gap();
    }
}

/// Files that are generated or large show only their names until the user wants more.
pub fn is_folded(file: &FileChange, folds: Option<&Folds>) -> bool {
    let chosen = folds.and_then(|folds| folds.get(&file.path)).copied();
    chosen.unwrap_or_else(|| file.skipped().is_some())
}

/// Where the name of a file stands above its lines.
pub fn part(file: &FileChange) -> String {
    format!("file {}", file.path)
}

/// Whether a note stands below one of these changes. The numbers of removed lines mean
/// another version here than in the note.
fn has_line_of(changes: &Changes, note: &LineRemark) -> bool {
    let mut files = changes.files.iter().filter(|file| file.path == note.path);
    let has_line = |file: &FileChange| match &file.body {
        ChangeBody::Rows(hunks) => {
            let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
            rows.any(|row| row.new == Some(note.line))
        }
        _ => false,
    };
    note.side == Side::New && files.any(has_line)
}

fn draw_hidden_notes(doc: &mut Doc, hidden: usize) {
    if hidden > 0 {
        let notes = count(hidden, "note of yours is", "notes of yours are");
        doc.prose_note(&format!("{notes} about lines that aren't shown here."));
        doc.gap();
    }
}

/// Notes that no line here belongs to.
pub fn draw_lost(doc: &mut Doc, lost: &[LineRemark], what: &str) {
    if lost.is_empty() {
        return;
    }
    doc.prose_note(what);
    for note in lost {
        diff::draw_note(doc, &format!("{}: ", note.place()), note);
    }
    doc.gap();
}

fn draw_files(doc: &mut Doc, (changes, shown): (&Changes, &Shown), beside: &Beside) {
    // Their places in the list are those of all files.
    let is_here = |file: &FileChange| shown.has(&file.path);
    let files: Vec<_> = changes.files.iter().enumerate().collect();
    let (files, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|(_, file)| is_here(file));
    if !others.is_empty() {
        let others = count(others.len(), "other file changed", "other files changed");
        let what = "that the pull request doesn't change, for example because of a merge.";
        doc.prose_note(&format!("{others} {what}"));
        doc.gap();
    }
    if beside.is_new && files.is_empty() && !changes.is_cut {
        doc.note("Nothing in its files is new.");
        return;
    }
    if beside.is_new && changes.is_cut {
        let is_all_cut = matches!(shown, Shown::Only { all, .. } if all.is_cut);
        doc.prose_note(if is_all_cut {
            NOT_ALL_ANYWHERE
        } else {
            NOT_ALL_NEW
        });
        doc.gap();
        if files.is_empty() {
            return;
        }
    }
    if files.is_empty() && changes.is_cut {
        doc.prose_note(none_listed(beside.from));
        return;
    }
    if files.is_empty() {
        doc.note("No changed files.");
        return;
    }
    draw_total(doc, &files);
    if changes.is_cut && !beside.is_new {
        doc.prose_note(more_files(beside.from));
    }
    if files.len() > 1 {
        draw_list(doc, &files);
    }
    let talk = beside.talk.map(ByFile::new);
    let elsewhere = talk
        .as_ref()
        .map_or(0, |talk| talk.beside(files.iter().map(|(_, file)| *file)));
    if elsewhere > 0 {
        let comments = count(elsewhere, "comment is", "comments are");
        let what = "about files that aren't in this list. The Review tab shows all comments.";
        doc.gap();
        doc.prose_note(&format!("{comments} {what}"));
    }
    let many = files.len();
    for (at, (index, file)) in files.into_iter().enumerate() {
        doc.gap();
        doc.part(part(file));
        let said = talk
            .as_ref()
            .map(|talk| Said::about(file, talk, beside.is_new));
        let said = said.unwrap_or_default();
        let is_folded = is_folded(file, beside.folds);
        let hidden = is_folded.then(|| Inside::of(file, &said, beside));
        let number = match (at + 1, !changes.is_cut) {
            // An only file needs no number.
            (_, true) if many == 1 => None,
            (number, true) => Some(format!("file {number} of {many}")),
            (number, false) => Some(format!("file {number} of more than {many}")),
        };
        draw_name(doc, file, number, hidden.as_ref());
        doc.about(About::File(index));
        draw_odd(doc, index, file);
        if is_folded {
            continue;
        }
        if let Some(old) = &file.old_path {
            doc.note(&format!("Before: {}", clean(old)));
        }
        let first = doc.rows.len();
        if let Some(hints) = beside.hints {
            hints.draw_missing(doc, &file.path);
        }
        said.draw_above(doc, beside.reader);
        for row in &mut doc.rows[first..] {
            row.about = Some(About::File(index));
        }
        let below = Below {
            from: beside.from,
            notes: beside.notes,
            hints: beside.hints,
            is_new: beside.is_new,
            said,
            reader: beside.reader,
        };
        diff::draw(doc, index, file, &below);
    }
}

fn draw_total(doc: &mut Doc, files: &[(usize, &FileChange)]) {
    let sum = |lines: fn(&FileChange) -> u32| {
        let lines = files.iter().map(|(_, file)| u64::from(lines(file)));
        lines.sum::<u64>()
    };
    let mut total = vec![Span::styled(
        count(files.len(), "file", "files"),
        doc.theme.title(),
    )];
    total.push(Span::raw(GAP));
    total.extend(sizes(doc, sum(|file| file.added), sum(|file| file.removed)));
    doc.line(total);
}

fn none_listed(from: ReadFrom) -> &'static str {
    match from {
        ReadFrom::GitHub => {
            "GitHub listed no files, but there are some. \
             Open the pull request in the browser to see them."
        }
        ReadFrom::Folder => {
            "Files have changed, but none is listed here. The work folder has them."
        }
    }
}

fn more_files(from: ReadFrom) -> &'static str {
    match from {
        ReadFrom::GitHub => {
            "There are more files. Open the pull request in the browser to see them all."
        }
        ReadFrom::Folder => "There are more files. The work folder has them all.",
    }
}

/// What a folded file has between its lines.
struct Inside {
    /// Only the open ones.
    comments: usize,
    /// The user's own.
    notes: usize,
    /// Of an AI.
    hints: usize,
    missing: Option<Missing>,
}

impl Inside {
    fn of(file: &FileChange, said: &Said, beside: &Beside) -> Self {
        let notes = beside.notes.iter().filter(|note| note.path == file.path);
        let hints = beside.hints;
        Self {
            comments: said.open(),
            notes: notes.count(),
            hints: hints.map_or(0, |hints| hints.count_below(file, beside.is_new)),
            missing: hints.and_then(|hints| hints.missing(&file.path)),
        }
    }
}

/// The name and what happened to the file, and at the right end which one it is and its size.
/// If no lines follow, also why it may be folded, and what is in there.
fn draw_name(doc: &mut Doc, file: &FileChange, number: Option<String>, hidden: Option<&Inside>) {
    let mark = if hidden.is_some() {
        signs::FOLDED
    } else {
        signs::OPEN
    };
    let mark = Span::raw(format!("{mark} "));
    let path = clean(&file.path);
    let word = match file.kind {
        ChangeKind::Added => "   new",
        ChangeKind::Removed => "   deleted",
        ChangeKind::Renamed => "   renamed",
        ChangeKind::Copied => "   copied",
        ChangeKind::Modified | ChangeKind::Other => "",
    };
    let word = (!word.is_empty()).then(|| doc.dim(word));
    let mut quiet: Vec<_> = word.into_iter().collect();
    let mut warnings = Vec::new();
    if let Some(inside) = hidden {
        let why = file.skipped().map(|why| match why {
            Skipped::Generated => "generated",
            Skipped::Large => "large",
        });
        quiet.extend(why.map(|why| doc.dim(format!("{GAP}{why}"))));
        let counts = [
            (inside.comments, "open comment", "open comments"),
            (inside.notes, "note", "notes"),
            (inside.hints, "AI hint", "AI hints"),
        ];
        let counts = counts.into_iter().filter(|(many, ..)| *many > 0);
        let counts = counts.map(|(many, one, more)| format!("{GAP}{}", count(many, one, more)));
        warnings.extend(counts.map(|text| Span::styled(text, doc.theme.warning())));
        let missing = inside.missing.map(Missing::short);
        warnings.extend(missing.map(|text| doc.dim(format!("{GAP}{text}"))));
    }
    let columns = |spans: &[Span]| spans.iter().map(Span::width).sum::<usize>();
    let sizes = sizes_of(doc, file);
    let number = number.map(|number| {
        if sizes.is_empty() {
            number
        } else {
            format!("{number}, ")
        }
    });
    // A number that is cut would be another one, so everything else gives way before the sizes.
    let fixed = mark.width() + width(&path).min(LEAST) + GAP.len() + columns(&sizes);
    let mut after = fit_words(doc, quiet, warnings, doc.width.saturating_sub(fixed));
    let used = mark.width() + width(&path) + columns(&after) + columns(&sizes);
    let free = doc.width.saturating_sub(used);
    // It says less than the name, which would be cut.
    let number = number.filter(|number| GAP.len() + width(number) <= free);
    let gap = free.saturating_sub(number.as_deref().map_or(0, width));
    after.push(Span::raw(" ".repeat(gap.max(GAP.len()))));
    after.extend(number.map(|number| doc.dim(number)));
    after.extend(sizes);
    let path = Span::styled(path, doc.theme.title());
    doc.line_with(vec![mark], Long::path(path), after);
}

/// As many of them as fit, and a sign if some are missing. The quiet ones give way first.
fn fit_words(
    doc: &Doc,
    mut quiet: Vec<Span<'static>>,
    mut warnings: Vec<Span<'static>>,
    limit: usize,
) -> Vec<Span<'static>> {
    let more = format!("{GAP}…");
    let mut is_short = false;
    loop {
        let words: usize = quiet.iter().chain(&warnings).map(Span::width).sum();
        let sign = if is_short { width(&more) } else { 0 };
        if words + sign <= limit {
            let more = is_short.then(|| doc.dim(more));
            return quiet.into_iter().chain(warnings).chain(more).collect();
        }
        if quiet.pop().or_else(|| warnings.pop()).is_none() {
            return Vec::new();
        }
        is_short = true;
    }
}

/// What of the file isn't shown as it is, below its name. Never in the same row: whoever wants
/// to hide something chooses a name that leaves no room there.
fn draw_odd(doc: &mut Doc, index: usize, file: &FileChange) {
    // A line can be folded, or longer than the window is wide.
    let odd_lines = match file.lines_with_hidden() {
        0 => None,
        many => {
            let lines = count(many, "line", "lines");
            Some(format!("{lines} with hidden characters or odd spaces"))
        }
    };
    let new = file.has_odd_path.then(|| "Odd signs in the name".into());
    let old = file.has_odd_old_path;
    let old = old.then(|| "Odd signs in the old name".into());
    let warning = doc.theme.warning();
    for text in [new, old, odd_lines].into_iter().flatten() {
        doc.wrapped(Span::raw(INDENT), &text, warning);
        doc.about(About::File(index));
    }
}

/// Every file with its sizes, which start in the same column.
fn draw_list(doc: &mut Doc, files: &[(usize, &FileChange)]) {
    let rows = files.iter().map(|(_, file)| {
        let sizes = sizes_of(doc, file);
        (clean(&file.path), sizes)
    });
    let rows: Vec<_> = rows.collect();
    let columns = |sizes: &[Span]| sizes.iter().map(Span::width).sum::<usize>();
    let sizes = rows.iter().map(|(_, sizes)| columns(sizes)).max();
    let room = doc
        .width
        .saturating_sub(INDENT.len() + GAP.len() + sizes.unwrap_or(0));
    // Whole folders are cut, so the longest path may leave some of the room.
    let paths = rows.iter().map(|(path, _)| width(&fit_path(path, room)));
    let most = paths.max().unwrap_or(0);
    for ((index, _), (path, sizes)) in files.iter().zip(rows) {
        let missing = most.saturating_sub(width(&fit_path(&path, most)));
        let gap = Span::raw(" ".repeat(missing) + GAP);
        let path = Long::path(Span::raw(path)).at_most(most);
        let after = [gap].into_iter().chain(sizes).collect();
        doc.line_with(vec![Span::raw(INDENT)], path, after);
        doc.about(About::Listed(*index));
    }
}

fn sizes_of(doc: &Doc, file: &FileChange) -> Vec<Span<'static>> {
    if file.has_sizes() {
        sizes(doc, file.added.into(), file.removed.into()).into()
    } else {
        Vec::new()
    }
}

fn sizes(doc: &Doc, added: u64, removed_lines: u64) -> [Span<'static>; 2] {
    [
        Span::styled(format!("+{added}"), doc.theme.good()),
        Span::styled(format!(" -{removed_lines}"), removed(doc.theme)),
    ]
}
