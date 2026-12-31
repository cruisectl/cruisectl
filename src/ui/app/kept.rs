//! What a closed form says about its text. That it's kept is only said once the
//! disk has it.

use jiff::{SignedDuration, Timestamp};
use uuid::Uuid;

use super::messages::Messages;
use super::new_story::Asked;
use super::{App, posts};
use crate::domain::{EditStage, JiraAccount, PostStage, Snapshot, StoryKey, UnsavedStage};

/// So often at most, a text that is being typed goes to the engine.
const PAUSE: SignedDuration = SignedDuration::from_millis(500);
const SAVING: &str = "Saving...";
/// Here, neither `:unsent` nor the board show it.
const ELSEWHERE: &str = "Kept as a draft, in its own account.";
const UNKNOWN: &str = "It's unclear whether your last words were saved. Look at the draft again.";
/// What another window did with a draft.
pub(super) const GONE: &str = "This isn't here any more. Jira has it, or it was thrown away.";

/// Where the text of a draft is. The engine shows a draft before it answers a
/// save, so its last snapshot knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rest {
    OnDisk,
    /// It goes with the engine if it isn't saved again.
    InMemory,
    /// Another window sends it.
    OnItsWay,
    InJira,
    Gone,
    /// It can be there although it isn't shown.
    Unknown,
}

/// The same in a form that is still open.
const GONE_POST: &str = "This isn't here any more. Jira has it, or it was thrown away. Look at \
                         the story, and close this with Esc.";
const GONE_STORY: &str = "This isn't here any more. Jira has it, or it was thrown away. Look at \
                          the board, and close this with Esc.";

impl Rest {
    /// Whether the engine has to save it, or to say what became of it. A draft
    /// that is gone would come back.
    pub fn needs_save(self) -> bool {
        matches!(self, Self::InMemory | Self::Unknown)
    }
}

/// Whether a text was saved so short ago that the next time can wait.
pub(super) fn is_soon(saved: Timestamp, now: Timestamp) -> bool {
    (SignedDuration::ZERO..PAUSE).contains(&now.duration_since(saved))
}

/// The question about what an editor saved, though it ended with a fault.
pub(super) fn use_saved(why: &str, start: &str) -> String {
    format!("{why}\nIt saved this:\n{start}\nUse what it saved?")
}

/// The question about a text that a closed window left in the editor.
pub(super) fn use_found(found: &str, start: &str) -> String {
    format!("{found}\n{start}\nUse it instead of the one in the draft?")
}

/// The snapshot, if it shows all that this account has.
pub(super) fn all_of<'a>(
    snapshot: Option<&'a Snapshot>,
    account: Option<&JiraAccount>,
) -> Option<&'a Snapshot> {
    let snapshot = snapshot.filter(|s| !s.is_cut);
    snapshot.filter(|s| s.account.as_ref() == account)
}

/// Where a comment or a log entry is.
pub(super) fn rest_of_post(
    snapshot: Option<&Snapshot>,
    account: Option<&JiraAccount>,
    id: Uuid,
) -> Rest {
    let Some(snapshot) = all_of(snapshot, account) else {
        return Rest::Unknown;
    };
    match snapshot.posts.iter().find(|post| post.id == id) {
        None => Rest::Gone,
        Some(post) if post.stage == PostStage::Sending => Rest::OnItsWay,
        Some(post) if post.stage == PostStage::Arrived => Rest::InJira,
        Some(post) if post.is_on_disk => Rest::OnDisk,
        Some(_) => Rest::InMemory,
    }
}

/// What to say as long as the engine saves the text of a closed form. `later`
/// gets the words for then.
pub(super) fn wait_for_save(kept: String, later: &mut Option<String>) -> String {
    *later = Some(kept);
    SAVING.into()
}

