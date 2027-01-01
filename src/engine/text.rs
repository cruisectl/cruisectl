//! What the engine tells the user.

use std::fmt;

use crate::clean::{clean, cut_after};
use crate::domain::{StoryKey, StoryService};
use crate::ports::{PortError, Refusal};
use crate::protocol::ActionOutcome;

pub const OFFLINE: &str = "You're offline. Nothing was changed. Check your connection and \
    sync, then try again.";
/// The same in a form, where no key syncs.
pub const OFFLINE_IN_FORM: &str = "You're offline, so nothing was sent. Check your connection. \
    cruisectl looks for Jira by itself, so try again in a moment.";
/// Longer than what the screen says all the time without a connection, or the key would
/// seem to do nothing.
const OFFLINE_NO_FORM: &str = "The form needs Jira, but you're offline. Check your connection \
    and try again.";
pub const NOTHING_TO_UNDO: &str = "Nothing to undo.";
pub const UNDO_GONE: &str = "This change can't be undone any more. Nothing was undone. If you \
    still want that, change it back yourself.";
pub const NOTHING_OLDER: &str = "There is no older change to undo.";
pub const STOPPING: &str = "The engine is stopping.";
pub const NOT_SENT: &str = "This wasn't sent to Jira.";
pub const ACCOUNT_CHANGED: &str = "This wasn't sent to Jira, because the account changed. Log \
    in as before if you still want it.";
pub const ACCOUNT_CHANGED_MEANWHILE: &str = "The account changed before Jira had answered, so it's \
    unclear whether this worked. Look at it in Jira.";
/// Nothing of the old account may go into the new one, so the answer is thrown away.
pub const LOGIN_CHANGED: &str = "The login changed meanwhile.";
pub const OVERTAKEN: &str = "Someone else moved a story in the meantime.";
pub const NO_STORY: &str = "No story was chosen. Choose one first.";
pub const OLD_PLACES: &str = "where they were";
pub const NO_DATA: &str = "Jira sent no data. Sync again.";

/// What the user can do about it. It comes last, after what was done and what wasn't.
pub const LOOK_AGAIN: &str = "Look at the board again.";
/// For what a stop of the engine has ended.
pub const NEXT_START: &str = "Try again after the next start.";

/// For the log of actions, if the user gets a question instead.
pub const ASKED: &str = "Not sent: you have to decide something first.";

pub const REPORT: &str = "Something went wrong in cruisectl. Please report this.";

const MAX_CHARS: usize = 300;
/// A text names at most this many stories or ranks, and counts more of them.
pub const MAX_NAMED: usize = 3;

/// Safe to show, and with a full stop at the end.
pub fn sentence(text: &str) -> String {
    format!("{}.", clean(text).trim_end_matches('.'))
}

/// The stories for the user.
pub fn who(keys: &[StoryKey]) -> String {
    if keys.len() > MAX_NAMED {
        return format!("{} stories", keys.len());
    }
    let keys: Vec<String> = keys.iter().map(ToString::to_string).collect();
    keys.join(", ")
}

/// Where these stories are. One change is only about those of one service.
pub fn service_of(keys: &[StoryKey]) -> StoryService {
    keys.first().map_or(StoryService::Jira, StoryKey::service)
}

/// The engine has the newest board already, so another sync doesn't bring the story back.
pub fn missing(key: &StoryKey) -> String {
    let next = key.service().says("Look for it in Jira.");
    format!("Can't find {key} on your board. {next}")
}

/// The same for an undo, which is gone after that.
pub fn missing_for_undo(key: &StoryKey) -> String {
    let next = key.service().says("Look for it in Jira.");
    format!("Can't find {key} on your board any more, so this can't be undone. {next}")
}

pub fn busy(key: &StoryKey) -> String {
    format!("{key} is still being changed. Try again in a moment.")
}

/// For an undo that waited for the change before it.
pub fn undo_not_sent_after(keys: &[StoryKey]) -> String {
    format!(
        "{}: the undo wasn't sent, because the change before it wasn't confirmed. Look at the \
         board.",
        all_names(keys)
    )
}

