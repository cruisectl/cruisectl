//! What goes away when the data is of another Jira account.

use super::App;
use super::news::News;
use super::posts::ReportHours;
use crate::domain::{JiraAccount, StoryService};

const STORY_CLOSED: &str = "The Jira account changed, so the open story is closed.";

impl App {
    /// Nothing of the old account may be shown or sent any more. The new one can
    /// have stories with the same keys.
    pub(super) fn forget_account(&mut self) {
        // Even the same key would be another story.
        self.hits.clear();
        self.last_click = None;
        self.undo = None;
        self.front.messages.engine = News::default();
        for page in &mut self.pages {
            page.screen.forget_items();
        }
        for sent in &mut self.sent {
            sent.forget_account();
        }
        self.agent_part().close_form();
        self.front.dialogs.retain(|dialog| !dialog.is_about_story());
        self.forget_reports();
        self.slides().forget();
        ReportHours::of(&mut self.pages, &self.looks).forget(&mut self.front);
        self.offers.retain(|offer| !offer.is_about_story());
        self.way.forget_stories();
        if let Some(detail) = &mut self.detail {
            detail.need_round = None;
        }
        let detail = self.detail.as_ref();
        if detail.is_some_and(|detail| detail.reading().is_some()) {
            self.close_detail(&self.says(STORY_CLOSED));
            self.follow_story();
        }
        self.forget_shelved_stories();
    }

    fn forget_shelved_stories(&mut self) {
        let stories = self.panes.stories.iter_mut();
        let mut closed = Vec::new();
        for (pane, shelved) in stories {
            shelved.way.clear();
            shelved.detail.need_round = None;
            if shelved.detail.reading().is_some() {
                closed.push(*pane);
            }
        }
        if !closed.is_empty() {
            self.front.messages.inform(&self.says(STORY_CLOSED));
        }
        for pane in closed {
            self.panes.leave(pane);
        }
    }

    /// Whose data the user sees.
    pub(super) fn account(&self) -> Option<JiraAccount> {
        self.snapshot.as_ref()?.account.clone()
    }

    /// Where the stories are, as far as it is known.
    pub(super) fn service(&self) -> StoryService {
        let snapshot = self.snapshot.as_ref();
        snapshot.map(|s| s.service).unwrap_or_default()
    }

    /// One of our own texts about Jira, for the service that has the stories.
    pub(super) fn says(&self, text: &'static str) -> String {
        self.service().says(text)
    }

    /// The site of the data, or else the one in the settings.
    pub(super) fn jira_site(&self) -> Option<&str> {
        let account = self.snapshot.as_ref().and_then(|s| s.account.as_ref());
        let site = account.map(|account| &account.site);
        site.or(self.site.as_ref()).map(String::as_str)
    }
}
