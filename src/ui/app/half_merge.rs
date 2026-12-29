//! Ends a merge that waits in a work folder: undoes it, or forgets it once the user has sorted it
//! out by hand.

use super::dialogs::Dialog;
use super::questions::{Answer, Question};
use super::{App, Effect, Engine, Note};
use crate::domain::half_merge::{
    ForgottenMerge, LateInMerge, MergeEnd, MergeEnded, OpenInMerge, UndoneMerge,
};
use crate::domain::put_aside::FirstOf;
use crate::domain::work::{LostChange, LostWhat};
use crate::domain::{Sha, Subject};
use crate::protocol::ToEngine;
use crate::ui::screens::detail::Detail;
use crate::ui::screens::half_merge::{MergeWish, name};
use crate::ui::screens::put_aside::some;
use crate::ui::screens::words::count;
use crate::ui::text::clean;

const UNDOES: &str = "Undoing the merge...";
const LOOKS: &str = "Looking at what is still open...";
const FORGETS: &str = "Forgetting the merge...";
const STILL_AT_IT: &str = "cruisectl is still at the last thing that you wanted to do with this \
    merge. Wait for its answer.";
const UNDO_UNKNOWN: &str = "The engine stopped before it answered, so the merge may be undone \
    already. Look at the Agent tab again.";
const FORGET_UNKNOWN: &str = "The engine stopped before it answered, so the merge may be \
    forgotten already. Look at the Agent tab again.";

/// What the engine hasn't answered yet, with the numbers.
#[derive(Debug, Default)]
pub(super) struct MergeWishes(Vec<(u64, MergeWish)>);

impl App {
    /// An undo takes files back, so it needs a yes. For the other way, the engine first says what
    /// is still open.
    pub(super) fn want_end_of_merge(&mut self, wish: MergeWish) -> Vec<Effect> {
        if wish.how != MergeEnd::Undo {
            return self.end_merge(wish);
        }
        let question = Question::new(ask_to_undo(&wish), Answer::EndMerge(Box::new(wish)));
        self.dialogs.push_front(Dialog::Question(question));
        Vec::new()
    }

    /// Without an engine nothing is sent, and the user hears why.
    pub(super) fn end_merge(&mut self, wish: MergeWish) -> Vec<Effect> {
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        if self.merges.0.iter().any(|(_, asked)| asked.at == wish.at) {
            self.messages.inform(STILL_AT_IT);
            return Vec::new();
        }
        self.last_ask += 1;
        let ask = self.last_ask;
        self.messages.inform(says(&wish.how));
        let (at, how) = (wish.at.clone(), wish.how.clone());
        self.merges.0.push((ask, wish));
        vec![Effect::Send(ToEngine::EndMerge { ask, at, how })]
    }

    pub(super) fn on_merge_end(&mut self, ask: u64, answer: Result<Box<MergeEnded>, String>) {
        let place = self.merges.0.iter().position(|(number, _)| *number == ask);
        let Some((_, wish)) = place.map(|place| self.merges.0.remove(place)) else {
            return;
        };
        self.messages.take_back(says(&wish.how));
        let at = Subject::HalfMerge(wish.at.clone());
        self.read_merge_again(&at);
        match answer.map(|ended| *ended) {
            Ok(MergeEnded::Undone(undone)) => {
                self.messages.inform(&what_it_did(&undone));
                self.name_rescued(&wish, &undone.late.rescued);
            }
            Ok(MergeEnded::Forgotten(forgotten)) => {
                self.messages.inform(&what_is_left(&forgotten));
                self.name_rescued(&wish, &forgotten.late.rescued);
            }
            Ok(MergeEnded::Asks { open, mark }) => {
                let is_again = wish.how != MergeEnd::Forget(None);
                let lines = ask_to_forget(&wish, &open, is_again);
                let how = MergeEnd::Forget(Some(mark));
                let wish = MergeWish { how, ..wish };
                let question = Question::new(lines, Answer::EndMerge(Box::new(wish)));
                self.ask_on_page(question, &at);
            }
            Err(why) => self.messages.fail(&why),
        }
    }

    /// The page about it stays open behind the question.
    fn ask_on_page(&mut self, question: Question, at: &Subject) {
        let is_its =
            |dialog: &Dialog| matches!(dialog, Dialog::Form(form) if form.wanted.contains(at));
        self.ask_before(question, is_its);
    }