/// For a change that waited. The one before it was refused or is unclear, or
/// the user has to answer a question first.
pub fn not_sent_after(keys: &[StoryKey]) -> String {
    let names = all_names(keys);
    if keys.len() == 1 {
        format!(
            "{names}: the next change wasn't sent, because the one before it wasn't confirmed. \
             Look at the board, then try again."
        )
    } else {
        format!(
            "{names}: the next changes weren't sent, because the one before them wasn't \
             confirmed. Look at the board, then try again."
        )
    }
}

/// For changes that waited while Jira gave no answer at all.
pub fn not_sent_in_silence(keys: &[StoryKey]) -> String {
    let names = all_names(keys);
    let what = if keys.len() == 1 {
        format!("The change of {names} wasn't")
    } else {
        format!("The changes of {names} weren't")
    };
    let service = service_of(keys).name();
    format!("{what} sent, because {service} didn't answer. Try again later.")
}

/// The same for an undo.
pub fn undo_not_sent_in_silence(keys: &[StoryKey]) -> String {
    let (names, service) = (all_names(keys), service_of(keys).name());
    format!(
        "The undo of {names} wasn't sent, because {service} didn't answer. Look at the board later."
    )
}

/// For an undo that still waited at a stop.
pub fn undo_not_sent(keys: &[StoryKey]) -> String {
    format!(
        "{}: the undo wasn't sent to {}. {}",
        all_names(keys),
        service_of(keys).name(),
        change_back(keys)
    )
}

/// For a change that still waited at a stop.
pub fn not_sent(keys: &[StoryKey]) -> String {
    let (names, service) = (all_names(keys), service_of(keys).name());
    if keys.len() == 1 {
        format!("{names}: the last change wasn't sent to {service}. {NEXT_START}")
    } else {
        format!("{names}: the last changes weren't sent to {service}. {NEXT_START}")
    }
}

/// Every story, however many: their cards go back, and the user has to know
/// which ones.
fn all_names(keys: &[StoryKey]) -> String {
    let names: Vec<String> = keys.iter().map(StoryKey::to_string).collect();
    without_breaks(&names.join(", "))
}

/// For an undo of changes that still waited.
pub fn dropped(keys: &[StoryKey]) -> String {
    let who = who(keys);
    if keys.len() == 1 {
        format!("The change of {who} wasn't sent yet, so it was dropped.")
    } else {
        format!("The changes of {who} weren't sent yet, so they were dropped.")
    }
}

/// What a change did, such as `PAY-1 to Done`.
pub fn what_moved(keys: &[StoryKey], place: &str) -> String {
    one_line(&format!("{} {place}", who(keys)))
}

/// The same for a change of what a story says.
pub fn what_edited(key: &StoryKey) -> String {
    one_line(&format!("the edit of {key}"))
}

/// For changes that can only be taken back together.
pub fn last_changes(keys: &[StoryKey]) -> String {
    one_line(&format!("the last changes of {}", who(keys)))
}

/// For an undo of a change that is not the latest one any more.
pub fn newer_change(what: &str) -> String {
    format!("There is a newer change now: {what}. Nothing was undone. Undo that one first.")
}

/// For a yes to a question about an undo.
pub fn too_late_to_undo(keys: &[StoryKey]) -> String {
    let who = who(keys);
    format!(
        "The change of {who} can't be undone any more. {}",
        change_back(keys)
    )
}

/// What to do if cruisectl doesn't know the change any more that the user wants to undo,
/// for example after a stop.
pub fn change_back(keys: &[StoryKey]) -> String {
    let them = if keys.len() == 1 { "it" } else { "them" };
    format!("If you still want that, change {them} back yourself.")
}

/// Adds what to do about a story that isn't where the user has seen it.
pub fn look_first(why: &str) -> String {
    format!("{why} {}", crate::ports::LOOK_FIRST)
}

