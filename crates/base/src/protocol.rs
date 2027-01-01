//! The messages between the UI and the background engine.
//!
//! `Hello`, `Welcome`, `Shutdown` and `Bye` never change shape, so that
//! different versions can always talk that far.

mod frame;
mod terminal;

use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use frame::{FrameError, MAX_FRAME, read_frame, write_frame};
pub use terminal::{HISTORY_PAGE, Input, MAX_INPUT, Signal};

use crate::domain::half_merge::{MergeAt, MergeEnd, MergeEnded};
use crate::domain::put_aside::{AsideDeletion, AsideId, AsideMark, PutBack};
use crate::domain::repo_check::RepoRequest;
use crate::domain::work::{Noted, Running, WorkId, WorkRequest};
use crate::domain::{
    Action, AgentAnswer, AgentRequest, Ages, Cause, Choice, Consent, Content, Deed, DeedId, Errand,
    FieldAsk, FileWish, FoundFile, ItemRef, JiraAccount, LineRemark, MadeItem, NotesOf, Notice,
    PostAnswer, PostRequest, PrId, ReviewDraft, Sha, Snapshot, SprintAnswer, SprintRequest,
    StoryAnswer, StoryDetails, StoryKey, StoryRequest, Subject, TextRef, Unread,
};
use crate::service::Service;
use crate::terminal::{Changes, Colors, Page, Size};

/// Differs whenever another message changes shape. It comes from the stored sample
/// of all messages and is no number to raise by hand: two changes made side by
/// side would take the same one, and Git would put them together without a word.
///
/// A message that keeps its shape but means something else doesn't change the
/// sample. Then add a line to `new_meanings` in the test and in the sample.
pub const PROTOCOL: u32 = number_of(include_bytes!("protocol/sample.json"));

/// A short checksum, without any protection against bad intentions.
const fn number_of(sample: &[u8]) -> u32 {
    const fn mix(sum: u128, next: u128) -> u128 {
        (sum.rotate_left(25) ^ next).wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645)
    }
    // The compiler refuses to build a number that takes too many steps ("constant
    // evaluation is taking a long time"). Large blocks leave room for the sample
    // to become several times as long.
    let (blocks, rest) = sample.as_chunks();
    let mut sum = 0;
    let mut at = 0;
    while at < blocks.len() {
        sum = mix(sum, u128::from_le_bytes(blocks[at]));
        at += 1;
    }
    at = 0;
    while at < rest.len() {
        sum = mix(sum, rest[at] as u128);
        at += 1;
    }
    // Every bit reaches the upper part when it is multiplied.
    (sum >> 96) as u32
}

/// What became of an action, in words for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionOutcome {
    /// An empty text means that there is nothing to tell: a newer action took
    /// the place of this one before it was sent, or another one says it all.
    Done(String),
    /// It is done, but it replaced this text of somebody else.
    Replaced {
        key: StoryKey,
        notice: Notice,
    },
    /// GitHub did it. The text says what, and also if something that should follow
    /// didn't work.
    Made {
        text: String,
        /// What the user can open now.
        item: Option<MadeItem>,
        /// Whether all of it was done.
        is_whole: bool,
    },
    /// GitHub has it but isn't done. The text of the user is kept until then.
    Taken {
        text: String,
        /// As in its [`Doubt`](crate::domain::Doubt).
        since: Timestamp,
    },
    NeedsConfirmation(String),
    /// Nothing was changed: the user first has to type this word.
    NeedsTyped {
        question: String,
        word: String,
    },
    /// Nothing was changed: there are several ways, and the user has to pick one.
    Choose {
        question: String,
        options: Vec<Choice>,
    },
    /// Nothing was changed: the move needs these fields.
    NeedsFields(Vec<FieldAsk>),
    /// Nothing was changed, but the same can work in a moment: another change of
    /// the story is on its way, or Jira couldn't be asked. If this was an answer,
    /// its question is still open.
    Busy(String),
    Failed(String),
}

