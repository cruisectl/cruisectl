//! What the user fills in or reads before something happens on GitHub.
//!
//! Every form has its own file with an `open` function. [`wanted`] says which of
//! them a command is for, and [`open`] is the only way to them.

pub mod answer;
pub mod check;
pub mod deploy;
pub(in crate::ui) mod fields;
pub mod leave;
pub mod link;
pub mod merge;
mod noted;
pub(in crate::ui) mod notices;
pub mod open;
pub mod posting;
pub mod push;
mod reader;
mod reason;
pub mod review;
pub mod settle;
pub mod split;
pub mod start;
pub mod tell_session;
pub mod text;

use std::fmt::Debug;

use crossterm::event::KeyEvent;
use ratatui::Frame;
use ratatui::layout::Rect;

pub(super) use self::fields::SEND;
use super::Cmd;
use super::screens::detail::Tab;
use super::screens::half_merge::SeenMerge;
use super::screens::proof::Proven;
use super::screens::top_page::TopPage;
use super::screens::{View, failure, half_merge, proof};
use crate::domain::work::{WorkRequest, WorkView};
use crate::domain::{
    AgentRequest, Check, CheckState, Content, Deed, Errand, ItemRef, LineRemark, PrId, ReviewDraft,
    ReviewTrip, Run, RunIndex, RunState, Sha, Snapshot, SplitChange, StoryKey, Subject, ToPush,
    newest,
};
use crate::protocol::DraftRequest;

const NO_DEPLOYMENT: &str = "No deployment waits here. To review the code, go to Changes.";
const CHOOSE_RUN: &str = "Choose the run in Checks.";
const WAITS_NO_MORE: &str =
    "This deployment doesn't seem to wait any more. Look again in a moment.";
const NO_REPO: &str = "No repo of GitHub is known yet. Connect GitHub first, or wait a moment.";
const RUN_UNKNOWN: &str = "A deployment waits, but its run isn't known here. Look at it on GitHub.";

/// What a form wants after a key or a click.
#[derive(Debug, Clone, PartialEq)]
pub enum FormStep {
    Stay,
    /// The user has given up on it.
    Close,
    /// Read this from GitHub, and again every 20 seconds as long as the form is
    /// open. [`Form::on_look`] gets the answers.
    Look(Subject),
    /// The same, but at once: what is here is old. An answer that is on its way counts.
    LookNow(Subject),
    /// Let the user change this text in an editor of their own.
    /// [`Form::on_text`] gets the new one.
    Edit(String),
    /// The user has decided. The app asks what the engine wants to know, and
    /// closes the form once it's certain that this was done.
    Send(Box<Errand>),
    /// Read or change the notes of a review, which stay on this computer.
    /// [`Form::on_draft`] gets the answer.
    Draft(DraftRequest),
    /// Tell this to a work of an agent. The form closes once the engine has it.
    Tell(Box<WorkRequest>),
    /// Ask this about an agent in a terminal. The form waits for the answer.
    AskAgent(Box<AgentRequest>),
    /// Show the user these notes as one message for a terminal, and ask before it goes there.
    Give(Box<tell_session::Giving>),
    /// All that was written is among those notes now, so it closes without a question.
    Done,
    /// Keep these parts of a pull request on this computer. The form closes once they are.
    KeepSplit(Box<SplitChange>),
    /// GitHub has nothing to do, so only the story moves, like on the board.
    Move(Box<ReviewTrip>),
}

/// What the app offers once a deed was done. The user can still say no.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum After {
    /// The engine asks before this one too.
    Deed(Deed),
    /// Move the story to where the board has those that are done.
    Finish(StoryKey),
    /// Make it a draft again, after a question of the engine.
    DraftAgain(PrId),
    /// Move the story back to where the board has the work.
    GoBack(StoryKey),
}

