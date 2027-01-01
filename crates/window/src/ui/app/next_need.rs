//! From anywhere to what needs the user, one after the other.

use super::App;
use super::way::not_here_yet;
use crate::domain::{ItemRef, Snapshot, WorkItem, work_list};
use crate::ui::command::ScreenId;
use crate::ui::hits::Spot;
use crate::ui::screens::detail::{Detail, NeedRound, home};
use crate::ui::screens::not_loaded;
use crate::ui::text::clean;

const NOT_LOADED: &str = "What needs you isn't";
const NOTHING: &str = "Nothing needs you.";
const NOTHING_SO_FAR: &str = "Nothing that has loaded needs you. Some data is missing.";
const NOTHING_ELSE: &str = "Nothing else needs you.";

impl App {
    pub(super) fn go_to_next_need(&mut self) {
        let Some(snapshot) = &self.snapshot else {
            return self
                .front
                .messages
                .inform(&format!("{NOT_LOADED} loaded yet."));
        };
        let needs = work_list(snapshot).needs_you;
        if needs.is_empty() {
            let unknown = not_loaded(NOT_LOADED, snapshot);
            let nothing = if has_read_all(snapshot) {
                NOTHING
            } else {
                NOTHING_SO_FAR
            };
            return self
                .front
                .messages
                .inform(unknown.as_deref().unwrap_or(nothing));
        }
        let open = self.open_entry(&needs, snapshot);
        let mut seen = self.seen_needs(&needs, open);
        let next = needs.iter().position(|need| !seen.contains(&need.item));
        let is_new_round = next.is_none();
        let Some(at) = next.or_else(|| (0..needs.len()).find(|at| Some(*at) != open)) else {
            return self.front.messages.inform(NOTHING_ELSE);
        };
        if is_new_round {
            seen.clear();
        }
        // One that was settled and comes back is new.
        seen.retain(|item| needs.iter().any(|need| need.item == *item));
        let item = needs[at].item.clone();
        seen.push(item.clone());

        let page = Detail::open(&item, snapshot);
        let problem = page.as_ref().err().map(|gone| {
            let text = not_here_yet(&item, snapshot);
            text.unwrap_or_else(|| gone.clone())
        });
        match page {
            Ok(page) => self.open_need(page, item.clone(), seen),
            Err(_) => self.pass_need(seen),
        }
        self.choose_need(&item);
        let start = if is_new_round && at == 0 && needs.len() > 1 {
            "Back at the first. "
        } else {
            ""
        };
        let (number, count, reason) = (at + 1, needs.len(), clean(&needs[at].reason));
        let end = problem.map(|text| format!(" {text}")).unwrap_or_default();
        let text = format!("{start}{number} of {count} that need you: {reason}.{end}");
        self.front.messages.inform(&text);
    }

    /// The round that goes on, if the page of its last entry is open or below the open one.
    pub(super) fn need_round(&self) -> Option<&NeedRound> {
        let below = self.way.stories.iter().rev();
        let mut pages = self.detail.iter().chain(below);
        pages.find_map(|page| page.need_round.as_ref())
    }

    /// Which entry the open page belongs to.
    fn open_entry(&self, needs: &[WorkItem], s: &Snapshot) -> Option<usize> {
        let detail = self.detail.as_ref()?;
        match &detail.need_round {
            Some(round) => needs.iter().position(|need| need.item == round.item),
            None => {
                let is_open = |need: &WorkItem| detail.is_about(&home(&need.item, s));
                needs.iter().position(is_open)
            }
        }
    }

    /// Who opens an entry by hand goes on with those behind it.
    fn seen_needs(&self, needs: &[WorkItem], open: Option<usize>) -> Vec<ItemRef> {
        let seen = match self.need_round() {
            Some(round) => &round.seen,
            None => &self.way.seen_needs,
        };
        let items = |needs: &[WorkItem]| needs.iter().map(|need| need.item.clone()).collect();
        match open {
            Some(at) if seen.is_empty() => items(&needs[..=at]),
            Some(at) => [seen.clone(), items(&needs[at..=at])].concat(),
            None => seen.clone(),
        }
    }

    /// It lies on top of the place where the user began, instead of the entry before it.
    /// So `Esc` leads back there, whatever is open there.
    fn open_need(&mut self, mut page: Detail, item: ItemRef, seen: Vec<ItemRef>) {
        page.need_round = Some(NeedRound { item, seen });
        self.uncover();
        if self.panes.open().is_some() {
            // The program there goes on without its pane.
            return self.put_story(self.panes.focused(), page);
        }
        if self
            .detail
            .take_if(|open| open.need_round.is_some())
            .is_none()
        {
            let mut below = self.way.stories.iter();
            if let Some(entry) = below.rposition(|page| page.need_round.is_some()) {
                self.way.stories.truncate(entry);
                self.detail = None;
            }
        }
        match self.detail {
            Some(_) => self.put_on_top(page),
            None => self.detail = Some(page),
        }
    }

    /// It can't be opened, so what is open stays, and the next time it goes on behind it.
    fn pass_need(&mut self, seen: Vec<ItemRef>) {
        let below = self.way.stories.iter_mut().rev();
        let mut pages = self.detail.iter_mut().chain(below);
        match pages.find_map(|page| page.need_round.as_mut()) {
            Some(round) => round.seen = seen,
            None => self.way.seen_needs = seen,
        }
    }

    /// Only in My work the user comes back to a list of the same entries.
    fn choose_need(&mut self, item: &ItemRef) {
        let list = self.pages.get_mut(self.open);
        let list = list.filter(|page| page.id == ScreenId::Work);
        if let (Some(snapshot), Some(list)) = (&self.snapshot, list) {
            list.screen.select(&Spot::Item(item.clone()), snapshot);
        }
    }
}

/// Whether nothing can be missing in the list only because it wasn't read.
fn has_read_all(s: &Snapshot) -> bool {
    let has_all_repos = s.repos.iter().all(|repo| repo.synced_at.is_some());
    has_all_repos && s.works.is_some() && !s.has_trouble()
}
