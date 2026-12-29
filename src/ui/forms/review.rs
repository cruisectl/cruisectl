//! Reviews of a pull request: notes on its lines, which stay on this computer until they
//! all go out with one verdict, and the wish that others review it.

mod note;
mod team;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;

use super::fields::{EDIT, Fields, beside_margin, one_row};
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep, Opened};
use crate::domain::folder_changes::FolderOwner;
use crate::domain::pr_text::span;
use crate::domain::{
    Changes, Content, Deed, LineRemark, NotedBranch, NotesOf, Pr, PrId, ReviewDraft, ReviewKind,
    Sha, Snapshot, Subject, in_quotes,
};
use crate::protocol::DraftRequest;
use crate::ui::app::hints::Hint;
use crate::ui::hits::Target;
use crate::ui::screens::View;

const VERDICT: &str = "Verdict";
const TEXT: &str = "Text";
const VERB: &str = "Send";
const NAMES: [(ReviewKind, &str); 3] = [
    (ReviewKind::Approve, "Approve"),
    (ReviewKind::RequestChanges, "Request changes"),
    (ReviewKind::Comment, "Comment"),
];
/// So many notes leave room for the text.
const MOST_NOTES: usize = 5;
const TAKE: KeyEvent = KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL);
pub(super) const NOT_OPEN: &str = "Notes on lines are for open pull requests.";
const NO_CHANGES: &str = "The changes aren't here yet, so this can't be a note on a line.";
const NO_PR: &str = "This pull request isn't in the list any more.";
pub(super) const NEW_COMMITS: &str =
    "New commits came since you looked. Close this and look at them first.";
/// Whether it is still on its way, gone or can't be read, which the page says.
const NOT_READ: &str = "Wait until your notes are here.";
const NOT_PLACED: &str = "Wait until the changes are here, to see where your notes belong.";
const NO_WORDS: &str = "GitHub wants a text for this. Write one first.";
const LOST: &str = "Some notes have no line any more. Put them into the text first.";
const CHANGED: &str = "Your notes have changed meanwhile. Look at them again.";
const NO_VERDICT: &str = "Not chosen yet";
const CHOOSE: &str = "Choose your verdict first.";
const FROM_AI: &str = "An AI wrote this. Change it until it says what you mean.";
const OLDER_HINT: &str = "Its hint was about an older commit. Check that it still fits.";
const YOUR_OWN: &str = "This is yours, so GitHub lets you only comment on it.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Approve,
    RequestChanges,
    /// A note on the lines under the cursor.
    Note,
    SendToTeam,
}

/// What the user has in front of them in the changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub head: Sha,
    /// The selected lines, still without a text, or why there can be no note there.
    pub lines: Result<LineRemark, &'static str>,
    /// The first of these lines as in [`Row::named`], only to show it.
    pub named: Option<String>,
    /// The hint of an AI under the cursor. The lines are its own then.
    pub hint: Option<SeenHint>,
    /// The note of the user under the cursor, or that the selected lines have already. The lines
    /// are its own then.
    pub own: Option<OwnNote>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnNote {
    pub of: NotesOf,
    pub note: LineRemark,
    /// Whether its lines aren't in the changes any more.
    pub is_lost: bool,
}

/// A hint that can become a part of the review.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenHint {
    /// Also the file, if the hint has no line.
    pub words: String,
    /// It is about no line, so it can't be a note on one.
    pub is_for_text: bool,
    pub is_older: bool,
}

/// What a form has from a hint. The user has written none of it.
#[derive(Debug)]
struct FromHint {
    is_older: bool,
    /// The text as the form filled it in.
    given: String,
    /// Whether it stands behind what the user has written before, if there is something.
    is_behind: bool,
    /// Whether a text that was kept for later is in the form, too.
    has_kept: bool,
}

impl FromHint {
    fn new(hint: &SeenHint) -> Self {
        Self {
            is_older: hint.is_older,
            given: hint.words.clone(),
            is_behind: false,
            has_kept: false,
        }
    }

    /// Whether this text can go: it is as the form filled it in, and all of it is still
    /// somewhere else. A kept text would come back without the hint.
    fn is_all_of(&self, text: &str) -> bool {
        !self.has_kept && self.given == text
    }

    /// The text with the user's own before it, which must not get lost. `None` if it is
    /// there already.
    fn behind(&mut self, own: &str, text: &str) -> Option<String> {
        if std::mem::replace(&mut self.is_behind, true) {
            return None;
        }
        let own = own.trim();
        let both = if own.is_empty() {
            text.to_string()
        } else if own.contains(text) {
            own.to_string()
        } else {
            format!("{own}\n\n{text}")
        };
        if self.given == text {
            self.given.clone_from(&both);
        }
        Some(both)
    }

