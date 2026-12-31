//! What the answers of a question are called: what they do, so that nobody has to work out what
//! a yes means.

use super::super::new_story::Yes;
use super::super::posts::PostYes;
use super::super::{Leaving, sprints};
use super::{Answer, Question};
use crate::domain::half_merge::MergeEnd;
use crate::domain::work::{UserWish, WorkRequest};
use crate::domain::{Action, Deed, PostKind, ReviewKind, StoryRequest};

/// Nothing happens now, and it can be done later.
pub(super) const NOT_NOW: &str = "Not now";
/// Nothing brings back what the question shows.
const CLOSE: &str = "Close";
/// For what would be gone.
const KEEP: &str = "Keep it";

impl Answer {
    /// What the yes does, in the words of the question.
    pub(super) fn yes(&self) -> &'static str {
        match self {
            Self::Act(_, action) => of_action(action),
            Self::Move(action) => of_action(action),
            Self::Deed(asked) => of_deed(&asked.errand.deed),
            Self::Shutdown(_) => "Stop the engine",
            Self::Restart | Self::Replace => "Restart",
            Self::Story(yes) => of_story(yes),
            Self::Post(yes) => match yes {
                PostYes::Send(_, PostKind::Comment | PostKind::Reply(_)) => "Send",
                PostYes::Send(_, PostKind::Edit(_)) => "Change the comment",
                PostYes::Send(_, PostKind::Time) => "Log the time",
                PostYes::ThrowAway | PostYes::Drop(_) => "Throw away",
                PostYes::TakeOut(_) => "Take out",
                PostYes::UseText => "Use it",
                PostYes::Look(_) => "Open the browser",
            },
            Self::Sprint(yes) => match yes {
                sprints::Yes::GoOn(_) => "Go on",
                sprints::Yes::Look(_) => "Look again",
                sprints::Yes::Start(_) => "Start the sprint",
            },
            Self::Paste(_) | Self::Give(..) => "Paste",
            Self::Copy(..) => "Allow",
            Self::Link(_) => "Open the browser",
            Self::Stop(..) => "Stop",
            Self::Command(_) => "Copy",
            Self::Leave(Leaving::ForGood) => "Quit",
            Self::Leave(Leaving::ForSetup) => "Open the setup",
            Self::ReplaceFile(_) => "Replace",
            Self::WriteAnew => "Write it anew",
            Self::SplitAnew(_) => "Ask the AI anew",
            Self::OtherLogin(_) => "Go on",
            Self::DropText | Self::DropWords => "Throw away",
            Self::Tell(request) => of_request(request),
            Self::TellAsItIs(_) | Self::StartAsItIs(_) => "Send anyway",
            Self::StartUnguarded(_) => "Start it",
            Self::Aside(wish) if wish.deletes() => "Delete",
            Self::Aside(_) => "Put back",
            Self::EndMerge(wish) if wish.how == MergeEnd::Undo => "Undo the merge",
            Self::EndMerge(_) => "Count as sorted out",
            Self::Seen(_) => "It is there",
            Self::Known => "I have read it",
        }
    }

    /// Whether there is nothing to decide, so that all answers would do the same.
    pub(super) fn only_closes(&self) -> bool {
        matches!(self, Self::Story(Yes::GoOn))
    }

    fn no(&self) -> &'static str {
        match self {
            Self::Seen(_) => "It isn't there",
            // It is never asked again.
            Self::Copy(..) => "Don't allow",
            // The text is nowhere then.
            Self::Paste(_) => "Don't paste",
            Self::SplitAnew(_) => "Keep my changes",
            Self::DropText
            | Self::DropWords
            | Self::ReplaceFile(_)
            | Self::WriteAnew
            | Self::Story(Yes::ThrowAway | Yes::TakeBack(_))
            | Self::Post(PostYes::ThrowAway | PostYes::Drop(_) | PostYes::TakeOut(_)) => KEEP,
            Self::Story(Yes::Send(request)) if matches!(**request, StoryRequest::Drop { .. }) => {
                KEEP
            }
            Self::Aside(wish) if wish.deletes() => KEEP,
            Self::Tell(request) if loses_something(request) => KEEP,
            _ => NOT_NOW,
        }
    }
}

impl Question {
    /// What a no is called.
    pub(super) fn no(&self) -> &'static str {
        match self.notice {
            _ if self.yes.only_closes() => "Back to the form",
            // The engine forgets that text with any answer, so nobody can put it off.
            Some(_) => CLOSE,
            None => self.yes.no(),
        }
    }
}

fn of_action(action: &Action) -> &'static str {
    match action {
        Action::SetSprint { keys, .. } if keys.len() > 1 => "Move the stories",
        Action::MoveStory { .. } | Action::Rank { .. } | Action::SetSprint { .. } => {
            "Move the story"
        }
        Action::Undo { .. } => "Undo",
        Action::SkipUndo => "Skip",
    }
}