pub fn moved_by_someone(key: &StoryKey, place: &str) -> String {
    format!("{} Someone else moved it.", moved(key, place))
}

/// For a story that moved, if it's unknown who did it.
pub fn moved(key: &StoryKey, place: &str) -> String {
    format!("{key} is now in {place}.")
}

/// Like [`moved_by_someone`], if the place that we took it from is known too.
pub fn moved_between(key: &StoryKey, was: &str, now: &str) -> String {
    format!("{} Someone else moved it.", elsewhere(key, was, now))
}

/// The same if it can have been the user.
pub fn elsewhere(key: &StoryKey, was: &str, now: &str) -> String {
    format!("{key} was in {was} and is now in {now}.")
}

/// For a move that has nothing left to do.
pub fn there_already(key: &StoryKey, place: &str) -> String {
    one_line(&format!("{key} is in {place} already."))
}

/// For an undo of a move, if the story is not where that move put it.
pub fn not_undoable(key: &StoryKey, was: &str, now: &str) -> String {
    format!(
        "{key} was in {was} and is now in {now}, so this can't be undone. If you still \
         want that, move it yourself."
    )
}

pub fn no_answer(service: &str) -> String {
    format!("{service} didn't answer in time.")
}

pub fn broken(service: &str) -> String {
    format!("{service} couldn't be read because of a bug in cruisectl. Please report this.")
}

pub fn before_itself(key: &StoryKey) -> String {
    format!("Can't rank {key} before itself. Choose another place.")
}

pub const SILENT_DISK: &str = "The disk of this computer didn't answer in time.";
pub const SLOW_DISK: &str = "The disk took too long.";
/// The same for a step of the user that ended there. Not for work in the background, and
/// not after Jira took something: another try could do that twice.
pub const SLOW_DISK_NOW: &str = "The disk took too long. Try again.";

/// Says so if a step of the user ended because of that.
pub fn try_again(why: String) -> String {
    if why == SLOW_DISK {
        SLOW_DISK_NOW.into()
    } else {
        why
    }
}

/// Why the form for a story, a comment or time didn't open.
pub fn not_opened(service: StoryService, why: &PortError) -> String {
    match why {
        PortError::Offline => service.says(OFFLINE_NO_FORM),
        // It is about this text alone, so nothing on the screen says it yet.
        PortError::Refused(why) | PortError::Never(why) => why.clone(),
        why => format!("The form didn't open. {why}"),
    }
}

/// For a change that must not be sent without its log entry.
pub fn not_logged(why: &str) -> String {
    not_logged_for(StoryService::Jira, why)
}

pub fn not_logged_for(service: StoryService, why: &str) -> String {
    format!("{} {}", without_log(service), one_line(why))
}

pub fn without_log(service: StoryService) -> String {
    let service = service.name();
    format!("The action log couldn't be saved, so this wasn't sent to {service}.")
}

/// For a story that is not where the move put it.
pub fn moved_on(done: &str, place: &str) -> String {
    let done = done.trim_end_matches('.');
    one_line(&format!("{done}, but it is now in {place}."))
}

pub fn still_closed(done: &str, key: &StoryKey) -> String {
    one_line(&format!(
        "{done} {key} is still closed on GitHub. Reopen it there if it isn't done."
    ))
}

/// If nobody knows for sure what became of it after the move.
pub fn was_closed(done: &str, key: &StoryKey) -> String {
    one_line(&format!(
        "{done} {key} was closed on GitHub just before. Look there whether it still is."
    ))
}

pub fn unchanged(why: &str) -> String {
    format!("{why} Nothing was changed.")
}

/// Adds the steps that Jira made, and those that it never got.
pub fn with_rest(why: &str, done: &str, left: &str) -> String {
    let mut text = why.to_string();
    for (what, steps) in [("Done", done), ("Not done", left)] {
        if !steps.is_empty() {
            text.extend([" ", what, ": ", steps, "."]);
        }
    }
    text.trim_start().into()
}

pub fn other_list(key: &StoryKey) -> String {
    format!("{key} is in another list. {LOOK_AGAIN}")
}