/// The notes of a review that isn't sent yet, one for each pull request, those on a work
/// folder, and the texts of deeds that were not sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftRequest {
    /// If an open pull request shows the changes of the work folder by now, this and all others
    /// are about that. A request about one note goes to wherever that is now.
    Read(NotesOf),
    /// Adds the note `now`, puts it in the place of `was`, or takes `was` out. One at a
    /// time, because another window or a review on its way can have changed the others.
    Note {
        of: NotesOf,
        /// The commit that the user sees.
        head: Sha,
        was: Option<Box<LineRemark>>,
        now: Option<Box<LineRemark>>,
        /// That commit doesn't have the lines of the note any more, so they are from before.
        is_lost: bool,
    },
    /// New commits have moved the notes. If they aren't as in `was` any more, nothing
    /// changes, and the answer has them as they are.
    Move {
        was: Box<ReviewDraft>,
        now: Box<ReviewDraft>,
    },
    /// These went into the terminal of an agent, with these places.
    Give {
        of: NotesOf,
        session: Uuid,
        notes: Vec<Noted>,
    },
    /// The user doesn't need this one any more, which an agent got.
    Forget { of: NotesOf, note: Uuid },
    /// The user leaves the form of this text, but wants to go on with it later.
    KeepText {
        text: TextRef,
        /// The GitHub login that it is for.
        me: Option<String>,
        deed: Box<Deed>,
    },
    /// The user doesn't want this [`KeptText`](crate::domain::KeptText) any more.
    DropText(TextRef),
}

