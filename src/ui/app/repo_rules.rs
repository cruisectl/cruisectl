//! What the user does with the rules that an AI suggests for a repo.

use uuid::Uuid;

use super::{App, Effect};
use crate::domain::{AiRequest, Subject};
use crate::ui::Cmd;
use crate::ui::browser;
use crate::ui::screens::rules::{RuleWish, RulesScreen};

const GOES_DOWN: &str = "It goes to “Declined”, further down. Press {stop} there to take it back.";
const GOES_AWAY: &str = "The newest answer lacks it, so it goes away. An AI can suggest it again.";
const NO_SUGGESTION: &str = "Go to a suggestion first.";
const NO_COMMENT: &str = "Go to a comment first. Press {open} on a suggestion to see them.";

impl App {
    /// The rules, if nothing lies on top of them.
    pub(super) fn open_rules(&self) -> Option<&RulesScreen> {
        if self.detail.is_some() || self.is_covered() {
            return None;
        }
        self.pages.get(self.open)?.screen.rules()
    }

    /// `None` if the command isn't for the rules, or if the screen can do it by itself.
    pub(super) fn run_on_rules(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let screen = self.open_rules()?;
        match cmd {
            Cmd::Rerun => {
                let repo = screen.repo()?;
                Some(self.look_for_rules(repo))
            }
            Cmd::Stop => {
                let wish = screen.repo().zip(screen.wish());
                Some(self.decide_about_rule(wish))
            }
            Cmd::Browser => {
                let (is_comment, link) = (screen.is_on_comment(), screen.link());
                Some(self.open_commented_pr(is_comment, link.as_deref()))
            }
            _ => None,
        }
    }

    /// The same key again stops it.
    fn look_for_rules(&mut self, repo: String) -> Vec<Effect> {
        if let Some(id) = self.rules_under_way(&repo) {
            return self.stop_ai(id);
        }
        let (id, agreed) = (Uuid::new_v4(), None);
        let account = self.account();
        self.send_to_ai(account, AiRequest::Rules { id, repo, agreed })
    }

    fn rules_under_way(&self, of: &str) -> Option<Uuid> {
        self.request_under_way(|wanted| match wanted {
            AiRequest::Rules { id, repo, .. } if repo == of => Some(*id),
            _ => None,
        })
    }

    fn decide_about_rule(&mut self, wish: Option<(String, RuleWish)>) -> Vec<Effect> {
        let Some((repo, wish)) = wish else {
            self.front.messages.inform(NO_SUGGESTION);
            return Vec::new();
        };
        let at = Subject::Rules(repo.clone());
        let (request, where_to) = match wish {
            RuleWish::Decline(rule) => (AiRequest::DeclineRule { repo, rule }, Some(GOES_DOWN)),
            RuleWish::TakeBack { rule, comes_back } => {
                let where_to = (!comes_back).then_some(GOES_AWAY);
                (AiRequest::TakeBackRule { repo, rule }, where_to)
            }
        };
        let effects = self.ask_about_said(at, request, "The rule");
        if let Some(text) = where_to.filter(|_| !effects.is_empty()) {
            let text = self.with_keys(text.into());
            self.front.messages.inform(&text);
        }
        effects
    }

    /// Only a page of GitHub is opened, wherever the address comes from.
    fn open_commented_pr(&mut self, is_comment: bool, link: Option<&str>) -> Vec<Effect> {
        if !is_comment {
            let text = self.with_keys(NO_COMMENT.into());
            self.front.messages.inform(&text);
            return Vec::new();
        }
        if self.demo {
            self.front
                .messages
                .inform("The pull requests of the demo have no page.");
            return Vec::new();
        }
        let Some(page) = link.and_then(browser::page_on_github) else {
            self.front
                .messages
                .inform("The page of this pull request isn't known.");
            return Vec::new();
        };
        self.front
            .messages
            .inform("Opening the page in the browser.");
        vec![Effect::Browse(page)]
    }

    pub(super) fn name_in_rules(&self, cmd: Cmd) -> Option<&'static str> {
        let screen = self.open_rules()?;
        if cmd != Cmd::Rerun {
            return screen.name_of(cmd);
        }
        let at_work = self.rules_under_way(&screen.repo()?);
        Some(if at_work.is_some() {
            "Stop the AI"
        } else {
            "Ask an AI"
        })
    }

    /// Why the command has no use here.
    pub(super) fn not_in_rules(&self, cmd: Cmd) -> Option<&'static str> {
        self.open_rules()?;
        Some(match cmd {
            Cmd::Rerun | Cmd::Reload => "go to a repo first",
            Cmd::Stop => "go to a suggestion first",
            Cmd::Copy => "nothing here is to copy",
            Cmd::Browser => "go to a comment first",
            _ => return None,
        })
    }
}