/// What to say after a change that may not have worked.
pub const NOT_CHECKED: &str = "Sync to check.";
pub const CHECKED: &str = "The board shows what Jira says now.";
/// Jira's lists can show an old order for a while.
pub const RANK_CHECKED: &str = "If it did, the board shows it soon.";

/// For a change that Jira may or may not have made, as a whole or in part.
/// Without an `error`, the service did not answer. `next` tells what the board shows.
pub fn unclear(
    service: StoryService,
    target: &str,
    error: Option<&PortError>,
    in_part: bool,
    next: &str,
) -> String {
    let error = error.map(|error| one_line(&error.to_string()));
    let what = match (error, in_part) {
        (None, false) => service.says("Jira didn't answer, so it's unclear whether this worked."),
        (None, true) => service.says("Jira didn't answer. Some stories may have moved."),
        (Some(error), false) => may_have_worked(&error),
        (Some(error), true) => format!("{error} Some stories may have moved."),
    };
    format!("{target}: {what} {next}")
}

/// For the log of actions, if nobody knows whether a change was made. The log is kept, so this
/// is never anything but a text of ours.
pub fn lost_answer(service: StoryService) -> &'static str {
    match service {
        StoryService::Jira => "Jira's answer got lost",
        StoryService::GitHub => "GitHub's answer got lost",
    }
}

pub const UNSURE: &str = "It's unclear whether this worked.";

pub fn may_have_worked(error: impl fmt::Display) -> String {
    format!("{error} {UNSURE}")
}

/// Only an undo has several steps.
pub fn partly_undone(why: &str) -> String {
    format!("Only partly undone. {why}")
}

/// Stories that were refused for the same reason are named together.
pub fn refused(stories: &[Refusal]) -> String {
    let mut reasons: Vec<(&str, Vec<String>)> = Vec::new();
    for story in stories {
        let key = story.key.to_string();
        match reasons.iter_mut().find(|(why, _)| *why == story.why) {
            Some((_, keys)) => keys.push(key),
            None => reasons.push((&story.why, vec![key])),
        }
    }
    let lines = reasons.iter().map(|(why, keys)| match keys.as_slice() {
        [key] if why.split(' ').next() == Some(key) => (*why).to_string(),
        [key] => format!("{key}: {why}"),
        keys => format!("{}: {}", keys.join(", "), for_several(why)),
    });
    lines.collect::<Vec<_>>().join(" ")
}

/// For stories that were refused with one request, and so for one reason.
pub fn refused_together(keys: &[StoryKey], why: &str) -> String {
    let why = if keys.len() == 1 {
        why.into()
    } else {
        for_several(why)
    };
    format!("{}: {why}", who(keys))
}

/// A refusal has the words for one story.
fn for_several(why: &str) -> String {
    why.replace(crate::ports::LOOK_AT_STORY, "Look at the stories in Jira.")
}

pub fn which_way(key: &StoryKey, place: &str) -> String {
    one_line(&format!("Which way should {key} go to {place}?"))
}

/// The result in the log of a move that ended well, but not by us: the story was there
/// already, or somebody else was faster. A report finds it by this text, also in old entries.
pub const NOTHING_CHANGED: &str = "ok, nothing to change";

/// How an outcome reads in the log.
pub fn result(outcome: &ActionOutcome) -> String {
    match outcome {
        ActionOutcome::Failed(why) | ActionOutcome::Busy(why) => why.clone(),
        ActionOutcome::Choose { options, .. } => {
            let error = PortError::Choose(options.clone());
            one_line(&unchanged(&error.to_string()))
        }
        ActionOutcome::NeedsFields(fields) => {
            let error = PortError::NeedsFields(fields.clone());
            one_line(&unchanged(&error.to_string()))
        }
        ActionOutcome::Done(_)
        | ActionOutcome::Replaced { .. }
        | ActionOutcome::Made { .. }
        | ActionOutcome::Taken { .. }
        | ActionOutcome::NeedsConfirmation(_)
        | ActionOutcome::NeedsTyped { .. } => "ok".into(),
    }
}