/// The latest change of a client, as long as it can be undone. An edit is also
/// offered if it can't be now, so that the user hears why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoOffer {
    /// What [`Action::Undo`] has to name.
    pub change: u64,
    /// The number that the client gave the action behind it, or 0 for an edit.
    pub request: u64,
    /// For the user, such as `PAY-158 to In Progress`.
    pub what: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToEngine {
    Hello {
        protocol: u32,
    },
    Act {
        id: u64,
        /// Whose data the user saw, as in the last [`Snapshot`]. If the engine has
        /// another account by now, it does nothing.
        account: Option<JiraAccount>,
        action: Action,
        confirmed: bool,
    },
    /// Asks for everything about a story. The answer has the same number. Only
    /// the last question of a client is sure to get one.
    Details {
        ask: u64,
        key: StoryKey,
        /// The `comment_total` of the comments that the client has. As long as
        /// it is the same, the answer may have only the newest ones.
        known_comments: Option<u64>,
    },
    /// Something about a story that Jira doesn't have yet. Every one gets an answer
    /// with the same number.
    NewStory {
        ask: u64,
        /// As in [`ToEngine::Act`].
        account: Option<JiraAccount>,
        request: Box<StoryRequest>,
    },
    /// Something about a comment or logged time. Every one gets an answer with the
    /// same number.
    Post {
        ask: u64,
        /// As in [`ToEngine::Act`].
        account: Option<JiraAccount>,
        request: Box<PostRequest>,
    },
    /// Something about a whole sprint. It is no [`Action`]: it has no undo. Every
    /// one gets an answer with the same number.
    Sprint {
        ask: u64,
        /// As in [`ToEngine::Act`].
        account: Option<JiraAccount>,
        request: Box<SprintRequest>,
    },
    /// Asks for something that is too long for a snapshot. The answer has the same
    /// number. Only the last question of a client is sure to get one.
    Look {
        ask: u64,
        at: Subject,
    },
    /// Something on GitHub in the user's name. It is no [`Action`]: it moves no
    /// card and has no undo. Its answer is an [`ToUi::Outcome`] too.
    Do {
        id: u64,
        /// The ID of the GitHub login that the user saw, as in the last
        /// [`Snapshot`]. If the engine has another one by now, it does nothing.
        me: Option<String>,
        errand: Box<Errand>,
        consent: Consent,
    },
    /// Something about the works of agents. Its answer is an [`ToUi::Outcome`] too.
    Work {
        id: u64,
        request: Box<WorkRequest>,
    },
    /// Something about a repo of the settings. Its answer is an [`ToUi::Outcome`] too.
    Repo {
        id: u64,
        request: RepoRequest,
    },
    /// The user has looked on GitHub for a deed of which nobody knew what became.
    Settle {
        id: DeedId,
        /// The time of the [`Doubt`](crate::domain::Doubt), because the same deed can
        /// have been sent again since.
        at: Timestamp,
        is_there: bool,
    },
    /// Something about a text for GitHub that is only on this computer. Every one
    /// gets an answer with the same number.
    Draft {
        ask: u64,
        request: DraftRequest,
    },
    /// Puts something back that was put aside. Every one gets an answer with the same number.
    PutBack {
        ask: u64,
        id: AsideId,
    },
    /// Deletes something for good that was put aside, if this is the mark of all that it has.
    /// Every one gets an answer with the same number.
    DeleteAside {
        ask: u64,
        id: AsideId,
        agreed: Option<AsideMark>,
    },
    /// Ends a merge of the main branch that waits in a work folder. Every one gets an answer
    /// with the same number.
    EndMerge {
        ask: u64,
        at: MergeAt,
        how: MergeEnd,
    },
    /// The user wants this file in their editor. Every wish gets an answer with the same
    /// number.
    OpenFile {
        ask: u64,
        wish: Box<FileWish>,
    },
    /// The user wants to see a picture that an agent has made while it tried an app. Every wish
    /// gets an answer with the same number.
    OpenPicture {
        ask: u64,
        work: WorkId,
        name: String,
    },
    /// The changes of the pull request up to this commit are in front of the user.
    Seen {
        pr: PrId,
        head: Sha,
    },
    /// What the user has in front of them now, so that it is kept new.
    OnScreen(Option<ItemRef>),
    Sync,
    /// No notifications from now on, or notifications again.
    Mute(bool),
    /// The login or the account at this service has changed. The engine reads both
    /// anew, so that no message ever holds a token.
    LoginChanged(Service),
    /// The user logged out there, so nothing of the account may stay.
    LoggedOut(Service),
    /// Starts the user's shell in this folder. The answer has the same number.
    StartShell {
        ask: u64,
        folder: PathBuf,
        size: Size,
    },
    /// Something about an agent in a terminal. Every one gets an answer with the same
    /// number.
    Agent {
        ask: u64,
        /// As in [`ToEngine::Act`].
        account: Option<JiraAccount>,
        request: Box<AgentRequest>,
        /// Of the terminal, if one starts.
        size: Size,
    },
    /// Ends a program and all that belongs to it.
    StopSession {
        session: Uuid,
    },
    /// From now on, this client gets the view of the session. The one that was
    /// typed in last decides about the size, and before that the first one.
    Open {
        session: Uuid,
        size: Size,
    },
    Close {
        session: Uuid,
    },
    /// Only for a session that this client has open, like the next three.
    Input {
        session: Uuid,
        input: Input,
    },
    Resize {
        session: Uuid,
        size: Size,
    },
    /// Asks for the lines above the one with this number, as counted in
    /// [`View::first`](crate::terminal::View::first). Of several questions about a
    /// session, only the last is sure of an answer.
    History {
        session: Uuid,
        before: u64,
        count: usize,
    },
    /// Forgets what the program wants to get from the user, such as the mouse. For
    /// a terminal that a program left in a mess.
    ResetTerminal {
        session: Uuid,
    },
    /// The colors of the client's terminal, for programs that ask.
    Colors(Colors),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToUi {
    Welcome {
        protocol: u32,
        version: String,
        busy: usize,
    },
    Snapshot(Box<Snapshot>),
    /// The services answered at these times, and nothing else changed since the last
    /// snapshot.
    Synced(Ages),
    /// The steps that run now, with how far they are. Nothing else changed since the last
    /// snapshot.
    Running(Vec<(WorkId, Running)>),
    Outcome {
        id: u64,
        outcome: ActionOutcome,
    },
    /// What this client can undo now. Comes whenever that changes, and before the
    /// outcome that changed it. At first there is nothing.
    CanUndo(Option<UndoOffer>),
    Details {
        ask: u64,
        key: StoryKey,
        answer: Result<Box<StoryDetails>, Unread>,
    },
    /// The ID of the new session, or why there is none.
    Started {
        ask: u64,
        session: Result<Uuid, String>,
    },
    Agent {
        ask: u64,
        answer: Box<AgentAnswer>,
    },
    /// What changed since the last view of this session that the client got. For
    /// a whole one, that is `View::default()`.
    View {
        session: Uuid,
        whole: bool,
        changes: Box<Changes>,
    },
    History {
        session: Uuid,
        /// As in the question.
        before: u64,
        page: Page,
    },
    /// No more views come. A snapshot has the reason, maybe a moment later.
    SessionEnded {
        session: Uuid,
    },
    /// The engine did not do what the client asked for with this session.
    Refused {
        session: Uuid,
        why: String,
    },
    /// The paste with this number didn't happen: the user has to see its text first.
    /// If they agree, the client sends it again.
    AskPaste {
        session: Uuid,
        number: u64,
    },
    Signal {
        session: Uuid,
        signal: Signal,
    },
    /// Something began to call the user. A snapshot from before has it.
    News {
        text: String,
        /// Whose data it is about.
        account: Option<Box<JiraAccount>>,
        /// `None` if it is about more than one.
        cause: Option<Cause>,
    },
    NewStory {
        ask: u64,
        answer: StoryAnswer,
    },
    Post {
        ask: u64,
        answer: PostAnswer,
    },
    Sprint {
        ask: u64,
        answer: Box<SprintAnswer>,
    },
    Look {
        ask: u64,
        at: Subject,
        /// The error is for the user.
        answer: Result<Box<Content>, String>,
    },
    /// The draft as it is now. The error is for the user.
    Draft {
        ask: u64,
        answer: Result<Option<Box<ReviewDraft>>, String>,
    },
    /// The error is for the user, and then nothing was put back.
    PutBack {
        ask: u64,
        answer: Result<Box<PutBack>, String>,
    },
    /// The error is for the user, and then nothing was deleted.
    DeleteAside {
        ask: u64,
        answer: Result<Box<AsideDeletion>, String>,
    },
    /// The error is for the user, and says so if anything was changed.
    EndMerge {
        ask: u64,
        answer: Result<Box<MergeEnded>, String>,
    },
    /// Where the file is. The error is for the user.
    File {
        ask: u64,
        answer: Result<FoundFile, String>,
    },
    /// Where the picture is on this computer. The error is for the user.
    Picture {
        ask: u64,
        answer: Result<String, String>,
    },
    Bye,
}

#[cfg(test)]
mod sample_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn json<T: Serialize>(message: &T) -> String {
        serde_json::to_string(message).expect("serialize")
    }

    #[test]
    fn the_messages_every_version_must_understand_keep_their_shape() {
        let welcome = ToUi::Welcome {
            protocol: 1,
            version: "0.1.0".into(),
            busy: 2,
        };

        assert_eq!(
            json(&ToEngine::Hello { protocol: 1 }),
            r#"{"Hello":{"protocol":1}}"#
        );
        assert_eq!(json(&ToEngine::Shutdown), r#""Shutdown""#);
        assert_eq!(
            json(&welcome),
            r#"{"Welcome":{"protocol":1,"version":"0.1.0","busy":2}}"#
        );
        assert_eq!(json(&ToUi::Bye), r#""Bye""#);
    }
}
