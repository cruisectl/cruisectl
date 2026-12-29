//! A merge of the main branch that waits in a work folder, on the whole screen: how far it is,
//! what was kept, and the keys that end it.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Span;

use super::View;
use super::detail::doc::Doc;
use super::detail::pager::Pager;
use super::failure::page::{Page, Reader};
use super::failure::text::Text;
use super::put_aside::page::{commit_row, day, list, names};
use super::top_page::{OwnCmd, OwnRefusal, TopPage, TopStep};
use super::words::count;
use crate::domain::half_merge::{KeptWork, MergeAt, MergeEnd, MergeFolder, MergeStage};
use crate::domain::{Content, Subject};
use crate::ui::Cmd;
use crate::ui::forms::Opened;
use crate::ui::text::clean;
use crate::ui::theme::Theme;

const GONE: &str = "The work folder isn't there any more.";
const NO_MERGE: &str = "No merge waits here.";
const DROP_FIRST: &str = "Drop the work first, with x on the Agent tab. Its branch and its work \
    folder stay. Then you can end the merge here.";
const IS_GONE: OwnRefusal = OwnRefusal {
    says: GONE,
    in_menu: "the work folder is gone",
};
const NOTHING_WAITS: OwnRefusal = OwnRefusal {
    says: NO_MERGE,
    in_menu: "no merge waits here",
};
const IN_THE_WAY: OwnRefusal = OwnRefusal {
    says: "This merge can't be ended now. The page says why.",
    in_menu: "the page says why",
};
const NOT_DROPPED: OwnRefusal = OwnRefusal {
    says: "Drop the work first, with x on the Agent tab.",
    in_menu: "drop the work first",
};
const WHAT_HELPS: &str = "Undo puts all files back to how they were before the merge, and keeps \
    first what would be gone. If you have sorted out the merge by hand, say so: then cruisectl \
    forgets it and changes no file.";
const KEPT: &str = "Kept in the work folder";
const HOW_TO_SEE: &str = "To see what is in one, run \"git diff HEAD\" with its number in the \
    work folder.";
const UNREAD: &str = "cruisectl couldn't read all that was kept here, so something can be missing.";

/// What the user has in front of them when they open it.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenMerge {
    pub at: MergeAt,
    pub folder: MergeFolder,
    /// Until then the work may go on, so nobody else ends its merge.
    pub is_over: bool,
}

impl SeenMerge {
    /// For the hint of the key that opens it.
    pub fn name(&self) -> &'static str {
        if self.folder.waiting.is_some() {
            "Merge"
        } else {
            "Kept work"
        }
    }
}

/// A merge that the user wants to end.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeWish {
    pub at: MergeAt,
    /// Of the work folder.
    pub path: String,
    /// So many leave the branch with an undo.
    pub commits: usize,
    pub how: MergeEnd,
}

pub fn open(seen: &SeenMerge) -> Opened {
    Opened::Page(Box::new(MergePage {
        at: seen.at.clone(),
        folder: Some(seen.folder.clone()),
        is_over: seen.is_over,
        page: Page::new(Pager::default()),
    }))
}

/// `feat/card in shop/pay`, safe to show.
pub fn name(at: &MergeAt) -> String {
    format!("{} in {}", clean(&at.branch), clean(&at.repo))
}

/// What the rows depend on.
#[derive(Debug, PartialEq)]
struct Basis {
    width: usize,
    theme: Theme,
    folder: Option<MergeFolder>,
    /// Why the last look brought nothing.
    problem: Option<(String, Style)>,
}

#[derive(Debug)]
struct MergePage {
    at: MergeAt,
    /// As it was at the last look that worked. `None` if it is gone.
    folder: Option<MergeFolder>,
    is_over: bool,
    page: Page<Basis>,
}

impl MergePage {
    fn problem(&self, view: &View) -> Option<(String, Style)> {
        let at = self.looks_at();
        let has_failed = view.looks.has_failed(std::slice::from_ref(&at));
        let why = has_failed.then(|| view.looks.state(&at, view.now, view.theme));
        why.flatten()
    }

    /// Why the merge can't be ended now.
    fn refusal(&self) -> Option<OwnRefusal> {
        let Some(folder) = &self.folder else {
            return Some(IS_GONE);
        };
        match &folder.waiting {
            None => Some(NOTHING_WAITS),
            Some(merge) if merge.in_the_way.is_some() => Some(IN_THE_WAY),
            Some(_) => (!self.is_over).then_some(NOT_DROPPED),
        }
    }

    fn wish(&self, how: MergeEnd) -> Option<MergeWish> {
        let folder = self.folder.as_ref()?;
        let merge = folder.waiting.as_ref()?;
        Some(MergeWish {
            at: self.at.clone(),
            path: folder.path.clone(),
            commits: merge.commits,
            how,
        })
    }
}

