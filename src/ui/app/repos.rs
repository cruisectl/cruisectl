//! The commands for the check of the repos.

use super::{App, Effect};
use crate::domain::Subject;
use crate::domain::repo_check::RepoRequest;
use crate::protocol::{ActionOutcome, ToEngine};
use crate::ui::Cmd;
use crate::ui::browser;
use crate::ui::screens::repos::ReposScreen;

/// What the engine hasn't answered, with the number of the question and the name of the repo.
#[derive(Debug, Default)]
pub(super) struct ReposAsked(Vec<(u64, String)>);

impl App {
    /// The check of the repos, if nothing lies on top of it.
    pub(super) fn open_repos(&self) -> Option<&ReposScreen> {
        if self.detail.is_some() || self.is_covered() {
            return None;
        }
        self.pages.get(self.open)?.screen.repos()
    }

    /// `None` if the command isn't for a repo, or if the screen can do it by itself.
    pub(super) fn run_on_repos(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let screen = self.open_repos()?;
        if cmd == Cmd::Browser {
            let link = screen.link();
            return Some(self.open_repo(link.as_deref()));
        }
        Some(match screen.request(cmd)? {
            Ok(request) => self.ask_about_repo(request),
            Err(why) => {
                self.front.messages.inform(&why);
                Vec::new()
            }
        })
    }

    fn ask_about_repo(&mut self, request: RepoRequest) -> Vec<Effect> {
        if !self.front.finds_engine() {
            return Vec::new();
        }
        let (RepoRequest::RunTests(repo)
        | RepoRequest::StopTests(repo)
        | RepoRequest::LookAgain(repo)) = &request;
        self.last_id += 1;
        self.repos.0.push((self.last_id, repo.clone()));
        let id = self.last_id;
        vec![Effect::Send(ToEngine::Repo { id, request })]
    }

    pub(super) fn on_repo_outcome(&mut self, id: u64, outcome: ActionOutcome) {
        let Some(index) = self.repos.0.iter().position(|(asked, _)| *asked == id) else {
            return self.on_deed_outcome(id, outcome);
        };
        let (_, repo) = self.repos.0.remove(index);
        match outcome {
            ActionOutcome::Done(text) => self.front.messages.inform(&text),
            ActionOutcome::Failed(text) | ActionOutcome::Busy(text) => {
                self.front.messages.fail(&text);
            }
            // The engine asks nothing back about a repo.
            _ => {}
        }
        self.looks.read_again(&Subject::Repo(repo));
    }

    /// The address comes from the settings, so only a page of GitHub is opened.
    fn open_repo(&mut self, link: Option<&str>) -> Vec<Effect> {
        if self.demo {
            self.front
                .messages
                .inform("The repos of the demo have no page.");
            return Vec::new();
        }
        let Some(page) = link.and_then(browser::page_on_github) else {
            self.front
                .messages
                .inform("The page of this repo isn't known yet.");
            return Vec::new();
        };
        self.front
            .messages
            .inform("Opening the page in the browser.");
        vec![Effect::Browse(page)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ItemRef;
    use crate::domain::fixtures::{key, snapshot, story};
    use crate::protocol::ToUi;
    use crate::ui::ScreenId;
    use crate::ui::keymap::KeyMap;

    /// Such as a pull request that was just made. The keys belong to what lies on top.
    #[test]
    fn a_story_that_opens_over_the_repos_takes_their_keys() {
        let mut app = App::new(KeyMap::default());
        let mut with_story = snapshot();
        with_story.stories = vec![story("PAY-1")];
        app.on_message(ToUi::Snapshot(Box::new(with_story)));
        app.show(ScreenId::Repos);
        assert!(app.open_repos().is_some());
        assert!(app.open_item(&ItemRef::Story(key("PAY-1"))));
        assert!(app.open_repos().is_none());
    }
}
