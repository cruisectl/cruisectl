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

const WAITS: &str = "A merge of the main branch isn't finished here. Enter shows it.";
const UNREAD: &str = "cruisectl couldn't see whether a merge waits in the work folder.";

/// Where to look for one. `None` while cruisectl itself works there, or if nobody ever has.
pub(super) fn place(work: &WorkView) -> Option<MergeAt> {
    let is_of_user = work.phase.is_over() || work.hold == Some(Hold::TakenOver);
    (work.has_begun && is_of_user).then(|| MergeAt {
        repo: work.repo.clone(),
        branch: work.branch.clone(),
    })
}

/// Why the last look brought nothing. That it is on its way isn't worth a line, because most
/// folders have no merge.
pub(super) fn problem(
    work: &WorkView,
    looks: &Looks,
    context: &Context,
) -> Option<(String, Style)> {
    let at = domain::Subject::HalfMerge(place(work)?);
    let has_failed = looks.has_failed(std::slice::from_ref(&at));
    let state = has_failed.then(|| looks.state(&at, context.now, context.theme));
    state.flatten()
}

pub(super) fn draw(doc: &mut Doc, work: &WorkView, looks: &Looks, context: &Context) {
    let problem = problem(work, looks, context);
    let known = known(work, looks);
    if problem.is_none() && known.is_none() {
        return;
    }
    doc.part(format!("{} merge", work::part(work.id)));
    doc.gap();
    let warning = doc.theme.warning();
    match known {
        Some(folder) if folder.waiting.is_some() => {
            doc.wrapped(Span::raw(""), &format!("{LOOK} {WAITS}"), warning);
        }
        Some(folder) => {
            let was = if folder.kept.total == 1 {
                "was"
            } else {
                "were"
            };
            let kept = count(folder.kept.total, "commit", "commits");
            doc.prose_note(&format!(
                "{kept} {was} kept when something was undone in the work folder. Enter shows more."
            ));
        }
        None => {}
    }
    if let Some((why, style)) = problem {
        doc.wrapped(Span::raw(""), UNREAD, warning);
        doc.wrapped(Span::raw(""), &why, style);
    }
}

/// What there is to show, if there is anything.
fn known<'a>(work: &WorkView, looks: &'a Looks) -> Option<&'a MergeFolder> {
    let folder = looks.merge_folder(&place(work)?)?;
    (folder.waiting.is_some() || !folder.kept.is_empty()).then_some(folder)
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
        Some(SeenMerge {
            at: place(work)?,
            folder: known(work, &self.looks)?.clone(),
            is_over: work.phase.is_over(),
        })
    }
}