impl TopPage for MergePage {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let basis = Basis {
            width: usize::from(area.width),
            theme: view.theme,
            folder: self.folder.clone(),
            problem: self.problem(view),
        };
        let make = || {
            let mut doc = Doc::new(usize::from(area.width), view.theme);
            self.write(&mut doc, view);
            Text::of(doc)
        };
        self.page
            .draw(frame, area, (view.hits, view.theme), (basis, make));
    }

    fn reader(&self) -> &Reader {
        &self.page.reader
    }

    fn reader_mut(&mut self) -> &mut Reader {
        &mut self.page.reader
    }

    fn looks_at(&self) -> Subject {
        Subject::HalfMerge(self.at.clone())
    }

    fn on_look(&mut self, content: &Content) {
        if let Content::HalfMerge(folder) = content {
            self.folder = folder.as_deref().cloned();
        }
    }

    fn says_problem(&self) -> bool {
        true
    }

    fn own(&self) -> Vec<OwnCmd> {
        let refusal = self.refusal();
        let own = [(Cmd::Undo, "Undo"), (Cmd::Approve, "Sorted out")];
        let own = own.map(|(cmd, name)| OwnCmd { cmd, name, refusal });
        own.into()
    }

    fn on_own(&mut self, cmd: Cmd) -> TopStep {
        let how = match cmd {
            Cmd::Undo => MergeEnd::Undo,
            _ => MergeEnd::Forget(None),
        };
        let wish = self.wish(how).map(Box::new);
        wish.map_or(TopStep::Stay, TopStep::EndMerge)
    }
}

impl MergePage {
    fn write(&self, doc: &mut Doc, view: &View) {
        let warning = view.theme.warning();
        doc.part("about");
        doc.wrapped(Span::raw(""), &name(&self.at), view.theme.title());
        if let Some((why, style)) = self.problem(view) {
            doc.gap();
            doc.part("problem");
            doc.wrapped(Span::raw(""), &why, style);
        }
        let Some(folder) = &self.folder else {
            doc.gap();
            doc.part("gone");
            doc.wrapped(Span::raw(""), GONE, Style::new());
            return;
        };
        doc.part("folder");
        doc.wrapped(Span::raw(""), &clean(&folder.path), Style::new());
        doc.gap();
        doc.part("stage");
        match &folder.waiting {
            Some(merge) => {
                doc.wrapped(Span::raw(""), stage(merge.stage), warning);
                let blocked = merge.in_the_way.as_deref().map(clean);
                let blocked = blocked.or_else(|| (!self.is_over).then(|| DROP_FIRST.into()));
                doc.gap();
                doc.part("help");
                match blocked {
                    Some(why) => doc.wrapped(Span::raw(""), &why, warning),
                    None => doc.prose_note(WHAT_HELPS),
                }
                if merge.commits > 0 {
                    doc.gap();
                    doc.part("commits");
                    doc.wrapped(Span::raw(""), &since(merge.commits), Style::new());
                }
                names(doc, "Changed on both sides", &merge.files);
            }
            None => doc.wrapped(Span::raw(""), NO_MERGE, Style::new()),
        }
        match &folder.kept {
            Ok(kept) => list(doc, (KEPT, HOW_TO_SEE), kept, |doc, kept| {
                commit_row(doc, (&kept.id, &kept.title), &after(kept, view));
            }),
            Err(why) => {
                doc.gap();
                doc.part("kept");
                doc.wrapped(Span::raw(""), UNREAD, warning);
                doc.wrapped(Span::raw(""), &clean(why), Style::new());
            }
        }
    }
}

/// What there is to say about it besides its title.
fn after(kept: &KeptWork, view: &View) -> Vec<String> {
    let others = (kept.others > 0).then(|| {
        let others = count(kept.others, "more commit", "more commits");
        format!("with {others}")
    });
    let is_on_branch = kept
        .is_on_branch
        .then(|| "a branch has it by now".to_owned());
    let date = kept.date.map(|date| day(date, view));
    [date, others, is_on_branch].into_iter().flatten().collect()
}

fn stage(stage: MergeStage) -> &'static str {
    match stage {
        MergeStage::InConflict => {
            "A merge of the main branch waits here. Somebody has to solve its conflicts."
        }
        MergeStage::CutOff => {
            "A merge of the main branch, or its undo, was cut off while files were written. So \
             some files can be of the other side."
        }
        MergeStage::Unchecked => {
            "Somebody has put the main branch into this one, but nobody has looked at how."
        }
    }
}

fn since(commits: usize) -> String {
    let verb = if commits == 1 { "was" } else { "were" };
    let commits = count(commits, "commit", "commits");
    format!("{commits} {verb} made since the merge began. An undo takes them from the branch too.")
}