/// The engine has saved the text of a closed form, but maybe not as the user
/// thinks: `moved` says why. `is_saving` is whether it still saves that of another one.
pub(super) fn say_kept(
    kept: Option<&str>,
    moved: Option<&str>,
    is_foreign: bool,
    is_saving: bool,
    messages: &mut Messages,
) {
    if let Some(why) = moved {
        end_saving(is_saving, messages);
        messages.fail(why);
    } else if let Some(kept) = kept.filter(|_| !is_saving) {
        let text = if is_foreign { ELSEWHERE } else { kept };
        messages.go_on(SAVING, text);
    }
}

/// Something else became of the text of a closed form. `is_saving` is as in [`say_kept`].
pub(super) fn end_saving(is_saving: bool, messages: &mut Messages) {
    if !is_saving {
        messages.take_back(SAVING);
    }
}

/// The engine ended before it said whether it saved the text.
pub(super) fn say_unknown_save(messages: &mut Messages) {
    messages.take_back(SAVING);
    messages.fail(UNKNOWN);
}

impl App {
    /// Where a new story is.
    pub(super) fn rest_of_story(&self, account: Option<&JiraAccount>, id: Uuid) -> Rest {
        let Some(snapshot) = all_of(self.snapshot.as_ref(), account) else {
            return Rest::Unknown;
        };
        match snapshot.unsaved.iter().find(|story| story.id == id) {
            None => Rest::Gone,
            Some(story) => match story.stage {
                UnsavedStage::Saving => Rest::OnItsWay,
                UnsavedStage::Created(_) => Rest::InJira,
                _ if story.is_on_disk => Rest::OnDisk,
                _ => Rest::InMemory,
            },
        }
    }

    /// The same for a change of this story. A story has one sign for all its
    /// changes, and none if they leave it as it is.
    pub(super) fn rest_of_edit(&self, account: Option<&JiraAccount>, key: &StoryKey) -> Rest {
        let Some(snapshot) = all_of(self.snapshot.as_ref(), account) else {
            return Rest::Unknown;
        };
        match snapshot.edits.iter().find(|edit| edit.key == *key) {
            None => Rest::Gone,
            Some(edit) if edit.stage == EditStage::Saving => Rest::OnItsWay,
            Some(edit) if edit.is_on_disk => Rest::OnDisk,
            Some(_) => Rest::InMemory,
        }
    }

    /// Whether the last snapshot has the texts of the open forms: of a comment, and of a
    /// new story.
    pub(super) fn are_open_texts_there(&mut self) -> [bool; 2] {
        let is_there = |rest| matches!(rest, Rest::OnDisk | Rest::InMemory | Rest::OnItsWay);
        let post = posts::rest_of_open(&self.front, self.snapshot.as_ref());
        [post, self.rest_of_open_story()].map(is_there)
    }

    /// After a lost answer, cruisectl can find in Jira what is still open in a form. That
    /// doesn't close it, since the user may be typing.
    pub(super) fn tell_gone(&mut self, were_there: [bool; 2]) {
        let is_gone = |rest| matches!(rest, Rest::Gone | Rest::InJira);
        let [post, story] = were_there;
        let snapshot = self.snapshot.as_ref();
        if post && is_gone(posts::rest_of_open(&self.front, snapshot)) {
            posts::tell_saved(&self.says(GONE_POST), &mut self.front);
        }
        if story && is_gone(self.rest_of_open_story()) {
            let text = self.says(GONE_STORY);
            self.tell_saved_story(&text);
        }
    }

    /// Whether the engine still saves the text of another closed form.
    pub(super) fn is_saving(&self) -> bool {
        self.asked.iter().any(Asked::is_saving) || self.posts.is_saving()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_saved_again_after_a_pause_or_when_the_clock_goes_back() {
        let saved = Timestamp::UNIX_EPOCH + SignedDuration::from_hours(2);
        let after = |millis| is_soon(saved, saved + SignedDuration::from_millis(millis));

        assert!(after(0));
        assert!(after(499));
        assert!(!after(500));
        assert!(!after(-1), "it would wait until the clock has caught up");
    }
}
