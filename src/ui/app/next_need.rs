//! From anywhere to what needs the user, one after the other.

use super::App;
use crate::domain::{ItemRef, Snapshot, WorkItem, work_list};
use crate::ui::command::ScreenId;
use crate::ui::hits::Spot;
use crate::ui::screens::detail::Detail;
use crate::ui::screens::not_loaded;
use crate::ui::text::clean;

const NOT_LOADED: &str = "What needs you isn't";
const NOTHING: &str = "Nothing needs you.";
const NOTHING_SO_FAR: &str = "Nothing that has loaded needs you. Some data is missing.";
const NOTHING_ELSE: &str = "Nothing else needs you.";

/// The entry that opened last.
pub(super) struct NeedVisit {
    item: ItemRef,
    /// The item of its page, which can be the story of a pull request.
    page: ItemRef,
    /// Its place in the list.
    at: usize,
}

impl App {
    pub(super) fn go_to_next_need(&mut self) {
        let Some(snapshot) = &self.snapshot else {
            return self.messages.inform(&format!("{NOT_LOADED} loaded yet."));
        };
        let needs = work_list(snapshot).needs_you;
        if needs.is_empty() {
            let unknown = not_loaded(NOT_LOADED, snapshot);
            let nothing = if has_read_all(snapshot) {
                NOTHING
            } else {
                NOTHING_SO_FAR
            };
            return self.messages.inform(unknown.as_deref().unwrap_or(nothing));
        }
        let (current, start) = self.place_in(&needs);
        let count = needs.len();
        // One that is gone since the last snapshot can't be opened.
        let next = (start..start + count).find_map(|step| {
            let at = step % count;
            let page = Detail::open(&needs[at].item, snapshot).ok()?;
            Some((at, page.scene().0))
        });
        match next {
            Some((at, page)) if current != Some(at) => {
                self.open_need(&needs, at, page);
                let begins_again = at < start;
                self.say_need(&needs, at, begins_again);
            }
            _ => self.messages.inform(NOTHING_ELSE),
        }
    }

    /// Which entry is open, if one is, and with which to go on. What was settled has left the
    /// list, and then the next one has its place.
    fn place_in(&self, needs: &[WorkItem]) -> (Option<usize>, usize) {
        let index = |item: &ItemRef| needs.iter().position(|need| need.item == *item);
        let open = self.detail.as_ref().map(|detail| detail.scene().0);
        if let Some(visit) = self.visit_on_the_way() {
            let at = index(&visit.item);
            let is_open = open.as_ref() == Some(&visit.page);
            return (at.filter(|_| is_open), at.map_or(visit.at, |at| at + 1));
        }
        let at = open.as_ref().and_then(index);
        (at, at.map_or(0, |at| at + 1))
    }

    /// The last visit, as long as its page is open or `Esc` leads to it.
    fn visit_on_the_way(&self) -> Option<&NeedVisit> {
        let visit = self.way.need.as_ref()?;
        let mut pages = self.way.stories.iter().chain(&self.detail);
        pages
            .any(|page| page.is_about(&visit.page))
            .then_some(visit)
    }

    fn open_need(&mut self, needs: &[WorkItem], at: usize, page: ItemRef) {
        // Esc leads to where the user began, and not through every entry.
        let last = self.way.need.take();
        let is_last = |page: &Detail| last.as_ref().is_some_and(|last| page.is_about(&last.page));
        if let Some(step) = self.way.stories.iter().position(is_last) {
            self.way.stories.truncate(step);
            self.detail = None;
        }
        self.detail.take_if(|page| is_last(page));

        let need = &needs[at];
        self.open_made(&need.item);
        // Only there the user comes back to a list of the same entries.
        let list = self.pages.get_mut(self.open);
        let list = list.filter(|page| page.id == ScreenId::Work);
        if let (Some(snapshot), Some(list)) = (&self.snapshot, list) {
            let row = Spot::Item(need.item.clone());
            list.screen.select(&row, snapshot);
        }
        self.way.need = Some(NeedVisit {
            item: need.item.clone(),
            page,
            at,
        });
    }

    fn say_need(&mut self, needs: &[WorkItem], at: usize, begins_again: bool) {
        let start = if begins_again {
            "Back at the first. "
        } else {
            ""
        };
        let (number, count, reason) = (at + 1, needs.len(), clean(&needs[at].reason));
        let text = format!("{start}{number} of {count} that need you: {reason}.");
        self.messages.inform(&text);
    }
}

/// Whether nothing can be missing in the list only because it wasn't read.
fn has_read_all(s: &Snapshot) -> bool {
    let has_all_repos = s.repos.iter().all(|repo| repo.synced_at.is_some());
    has_all_repos && s.works.is_some() && !s.has_trouble()
}