/// A form that takes all keys while it is open.
///
/// It does no I/O and keeps what was typed. It never learns about an outcome: if
/// something went wrong, it is simply there again, as it was.
pub trait Form: Debug {
    /// `area` is at least 78 columns wide. Add everything that can be clicked to
    /// `view.hits`: a [`Target::Key`](super::hits::Target::Key) is the same as the
    /// key, and the wheel sends `Up` and `Down` over a
    /// [`Pane::Dialog`](super::hits::Pane::Dialog), unless there are
    /// [`fields`](Self::fields). `view.looks` has only what this
    /// form asked for. The app says below the form that it is on its way, or why it
    /// couldn't be read, with a key to try again.
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View);

    fn on_key(&mut self, key: KeyEvent) -> FormStep;

    /// The fields, if the keys go to them now. The wheel only scrolls in them, and never moves
    /// the keys.
    fn fields(&mut self) -> Option<&mut fields::Fields> {
        None
    }

    /// A click on a [`Target::Choice`](super::hits::Target::Choice).
    fn on_choice(&mut self, _id: &str, _is_double: bool) -> FormStep {
        FormStep::Stay
    }

    /// A click into a [`Target::Input`](super::hits::Target::Input), of which
    /// `limit` columns are visible.
    fn on_point(&mut self, _text: &str, _limit: usize, _column: usize) {}

    fn on_paste(&mut self, _text: &str) {}

    /// The text from the user's editor.
    fn on_text(&mut self, _text: String) {}

    /// What was read for [`FormStep::Look`].
    fn on_look(&mut self, _content: &Content) {}

    /// What to ask about notes now that it has that. See [`FormStep::Draft`].
    fn draft_after_look(&mut self) -> Option<DraftRequest> {
        None
    }

    /// What to read as soon as it opens. See [`FormStep::Look`].
    fn first_look(&self) -> Option<Subject> {
        None
    }

    /// What to read beside that, for as long as it's open.
    fn also_looks(&self) -> Vec<Subject> {
        Vec::new()
    }

    /// The answer to [`FormStep::Draft`]: the notes as they are now, or why they
    /// aren't saved. The app says that too.
    fn on_draft(&mut self, _answer: Result<Option<&ReviewDraft>, &str>) -> FormStep {
        FormStep::Stay
    }

    /// What to ask about notes as soon as it opens. See [`FormStep::Draft`].
    fn first_draft(&self) -> Option<DraftRequest> {
        None
    }

    /// What can follow its deed. If that was a merge, the app waits until the pull
    /// request is merged.
    fn after(&self) -> Vec<After> {
        Vec::new()
    }

    /// What the user has written so far, as the deed that would be sent, even if it
    /// isn't complete. `None` if there is nothing but white space, or only what was
    /// filled in for them. If they leave the form, the app asks whether to keep it.
    fn holds(&self) -> Option<Deed> {
        None
    }

    /// Whether it holds a text that nobody else keeps, so that it's gone with the form.
    /// The app asks before that.
    fn has_unkept_text(&self) -> bool {
        false
    }

    /// The question before that.
    fn asks_to_leave(&self) -> &'static str {
        "Throw your text away?"
    }

    /// The engine did not take what it has sent. It can be about something else by now.
    fn on_refusal(&mut self) {}

    /// The engine has taken what it has sent. Returns whether it stays for the next answer.
    fn on_told(&mut self) -> bool {
        false
    }

    /// Whether this key says yes to a question of the form. Like the one that sends it, such
    /// a key counts only a moment after the question came.
    fn is_answer(&self, _key: KeyEvent) -> bool {
        false
    }

    /// Whether it asks something else since the last call, which the user has to see before
    /// their next key.
    fn asks_anew(&mut self) -> bool {
        false
    }

    /// The works as they are now, after each refusal and with each piece of news. Returns
    /// whether it asks something else now, which the user has to see before their next key.
    fn on_works(&mut self, _works: &[WorkView]) -> bool {
        false
    }

    /// What a push would send by now, which the user has to see before their next key.
    fn on_to_push(&mut self, _facts: &ToPush) {}

    /// Who has what it has sent.
    fn waits_for(&self) -> &'static str {
        "Waiting for GitHub."
    }

    /// The notes of a review whose words are in that text now.
    fn notes_in_text(&self) -> &[LineRemark] {
        &[]
    }

    /// A deed that was not sent, or nobody knows. If it was written in a form like
    /// this one, for the same thing on GitHub, fill in its texts and return `true`.
    fn on_kept(&mut self, _deed: &Deed) -> bool {
        false
    }
}

/// What a command leads to.
#[derive(Debug)]
pub enum Opened {
    Form(Box<dyn Form>),
    /// It is only read, and the keys of the program go on.
    Page(Box<dyn TopPage>),
    /// Nothing has to be filled in. The engine still asks before it's done.
    Deed(Box<Errand>),
}

/// What the user has in front of them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    /// The open item, or the one under the cursor.
    pub item: Option<ItemRef>,
    /// The tab of the open item.
    pub tab: Option<Tab>,
    /// The pull request that is shown or under the cursor.
    pub pr: Option<PrId>,
    /// Set if the changes in front are those of a work folder, without a pull request.
    pub folder: Option<review::SeenFolder>,
    /// The run under the cursor, by its ID.
    pub run: Option<u64>,
    /// The commit and the lines in the changes that are in front.
    pub seen: Option<Box<review::Seen>>,
    /// The remark under the cursor.
    pub said: Option<Box<text::Said>>,
    /// The criterion under the cursor.
    pub criterion: Option<Box<Proven>>,
    /// The merge that waits in the work folder of the work under the cursor, or what is left
    /// of one.
    pub merge: Option<Box<SeenMerge>>,
}

