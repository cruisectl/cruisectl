//! The story that is open: when to ask for all of it, and its page.

use jiff::Timestamp;

use super::address::Address;
use super::dialogs::Dialog;
use super::menu::Menu;
use super::posts::ReportHours;
use super::start_agent::looks_at_gaps;
use super::{App, Effect, Engine, around};
use crate::domain::work::WorkId;
use crate::domain::{Content, StoryDetails, StoryKey, Unread, no_connection};
use crate::protocol::ToEngine;
use crate::ui::hits::Target;
use crate::ui::notices::{NO_PAGE_IN_DEMO, OPENS_LINK};
use crate::ui::screens::detail::{Detail, Link, Reading};
use crate::ui::text::clean;
use crate::ui::{ScreenId, browser};

impl App {
    /// The site of Jira, whose pages may be opened in the browser.
    #[must_use]
    pub fn with_site(self, site: Option<String>) -> Self {
        Self { site, ..self }
    }

    /// Call this after every change and at least once a second.
    pub fn on_tick(&mut self, now: Timestamp) -> Vec<Effect> {
        self.started.get_or_insert(now);
        self.front.messages.on_tick(now);
        self.drop_seen_news();
        self.scroll_at_edge(now);
        self.tell_new_commits();
        let kept = self.story_part().keep(now);
        let form = self.go_on_with_form();
        let offered = self.make_offer();
        let moved = self.agents.moves();
        let moved = self.dispatch(moved);
        let set_up = self.agent_part().go_on_after_setup();
        let asked = self.ask_engine(now);
        let seen = self.tell_seen();
        let on_screen = self.tell_on_screen();
        let told = self.tell_panes(now);
        let panes = self.keep_panes();
        let post = self.posts.keep(now, &mut around!(self));
        let file = self.open_found();
        let all = kept.into_iter().chain(post).chain(asked).chain(on_screen);
        let all = all.chain(form).chain(offered).chain(moved).chain(set_up);
        all.chain(told)
            .chain(panes)
            .chain(seen)
            .chain(file)
            .collect()
    }

    /// Call this before the program ends.
    pub fn on_end(&mut self) -> Vec<Effect> {
        self.end_drag();
        let panes = self.keep_panes();
        let post = self.posts.keep_now(&mut around!(self));
        let kept = self.story_part().keep_now().into_iter().chain(post);
        kept.chain(panes).chain(self.tell_seen()).collect()
    }

    /// Here and not with the answer of GitHub, since the way to the changes can lead
    /// through any command.
    fn tell_new_commits(&mut self) {
        let mut stories = self.stories_in_view().into_iter();
        if let Some(news) = stories.find_map(Detail::news) {
            self.front.messages.inform(&news);
        }
    }

    /// Call this before a key or the mouse changes anything. New commits come by themselves
    /// while nobody is there, so they only count as seen once the user does something. Nobody
    /// would hear of it without the engine.
    pub(super) fn note_seen(&mut self, now: Timestamp) {
        if self.front.engine != Engine::Connected || self.too_small.get() {
            return;
        }
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let others = self.panes.other_stories_in_view_mut();
        let stories = self.detail.iter_mut().chain(others);
        let seen = stories.filter_map(|detail| detail.sees(snapshot, now));
        self.seen_commits.extend(seen);
    }

    pub(super) fn tell_seen(&mut self) -> Vec<Effect> {
        let seen = self.seen_commits.drain(..);
        seen.map(|(pr, head)| Effect::Send(ToEngine::Seen { pr, head }))
            .collect()
    }

    fn ask_engine(&mut self, now: Timestamp) -> Vec<Effect> {
        if self.front.engine != Engine::Connected {
            return Vec::new();
        }
        let story = self.ask_for_story(now);
        // The form for an agent lies in front of every other one.
        let gaps = self.agent_part().ask_for_gaps(now);
        if gaps.is_some() {
            self.lose_other_looks(self.front.last_ask);
        }
        let look = gaps.or_else(|| {
            let looks = looks_at_gaps(&mut self.front);
            if looks.is_some_and(|looks| looks.awaited().is_some()) {
                // Another question would take the place of this one.
                return None;
            }
            match self.ask_for_form(now) {
                None if self.front.has_form() => None,
                // Nobody sees what is behind the page.
                None if self.on_top.is_some() => self.ask_for_page_on_top(now),
                None => self.ask_for_look(now),
                look => look,
            }
        });
        story.into_iter().chain(look).collect()
    }