fn of_deed(deed: &Deed) -> &'static str {
    match deed {
        Deed::Comment { .. } | Deed::Reply { .. } => "Post",
        Deed::Resolve { resolved: true, .. } => "Resolve",
        Deed::Resolve { .. } => "Reopen",
        Deed::Review { verdict, .. } => match verdict {
            ReviewKind::Approve => "Approve",
            ReviewKind::RequestChanges => "Request changes",
            ReviewKind::Comment => "Send the review",
        },
        Deed::Open { draft: true, .. } => "Open the draft",
        Deed::Open { .. } => "Open the pull request",
        Deed::SetDraft { draft: true, .. } => "Turn it into a draft",
        Deed::SetDraft { .. } => "Send to the team",
        Deed::AskReviewers { .. } => "Ask for a review",
        Deed::AskCopilot { .. } => "Ask Copilot",
        Deed::Describe { .. } => "Change the description",
        Deed::Retitle { .. } => "Change the title",
        // Only the queue decides when it is merged.
        Deed::Merge { method: None, .. } => "Put into the queue",
        Deed::Merge { .. } => "Merge",
        Deed::DeleteBranch { .. } => "Delete the branch",
        Deed::Rerun { .. } => "Run again",
        Deed::Cancel { force: true, .. } => "Force it to end",
        // "Cancel" alone could also mean this question.
        Deed::Cancel { .. } => "Cancel the run",
        Deed::Start { .. } => "Start the workflow",
        Deed::Deploy { approve: true, .. } => "Approve",
        Deed::Deploy { .. } => "Reject",
        // Nobody is asked about these.
        Deed::Link { .. }
        | Deed::ForgetLink { .. }
        | Deed::Answer { .. }
        | Deed::ForgetAnswer { .. } => "Go on",
    }
}

fn of_story(yes: &Yes) -> &'static str {
    match yes {
        Yes::Agree | Yes::Confirm { edits: false } | Yes::CreateAnyway(_) => "Create the story",
        // Of somebody else's text, or of a part that this one lacks.
        Yes::Confirm { edits: true } => "Save mine",
        Yes::SaveImproved(..) => "Save",
        Yes::ThrowAway => "Throw away",
        Yes::Send(request) => match **request {
            StoryRequest::SayReady { .. } => "Call it ready",
            StoryRequest::Drop { .. } => "Throw away",
            _ => "Go on",
        },
        Yes::UseText => "Use it",
        Yes::EditAgain(_) => "Edit the story",
        Yes::GoOn => "Go on",
        // Often for all later texts too.
        Yes::LetAi(_) => "Allow it",
        // True for a program that is allowed already, and for one that isn't yet.
        Yes::CheckStories(_) => "Allow the checks",
        Yes::TakeBack(_) => "Delete the story",
    }
}

fn of_request(request: &WorkRequest) -> &'static str {
    let wish = match request {
        WorkRequest::Start(_) => return "Hand over",
        WorkRequest::Move { .. } => return "Move",
        WorkRequest::PutAway(away) if away.noticed.is_empty() => return "Hide it",
        WorkRequest::PutAway(_) => return "Delete",
        WorkRequest::Tell { what, .. } => what,
    };
    match wish {
        UserWish::Pause => "Pause",
        UserWish::Go | UserWish::GoAs(_) => "Go on",
        UserWish::CheckAgain => "Check again",
        UserWish::TakeOver => "Take over",
        UserWish::HandBack => "Hand back",
        UserWish::Accept { .. } => "Accept",
        UserWish::Decide { leave: None, .. } => "Fix",
        UserWish::Decide { .. } | UserWish::LeaveRest(_) => "Leave it",
        UserWish::DecideLoss { agreed: None, .. } => "Put back",
        UserWish::DecideLoss { .. } => "It's fine",
        UserWish::SetCheck { .. } => "Change the check",
        UserWish::Undo => "Undo",
        UserWish::AskCopilot => "Ask Copilot",
        UserWish::WithoutCopilot => "Go on without it",
        UserWish::SendBack(_) | UserWish::SendNotes { .. } => "Send back",
        UserWish::Pick(_) => "Give to the agent",
        UserWish::Drop => "Drop the work",
        UserWish::Forget { .. } => "Forget the work",
    }
}

fn loses_something(request: &WorkRequest) -> bool {
    match request {
        WorkRequest::PutAway(_) => true,
        WorkRequest::Tell { what, .. } => matches!(what, UserWish::Drop | UserWish::Forget { .. }),
        WorkRequest::Start(_) | WorkRequest::Move { .. } => false,
    }
}

