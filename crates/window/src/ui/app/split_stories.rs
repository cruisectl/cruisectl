//! Stories in panes. The one in the pane with the focus is the open story of the
//! app, as on every other screen. The others wait here until it is their turn.

use super::panes::Panes;
use super::{App, Kind};
use crate::domain::{ItemRef, Snapshot};
use crate::ui::layout::{PaneId, Shows};
use crate::ui::screens::detail::Detail;
use crate::ui::screens::words::{LOADING, NO_GITHUB_DATA, before_jira, no_stories};
use crate::ui::screens::{GITHUB, not_connected};

/// A story in a pane that isn't the open one.
pub(super) struct Shelved {
    pub detail: Detail,
    /// The stories whose links led to it.
    pub way: Vec<Detail>,
}

impl App {
    /// Whether nothing but the list is in this pane.
    pub(super) fn is_list(&self, pane: PaneId) -> bool {
        self.story_in(pane).is_none()
            && self.panes.terminal_in(pane).is_none()
            && matches!(self.panes.tabs.shows(pane), Some(Shows::Page(_)))
    }

    pub(super) fn story_in(&self, pane: PaneId) -> Option<&Detail> {
        if self.panes.is_shown && pane == self.panes.focused() {
            return self.detail.as_ref();
        }
        self.panes.stories.get(&pane).map(|shelved| &shelved.detail)
    }

    /// Brings the arrangement in line with the open story, which links and the
    /// way back can change.
    pub(super) fn follow_story(&mut self) {
        if !self.panes.is_shown {
            return;
        }
        let pane = self.panes.focused();
        let shown = self.panes.tabs.shows(pane);
        let next = match &self.detail {
            Some(detail) => Shows::Item(detail.scene().0),
            None if matches!(shown, Some(Shows::Item(_))) && !self.panes.awaits_story() => {
                return self.leave_pane();
            }
            None => return,
        };
        if shown != Some(&next) {
            self.panes.forget_start(pane);
            self.panes.set(self.panes.tabs.show(pane, next));
        }
    }

    pub(super) fn put_story_away(&mut self) {
        if !self.panes.is_shown {
            return;
        }
        let way = std::mem::take(&mut self.way.stories);
        if let Some(detail) = self.detail.take() {
            let pane = self.panes.focused();
            self.panes.stories.insert(pane, Shelved { detail, way });
        }
        // What was typed there was for that story.
        self.prompt.take_if(|prompt| prompt.kind == Kind::Filter);
    }

    pub(super) fn take_story_out(&mut self) {
        if !self.panes.is_shown {
            return;
        }
        let pane = self.panes.focused();
        if let Some(Shelved { detail, way }) = self.panes.stories.remove(&pane) {
            self.detail = Some(detail);
            self.way.stories = way;
        }
    }

    /// Opens a story in any pane, whatever is there. If another pane has it already, it
    /// opens there.
    pub(super) fn put_story(&mut self, pane: PaneId, detail: Detail) {
        let open = self.panes.pane_with(&Shows::Item(detail.scene().0));
        let pane = match open.filter(|open| *open != pane) {
            Some(open) => {
                self.arrange(self.panes.tabs.focus_on(open));
                open
            }
            None => pane,
        };
        self.panes.awaited.remove(&pane);
        self.panes.forget_start(pane);
        if self.panes.is_shown && pane == self.panes.focused() {
            self.leave_stories();
            self.detail = Some(detail);
            self.follow_story();
            return;
        }
        let item = Shows::Item(detail.scene().0);
        self.panes.set(self.panes.tabs.show(pane, item));
        let way = Vec::new();
        self.panes.stories.insert(pane, Shelved { detail, way });
    }

    /// Instead of a session that has no terminal, its recorded output, if there is one.
    pub(super) fn show_output(&mut self, pane: PaneId, output: Option<Detail>) {
        let open = |detail: &Detail| self.panes.pane_with(&Shows::Item(detail.scene().0));
        let open = output.as_ref().and_then(open);
        let output = output.filter(|_| open.is_none());
        if let Some(output) = output {
            return self.put_story(pane, output);
        }
        let has_keys = pane == self.panes.focused();
        self.panes.give_up(pane);
        if let Some(open) = open.filter(|_| has_keys) {
            self.arrange(self.panes.tabs.focus_on(open));
        }
    }