    fn about(&self) -> impl Iterator<Item = String> + use<> {
        let older = self.is_older.then_some(OLDER_HINT);
        [Some(FROM_AI), older].into_iter().flatten().map(Into::into)
    }
}

/// The work folder that is in front, for a note on its lines.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenFolder {
    pub owner: FolderOwner,
    /// `None` as long as its changes aren't here.
    pub branch: Option<NotedBranch>,
    /// What to say where nothing can be written.
    pub why_no_code: &'static str,
}

pub fn open_in_folder(folder: &SeenFolder, seen: Option<&Seen>) -> Result<Opened, String> {
    let seen = seen.ok_or(folder.why_no_code)?;
    let own = seen.own.as_ref().map(|own| own.of.clone());
    let branch = || folder.branch.clone().map(NotesOf::Folder);
    let of = own.or_else(branch).ok_or(folder.why_no_code)?;
    let lines = (seen.lines.clone()?, seen.named.clone());
    let changes = Subject::FolderChanges(folder.owner);
    Ok(note::open(NotedCode { of, changes }, seen, lines))
}

/// Why nothing in front of the user can get a note.
pub fn no_note(id: &PrId, seen: Option<&Seen>, s: &Snapshot) -> Option<&'static str> {
    let pr = s.prs.iter().find(|pr| pr.id == *id);
    if pr.is_none_or(|pr| !pr.is_open()) {
        return Some(NOT_OPEN);
    }
    let Some(seen) = seen else {
        return Some(NO_CHANGES);
    };
    // A hint for the text of the review needs no line.
    let is_for_text = seen.hint.as_ref().is_some_and(|hint| hint.is_for_text);
    seen.lines.as_ref().err().filter(|_| !is_for_text).copied()
}

pub fn open(id: &PrId, wish: Wish, seen: Option<&Seen>, s: &Snapshot) -> Result<Opened, String> {
    let pr = s.prs.iter().find(|pr| pr.id == *id).ok_or(NO_PR)?;
    if !pr.is_open() {
        let state = if pr.is_merged() { "merged" } else { "closed" };
        return Err(format!("This is {state} already."));
    }
    let head = seen.map_or(&pr.head, |seen| &seen.head);
    let is_mine = s.github_me.as_ref().is_some_and(|me| me.id == pr.author.id);
    let verdict = match wish {
        Wish::SendToTeam => return Ok(team::open(pr, head, s)),
        Wish::Note => {
            let seen = seen.ok_or(note::NO_CODE)?;
            if let Some(hint) = seen.hint.as_ref().filter(|hint| hint.is_for_text) {
                let form = ReviewForm::new(pr, head, None, is_mine).with_hint(hint);
                return Ok(Opened::Form(Box::new(form)));
            }
            let lines = (seen.lines.clone()?, seen.named.clone());
            return Ok(note::open(NotedCode::on_pr(&pr.id), seen, lines));
        }
        Wish::Approve => ReviewKind::Approve,
        Wish::RequestChanges => ReviewKind::RequestChanges,
    };
    let form = ReviewForm::new(pr, head, Some(verdict), is_mine);
    Ok(Opened::Form(Box::new(form)))
}

/// What the notes of a form are about.
#[derive(Debug, Clone, PartialEq)]
struct NotedCode {
    of: NotesOf,
    /// Tells where older notes belong now.
    changes: Subject,
}

impl NotedCode {
    fn on_pr(pr: &PrId) -> Self {
        Self {
            of: pr.clone().into(),
            changes: Subject::Changes(pr.clone()),
        }
    }
}

/// The notes as they are on this computer, for the commit that the user sees.
#[derive(Debug)]
enum Notes {
    Asked,
    /// They are about an older commit, so the changes have to tell where they belong now.
    Older(Box<ReviewDraft>),
    /// If they moved, also as the engine still has them.
    Here(Option<Box<ReviewDraft>>, Option<Box<ReviewDraft>>),
}

impl Notes {
    /// What came from the engine, and what to read next.
    fn take(draft: Option<&ReviewDraft>, on: &NotedCode, head: &Sha) -> (Self, FormStep) {
        let draft = draft.cloned().map(Box::new);
        match draft {
            Some(draft) if draft.head != *head => {
                (Self::Older(draft), FormStep::Look(on.changes.clone()))
            }
            draft => (Self::Here(draft, None), FormStep::Stay),
        }
    }

