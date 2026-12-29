//! That a merge of the main branch waits in the work folder of a work, or what is left of one.

use ratatui::style::Style;
use ratatui::text::Span;

use super::doc::Doc;
use super::subject::Subject;
use super::words::count;
use super::{Context, Detail, Tab, work};
use crate::domain;
use crate::domain::Snapshot;
use crate::domain::half_merge::{MergeAt, MergeFolder};
use crate::domain::work::{Hold, WorkView};
use crate::ui::screens::half_merge::SeenMerge;
use crate::ui::screens::looks::Looks;
use crate::ui::signs::LOOK;

const WAITS: &str = "A merge of the main branch isn't finished here. Open this to see it.";
const UNREAD_KEPT: &str = "cruisectl couldn't read all that was kept in the work folder. Open \
    this to see why.";
const UNREAD: &str = "cruisectl couldn't see whether a merge waits in the work folder.";

/// Where to look for one. `None` while cruisectl itself works there, or if nobody ever has. The
/// demo has no work folders.
pub(super) fn place(work: &WorkView, s: &Snapshot) -> Option<MergeAt> {
    let is_of_user = work.phase.is_over() || work.hold == Some(Hold::TakenOver);
    // A story that was dropped and handed over again has the folder of the newer work.
    let has_folder = |other: &WorkView| {
        let is_same = other.branch == work.branch && other.repo.eq_ignore_ascii_case(&work.repo);
        let is_newer = !other.phase.is_over() || other.has_begun && other.since > work.since;
        other.id != work.id && is_same && is_newer
    };
    let is_gone = s.works.iter().flatten().any(has_folder);
    (work.has_begun && is_of_user && !is_gone && !s.demo).then(|| MergeAt {
        repo: work.repo.clone(),
        branch: work.branch.clone(),
    })
}

/// Why the last look brought nothing. That it is on its way isn't worth a line, because most
/// folders have no merge.
pub(super) fn problem(
    at: Option<&MergeAt>,
    looks: &Looks,
    context: &Context,
) -> Option<(String, Style)> {
    let at = domain::Subject::HalfMerge(at?.clone());
    let has_failed = looks.has_failed(std::slice::from_ref(&at));
    let state = has_failed.then(|| looks.state(&at, context.now, context.theme));
    state.flatten()
}

pub(super) fn draw(
    doc: &mut Doc,
    (name, at): (&str, Option<&MergeAt>),
    looks: &Looks,
    context: &Context,
) {
    let problem = problem(at, looks, context);
    let known = at.and_then(|at| known(at, looks));
    if problem.is_none() && known.is_none() {
        return;
    }
    doc.part(format!("{name} merge"));
    doc.gap();
    let warning = doc.theme.warning();
    if let Some(folder) = known {
        if folder.waiting.is_some() {
            doc.wrapped(Span::raw(""), &format!("{LOOK} {WAITS}"), warning);
        }
        match only_here(folder) {
            Err(_) => doc.wrapped(Span::raw(""), UNREAD_KEPT, warning),
            Ok(kept) if kept > 0 && folder.waiting.is_none() => {
                let (is, them) = if kept == 1 {
                    ("is", "it")
                } else {
                    ("are", "them")
                };
                let kept = count(kept, "commit", "commits");
                doc.prose_note(&format!(
                    "{kept} {is} kept in the work folder, and no branch has {them}. Open this \
                     to see more."
                ));
            }
            Ok(_) => {}
        }
    }
    if let Some((why, style)) = problem {
        doc.wrapped(Span::raw(""), UNREAD, warning);
        doc.wrapped(Span::raw(""), &why, style);
    }
}

/// What there is to show, if there is anything.
fn known<'a>(at: &MergeAt, looks: &'a Looks) -> Option<&'a MergeFolder> {
    let folder = looks.merge_folder(at)?;
    let has_kept = only_here(folder) != Ok(0);
    (folder.waiting.is_some() || has_kept).then_some(folder)
}

/// So many kept commits are on no branch, or why nobody could read them. Whoever has taken one over
/// needs no line about it for as long as the work folder stays.
fn only_here(folder: &MergeFolder) -> Result<usize, &str> {
    let kept = folder.kept.as_ref().map_err(String::as_str)?;
    let taken_over = kept.first.iter().filter(|kept| kept.is_on_branch).count();
    Ok(kept.total.saturating_sub(taken_over))
}

impl Detail {
    /// That of the work under the cursor, wherever in its text that is.
    pub(super) fn merge_at_cursor(&self, s: &Snapshot) -> Option<SeenMerge> {
        if self.tab != Tab::Agent {
            return None;
        }
        let row = self.row(s)?;
        let works = Subject::find(&self.item, s)?.works;
        let is_its = |work: &&&WorkView| {
            let rest = row.part.strip_prefix(&work::part(work.id));
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        let work = works.iter().find(is_its)?;
        let at = place(work, s)?;
        Some(SeenMerge {
            folder: known(&at, &self.looks)?.clone(),
            at,
            is_over: work.phase.is_over(),
        })
    }
}