    /// After a snapshot: opens the stories from the last time, and closes those
    /// that are gone.
    pub(super) fn follow_stories(&mut self) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let mut gone = Vec::new();
        for (pane, shelved) in &mut self.panes.stories {
            if let Err(text) = shelved.detail.follow(snapshot) {
                gone.push((*pane, text));
            }
        }
        let mut opened = Vec::new();
        for pane in &self.panes.awaited {
            let Some(Shows::Item(item)) = self.panes.tabs.shows(*pane) else {
                continue;
            };
            match Detail::open(item, snapshot) {
                Ok(detail) => opened.push((*pane, detail)),
                // It may only be too early.
                Err(_) if !could_know(snapshot, item) => {}
                Err(text) => gone.push((*pane, text)),
            }
        }
        for (pane, detail) in opened {
            self.put_story(pane, detail);
        }
        for (pane, text) in gone {
            self.panes.awaited.remove(&pane);
            self.panes.leave(pane);
            self.front.messages.inform(&text);
        }
        // The pane with the focus may be gone, and the next one can have a story.
        self.take_story_out();
    }
}

/// What a pane says until its item is there, which can take long if something is wrong.
fn why_missing(item: &ItemRef, s: &Snapshot) -> Option<String> {
    match item {
        ItemRef::Story(_) => no_stories(s).or_else(|| before_jira(s).map(Into::into)),
        ItemRef::Pr(_) | ItemRef::Run(_) => not_connected(s, GITHUB).or_else(|| {
            let text = if s.github_me.is_some() {
                "GitHub hasn't told about this yet."
            } else {
                NO_GITHUB_DATA
            };
            s.has_trouble().then(|| text.into())
        }),
        ItemRef::Work(_) => None,
    }
}

/// Whether the service has answered, so that what is missing is gone.
fn could_know(snapshot: &Snapshot, item: &ItemRef) -> bool {
    let mut repos = snapshot.repos.iter();
    let was_all_read = || {
        let mut repos = snapshot.repos.iter();
        // Without a repo, only the login tells an answer from none.
        let has_answered = !snapshot.repos.is_empty() || snapshot.github_me.is_some();
        has_answered && repos.all(|repo| repo.synced_at.is_some())
    };
    match item {
        ItemRef::Story(_) => snapshot.synced_at.is_some(),
        ItemRef::Pr(id) => match repos.find(|repo| repo.id == id.repo) {
            Some(repo) => repo.knows_prs,
            None => was_all_read(),
        },
        // It doesn't say of which repo it is.
        ItemRef::Run(_) => was_all_read(),
        ItemRef::Work(_) => snapshot.works.is_some(),
    }
}

/// The stories in the panes, apart from the open one.
impl Panes {
    pub(super) fn other_stories_mut(&mut self) -> impl Iterator<Item = &mut Detail> {
        let others = self.stories.values_mut();
        others.map(|shelved| &mut shelved.detail)
    }

    pub(super) fn other_stories_in_view(&self) -> impl Iterator<Item = &Detail> {
        let visible = self.visible();
        let others = self.stories.iter();
        let others = others.filter(move |(pane, _)| visible.contains(pane));
        others.map(|(_, shelved)| &shelved.detail)
    }

    pub(super) fn other_stories_in_view_mut(&mut self) -> impl Iterator<Item = &mut Detail> {
        let visible = self.visible();
        let others = self.stories.iter_mut();
        let others = others.filter(move |(pane, _)| visible.contains(pane));
        others.map(|(_, shelved)| &mut shelved.detail)
    }

    /// Each with the stories that led to it.
    pub(super) fn other_stories_and_ways_mut(&mut self) -> impl Iterator<Item = &mut Detail> {
        let others = self.stories.values_mut();
        others.flat_map(|shelved| shelved.way.iter_mut().chain([&mut shelved.detail]))
    }

    /// Nobody will answer a story out of view any more, so it asks again once it shows.
    pub(super) fn lose_hidden_questions(&mut self) {
        let visible = self.visible();
        let stories = self.stories.iter_mut();
        let hidden = stories.filter(|(pane, _)| !visible.contains(pane));
        let readings = hidden.filter_map(|(_, shelved)| shelved.detail.reading_mut());
        for reading in readings.filter(|reading| reading.is_waiting()) {
            reading.forget_question();
        }
    }
}

impl Panes {
    /// For a pane that waits for its item.
    pub(super) fn why_waits(&self, pane: PaneId, snapshot: Option<&Snapshot>) -> String {
        let why = match (self.tabs.shows(pane), snapshot) {
            (Some(Shows::Item(item)), Some(s)) => why_missing(item, s),
            _ => None,
        };
        why.unwrap_or_else(|| LOADING.into())
    }

    /// Whether the pane with the focus waits for its story from the last time.
    pub(super) fn awaits_story(&self) -> bool {
        self.is_shown && self.awaited.contains(&self.focused())
    }
}