    /// `false` if there are newer commits than those that the user sees.
    fn look(&mut self, content: &Content, head: &Sha) -> bool {
        let Content::Changes(changes) = content else {
            return true;
        };
        if changes.head != *head {
            return false;
        }
        if matches!(self, Self::Older(_)) {
            self.place(changes);
        }
        true
    }

    /// Finds their lines in these changes. They can have been placed in others before.
    fn place(&mut self, changes: &Changes) {
        let was = match self {
            Self::Older(draft) | Self::Here(_, Some(draft)) | Self::Here(Some(draft), None) => {
                draft.clone()
            }
            Self::Asked | Self::Here(None, None) => return,
        };
        let moved = was.clone().moved_to(changes);
        let is_same = moved == *was;
        *self = Self::Here(Some(Box::new(moved)), (!is_same).then_some(was));
    }

    /// What the engine has to hear before anything else if they moved.
    fn to_move(&self) -> Option<FormStep> {
        let Self::Here(Some(now), Some(was)) = self else {
            return None;
        };
        let (was, now) = (was.clone(), now.clone());
        Some(FormStep::Draft(DraftRequest::Move { was, now }))
    }

    fn draft(&self) -> Option<&ReviewDraft> {
        match self {
            Self::Here(draft, _) => draft.as_deref(),
            Self::Asked | Self::Older(_) => None,
        }
    }
}

#[derive(Debug)]
struct ReviewForm {
    pr: PrId,
    name: String,
    head: Sha,
    is_mine: bool,
    /// What GitHub lets the user say, as the options of the first field.
    kinds: Vec<Option<ReviewKind>>,
    fields: Fields,
    notes: Notes,
    /// Those without a line whose words are in the text now. The engine still has them,
    /// until the text is kept.
    in_text: Vec<LineRemark>,
    /// There are newer commits than those that the user has seen.
    is_old: bool,
    /// Whether the review goes out once the engine has the moved notes.
    is_sending: bool,
    hint: Option<FromHint>,
    problem: Option<&'static str>,
}

impl ReviewForm {
    /// Without a verdict, the user has to choose one before anything goes out.
    fn new(pr: &Pr, head: &Sha, verdict: Option<ReviewKind>, is_mine: bool) -> Self {
        let kinds = NAMES
            .into_iter()
            .filter(|(kind, _)| !is_mine || *kind == ReviewKind::Comment)
            .map(|(kind, name)| (Some(kind), name));
        let none = (verdict.is_none() && !is_mine).then_some((None, NO_VERDICT));
        let kinds: Vec<_> = none.into_iter().chain(kinds).collect();
        let names = kinds.iter().map(|(_, name)| *name).collect();
        let place = kinds.iter().position(|(kind, _)| *kind == verdict);
        let fields = Fields::default().choice(VERDICT, names, place.unwrap_or(0));
        Self {
            pr: pr.id.clone(),
            name: in_quotes(&pr.title),
            head: head.clone(),
            is_mine,
            kinds: kinds.into_iter().map(|(kind, _)| kind).collect(),
            fields: fields.long(TEXT, "").at(TEXT).and_send(),
            notes: Notes::Asked,
            in_text: Vec::new(),
            is_old: false,
            is_sending: false,
            hint: None,
            problem: None,
        }
    }

    /// For a hint about no line.
    fn with_hint(mut self, hint: &SeenHint) -> Self {
        self.fields.set(TEXT, &hint.words);
        self.hint = Some(FromHint::new(hint));
        self
    }

    /// `None` as long as the user has to choose.
    fn verdict(&self) -> Option<ReviewKind> {
        *self.kinds.get(self.fields.chosen(VERDICT)?)?
    }

    fn show_kept(&mut self, own: &str) {
        if let Some(hint) = &mut self.hint {
            hint.has_kept = true;
        }
        let text = self.fields.text(TEXT).trim().to_string();
        let both = self.hint.as_mut().and_then(|hint| hint.behind(own, &text));
        self.fields.set(TEXT, both.as_deref().unwrap_or(own));
    }

    fn lost(&self) -> Vec<&LineRemark> {
        let all = self.notes.draft().into_iter();
        let all = all.flat_map(|draft| &draft.lost);
        let is_new = |note: &&LineRemark| !self.in_text.iter().any(|its| its.is_same(note));
        all.filter(is_new).collect()
    }

    fn lines(&self) -> &[LineRemark] {
        self.notes.draft().map_or(&[], |draft| &draft.lines)
    }

