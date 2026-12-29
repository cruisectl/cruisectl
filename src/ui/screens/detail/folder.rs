//! What an agent has changed in its work folder. The Changes tab shows that as long as there
//! is no pull request.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::doc::{Doc, GAP};
use super::shorten::{Long, fit_with};
use super::subject::Subject;
use super::{Context, Detail, Tab, changes};
use crate::domain::folder_changes::{FolderChanges, FolderOwner};
use crate::domain::{self, Changes, PrId};
use crate::ui::screens::looks::Looks;
use crate::ui::text::clean;

const NO_FOLDER: &str = "There is no work folder of an agent for it either.";
const UNCHANGED: &str = "Nothing has changed in the work folder yet.";
const MAY_CHANGE: &str = "The agent still works on it, so it can change at any time.";
const LEFT_OUT: &str = "Not shown, because they could hold a login, can't be read or are a repo \
                        of their own: ";

/// Whose changes the tab shows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ChangesOf {
    Pr(PrId),
    Folder(FolderOwner),
}

impl Detail {
    pub(super) fn changes_of(&self) -> Option<ChangesOf> {
        let of_pr = self.pr.clone().map(ChangesOf::Pr);
        of_pr.or_else(|| self.folder.map(ChangesOf::Folder))
    }

    /// The changes of the work folder that is shown, once they are here.
    pub(super) fn changes_in_folder(&self) -> Option<&Changes> {
        let found = self.looks.folder(self.folder?)?;
        found.map(|found| &found.changes)
    }

    /// The one to show with new data. Another session can go on in the same folder.
    pub(super) fn folder_in(&self, subject: &Subject) -> Option<FolderOwner> {
        let owners = subject.folder_owners();
        let known = self.folder.filter(|known| owners.contains(known));
        let same_repo = || {
            let (repo, _) = subject.folder_name(self.folder?)?;
            let mut owners = owners.iter().copied();
            owners.find(|owner| {
                let other = subject.folder_name(*owner);
                other.is_some_and(|(other, _)| other.eq_ignore_ascii_case(repo))
            })
        };
        known.or_else(same_repo).or(owners.first().copied())
    }

    /// The work folder so many places further on the tab of changes.
    pub(super) fn other_folder(&self, is_next: bool, subject: &Subject) -> Option<FolderOwner> {
        let shown = self.folder.filter(|_| self.tab == Tab::Changes)?;
        let owners = subject.folder_owners();
        let at = owners.iter().position(|owner| *owner == shown)?;
        let at = if is_next { at + 1 } else { at.checked_sub(1)? };
        owners.get(at).copied()
    }

    /// Whether the keys for that go from one work folder to another here.
    pub(super) fn has_other_folders(&self, subject: &Subject) -> bool {
        self.tab == Tab::Changes && self.folder.is_some() && subject.folder_owners().len() > 1
    }

    /// Which folder it is, above its changes. `switch` has the keys that go to another one.
    pub(super) fn pinned_folder(
        &self,
        subject: &Subject,
        context: &Context,
        place: impl FnOnce(usize, usize) -> String,
    ) -> Vec<Line<'static>> {
        let Some(shown) = self.folder.filter(|_| self.tab == Tab::Changes) else {
            return Vec::new();
        };
        let owners = subject.folder_owners();
        let at = owners.iter().position(|owner| *owner == shown);
        let Some((at, (repo, branch))) = at.zip(subject.folder_name(shown)) else {
            return Vec::new();
        };
        let found = self.looks.folder(shown).flatten();
        let branch = found.map(|found| found.branch.as_str()).or(branch);
        let branch = branch.map(|branch| format!(" {}", clean(branch)));
        let title = clean(repo) + &branch.unwrap_or_default();
        let title = Long::text(Span::styled(title, context.theme.title()));
        let state = format!("{GAP}work folder{}", place(at, owners.len()));
        let state = Span::styled(state, context.theme.dim());
        let (line, _) = fit_with(Vec::new(), title, vec![state], context.width);
        vec![line, Line::default()]
    }
}

pub(super) fn draw(
    doc: &mut Doc,
    (subject, owner): (&Subject, FolderOwner),
    looks: &Looks,
    folds: Option<&changes::Folds>,
    context: &Context,
) {
    let no_prs = subject.no_prs();
    let at = domain::Subject::FolderChanges(owner);
    let state = looks.state(&at, context.now, context.theme);
    let Some(found) = looks.folder(owner) else {
        doc.prose_note(&no_prs);
        doc.gap();
        draw_state(doc, state);
        return;
    };
    match found {
        None => doc.prose_note(&format!("{no_prs} {NO_FOLDER}")),
        Some(found) => {
            let from = found.from.short();
            let what = "This is what the work folder has changed, committed or not, compared with";
            let still = subject.is_agent_working().then(|| format!(" {MAY_CHANGE}"));
            let still = still.unwrap_or_default();
            doc.prose_note(&format!(
                "{no_prs} {what} commit {from} of the main branch.{still}"
            ));
        }
    }
    doc.gap();
    draw_state(doc, state);
    if let Some(found) = found {
        draw_found(doc, found, folds, context);
    }
}

fn draw_state(doc: &mut Doc, state: Option<(String, Style)>) {
    if let Some((text, style)) = state {
        doc.wrapped(Span::raw(""), &text, style);
        doc.gap();
    }
}

fn draw_found(
    doc: &mut Doc,
    found: &FolderChanges,
    folds: Option<&changes::Folds>,
    context: &Context,
) {
    let left_out = &found.left_out;
    if left_out.total > 0 {
        let more = left_out.total.saturating_sub(left_out.first.len());
        let more = (more > 0).then(|| format!(" and {more} more"));
        let names = left_out.first.join(", ") + &more.unwrap_or_default();
        let warning = context.theme.warning();
        doc.wrapped(Span::raw(""), &format!("{LEFT_OUT}{names}"), warning);
        doc.gap();
    }
    let changes = &found.changes;
    doc.part("files");
    if !changes.files.is_empty() || changes.is_cut {
        changes::draw_folder(doc, changes, folds, context);
    } else if left_out.total == 0 {
        doc.note(UNCHANGED);
    }
}