#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::noticed::NoticedPutAway;
    use crate::domain::work::WorkId;
    use crate::domain::{MergeMethod, PrId, Sha, StoryKey};
    use jiff::Timestamp;
    use uuid::Uuid;

    fn names(answer: &Answer) -> [&'static str; 2] {
        [answer.yes(), answer.no()]
    }

    fn pr() -> PrId {
        PrId {
            repo: "shop/pay".into(),
            number: 87,
        }
    }

    fn sha() -> Sha {
        Sha("4be1c07".into())
    }

    /// Both go to the same key, and only one of them has the change in the main branch at once.
    #[test]
    fn a_merge_and_a_place_in_the_queue_have_different_names() {
        let merge = |method| {
            of_deed(&Deed::Merge {
                pr: pr(),
                head: sha(),
                base: "main".into(),
                method,
                title: String::new(),
                body: String::new(),
            })
        };
        assert_eq!(merge(Some(MergeMethod::Squash)), "Merge");
        assert_eq!(merge(None), "Put into the queue");
    }

    /// The same key does the one or the other, depending on what there is.
    #[test]
    fn what_goes_one_way_or_the_other_says_which() {
        let draft = |draft| {
            of_deed(&Deed::SetDraft {
                pr: pr(),
                head: sha(),
                draft,
            })
        };
        assert_eq!(draft(true), "Turn it into a draft");
        assert_eq!(draft(false), "Send to the team");
        let deploy = |approve| {
            of_deed(&Deed::Deploy {
                repo: "shop/pay".into(),
                run: 7,
                attempt: 1,
                head: sha(),
                environments: Vec::new(),
                approve,
                comment: String::new(),
            })
        };
        assert_eq!([deploy(true), deploy(false)], ["Approve", "Reject"]);
        let cancel = |force| {
            of_deed(&Deed::Cancel {
                repo: "shop/pay".into(),
                run: 7,
                attempt: 1,
                force,
            })
        };
        assert_eq!(cancel(false), "Cancel the run");
        assert_eq!(cancel(true), "Force it to end");
        let confirm = |edits| of_story(&Yes::Confirm { edits });
        assert_eq!(
            [confirm(false), confirm(true)],
            ["Create the story", "Save mine"]
        );
        let leave = |leaving| Answer::Leave(leaving).yes();
        assert_eq!(leave(Leaving::ForGood), "Quit");
        assert_eq!(leave(Leaving::ForSetup), "Open the setup");
    }

    #[test]
    fn several_stories_are_not_called_one() {
        let to_backlog = |keys: &[&str]| {
            let keys = keys.iter().map(|key| StoryKey((*key).into())).collect();
            of_action(&Action::SetSprint { keys, sprint: None })
        };
        assert_eq!(to_backlog(&["PAY-1"]), "Move the story");
        assert_eq!(to_backlog(&["PAY-1", "PAY-2"]), "Move the stories");
    }

    /// "Not now" would sound as if it was gone later anyway.
    #[test]
    fn whoever_does_not_throw_something_away_keeps_it() {
        let tell = |what| {
            Answer::Tell(Box::new(WorkRequest::Tell {
                work: WorkId(Uuid::from_u128(7)),
                seen: Timestamp::UNIX_EPOCH,
                what,
            }))
        };
        let put_away = Answer::Tell(Box::new(WorkRequest::PutAway(NoticedPutAway {
            noticed: Vec::new(),
            gaps: Vec::new(),
        })));
        let send = |request| Answer::Story(Yes::Send(Box::new(request)));
        let drop = send(StoryRequest::Drop {
            id: Uuid::from_u128(1),
            seen: None,
            known: None,
            texts: Vec::new(),
        });
        let ready = send(StoryRequest::SayReady {
            key: StoryKey("PAY-1".into()),
            is_ready: true,
            seen: None,
        });
        let all = [
            (Answer::DropText, ["Throw away", KEEP]),
            (Answer::DropWords, ["Throw away", KEEP]),
            (Answer::Story(Yes::ThrowAway), ["Throw away", KEEP]),
            (drop, ["Throw away", KEEP]),
            (ready, ["Call it ready", NOT_NOW]),
            (Answer::Post(PostYes::ThrowAway), ["Throw away", KEEP]),
            (tell(UserWish::Drop), ["Drop the work", KEEP]),
            (
                tell(UserWish::Forget { left: None }),
                ["Forget the work", KEEP],
            ),
            (tell(UserWish::TakeOver), ["Take over", NOT_NOW]),
            (put_away, ["Hide it", KEEP]),
        ];
        for (answer, expected) in all {
            assert_eq!(names(&answer), expected, "{answer:?}");
        }
    }

    /// The program isn't asked about again, and what was pasted is nowhere else.
    #[test]
    fn a_no_that_is_for_good_does_not_say_not_now() {
        let copy = Answer::Copy(Uuid::from_u128(1), "text".into());
        assert_eq!(names(&copy), ["Allow", "Don't allow"]);
    }
}