    /// The engine answers only the last question about a story, so the next one waits for
    /// the answer. Whoever has waited longest comes first, or a slow answer for one story
    /// would keep the others from ever being read.
    fn ask_for_story(&mut self, now: Timestamp) -> Option<Effect> {
        let ask = self.front.last_ask + 1;
        let stories = self.stories_in_view();
        let mut readings = stories.iter().filter_map(|detail| detail.reading());
        if readings.any(Reading::is_waiting) {
            return None;
        }
        let stories = self.stories_in_view().into_iter();
        let readings = stories.filter_map(|detail| detail.reading_mut());
        let due = readings.filter(|reading| reading.is_due(now));
        let reading = due.min_by_key(|reading| reading.asked_at())?;
        let key = reading.key().clone();
        let known_comments = reading.ask(ask, now);
        self.front.last_ask = ask;
        self.panes.lose_hidden_questions();
        Some(Effect::Send(ToEngine::Details {
            ask,
            key,
            known_comments,
        }))
    }

    /// The open one first.
    fn stories_in_view(&mut self) -> Vec<&mut Detail> {
        let others = self.panes.other_stories_in_view_mut();
        self.detail.iter_mut().chain(others).collect()
    }

    /// What the user sees counts, so the screen behind a story waits. Several stories in view
    /// wait for each other's answer, but not for one that only updates what is there. Whoever
    /// has waited longest comes first, or a slow answer for one would keep the others from
    /// ever being read.
    fn ask_for_look(&mut self, now: Timestamp) -> Option<Effect> {
        let ask = self.front.last_ask + 1;
        let snapshot = self.snapshot.as_ref()?;
        let others = self.panes.other_stories_in_view_mut();
        let stories = self.detail.iter_mut().chain(others).map(|detail| {
            let wanted = detail.looks_at(snapshot);
            (detail.looks_mut(), wanted)
        });
        let mut views: Vec<_> = stories.collect();
        if views.is_empty() {
            let wanted = self.pages[self.open].screen.looks_at(snapshot);
            views.push((&mut self.looks, wanted));
        }
        let due = views
            .iter()
            .enumerate()
            .filter_map(|(index, (looks, wanted))| {
                let at = looks.due(wanted, now)?;
                Some((looks.asked_at(&at), index, at))
            });
        let (asked, index, at) = due.min_by_key(|(asked, ..)| *asked)?;
        if !views
            .iter()
            .all(|(looks, wanted)| looks.lets_in(wanted, asked))
        {
            return None;
        }
        let (looks, wanted) = &mut views[index];
        looks.ask(ask, at.clone(), wanted, now);
        self.front.last_ask = ask;
        self.lose_other_looks(ask);
        Some(Effect::Send(ToEngine::Look { ask, at }))
    }

    /// The engine answers only the last question, which has this number. Whatever else was
    /// asked for is asked for again once it shows.
    pub(super) fn lose_other_looks(&mut self, ask: u64) {
        let others = self.panes.other_stories_mut();
        let stories = self.detail.iter_mut().chain(others);
        let all = stories.map(Detail::looks_mut).chain([&mut self.looks]);
        for looks in all.filter(|looks| !looks.waits_for(ask)) {
            looks.forget_question();
        }
        if let Some(top) = self.on_top.as_mut() {
            top.lose_question_before(ask);
        }
        for form in self
            .deeds
            .forms(&mut self.front)
            .filter(|form| !form.looks.waits_for(ask))
        {
            form.looks.forget_question();
        }
    }

    /// The question may be from a story or from the screen behind it.
    pub(super) fn on_look(&mut self, ask: u64, answer: Result<Box<Content>, String>) {
        let answer = self.deed_part().take_look(ask, answer);
        let Some(answer) = answer.and_then(|answer| self.take_look_on_top(ask, answer)) else {
            return;
        };
        let others = self.panes.other_stories_mut();
        let asks = |detail: &&mut Detail| detail.looks().waits_for(ask);
        let asker = self.detail.iter_mut().chain(others).find(asks);
        let is_new = match asker {
            Some(detail) => detail.take_look(ask, answer),
            None => self.looks.answer(ask, answer),
        };
        ReportHours::of(&mut self.pages, &self.looks).follow_report(&self.time_zone);
        if is_new {
            self.last_click = None;
        }
    }