    /// Files that no screen names later. A message would go with the next key.
    fn name_rescued(&mut self, wish: &MergeWish, rescued: &FirstOf<String>) {
        if rescued.is_empty() {
            return;
        }
        let mut lines = vec![
            format!("Somebody wrote to files in {} meanwhile.", name(&wish.at)),
            String::new(),
            which(wish),
            "What they wrote is beside those files. Take over what you need, because cruisectl \
             doesn't name them again."
                .into(),
            String::new(),
        ];
        lines.push(format!("{}:", count(rescued.total, "file", "files")));
        // All that are known, because this is the only place for them.
        let names = rescued.first.iter();
        lines.extend(names.map(|name| format!("- {}", clean(name))));
        let more = rescued.total.saturating_sub(rescued.first.len());
        if more > 0 {
            let how = "Their names end in \".cruisectl-\" and a number.";
            lines.extend([format!("- and {more} more"), String::new(), how.into()]);
        }
        let question = Question::new(lines, Answer::Known);
        self.ask_on_page(question, &Subject::HalfMerge(wish.at.clone()));
    }

    /// What is known about it is old now, wherever it is shown.
    fn read_merge_again(&mut self, at: &Subject) {
        let others = self.panes.stories.values_mut();
        let others = others.map(|shelved| &mut shelved.detail);
        let stories = self.detail.iter_mut().chain(others);
        stories
            .map(Detail::looks_mut)
            .for_each(|looks| looks.read_again(at));
        for dialog in &mut self.dialogs {
            if let Dialog::Form(form) = dialog {
                form.looks.read_again(at);
            }
        }
    }

    /// Nobody answers any more.
    pub(super) fn lose_merge_wishes(&mut self) {
        for (_, wish) in std::mem::take(&mut self.merges).0 {
            match wish.how {
                MergeEnd::Undo => self.messages.fail(UNDO_UNKNOWN),
                MergeEnd::Forget(Some(_)) => self.messages.fail(FORGET_UNKNOWN),
                // It forgets at once if nothing is open.
                MergeEnd::Forget(None) => {
                    self.messages.take_back(LOOKS);
                    self.messages.fail(FORGET_UNKNOWN);
                }
            }
        }
    }
}

fn says(how: &MergeEnd) -> &'static str {
    match how {
        MergeEnd::Undo => UNDOES,
        MergeEnd::Forget(None) => LOOKS,
        MergeEnd::Forget(Some(_)) => FORGETS,
    }
}

fn which(wish: &MergeWish) -> String {
    format!("This is about {}.", clean(&wish.path))
}

fn ask_to_undo(wish: &MergeWish) -> Vec<String> {
    let mut lines = vec![
        format!("Undo the merge in {}?", name(&wish.at)),
        String::new(),
        which(wish),
    ];
    lines.push("All files go back to how they were before the merge.".into());
    if wish.commits > 0 {
        let commits = count(wish.commits, "commit", "commits");
        lines.push(format!(
            "The branch loses all that was committed since then: {commits}."
        ));
    }
    lines.push(
        "What would be gone is kept first, and the Agent tab shows it afterwards. Files that Git \
         ignores, or that look like a key, stay as they are."
            .into(),
    );
    lines
}