/// Makes a text from outside safe to show and to log: one line, not endless.
pub fn one_line(text: &str) -> String {
    cut_after(&without_breaks(text), MAX_CHARS)
}

fn without_breaks(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How an action reads in the log and in the message line.
#[derive(Clone, Debug)]
pub struct Label {
    /// For the log, such as `move to Done`.
    pub what: String,
    /// Every story, however many; `None` when there was nothing to undo.
    pub target: Option<String>,
    /// For the user once it worked.
    pub done: String,
}

impl Label {
    /// `place` completes "move …", such as `to Done`.
    pub fn new(keys: &[StoryKey], place: &str) -> Self {
        let who = match keys {
            [key] => key.to_string(),
            _ => format!("{} stories", keys.len()),
        };
        Self {
            what: one_line(&format!("move {place}")),
            target: (!keys.is_empty()).then(|| all_names(keys)),
            done: one_line(&format!("Moved {who} {place}.")),
        }
    }

    pub fn undo(keys: &[StoryKey], place: &str) -> Self {
        let label = Self::new(keys, place);
        Self {
            what: format!("undo: {}", label.what),
            done: label.done.replacen("Moved", "Undone: moved", 1),
            ..label
        }
    }

    /// For an undo that never got as far as knowing its way back.
    pub fn refused_undo(keys: &[StoryKey]) -> Self {
        Self {
            what: "undo".into(),
            ..Self::new(keys, "")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_cut_between_characters() {
        let text = one_line(&"ü".repeat(400));

        assert_eq!(text, format!("{}…", "ü".repeat(300)));
    }

    #[test]
    fn a_step_after_a_refusal_fits_the_number_of_stories() {
        let keys: Vec<StoryKey> = (1..=4).map(|n| StoryKey(format!("WEB-{n}"))).collect();
        let why = "No. Look at the story in Jira.";
        let told = |count: usize| refused_together(&keys[..count], why);

        assert_eq!(told(1), "WEB-1: No. Look at the story in Jira.");
        assert_eq!(told(2), "WEB-1, WEB-2: No. Look at the stories in Jira.");
        assert_eq!(told(4), "4 stories: No. Look at the stories in Jira.");
    }

    /// Each text says "Jira" or "GitHub", whatever the board shows by now.
    #[test]
    fn a_text_names_the_service_that_has_the_stories() {
        let texts = [
            |keys: &[StoryKey]| missing(&keys[0]),
            |keys: &[StoryKey]| missing_for_undo(&keys[0]),
            not_sent_in_silence,
            undo_not_sent_in_silence,
            undo_not_sent,
            not_sent,
            |keys: &[StoryKey]| unclear(service_of(keys), "It", None, false, NOT_CHECKED),
            |keys: &[StoryKey]| unclear(service_of(keys), "It", None, true, NOT_CHECKED),
        ];
        for (key, name, other) in [
            ("PAY-1", "Jira", "GitHub"),
            ("shop/pay#1", "GitHub", "Jira"),
        ] {
            for count in [1, 2] {
                let keys = vec![StoryKey(key.into()); count];
                for text in texts {
                    let text = text(&keys);
                    assert!(text.contains(name) && !text.contains(other), "{text}");
                }
            }
        }
    }

    #[test]
    fn the_log_names_every_story() {
        let keys: Vec<StoryKey> = (100..150).map(|n| StoryKey(format!("PAY-{n}"))).collect();

        let target = Label::new(&keys, "to Done").target.expect("target");

        let named: Vec<&str> = target.split(", ").collect();
        assert_eq!(named.len(), 50);
        assert_eq!(named[49], "PAY-149");
    }

    #[test]
    fn a_strange_key_stays_on_one_line() {
        let label = Label::new(&[StoryKey("PAY-1\n\u{1b}[2J".into())], "to Done");

        assert_eq!(label.target.expect("target"), "PAY-1 [2J");
    }
}
