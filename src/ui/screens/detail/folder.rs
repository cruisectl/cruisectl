//! What an agent has changed in its work folder. The Changes tab shows that as long as no
//! pull request does.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::doc::{Doc, GAP};
use super::pager::Pager;
use super::shorten::{Long, fit_with};
use super::subject::Subject;
use super::words::count;
use super::{Context, Detail, Tab, changes};
use crate::clean::show_hidden;
use crate::domain::folder_changes::{FolderChanges, FolderOwner, LeftOutFile, WhyLeftOut};
use crate::domain::put_aside::FirstOf;
use crate::domain::{self, Changes, NotedBranch, NotesOf, PrId, ReviewDraft};
use crate::ui::forms::review::SeenFolder;
use crate::ui::screens::looks::Looks;
use crate::ui::text::clean;

const NO_FOLDER: &str = "There is no work folder of an agent.";
const UNCHANGED: &str = "Nothing has changed in the work folder.";
const MAY_CHANGE: &str = "Its agent still works, so it can change at any time.";

const IGNORED: &str = "Files that Git ignores aren't shown, also if the agent has committed them.";
/// Between the reason why files aren't shown and their names.
const INDENT: &str = "  ";

const LOADING: &str = "The changes aren't here yet. Wait a moment.";
const UNREAD: &str = "The changes couldn't be read, so there is no code here for a note.";
const GONE: &str = "There is no work folder, so there is no code here for a note.";
const NO_CODE: &str = "Go to a line of code in Changes first.";

const WITHOUT_FOLDER: &str = "These notes of yours were about its lines.";
const LOST: &str = "These notes of yours have no line here any more.";

/// What is the user's own in here.
pub(super) struct FolderReader<'a> {
    pub folds: Option<&'a changes::Folds>,
    /// The notes on all branches and pull requests.
    pub drafts: &'a [ReviewDraft],
}

/// Whose changes the tab shows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ChangesOf {
    Pr(PrId),
    Folder(FolderOwner),
}

impl Detail {
    /// The pull request in front. The Changes tab can show a work folder instead.
    pub(super) fn pr(&self) -> Option<&PrId> {
        let pr = self.pr.as_ref();
        pr.filter(|_| self.folder_in_front().is_none())
    }

    pub(super) fn folder_in_front(&self) -> Option<FolderOwner> {
        self.folder.filter(|_| self.tab == Tab::Changes)
    }

    pub(super) fn changes_of(&self) -> Option<ChangesOf> {
        let folder = self.folder_in_front().map(ChangesOf::Folder);
        folder.or_else(|| self.pr.clone().map(ChangesOf::Pr))
    }

    /// The changes of the work folder that is shown, once they are here.
    pub(super) fn changes_in_folder(&self) -> Option<&Changes> {
        let found = self.looks.folder(self.folder_in_front()?)?;
        found.map(|found| &found.changes)
    }

    /// The same folder, for a note on its lines.
    pub(super) fn seen_folder(&self) -> Option<SeenFolder> {
        let owner = self.folder_in_front()?;
        let found = self.looks.folder(owner);
        let at = [domain::Subject::FolderChanges(owner)];
        let why_no_code = match found {
            Some(Some(_)) => NO_CODE,
            Some(None) => GONE,
            None if self.looks.has_failed(&at) => UNREAD,
            None => LOADING,
        };
        Some(SeenFolder {
            owner,
            branch: found.flatten().map(FolderChanges::noted_branch),
            why_no_code,
        })
    }

    /// The user's notes on what is in front, at the lines where they are now.
    pub(super) fn placed_notes(&self, subject: &Subject) -> Vec<ReviewDraft> {
        let all = &subject.snapshot.reviews;
        let placed = |of: NotesOf, changes: &Changes| {
            let mine = all.iter().filter(|draft| draft.of == of);
            mine.map(|draft| draft.clone().moved_to(changes)).collect()
        };
        match self.changes_of() {
            Some(ChangesOf::Pr(pr)) => match self.changes() {
                Some(changes) => placed(pr.into(), changes),
                None => Vec::new(),
            },
            Some(ChangesOf::Folder(owner)) => match self.looks.folder(owner) {
                Some(Some(found)) => {
                    let branch = found.noted_branch();
                    let others = without_folder((subject, owner), Some(&branch), all);
                    let mut mine = placed(NotesOf::Folder(branch), &found.changes);
                    mine.extend(others.into_iter().map(|(_, draft)| draft));
                    mine
                }
                Some(None) => {
                    let mine = without_folder((subject, owner), None, all).into_iter();
                    mine.map(|(_, draft)| draft).collect()
                }
                None => Vec::new(),
            },
            None => Vec::new(),
        }
    }