/// All that is open, by its name as far as there is room.
fn ask_to_forget(wish: &MergeWish, open: &OpenInMerge, is_again: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if is_again {
        let text = "Nothing is forgotten yet: what is open has changed since you were asked.";
        lines.extend([text.into(), String::new()]);
    }
    lines.extend([
        format!("Count the merge in {} as sorted out?", name(&wish.at)),
        String::new(),
        which(wish),
    ]);
    let file = |name: &String| format!("- {}", clean(name));
    let is_long = |change: &&LostChange| change.what == LostWhat::TooLong;
    // If the file is gone, its lines are gone too.
    let is_more = |change: &&LostChange| change.what == LostWhat::Besides && !change.is_gone;
    let changes = |is_it: &dyn Fn(&&LostChange) -> bool| {
        let first: Vec<_> = open.lacking.first.iter().filter(is_it).cloned().collect();
        let total = first.len();
        FirstOf { first, total }
    };
    let lacks = |change: &LostChange| {
        let what = what_is_lacking(change);
        format!("- {} ({what})", clean(&change.file.name))
    };
    let only_name = |change: &LostChange| file(&change.file.name);
    let lacking = changes(&|change| !is_long(change) && !is_more(change));
    let lasted = changes(&is_long);
    let parts = [
        (
            some(&open.marks, ("file has", "files have"), file),
            "marks of a conflict",
        ),
        (
            some(&lacking, ("file may", "files may"), lacks),
            "lack something of the main branch, and your next commit would take that back",
        ),
        (
            some(&changes(&is_more), ("file has", "files have"), only_name),
            "all of the main branch, but also something that neither side had",
        ),
        (
            some(&lasted, ("file", "files"), only_name),
            if lasted.total == 1 {
                "took too long to compare, so nobody knows whether it lacks something"
            } else {
                "took too long to compare, so nobody knows whether they lack something"
            },
        ),
        (
            some(&open.uncommitted, ("file isn't", "files aren't"), file),
            "committed yet",
        ),
    ];
    for (mut part, end) in parts {
        let Some(head) = part.first_mut() else {
            continue;
        };
        *head = format!("{} {end}:", head.trim_end_matches(':'));
        lines.push(String::new());
        lines.extend(part);
    }
    // The engine names only the first ones, so nobody here knows what is with the others.
    let unnamed = open.lacking.total.saturating_sub(open.lacking.first.len());
    if unnamed > 0 {
        let files = count(unnamed, "more file isn't", "more files aren't");
        lines.push(String::new());
        lines.push(format!(
            "{files} named here, and may lack something of the main branch too."
        ));
    }
    let after = "After a yes, cruisectl forgets the merge and changes no file.";
    lines.extend([String::new(), after.into()]);
    lines
}

fn what_is_lacking(change: &LostChange) -> &'static str {
    match change.what {
        _ if change.is_gone => "not there",
        LostWhat::Lines => "lines",
        LostWhat::Deletion => "deleted there",
        LostWhat::LineEnds => "ends of lines",
        LostWhat::Kind => "program or link",
        // The last two have words of their own.
        LostWhat::Content | LostWhat::Besides | LostWhat::TooLong => "content",
    }
}

fn what_it_did(undone: &UndoneMerge) -> String {
    let mut texts = vec!["The merge is undone.".to_owned()];
    if undone.commits > 0 {
        let commits = count(undone.commits, "commit", "commits");
        texts.push(format!("{commits} left the branch."));
    }
    if !undone.kept.is_empty() {
        let kept = ids(&undone.kept);
        texts.push(format!("What was there is kept as {kept}."));
    }
    if undone.is_agent_aside {
        texts.push("What the agent had committed is in :saved now.".into());
    }
    if !undone.left_out.is_empty() {
        let files = files(&undone.left_out);
        texts.push(format!("Not kept, but still in the work folder: {files}."));
    }
    texts.extend(taken_back(&undone.late));
    texts.join(" ")
}

fn what_is_left(forgotten: &ForgottenMerge) -> String {
    let mut texts = vec!["The merge counts as sorted out.".to_owned()];
    if !forgotten.kept.is_empty() {
        let kept = ids(&forgotten.kept);
        texts.push(format!(
            "An undo that was cut off had kept files as {kept}. Look there if something is \
             missing."
        ));
    }
    texts.extend(taken_back(&forgotten.late));
    texts.join(" ")
}

fn taken_back(late: &LateInMerge) -> Option<String> {
    (!late.taken_back.is_empty()).then(|| {
        let ids = ids(&late.taken_back);
        format!(
            "Somebody had taken work from before the merge off the branch. It is kept as {ids}."
        )
    })
}

fn ids(commits: &[Sha]) -> String {
    let ids: Vec<String> = commits.iter().map(Sha::short).collect();
    ids.join(", ")
}

/// The first few, and how many more there are.
fn files(all: &FirstOf<String>) -> String {
    const MOST: usize = 3;
    let shown: Vec<String> = all
        .first
        .iter()
        .take(MOST)
        .map(|file| clean(file))
        .collect();
    let more = all.total.saturating_sub(shown.len());
    let shown = shown.join(", ");
    if more == 0 {
        shown
    } else {
        format!("{shown} and {more} more")
    }
}
