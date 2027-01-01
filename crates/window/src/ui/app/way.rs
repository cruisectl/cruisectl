//! The way from one screen or linked story to the next, and back again.

mod ahead;

use jiff::Timestamp;

use self::ahead::WayAhead;
use super::App;
use crate::domain::{ItemRef, Snapshot, StoryKey};
use crate::ui::screens::detail::Detail;
use crate::ui::screens::{Page, not_loaded};
use crate::ui::text::clean;
use crate::ui::{Cmd, ScreenId};

const MOST_STEPS: usize = 20;

/// Where the user was before.
#[derive(Default)]
pub(super) struct WayBack {
    /// The stories whose links led to the open one, oldest first.
    pub stories: Vec<Detail>,
    /// The screens before this one, oldest first.
    screens: Vec<ScreenStep>,
    /// The entries that need the user and that they have been at, if the last one has no
    /// page: it closed by itself, or it couldn't be opened.
    pub seen_needs: Vec<ItemRef>,
    ahead: WayAhead,
    /// The tab of a story that a digit has opened, and when. See [`App::with_chosen_tab`].
    pub chosen_tab: Option<(Cmd, Timestamp)>,
    /// Whether the last thing that the user did was a step back with `Ctrl+o`.
    pub is_after_ctrl_o: bool,
}

/// A screen that the user has left.
struct ScreenStep {
    /// Its index in the pages.
    page: usize,
    /// What was open on it, and before that the stories that led there.
    stories: Vec<Detail>,
    /// Whether something was open on the list. The panes beside the agents keep theirs.
    had_open: bool,
}

impl ScreenStep {
    /// Whether it leads away from the bare list of this page.
    fn leads_from(&self, page: usize) -> bool {
        self.page != page || self.had_open
    }

    fn item(&self) -> Option<ItemRef> {
        Some(self.stories.last()?.place().0)
    }
}

impl WayBack {
    /// All that can be opened again.
    pub fn stories_mut(&mut self) -> impl Iterator<Item = &mut Detail> {
        let screens = self.screens.iter_mut();
        let on_screens = screens.flat_map(|step| step.stories.iter_mut());
        let ahead = self.ahead.stories_mut();
        self.stories.iter_mut().chain(on_screens).chain(ahead)
    }

    /// Only the screens stay.
    pub fn forget_stories(&mut self) {
        self.stories.clear();
        self.seen_needs.clear();
        self.end_way_forward();
        for step in &mut self.screens {
            step.stories.clear();
            step.had_open = false;
        }
    }
}

/// What to say if this can't be opened because Jira hasn't answered yet: an agent can
/// name its story before that. Lists name nothing else that isn't there.
pub(super) fn not_here_yet(item: &ItemRef, s: &Snapshot) -> Option<String> {
    match item {
        ItemRef::Story(key) => not_loaded(&format!("{} isn't", clean(&key.0)), s),
        ItemRef::Pr(_) | ItemRef::Run(_) | ItemRef::Work(_) => None,
    }
}

impl App {
    /// Opens a story that the open one names. `false` if it is not here.
    pub(super) fn open_linked(&mut self, key: &StoryKey) -> bool {
        let snapshot = self.snapshot.as_ref();
        let is_here = snapshot.is_some_and(|s| s.stories.iter().any(|story| story.key == *key));
        is_here && self.open_item(&ItemRef::Story(key.clone()))
    }

    /// Opens this on top of what is open. `false` if it is not here.
    pub(super) fn open_item(&mut self, item: &ItemRef) -> bool {
        let Some(Ok(next)) = self.snapshot.as_ref().map(|s| Detail::open(item, s)) else {
            return false;
        };
        if self.detail.as_ref().is_some_and(|open| open.is_about(item)) {
            return true;
        }
        // Two stories that name each other must not make the way longer.
        let mut steps = self.way.stories.iter();
        if steps.any(|detail| detail.is_about(item)) {
            self.go_back_to(Some(item));
            return true;
        }
        self.put_on_top(next);
        true
    }

    pub(super) fn put_on_top(&mut self, next: Detail) {
        if let Some(mut before) = self.detail.replace(next) {
            before.leave();
            self.way.stories.push(before);
        }
        shorten(&mut self.way.stories);
    }

    /// Opens the story from before as it was, or else the screen. Stories that
    /// are gone are skipped.
    pub(super) fn go_back(&mut self) {
        self.go_back_over(self.way.stories.len());
    }

