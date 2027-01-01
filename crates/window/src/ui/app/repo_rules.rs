//! What the user does with the rules that an AI suggests for a repo.

use uuid::Uuid;

use super::{App, Effect};
use crate::domain::{AiRequest, Subject};
use crate::ui::Cmd;
use crate::ui::browser;
use crate::ui::notices::{NO_PAGE_IN_DEMO, OPENS_PAGE};
use crate::ui::screens::rules::{RuleWish, RulesScreen};

const GOES_DOWN: &str = "It goes to “Declined”, further down. Press {stop} there to take it back.";
const GOES_AWAY: &str = "The newest answer lacks it, so it goes away. An AI can suggest it again.";
const NO_SUGGESTION: &str = "Go to a suggestion first.";
const NO_COMMENT: &str = "Go to a comment first. Press {open} on a suggestion to see them.";

impl App {
    /// The rules, if nothing lies on top of them.
    pub(super) fn open_rules(&self) -> Option<&RulesScreen> {
        self.screen_in_sight()?.rules()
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
            return self.story_part().stop_ai(id);
        }
        let (id, agreed) = (Uuid::new_v4(), None);
        let account = self.account();
        self.send_to_ai(account, AiRequest::Rules { id, repo, agreed })
    }

    fn rules_under_way(&self, of: &str) -> Option<Uuid> {
        let ai = &self.new_stories.ai;
        ai.under_way(self.snapshot.as_ref(), |wanted| match wanted {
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
        let effects = self.story_part().ask_about_said(at, request, "The rule");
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
            self.front.messages.inform(NO_PAGE_IN_DEMO);
            return Vec::new();
        }
        let Some(page) = link.and_then(browser::page_on_github) else {
            self.front
                .messages
                .inform("The page of this pull request isn't known.");
            return Vec::new();
        };
        self.front.messages.inform(OPENS_PAGE);
        vec![Effect::Browse(page)]
    }

    /// What the key does that asks an AI for rules, or stops it.
    pub(super) fn name_of_asking_for_rules(&self) -> Option<&'static str> {
        let at_work = self.rules_under_way(&self.open_rules()?.repo()?);
        Some(if at_work.is_some() {
            "Stop the AI"
        } else {
            "Ask an AI"
        })
    }
}