/// What a command is about. Each part belongs to one file.
#[derive(Debug, Clone, PartialEq)]
pub enum Wanted {
    Link(PrId),
    /// A new pull request, for this story if there is one.
    Open(Option<StoryKey>),
    /// Also what it is about, if the cursor is on a remark.
    Text(PrId, text::Wish, Option<Box<text::Said>>),
    /// Also what is on the screen, if those are its changes.
    Review(PrId, review::Wish, Option<Box<review::Seen>>),
    /// A note on what an agent has changed in its work folder.
    FolderNote(review::SeenFolder, Option<Box<review::Seen>>),
    Merge(PrId, Option<Sha>),
    Start(start::Wish),
    /// The run that waits, and whether it may go on.
    Deploy(u64, bool),
    /// Why this run failed, or its logs so far.
    Failure(u64),
    /// What shows that a criterion is met.
    Proof(Box<Proven>),
    /// How this criterion gets checked.
    Check(Box<Proven>),
    HalfMerge(Box<SeenMerge>),
    /// It isn't clear what the command is for. The text says what to do.
    Nothing(&'static str),
}

/// Whether the command can be for saying something, about the code or in a conversation. Only
/// then is it worth finding out what the user has in front of them, which takes long.
pub fn can_say(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::Approve | Cmd::Stop | Cmd::Comment)
}

/// Which form the command opens there. `None` if it has another use, or none.
pub fn wanted(cmd: Cmd, place: &Place, s: &Snapshot) -> Option<Wanted> {
    if let Cmd::OpenPr = cmd {
        return Some(Wanted::Open(story(place)));
    }
    if let Cmd::StartRun = cmd {
        return Some(Wanted::Start(start::Wish::New(place.pr.clone())));
    }
    match (cmd, &place.criterion) {
        (Cmd::Open, Some(proven)) if proven.proof.opens.is_some() => {
            return Some(Wanted::Proof(proven.clone()));
        }
        (Cmd::EditComment, Some(proven)) => return Some(Wanted::Check(proven.clone())),
        _ => {}
    }
    if let (Cmd::Open, Some(merge)) = (cmd, &place.merge) {
        return Some(Wanted::HalfMerge(merge.clone()));
    }
    if let Some(wanted) = place.run.and_then(|id| for_run(cmd, id, place.tab, s)) {
        return Some(wanted);
    }
    if let (Cmd::Comment, Some(folder)) = (cmd, &place.folder) {
        return Some(Wanted::FolderNote(folder.clone(), place.seen.clone()));
    }
    let pr = place.pr.clone()?;
    if let Some(wanted) = for_deployment(cmd, place, &pr, s) {
        return Some(wanted);
    }
    let review = |wish| Some(Wanted::Review(pr.clone(), wish, place.seen.clone()));
    let text = |wish| Some(Wanted::Text(pr.clone(), wish, place.said.clone()));
    match (cmd, place.tab) {
        (Cmd::Link, _) => Some(Wanted::Link(pr)),
        (Cmd::Merge, _) => {
            let seen = place.seen.as_ref().map(|seen| seen.head.clone());
            Some(Wanted::Merge(pr, seen))
        }
        (Cmd::SendToTeam, _) => review(review::Wish::SendToTeam),
        (Cmd::Approve, Some(Tab::Review)) => text(text::Wish::Agree),
        (Cmd::Stop, Some(Tab::Review)) => text(text::Wish::Reject),
        (Cmd::Comment, Some(Tab::Review)) => text(text::Wish::Reply),
        // Whoever wants to say something can say it. Else what they type next runs as keys.
        (Cmd::Comment, Some(Tab::Changes)) => {
            match review::no_note(&pr, place.seen.as_deref(), s) {
                Some(why) => Some(Wanted::Text(pr, text::Wish::Whole(why), None)),
                None => review(review::Wish::Note),
            }
        }
        // Who looks at a run doesn't mean the code.
        (Cmd::Approve | Cmd::Stop, Some(Tab::Checks)) => Some(Wanted::Nothing(NO_DEPLOYMENT)),
        (Cmd::Approve, _) => review(review::Wish::Approve),
        (Cmd::Stop, _) => review(review::Wish::RequestChanges),
        _ => None,
    }
}