    /// Whether something from GitHub that is on the screen couldn't be read.
    pub(super) fn has_failed_look(&self) -> bool {
        let Some(snapshot) = &self.snapshot else {
            return false;
        };
        let has_failed = |detail: &Detail| detail.looks().has_failed(&detail.looks_at(snapshot));
        let others = self.panes.other_stories_in_view();
        let mut stories = self.detail.iter().chain(others).peekable();
        if stories.peek().is_some() {
            return stories.any(has_failed);
        }
        let page = self.pages.get(self.open);
        page.is_some_and(|page| self.looks.has_failed(&page.screen.looks_at(snapshot)))
    }

    pub(super) fn look_again(&mut self) -> Vec<Effect> {
        let text = match self.list_of_noticed() {
            // Both are on this computer.
            _ if self.on_top.is_some() => "Reading this page again.",
            Some(_) => "Reading the notes again.",
            None if self.is_on(ScreenId::Numbers) => "Reading the numbers again.",
            None if self.is_on(ScreenId::PutAside) => "Reading the saved work again.",
            None if self.is_on(ScreenId::Rules) => "Reading the rules again.",
            None => "Reading GitHub again.",
        };
        self.front.messages.inform(text);
        self.sync()
    }

    /// The engine tries a login anew that didn't work, so what failed is read
    /// again at once.
    pub(super) fn sync(&mut self) -> Vec<Effect> {
        self.looks.retry();
        if let Some(top) = &mut self.on_top {
            top.looks_mut().retry();
        }
        let others = self.panes.other_stories_mut();
        for detail in self.detail.iter_mut().chain(others) {
            detail.looks_mut().retry();
        }
        self.dispatch(vec![Effect::Send(ToEngine::Sync)])
    }

    /// Only the story that has asked with this number takes the answer.
    pub(super) fn on_details(
        &mut self,
        ask: u64,
        key: &StoryKey,
        answer: Result<Box<StoryDetails>, Unread>,
    ) {
        let others = self.panes.other_stories_mut();
        let mut stories = self.detail.iter_mut().chain(others);
        let waits = |x: &&mut Detail| x.reading().is_some_and(|x| x.waits_for(ask));
        if stories
            .find(waits)
            .is_some_and(|detail| detail.read(ask, key, answer))
        {
            self.last_click = None;
        }
    }

    /// The next tick asks for all of it.
    pub(super) fn read_again(&mut self) {
        let detail = self.detail.as_mut();
        let Some(reading) = detail.and_then(|detail| detail.reading_mut()) else {
            let text = "Only stories can be read again so far.";
            self.front.messages.inform(text);
            return;
        };
        if !self.front.finds_engine() {
            return;
        }
        reading.want_all();
        let key = clean(&reading.key().0);
        self.front.messages.inform(&format!("Reading {key} again."));
    }

    /// Jira may have something else by now, so the next tick asks for it, in whatever pane.
    /// Without a key nobody can tell which story it is, and all of them are asked for.
    pub(super) fn read_changed(&mut self, key: Option<&StoryKey>) {
        let others = self.panes.other_stories_and_ways_mut();
        let stories = self.way.stories_mut().chain(&mut self.detail).chain(others);
        let readings = stories.filter_map(|detail| detail.reading_mut());
        for reading in readings.filter(|reading| key.is_none_or(|key| reading.is_of(key))) {
            reading.want_newer();
        }
    }

    pub(super) fn open_page(&mut self) -> Vec<Effect> {
        if let Some((work, name)) = self.picture_at_cursor() {
            return self.to_open.open_picture(work, &name, &mut self.front);
        }
        let detail = self.detail.as_ref();
        let pr = detail.zip(self.snapshot.as_ref());
        if let Some((pr, has_changes)) = pr.and_then(|(detail, s)| detail.page(s)) {
            let (number, page) = (pr.id.number, browser::page_of_pr(pr, has_changes));
            return self.open_pull_request(number, page);
        }
        let Some(reading) = detail.and_then(|detail| detail.reading()) else {
            let text = "Only stories and pull requests can be opened so far.";
            self.front.messages.inform(text);
            return Vec::new();
        };
        let key = reading.key().clone();
        let url = reading.details().map(|details| details.url.clone());
        self.browse(&clean(&key.0), |site| match &url {
            Some(url) => browser::address(url, site),
            None => browser::page_of(&key, site),
        })
    }

    /// Opens the page of this story, if it is on the user's site.
    pub(super) fn browse(
        &mut self,
        key: &str,
        page: impl FnOnce(&str) -> Option<String>,
    ) -> Vec<Effect> {
        let Some(site) = self.jira_site().map(String::from) else {
            self.say_no_site();
            return Vec::new();
        };
        let Some(page) = page(&site) else {
            let text = format!("The page of {key} isn't on {site}, so it wasn't opened.");
            self.front.messages.fail(&text);
            return Vec::new();
        };
        self.front
            .messages
            .inform(&format!("Opening {key} in the browser."));
        vec![Effect::Browse(page)]
    }