    /// Finds what the tabs were about in new data.
    pub(super) fn follow_changes(&mut self, subject: &Subject) {
        let before = self.changes_of();
        let was_open = self.folder_in_front();
        let folder = self.folder_in(subject);
        // Its changes are in there now.
        let gone = self.folder.filter(|_| folder.is_none());
        let instead = gone.and_then(|folder| subject.open_pr_beside(folder));
        // A newer pull request must not push away the one that is shown.
        let pr = instead.or_else(|| self.chosen_pr(subject).map(|(_, pr)| pr));
        self.pr = pr.map(|pr| pr.id.clone());
        self.folder = folder;
        if was_open.is_some() && self.tab == Tab::Changes {
            self.arrived = instead.map(|pr| pr.id.clone());
        }
        let now = self.changes_of();
        if before != now && !is_same_folder(subject, before.as_ref(), now.as_ref()) {
            self.pagers[Tab::Changes.index()] = Pager::default();
        }
    }

    /// The one to show with new data. Another session can go on in the same folder.
    fn folder_in(&self, subject: &Subject) -> Option<FolderOwner> {
        let mut owners = subject.folder_owners().into_iter();
        if let Some(shown) = self.folder {
            let is_it = |owner: &FolderOwner| *owner == shown;
            let known = owners.clone().find(is_it);
            let next = || {
                owners
                    .clone()
                    .find(|owner| subject.share_folder(*owner, shown))
            };
            if let Some(found) = known.or_else(next) {
                return Some(found);
            }
        } else if subject
            .prs
            .iter()
            .any(|pr| Some(&pr.id) == self.pr.as_ref())
        {
            // The user has come for that, or gone there.
            return None;
        }
        let has_open = subject.prs.iter().any(|pr| pr.is_open());
        let first = owners.find(|owner| subject.comes_first(*owner));
        first.filter(|_| !has_open)
    }

