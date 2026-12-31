//! The comments and the time that Jira doesn't have yet, or that others may see
//! than the user was told.

use std::collections::HashSet;

use jiff::Timestamp;
use uuid::Uuid;

use super::{App, Around, CHANGED, Dialog, Effect, Posts, title};
use crate::domain::{PostRequest, PostStage, StoryService, UnsentPost};
use crate::ui::app::menu::Menu;
use crate::ui::app::subject::Subject;
use crate::ui::hits::Target;
use crate::ui::notices::GOES_TO_JIRA;
use crate::ui::text::clean;

const NONE: &str = "Jira has all your comments.";
const TOO_MUCH: &str = "It's not known whether Jira has all your comments: there is too much data \
                        to show.";
const NO_DATA: &str = "It's not known yet whether Jira has all your comments.";

/// Lists them all, also those of stories that no screen shows any more.
pub(in crate::ui::app) fn show_unsent(around: &mut Around, subject: Subject) {
    let service = around.service();
    let posts = around.snapshot.iter().flat_map(|s| &s.posts);
    let entries = posts
        .clone()
        .map(|x| (label(x, service), Target::Post(x.id)));
    let entries: Vec<_> = entries.collect();
    let menu = Menu::new(heading(posts), entries, subject);
    if menu.is_none() {
        let text = match around.snapshot {
            Some(snapshot) if snapshot.is_cut => TOO_MUCH,
            Some(_) => NONE,
            None => NO_DATA,
        };
        around.front.messages.inform(&service.says(text));
    }
    around.front.dialogs.extend(menu.map(Dialog::Menu));
}

impl App {
    /// The unsent one in the row with the cursor.
    pub(in crate::ui::app) fn unsent_at_cursor(&self) -> Option<Uuid> {
        self.detail.as_ref()?.unsent(self.snapshot.as_ref()?)
    }
}

impl Posts {
    /// Goes on with one of them.
    pub(in crate::ui::app) fn open_unsent(&mut self, id: Uuid, around: &mut Around) -> Vec<Effect> {
        let mut posts = around.snapshot.iter().flat_map(|s| &s.posts);
        let Some(post) = posts.find(|post| post.id == id) else {
            around.front.messages.inform(CHANGED);
            return Vec::new();
        };
        if post.stage == PostStage::Sending {
            let text = around.says(GOES_TO_JIRA);
            around.front.messages.inform(&text);
            return Vec::new();
        }
        let heading = title(&post.key.0, &post.kind);
        self.open(PostRequest::Open { id }, &heading, around)
    }

    /// Says once that there are some, also after a new start. `is_first` is whether no snapshot
    /// came before this one, and `started` is when the window did.
    pub(in crate::ui::app) fn tell_unsent(
        &mut self,
        is_first: bool,
        started: Option<Timestamp>,
        around: &mut Around,
    ) {
        // The first snapshot tells about all.
        let is_open = |post: &&UnsentPost| {
            // The window before this one may have closed while the disk still wrote.
            let is_from_before = started.is_some_and(|started| post.since < started);
            let is_late = is_from_before && !self.seen.contains(&post.id);
            // The user has just written the others.
            let is_left = matches!(
                post.stage,
                PostStage::Missing
                    | PostStage::Refused(_)
                    | PostStage::Unknown(_)
                    | PostStage::Arrived
            );
            is_first || is_late || is_left
        };
        let posts = around.snapshot.iter().flat_map(|s| &s.posts);
        let open: HashSet<_> = posts
            .clone()
            .filter(is_open)
            .map(|post| (post.id, post.stage == PostStage::Arrived))
            .collect();
        if !open.is_subset(&self.told) {
            let to_check = open.iter().filter(|(_, is_to_check)| *is_to_check).count();
            let text = news(open.len() - to_check, to_check, around.service());
            let offer = Some(Target::Typed(":unsent"));
            around.front.messages.inform_with(&text, offer);
        }
        self.told = open;
        self.seen.extend(posts.map(|post| post.id));
    }
}

/// Counts those that Jira or GitHub doesn't have, and those that it has for other readers.
fn news(unsent: usize, to_check: usize, service: StoryService) -> String {
    let (name, there) = (service.name(), service.says("in Jira"));
    let text = match (unsent, to_check) {
        (1, 0) => format!("1 comment or log entry isn't {there} yet."),
        (_, 0) => format!("{unsent} comments or log entries aren't {there} yet."),
        (0, 1) => format!("{name} has your comment, but check who sees it."),
        (0, _) => format!("{name} has {to_check} of your comments, but check who sees them."),
        // Longer sentences would be cut off at 80 columns.
        _ => {
            let but = service.says("In Jira, but check who sees it");
            format!("Not {there} yet: {unsent}. {but}: {to_check}.")
        }
    };
    format!("{text} See :unsent.")
}

/// What a list with these is.
pub(in crate::ui) fn heading<'a>(mut posts: impl Iterator<Item = &'a UnsentPost>) -> &'static str {
    if posts.any(|post| post.stage == PostStage::Arrived) {
        "Not sent yet, or to check"
    } else {
        "Not sent yet"
    }
}

/// Such as `Comment on PAY-142: Done. (on its way)`.
fn label(post: &UnsentPost, service: StoryService) -> String {
    let start = clean(&post.start);
    let title = title(&post.key.0, &post.kind);
    match stage(&post.stage, service) {
        Some(stage) => format!("{title} ({stage}): {start}"),
        None => format!("{title}: {start}"),
    }
}

pub(in crate::ui) fn stage(stage: &PostStage, service: StoryService) -> Option<String> {
    let text = match stage {
        PostStage::Writing => return None,
        PostStage::Sending => "on its way",
        PostStage::Unclear => "looking for it in Jira",
        PostStage::Unknown(_) => "unclear whether Jira has it",
        PostStage::Missing => "probably not sent",
        PostStage::Refused(_) => "Jira refused it",
        PostStage::Arrived => "check who sees it",
    };
    Some(service.says(text))
}