    pub(super) fn open_pull_request(&mut self, number: u32, page: Option<String>) -> Vec<Effect> {
        if self.demo {
            self.front.messages.inform(NO_PAGE_IN_DEMO);
            return Vec::new();
        }
        let Some(page) = page else {
            let text = format!("The page of #{number} isn't on GitHub, so it wasn't opened.");
            self.front.messages.fail(&text);
            return Vec::new();
        };
        let text = format!("Opening #{number} in the browser.");
        self.front.messages.inform(&text);
        vec![Effect::Browse(page)]
    }

    fn say_no_site(&mut self) {
        let text = if self.demo {
            "The stories of the demo have no page.".into()
        } else {
            no_connection(self.service().name())
        };
        self.front.messages.inform(&text);
    }

    /// The links in the row with the cursor, each with its text.
    pub(super) fn links_at_cursor(&self) -> Option<Vec<(String, Link)>> {
        let detail = self.detail.as_ref();
        detail?.links(self.snapshot.as_ref()?)
    }

    /// What an agent has made, by its name.
    pub(super) fn picture_at_cursor(&self) -> Option<(WorkId, String)> {
        let mut links = self.links_at_cursor()?.into_iter();
        links.find_map(|(_, link)| match link {
            Link::Picture(work, name) => Some((work, name)),
            _ => None,
        })
    }

    pub(super) fn has_link_at_cursor(&self) -> bool {
        let found = self.links_at_cursor();
        found.is_some_and(|links| !links.is_empty())
    }

    /// Opens the link in the row with the cursor. With several, the user says
    /// which one.
    pub(super) fn open_links(&mut self) -> Vec<Effect> {
        let Some(links) = self.links_at_cursor() else {
            return Vec::new();
        };
        if let [(_, link)] = &links[..] {
            return self.open_link(link);
        }
        let entry = |(text, link): (String, Link)| {
            let text = match &link {
                Link::Web(address) if !text.contains(&clean(address)) => {
                    format!("{text} ({})", clean(address))
                }
                _ => text,
            };
            (text, Target::Link(link))
        };
        let entries = links.into_iter().map(entry).collect();
        let menu = Menu::new("Which link?", entries, self.subject());
        self.front.dialogs.extend(menu.map(Dialog::Menu));
        Vec::new()
    }

    /// Addresses come from outside, so only pages of Jira are opened.
    pub(super) fn open_link(&mut self, link: &Link) -> Vec<Effect> {
        if let Link::Step(cmd) = link {
            return self.run(*cmd);
        }
        if let Link::Part(part) = link {
            let both = self.detail.as_mut().zip(self.snapshot.as_ref());
            if let Some((detail, snapshot)) = both {
                detail.go_to_part(part, snapshot);
            }
            return Vec::new();
        }
        if let Link::Picture(work, name) = link {
            return self.to_open.open_picture(*work, name, &mut self.front);
        }
        if matches!(link, Link::Story(key) if self.open_linked(key)) {
            return Vec::new();
        }
        let Some(site) = self.jira_site().map(String::from) else {
            self.say_no_site();
            return Vec::new();
        };
        let page = match link {
            Link::Web(address) => browser::address(address, &site),
            Link::Story(key) => browser::page_of(key, &site),
            Link::Step(_) | Link::Part(_) | Link::Picture(..) => None,
        };
        let Some(page) = page else {
            let text = format!("This link isn't on {site}, so it wasn't opened.");
            self.front.messages.inform(&text);
            return Vec::new();
        };
        self.front.messages.inform(OPENS_LINK);
        vec![Effect::Browse(page)]
    }

    /// Shows where the picture is, so that the user can open it elsewhere.
    pub fn on_no_viewer(&mut self, path: &str) {
        self.front.messages.forget_news();
        self.front
            .dialogs
            .push_back(Dialog::Address(Address::of_picture(path, self.mouse)));
    }

    /// Shows the address, so that the user can take it elsewhere.
    pub fn on_no_browser(&mut self, address: &str) {
        // Such as that the page is opening.
        self.front.messages.forget_news();
        self.front
            .dialogs
            .push_back(Dialog::Address(Address::new(address, self.mouse)));
    }
}