    /// Closes the open story and those before it, up to this many from the first one.
    fn go_back_over(&mut self, kept: usize) {
        let was = self.stand();
        let mut closed = self.way.stories.split_off(kept);
        closed.extend(self.detail.take());
        self.way.seen_needs.clear();
        self.open_last_story();
        // The pane of a story can close with it, and the way forward begins where that leads.
        self.follow_story();
        self.has_closed(&was, closed);
    }

    fn open_last_story(&mut self) {
        while let Some(mut detail) = self.way.stories.pop() {
            let snapshot = self.snapshot.as_ref();
            if snapshot.is_some_and(|snapshot| detail.follow(snapshot).is_ok()) {
                self.detail = Some(detail);
                return;
            }
        }
    }

    /// Goes back to this story, or without one to the screen. It is no step of its own, so
    /// `Esc` doesn't lead here again.
    pub(super) fn go_back_to(&mut self, story: Option<&ItemRef>) {
        self.uncover();
        let Some(story) = story else {
            return self.go_back_over(0);
        };
        let mut steps = self.way.stories.iter();
        let step = steps.position(|detail| detail.is_about(story));
        self.go_back_over(step.map_or(self.way.stories.len(), |step| step + 1));
    }

    /// Closes the open story, and with it the way to it.
    pub(super) fn leave_stories(&mut self) {
        self.detail = None;
        self.way.stories.clear();
        self.way.seen_needs.clear();
    }

    /// Before another screen opens: `Esc` leads back to this one and to what is open on it.
    pub(super) fn leave_for(&mut self, next: usize) {
        let had_open = self.detail.is_some() || self.panes.open().is_some();
        self.leave_screen();
        if self.open == next && self.detail.is_none() {
            return;
        }
        self.way.end_way_forward();
        let mut stories = std::mem::take(&mut self.way.stories);
        if let Some(mut detail) = self.detail.take() {
            detail.leave();
            stories.push(detail);
        }
        let step = ScreenStep {
            page: self.open,
            stories,
            had_open,
        };
        // Who goes to and fro between two screens doesn't have to go all of it back.
        let is_same = |old: &ScreenStep| old.page == step.page && old.item() == step.item();
        self.way.screens.retain(|old| !is_same(old));
        self.way.screens.push(step);
        shorten(&mut self.way.screens);
    }

    /// Whether `Esc` leads to the screen from before now.
    pub(super) fn leads_to_screen(&self) -> bool {
        let page = self.page_in_front();
        let has_nothing_to_end = page.is_some_and(|page| !page.screen.ends_something());
        has_nothing_to_end && self.step_before().is_some()
    }

    /// Stories that are gone can leave steps that lead nowhere.
    fn step_before(&self) -> Option<&ScreenStep> {
        let mut steps = self.way.screens.iter();
        steps.rfind(|step| step.leads_from(self.open))
    }

    /// The open screen, if nothing lies on top of it.
    fn page_in_front(&self) -> Option<&Page> {
        let is_free = !self.is_covered()
            && self.detail.is_none()
            && self.panes.open().is_none()
            && !self.panes.awaits_story();
        self.pages.get(self.open).filter(|_| is_free)
    }

    pub(super) fn is_in_front(&self, id: ScreenId) -> bool {
        self.page_in_front().is_some_and(|page| page.id == id)
    }

    /// Whether something was open there. The tabs at the top don't tell.
    pub(super) fn leads_to_item(&self) -> bool {
        self.leads_to_screen() && self.step_before().is_some_and(|step| step.had_open)
    }

    pub(super) fn go_back_to_screen(&mut self) {
        let was = self.stand();
        let from = self.open;
        let mut gone = None;
        while let Some(mut step) = self.way.screens.pop() {
            let last = step.stories.last_mut().zip(self.snapshot.as_ref());
            let lost = last.and_then(|(detail, snapshot)| detail.follow(snapshot).err());
            gone = gone.or(lost);
            self.leave_screen();
            self.enter_screen(step.page);
            // Beside the agents, the stories are in their panes.
            if !step.stories.is_empty() {
                self.way.stories = step.stories;
                self.open_last_story();
            }
            if self.open != from || self.page_in_front().is_none() {
                self.has_left_screen(&was);
                break;
            }
        }
        if let Some(gone) = gone {
            self.front.messages.inform(&gone);
        }
    }
}

fn shorten<T>(steps: &mut Vec<T>) {
    let too_many = steps.len().saturating_sub(MOST_STEPS);
    steps.drain(..too_many);
}