    /// All that the keys go through on the tabs that show one pull request or work folder.
    pub(super) fn in_turn(&self, subject: &Subject) -> Vec<ChangesOf> {
        let prs = subject.prs.iter().map(|pr| ChangesOf::Pr(pr.id.clone()));
        let folders = subject.folder_owners().into_iter().map(ChangesOf::Folder);
        match self.tab {
            Tab::Changes => prs.chain(folders).collect(),
            tab if tab.is_for_pr() => prs.collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn go_to_changes_of(&mut self, other: ChangesOf) {
        match other {
            ChangesOf::Pr(pr) => self.go_to_pr(pr),
            ChangesOf::Folder(owner) => {
                self.folder = Some(owner);
                self.pagers[Tab::Changes.index()] = Pager::default();
            }
        }
    }

    /// Which folder it is, above its changes. `switch` has the keys that go to another one.
    pub(super) fn pinned_folder(
        &self,
        subject: &Subject,
        context: &Context,
        place: impl FnOnce(usize, usize) -> String,
    ) -> Vec<Line<'static>> {
        let Some(shown) = self.folder_in_front() else {
            return Vec::new();
        };
        let all = self.in_turn(subject);
        let at = all.iter().position(|one| *one == ChangesOf::Folder(shown));
        let Some((at, (repo, branch))) = at.zip(subject.folder_name(shown)) else {
            return Vec::new();
        };
        let found = self.looks.folder(shown).flatten();
        let branch = found.map(|found| found.branch.as_str()).or(branch);
        let branch = branch.map(|branch| format!(" {}", in_words(branch)));
        let title = clean(repo) + &branch.unwrap_or_default();
        let title = Long::text(Span::styled(title, context.theme.title()));
        let state = format!("{GAP}work folder{}", place(at, all.len()));
        let state = Span::styled(state, context.theme.dim());
        let (line, _) = fit_with(Vec::new(), title, vec![state], context.width);
        vec![line, Line::default()]
    }
}

/// Whether the place in the text is still the same one.
fn is_same_folder(subject: &Subject, one: Option<&ChangesOf>, other: Option<&ChangesOf>) -> bool {
    match (one, other) {
        (Some(ChangesOf::Folder(one)), Some(ChangesOf::Folder(other))) => {
            subject.share_folder(*one, *other)
        }
        _ => false,
    }
}

/// Notes on branches of a work folder that it isn't on any more, all of them without a line.
fn without_folder(
    (subject, owner): (&Subject, FolderOwner),
    now: Option<&NotedBranch>,
    drafts: &[ReviewDraft],
) -> Vec<(NotedBranch, ReviewDraft)> {
    let mine = drafts.iter().filter_map(|draft| match &draft.of {
        NotesOf::Folder(branch) if now != Some(branch) => {
            let is_its = subject.has_branch(owner, branch);
            is_its.then(|| (branch.clone(), draft.clone()))
        }
        _ => None,
    });
    let lost = mine.map(|(branch, mut draft)| {
        let lines = std::mem::take(&mut draft.lines);
        draft.lost.splice(0..0, lines);
        (branch, draft)
    });
    lost.collect()
}

/// In one row. What a terminal would hide has a name, because the user has to judge it.
fn in_words(text: &str) -> String {
    clean(&show_hidden(text))
}

pub(super) fn draw(
    doc: &mut Doc,
    (subject, owner): (&Subject, FolderOwner),
    looks: &Looks,
    reader: &FolderReader,
    context: &Context,
) {
    let no_pr = subject.no_pr_beside(owner);
    let at = domain::Subject::FolderChanges(owner);
    let state = looks.state(&at, context.now, context.theme);
    let Some(found) = looks.folder(owner) else {
        doc.prose_note(&no_pr);
        doc.gap();
        draw_state(doc, state);
        return;
    };
    match found {
        None => {
            doc.prose_note(&format!("{no_pr} {NO_FOLDER}"));
            let drafts = without_folder((subject, owner), None, reader.drafts).into_iter();
            let lost: Vec<_> = drafts.flat_map(|(_, draft)| draft.lost).collect();
            doc.gap();
            changes::draw_lost(doc, &lost, WITHOUT_FOLDER);
        }
        Some(found) => {
            let from = found.from.short();
            let what = "This is what the work folder has changed, committed or not, compared with";
            let still = subject.is_at_work(owner).then(|| format!(" {MAY_CHANGE}"));
            let still = still.unwrap_or_default();
            doc.prose_note(&format!(
                "{no_pr} {what} commit {from} of the main branch.{still}"
            ));
        }
    }
    doc.gap();
    draw_state(doc, state);
    if let Some(found) = found {
        let others = without_folder((subject, owner), Some(&found.noted_branch()), reader.drafts);
        for (branch, draft) in others {
            let branch = in_words(branch.branch());
            let what = format!("These notes of yours are about the branch {branch}.");
            changes::draw_lost(doc, &draft.lost, &what);
        }
        draw_found(doc, found, reader, context);
    }
}

fn draw_state(doc: &mut Doc, state: Option<(String, Style)>) {
    if let Some((text, style)) = state {
        doc.wrapped(Span::raw(""), &text, style);
        doc.gap();
    }
}

fn draw_found(doc: &mut Doc, found: &FolderChanges, reader: &FolderReader, context: &Context) {
    let (changes, left_out) = (&found.changes, found.left_out.total);
    let has_files = !changes.files.is_empty() || changes.is_cut;
    if left_out > 0 {
        let files = count(left_out, "file isn't", "files aren't");
        let place = if has_files {
            " Below the changes you see why."
        } else {
            ""
        };
        let warning = context.theme.warning();
        doc.wrapped(
            Span::raw(""),
            &format!("{files} shown here.{place}"),
            warning,
        );
        doc.gap();
    }
    let of = NotesOf::Folder(found.noted_branch());
    let draft = reader.drafts.iter().find(|draft| draft.of == of);
    // The agent may have gone on since they were written.
    let draft = draft.cloned().map(|draft| draft.moved_to(changes));
    let (notes, lost) = draft
        .map(|draft| (draft.lines, draft.lost))
        .unwrap_or_default();
    changes::draw_lost(doc, &lost, LOST);
    if has_files {
        doc.part("files");
        changes::draw_folder(doc, changes, (reader.folds, &notes), context);
    } else if left_out == 0 {
        doc.note(UNCHANGED);
    }
    doc.gap();
    draw_left_out(doc, &found.left_out);
    doc.prose_note(IGNORED);
}

/// Each name in a row of its own, below the reason. There can be hundreds.
fn draw_left_out(doc: &mut Doc, left_out: &FirstOf<LeftOutFile>) {
    doc.part("left out");
    let mut reasons: Vec<_> = left_out.first.iter().map(|file| file.why).collect();
    let mut known = Vec::new();
    reasons.retain(|why| {
        let is_new = !known.contains(why);
        known.push(*why);
        is_new
    });
    for why in reasons {
        let files = left_out.first.iter().filter(|file| file.why == why);
        let (named, nameless): (Vec<_>, Vec<_>) = files.partition(|file| file.path.is_some());
        if named.is_empty() && nameless.is_empty() {
            continue;
        }
        doc.wrapped(Span::raw(""), reason(why), Style::new());
        for path in named.iter().filter_map(|file| file.path.as_deref()) {
            doc.wrapped(Span::raw(INDENT), &in_words(path), Style::new());
        }
        if !nameless.is_empty() {
            let more = count(nameless.len(), "file", "files");
            let text = format!("{more} whose name can't be shown either");
            doc.wrapped(Span::raw(INDENT), &text, Style::new());
        }
        doc.gap();
    }
    let more = left_out.total.saturating_sub(left_out.first.len());
    if more > 0 {
        doc.note(&format!(
            "{} not named here.",
            count(more, "more file is", "more files are")
        ));
        doc.gap();
    }
}

fn reason(why: WhyLeftOut) -> &'static str {
    match why {
        WhyLeftOut::LooksPrivate => "Not shown, because they could hold a key or a login:",
        WhyLeftOut::AgentLogin => "Not shown, because they have a login that an agent works with:",
        WhyLeftOut::Hidden => "Not looked at, because somebody has told Git to skip them:",
        WhyLeftOut::NotForGit => "Not shown, because Git can't take them into a commit:",
        WhyLeftOut::OtherRepo => "Not looked at, because they are repos of their own:",
        WhyLeftOut::Submodule => "Not looked at, because they are submodules:",
    }
}