    fn deed(&self) -> Deed {
        Deed::Review {
            pr: self.pr.clone(),
            head: self.head.clone(),
            // Without one, it is only kept.
            verdict: self.verdict().unwrap_or(ReviewKind::Comment),
            body: self.fields.text(TEXT).trim().into(),
            lines: self.lines().to_vec(),
        }
    }

    /// First the engine gets the notes as they go out, so that it knows afterwards which
    /// of them are on GitHub.
    fn send(&mut self) -> FormStep {
        let has_text = !self.fields.text(TEXT).trim().is_empty();
        let problem = if self.is_old {
            NEW_COMMITS
        } else if matches!(self.notes, Notes::Asked) {
            NOT_READ
        } else if matches!(self.notes, Notes::Older(_)) {
            NOT_PLACED
        } else if !self.lost().is_empty() {
            LOST
        } else if self.verdict().is_none() {
            CHOOSE
        } else if !has_text && self.verdict() != Some(ReviewKind::Approve) {
            NO_WORDS
        } else if let Some(step) = self.notes.to_move() {
            self.is_sending = true;
            return step;
        } else {
            return FormStep::Send(Box::new(self.deed().into()));
        };
        self.problem = Some(problem);
        FormStep::Stay
    }

    /// Notes that GitHub can't show at a line still say something.
    fn take_lost(&mut self) {
        let lost: Vec<LineRemark> = self.lost().into_iter().cloned().collect();
        if lost.is_empty() {
            return;
        }
        let old = self.fields.text(TEXT).trim_end().to_string();
        let said = lost.iter().map(in_words);
        let parts = Some(old)
            .filter(|old| !old.is_empty())
            .into_iter()
            .chain(said);
        let text = parts.collect::<Vec<_>>().join("\n\n");
        self.fields.set(TEXT, &text);
        self.in_text.extend(lost);
    }

    fn about(&self) -> Vec<String> {
        let commit = format!("Commit {}.", self.head.short());
        let own = self.is_mine.then(|| YOUR_OWN.into());
        let hint = self.hint.iter().flat_map(FromHint::about);
        [commit].into_iter().chain(own).chain(hint).collect()
    }

    fn hints(&self) -> Vec<Hint> {
        let send = self.fields.send_hint(VERB);
        let take = Hint::new("Ctrl+t", "Notes into the text", Target::Key(TAKE));
        let take = (!self.lost().is_empty()).then_some(take);
        let close = hint("Esc", "Cancel", KeyCode::Esc);
        let fields = self.fields.hints().into_iter();
        send.into_iter()
            .chain(take)
            .chain(fields)
            .chain([close])
            .collect()
    }

    /// The rows above the fields. Those without a line come first, since they need an
    /// answer. Each part shows so many notes at the most.
    fn rows(&self, most: usize, columns: usize, view: &View) -> Vec<Line<'static>> {
        let (lost, lines) = (self.lost(), self.lines());
        let lines: Vec<&LineRemark> = lines.iter().collect();
        let row = |note: &LineRemark| {
            let was = note.written_at.map(|line| format!(" (was {line})"));
            let was = was.unwrap_or_default();
            let text = format!("{}{was}  {}", note.place(), note.body);
            format!("  {}", one_row(&text, columns.saturating_sub(2)))
        };
        let part = |title: String, notes: &[&LineRemark], style| {
            if notes.is_empty() {
                return Vec::new();
            }
            if most == 0 {
                // It has the number of them.
                return vec![Line::styled(title.replace(':', "."), style)];
            }
            let mut rows = vec![Line::styled(title, style)];
            rows.extend(notes.iter().take(most).map(|note| Line::raw(row(note))));
            if notes.len() > most {
                let more = format!("  And {} more.", notes.len() - most);
                rows.push(Line::styled(more, view.theme.dim()));
            }
            rows
        };
        let title = |count, what| match count {
            1 => format!("1 note {what}"),
            count => format!("{count} notes {what}"),
        };
        let gone = title(lost.len(), "without a line in these changes:");
        let here = match lines
            .iter()
            .filter(|note| note.written_at.is_some())
            .count()
        {
            0 => title(lines.len(), "on lines:"),
            moved => title(lines.len(), &format!("on lines, {moved} moved since:")),
        };
        let mut rows = part(gone, &lost, view.theme.warning());
        rows.extend(part(here, &lines, view.theme.dim()));
        if !rows.is_empty() {
            rows.push(Line::default());
        }
        rows
    }
}

/// The notes of this commit, and those without a line.
type Parts<'a> = (&'a Sha, &'a [LineRemark], &'a [LineRemark]);

fn parts_of(draft: Option<&ReviewDraft>) -> Option<Parts<'_>> {
    draft.map(|draft| (&draft.head, &draft.lines[..], &draft.lost[..]))
}