/// `tab` is `None` in a list, where `Enter` opens the run itself.
fn for_run(cmd: Cmd, id: u64, tab: Option<Tab>, s: &Snapshot) -> Option<Wanted> {
    let run = s.runs.iter().find(|run| run.id == id)?;
    let waits = run.state == RunState::WaitingForApproval;
    let nothing_began = [
        RunState::Queued,
        RunState::Skipped,
        RunState::ActionRequired,
    ];
    // The steps that are done can be read while the others still run.
    let has_logs = !nothing_began.contains(&run.state);
    match cmd {
        Cmd::Approve if waits => Some(Wanted::Deploy(id, true)),
        Cmd::Stop if waits => Some(Wanted::Deploy(id, false)),
        Cmd::Stop => Some(Wanted::Start(start::Wish::Cancel(id))),
        Cmd::Rerun => Some(Wanted::Start(start::Wish::Again(id))),
        Cmd::Open if tab.is_some() && has_logs => Some(Wanted::Failure(id)),
        _ => None,
    }
}

/// Where a deployment of the pull request waits, the keys to approve and reject are about
/// that. The page asks for it, and the code must not be approved by mistake.
fn for_deployment(cmd: Cmd, place: &Place, pr: &PrId, s: &Snapshot) -> Option<Wanted> {
    let approve = match cmd {
        Cmd::Approve => true,
        Cmd::Stop => false,
        _ => return None,
    };
    if let Some(Tab::Changes | Tab::Review) = place.tab {
        return None;
    }
    let shown = s.prs.iter().find(|its| its.id == *pr)?;
    let runs = RunIndex::new(s);
    // Also one of another commit, but the page may say nothing about that one.
    let is_waiting = |run: &&Run| run.state == RunState::WaitingForApproval;
    let mut waiting = runs.runs_of(shown).filter(is_waiting);
    if let Some(run) = waiting.next() {
        let is_only_one = waiting.next().is_none();
        let is_clear = is_only_one && run.head == shown.head && place.run.is_none();
        return Some(if is_clear {
            Wanted::Deploy(run.id, approve)
        } else {
            Wanted::Nothing(CHOOSE_RUN)
        });
    }
    let mut checks = newest(shown.checks.clone());
    checks.retain(|check| check.state == CheckState::AwaitingApproval);
    // Runs and checks aren't read at the same moment.
    let is_known = |check: &Check| {
        let mut runs = s.runs.iter().filter(|run| Some(run.id) == check.run);
        runs.any(|run| check.attempt.is_none_or(|attempt| run.attempt >= attempt))
    };
    if checks.is_empty() {
        return None;
    }
    Some(Wanted::Nothing(if checks.iter().all(is_known) {
        WAITS_NO_MORE
    } else {
        RUN_UNKNOWN
    }))
}

fn story(place: &Place) -> Option<StoryKey> {
    match &place.item {
        Some(ItemRef::Story(key)) => Some(key.clone()),
        _ => None,
    }
}

/// Whether the reason why it doesn't open ends with news from the engine.
pub fn says_to_wait(wanted: &Wanted, why: &str) -> bool {
    matches!(wanted, Wanted::Link(_)) || [WAITS_NO_MORE, NO_REPO].contains(&why)
}

/// Opens it. The error is what to tell the user.
pub fn open(wanted: &Wanted, s: &Snapshot) -> Result<Opened, String> {
    match wanted {
        Wanted::Link(pr) => link::open(pr, s),
        Wanted::Open(story) => open::open(story.as_ref(), s),
        Wanted::Text(pr, wish, said) => text::open(pr, *wish, said.as_deref()),
        Wanted::Review(pr, wish, seen) => review::open(pr, *wish, seen.as_deref(), s),
        Wanted::FolderNote(folder, seen) => review::open_in_folder(folder, seen.as_deref()),
        Wanted::Merge(pr, seen) => merge::open(pr, seen.as_ref(), s),
        Wanted::Start(wish) => start::open(wish, s),
        Wanted::Deploy(run, approve) => deploy::open(*run, *approve, s),
        Wanted::Failure(run) => failure::open(*run, s),
        Wanted::Proof(proven) => proof::open(proven),
        Wanted::Check(proven) => check::open(proven, s),
        Wanted::HalfMerge(seen) => Ok(half_merge::open(seen)),
        Wanted::Nothing(why) => Err((*why).into()),
    }
}

#[cfg(test)]
pub mod probe;
#[cfg(test)]
mod tests;