/// The place is as others wrote it, and this is Markdown.
fn in_words(note: &LineRemark) -> String {
    format!("{}: {}", span(&note.place()), note.body.trim())
}

impl Form for ReviewForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let page = Page {
            title: &format!("Review {} {}", self.pr, self.name),
            about: &self.about(),
            least_inside: LEAST_INSIDE,
            problem: self.problem.or(self.is_old.then_some(NEW_COMMITS)),
            send: self.fields.send_row(VERB),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        let [_, inner] = beside_margin(inside);
        let room = usize::from(inside.height.saturating_sub(self.fields.good_rows()));
        let rows = |most| self.rows(most, usize::from(inner.width), view);
        let mut all = (0..=MOST_NOTES).rev().map(rows);
        let rows = all.find(|all| all.len() <= room);
        let rows = rows.unwrap_or_else(|| self.rows(0, usize::from(inner.width), view));
        let height = u16::try_from(rows.len()).unwrap_or(u16::MAX);
        let parts = [Constraint::Length(height), Constraint::Fill(1)];
        let [notes, fields] = Layout::vertical(parts).areas(inside);
        let [_, notes] = beside_margin(notes);
        for (line, row) in rows.into_iter().zip(notes.rows()) {
            frame.render_widget(line, row);
        }
        self.fields.draw(frame, fields, view);
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.fields.sends(key)
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if key.code == KeyCode::Esc {
            return FormStep::Close;
        } else if self.fields.sends(key) {
            return self.send();
        } else if key == TAKE {
            self.take_lost();
        } else if let Some(text) = self.fields.to_edit().filter(|_| key == EDIT) {
            return FormStep::Edit(text);
        } else {
            self.fields.on_key(key);
        }
        FormStep::Stay
    }

    fn on_choice(&mut self, id: &str, _: bool) -> FormStep {
        self.fields.on_choice(id);
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.fields.on_point(text, limit, column);
    }

    fn fields(&mut self) -> Option<&mut Fields> {
        Some(&mut self.fields)
    }

    fn on_paste(&mut self, text: &str) {
        self.fields.on_paste(text);
    }

    fn on_text(&mut self, text: String) {
        self.fields.edited(text);
    }

    fn first_draft(&self) -> Option<DraftRequest> {
        Some(DraftRequest::Read(self.pr.clone().into()))
    }

    fn on_draft(&mut self, answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        let is_sending = std::mem::take(&mut self.is_sending);
        match answer {
            Ok(draft) => {
                let (notes, next) = Notes::take(draft, &NotedCode::on_pr(&self.pr), &self.head);
                let old = std::mem::replace(&mut self.notes, notes);
                if !is_sending {
                    return next;
                }
                // Only what the user has seen goes out.
                if parts_of(old.draft()) == parts_of(draft) {
                    return self.send();
                }
                self.problem = Some(CHANGED);
                next
            }
            // The app says why. Notes that are only kept in memory still count.
            Err(_) => FormStep::Stay,
        }
    }

    fn on_look(&mut self, content: &Content) {
        self.is_old = !self.notes.look(content, &self.head);
        self.fields.let_send(!self.is_old);
    }

    /// The notes stay anyway, so only the text could be lost.
    fn holds(&self) -> Option<Deed> {
        let text = self.fields.text(TEXT).trim();
        let is_given = self.hint.as_ref().is_some_and(|hint| hint.is_all_of(text));
        (!text.is_empty() && !is_given).then(|| self.deed())
    }

    fn notes_in_text(&self) -> &[LineRemark] {
        &self.in_text
    }

    fn on_kept(&mut self, deed: &Deed) -> bool {
        let Deed::Review {
            pr,
            head,
            verdict,
            body,
            lines,
        } = deed
        else {
            return false;
        };
        // Its line may not be there any more, so nothing else would show it again.
        if let [note] = &lines[..]
            && *verdict == ReviewKind::Comment
            && body.is_empty()
            && (pr, true) == (&self.pr, *head != self.head)
        {
            self.show_kept(&in_words(note));
            return true;
        }
        // One without a text and a verdict is a single note, which has its own form.
        let is_whole = *verdict == ReviewKind::Approve || !body.is_empty();
        // The verdict stays as it is here. A text that was kept without one is a comment.
        let is_same =
            self.verdict().is_none_or(|ours| ours == *verdict) || *verdict == ReviewKind::Comment;
        let is_ours = *pr == self.pr && is_same && is_whole;
        if is_ours {
            self.show_kept(body);
        }
        is_ours
    }
}
