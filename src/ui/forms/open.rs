//! Opens a pull request in steps: the repo, the branch, and what it says.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::fields::{EDIT, Fields};
use super::start::list::{Entry, List};
use super::start::page::{LEAST_INSIDE, Page, draw_long_trouble, hint};
use super::{Form, FormStep, NO_REPO, Opened};
use crate::domain::pr_text::{text_without_keys, title_without_keys};
use crate::domain::{
    Content, Deed, NewPr, Pr, Repo, Snapshot, StoryKey, Subject, in_quotes, issues_in_branch,
};
use crate::ui::app::hints::Hint;
use crate::ui::screens::View;
use crate::ui::text::clean;

const BRANCH: &str = "Branch";
const TITLE: &str = "Title";
const INTO: &str = "Into";
const STATE: &str = "State";
const TEXT: &str = "Text";
const VERB: &str = "Open";
/// The first one is safer, because nobody gets a message then.
const STATES: [&str; 2] = ["Draft", "Ready for review"];

const NO_RIGHT: &str = "You may not open pull requests in any of your repos. Ask for write access.";
const NO_BRANCH: &str = "Type the name of a branch first.";
const NO_TITLE: &str = "Write a title first.";
const NO_BASE: &str = "Name the branch that it goes into first.";
const SAME_BRANCH: &str = "A branch can't go into itself. Name another one.";

/// For `:pr`, with the story that the user is on.
pub fn open(story: Option<&StoryKey>, s: &Snapshot) -> Result<Opened, String> {
    if s.repos.is_empty() {
        return Err(NO_REPO.into());
    }
    // Where nobody knows the right, GitHub decides.
    let may_open = |repo: &&Repo| repo.right.may_write() != Some(false);
    let repos: Vec<&Repo> = s.repos.iter().filter(may_open).collect();
    if repos.is_empty() {
        return Err(NO_RIGHT.into());
    }
    let story = story.and_then(|key| s.stories.iter().find(|story| story.key == *key));
    let mut form = OpenPrForm::new(&repos);
    if let Some(story) = story {
        form.story = Some((story.key.0.clone(), story.title.clone()));
    }
    let branch = story.and_then(|story| branch_of(&story.key, s));
    let known = branch.filter(|(repo, _)| repos.iter().any(|its| its.id == *repo));
    if let Some((repo, branch)) = known {
        form.take_repo(&repo);
        form.fields.set(BRANCH, &branch);
    } else if let [repo] = repos[..] {
        form.take_repo(&repo.id);
    }
    Ok(Opened::Form(Box::new(form)))
}

/// The branch with the newest run that names the story and has no pull request yet.
fn branch_of(key: &StoryKey, s: &Snapshot) -> Option<(String, String)> {
    let is_open = |repo: &str, branch: &str| {
        let is_its = |pr: &&Pr| pr.is_open() && pr.id.repo == repo && pr.branch == branch;
        s.prs.iter().any(|pr| is_its(&pr))
    };
    let runs = s.runs.iter().filter(|run| {
        names(&run.branch, &run.repo, key) && run.pr.is_none() && !is_open(&run.repo, &run.branch)
    });
    let newest = runs.max_by_key(|run| run.at)?;
    Some((newest.repo.clone(), newest.branch.clone()))
}

/// Whether the key stands in the name as a whole: `PAY-15` isn't in `PAY-151-limit`.
fn names(branch: &str, repo: &str, key: &StoryKey) -> bool {
    if key.issue().is_some() {
        let mut named = issues_in_branch(branch, repo).into_iter();
        return named.any(|(named, _)| named.0.eq_ignore_ascii_case(&key.0));
    }
    let (branch, key) = (branch.to_ascii_lowercase(), key.0.to_ascii_lowercase());
    branch.match_indices(&key).any(|(at, _)| {
        let is_free = |end: Option<char>| !end.is_some_and(char::is_alphanumeric);
        is_free(branch[..at].chars().next_back())
            && is_free(branch[at + key.len()..].chars().next())
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Repo,
    Branch,
    Texts,
}

#[derive(Debug)]
struct OpenPrForm {
    step: Step,
    repos: List,
    has_choice: bool,
    repo: Option<String>,
    /// Its key and its title.
    story: Option<(String, String)>,
    /// Those of the step for the branch or for the texts.
    fields: Fields,
    /// The branch that GitHub was asked about last.
    branch: Option<String>,
    /// What it said about that one.
    plan: Option<NewPr>,
    /// What the texts were filled in with, so that nobody is asked about a loss.
    proposed: Option<Deed>,
    /// What was typed before, until the branch is known.
    kept: Option<Deed>,
    problem: Option<String>,
}

impl OpenPrForm {
    fn new(repos: &[&Repo]) -> Self {
        let entries = repos.iter().map(|repo| Entry::new(&repo.id, &repo.id, ""));
        Self {
            step: Step::Repo,
            repos: List::new(entries.collect()),
            has_choice: repos.len() > 1,
            repo: None,
            story: None,
            fields: Fields::default(),
            branch: None,
            plan: None,
            proposed: None,
            kept: None,
            problem: None,
        }
    }

    fn take_repo(&mut self, id: &str) {
        self.repos.choose(id);
        self.repo = Some(id.into());
        self.ask_for_branch("");
    }

    fn ask_for_branch(&mut self, name: &str) {
        self.step = Step::Branch;
        self.fields = Fields::default().line(BRANCH, name);
        self.branch = None;
        self.plan = None;
        self.proposed = None;
    }

    fn go_on(&mut self) -> FormStep {
        match self.step {
            Step::Repo => {
                let chosen = self.repos.chosen().map(|entry| entry.id.clone());
                if let Some(id) = chosen {
                    self.take_repo(&id);
                }
                FormStep::Stay
            }
            Step::Branch => {
                let branch = self.fields.text(BRANCH).trim().to_string();
                let Some(repo) = self.repo.clone().filter(|_| !branch.is_empty()) else {
                    self.problem = Some(NO_BRANCH.into());
                    return FormStep::Stay;
                };
                self.branch = Some(branch.clone());
                self.plan = None;
                FormStep::Look(Subject::NewPr { repo, branch })
            }
            Step::Texts => self.send(),
        }
    }

    /// Why no pull request can be opened for this branch.
    fn refusal(&self) -> Option<String> {
        let plan = self.plan.as_ref()?;
        if let Some(pr) = &plan.existing {
            Some(format!("{pr} is open for this branch already."))
        } else if plan.head.is_none() {
            Some("This branch isn't on GitHub. Push it first.".into())
        } else {
            None
        }
    }

    fn deed(&self) -> Option<Deed> {
        if self.step != Step::Texts {
            return None;
        }
        Some(Deed::Open {
            repo: self.repo.clone()?,
            branch: self.branch.clone()?,
            base: self.fields.text(INTO).trim().into(),
            title: self.fields.text(TITLE).trim().into(),
            body: self.fields.text(TEXT).trim_end().into(),
            draft: self.fields.chosen(STATE) == Some(0),
        })
    }

    fn send(&mut self) -> FormStep {
        self.problem = self.refusal();
        let Some(deed) = self.deed().filter(|_| self.problem.is_none()) else {
            return FormStep::Stay;
        };
        if let Deed::Open {
            branch,
            base,
            title,
            ..
        } = &deed
        {
            let problem = if title.is_empty() {
                NO_TITLE
            } else if base.is_empty() {
                NO_BASE
            } else if base == branch {
                SAME_BRANCH
            } else {
                return FormStep::Send(Box::new(deed.into()));
            };
            self.problem = Some(problem.into());
        }
        FormStep::Stay
    }

    fn title_of_story(&self) -> Option<String> {
        let (key, title) = self.story.as_ref()?;
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(format!("{key} {title}"))
    }

    /// Fills in the texts once. Later answers only tell whether it still can be opened.
    fn show_texts(&mut self, plan: &NewPr) {
        let fill = |title: &str, base: &str, draft: bool, body: &str| {
            Fields::default()
                .line(TITLE, title)
                .line(INTO, base)
                .choice(STATE, STATES.into(), usize::from(!draft))
                .long(TEXT, body)
                .and_send()
        };
        // The first title can come from the only commit of the branch, which an agent in a
        // terminal wrote, and the text too.
        let untold = self.story.as_ref().filter(|_| plan.hides_key);
        let bare = |title: String| match untold {
            Some((key, _)) => title_without_keys(&title, key),
            None => title,
        };
        let titles = [Some(plan.title.clone()), self.title_of_story()];
        let mut titles = titles.into_iter().chain([self.branch.clone()]).flatten();
        let title =
            titles.find_map(|title| Some(bare(title)).filter(|bare| !bare.trim().is_empty()));
        let title = title.or_else(|| self.branch.clone()).unwrap_or_default();
        let body = match untold {
            Some((key, _)) => text_without_keys(&plan.body, key),
            None => plan.body.clone(),
        };
        self.step = Step::Texts;
        self.fields = fill(&title, &plan.base, true, &body);
        self.proposed = self.deed();
        if let Some(Deed::Open {
            base,
            title,
            body,
            draft,
            ..
        }) = self.kept.take()
        {
            self.fields = fill(&title, &base, draft, &body);
        }
    }

    fn go_back(&mut self) -> FormStep {
        match self.step {
            Step::Branch if self.has_choice => {
                self.step = Step::Repo;
                FormStep::Stay
            }
            // What was typed is asked for when the form closes.
            _ => FormStep::Close,
        }
    }

    fn about(&self) -> Vec<String> {
        let repo = self.repo.as_deref().map(clean).unwrap_or_default();
        match self.step {
            Step::Repo => vec!["Choose the repo.".into()],
            Step::Branch => vec![format!("In {repo}. The branch has to be on GitHub.")],
            Step::Texts => {
                let branch = self.branch.as_deref().map(in_quotes).unwrap_or_default();
                let head = self.plan.as_ref().and_then(|plan| plan.head.as_ref());
                let head = head.map(|head| format!(", now at {}", head.short()));
                let head = head.unwrap_or_default();
                vec![format!("In {repo}, from {branch}{head}.")]
            }
        }
    }

    fn hints(&self) -> Vec<Hint> {
        let next = hint("Enter", "Next", KeyCode::Enter);
        let send = self.fields.send_hint(VERB);
        let is_first = self.step != Step::Branch || !self.has_choice;
        let close = hint(
            "Esc",
            if is_first { "Cancel" } else { "Back" },
            KeyCode::Esc,
        );
        match self.step {
            Step::Repo | Step::Branch => vec![next, close],
            Step::Texts => {
                let fields = self.fields.hints().into_iter();
                send.into_iter().chain(fields).chain([close]).collect()
            }
        }
    }

    fn look(&self) -> Option<Subject> {
        let (repo, branch) = (self.repo.clone()?, self.branch.clone()?);
        Some(Subject::NewPr { repo, branch })
    }
}

impl Form for OpenPrForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let refusal = self.refusal();
        let page = Page {
            title: "Open a pull request",
            about: &self.about(),
            least_inside: LEAST_INSIDE,
            problem: self.problem.as_deref().or(refusal.as_deref()),
            send: self.fields.send_row(VERB),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        if self.step == Step::Repo {
            self.repos.draw(frame, inside, view);
            return;
        }
        self.fields.draw(frame, inside, view);
        if let Some(at) = self.look().filter(|_| self.step == Step::Branch) {
            draw_long_trouble(frame, inside, &at, view);
        }
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        self.fields.sends(key)
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = None;
        if key.code == KeyCode::Esc {
            return self.go_back();
        }
        match self.step {
            Step::Repo | Step::Branch if key.code == KeyCode::Enter => return self.go_on(),
            Step::Repo => self.repos.on_key(key),
            Step::Texts if self.fields.sends(key) => return self.send(),
            Step::Branch | Step::Texts => {
                if let Some(text) = self.fields.to_edit().filter(|_| key == EDIT) {
                    return FormStep::Edit(text);
                }
                self.fields.on_key(key);
            }
        }
        FormStep::Stay
    }

    fn on_choice(&mut self, id: &str, _: bool) -> FormStep {
        self.problem = None;
        if self.step != Step::Repo {
            self.fields.on_choice(id);
        } else if self.repos.choose(id) {
            return self.go_on();
        }
        FormStep::Stay
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        match self.step {
            Step::Repo => self.repos.on_point(text, limit, column),
            _ => self.fields.on_point(text, limit, column),
        }
    }

    fn fields(&mut self) -> Option<&mut Fields> {
        (self.step != Step::Repo).then_some(&mut self.fields)
    }

    fn on_paste(&mut self, text: &str) {
        match self.step {
            Step::Repo => self.repos.on_paste(text),
            _ => self.fields.on_paste(text),
        }
    }

    fn on_text(&mut self, text: String) {
        self.fields.edited(text);
    }

    fn on_look(&mut self, content: &Content) {
        let Content::NewPr(plan) = content else {
            return;
        };
        self.plan = Some(plan.clone());
        let can_send = self.refusal().is_none();
        if self.step == Step::Texts {
            self.fields.let_send(can_send);
        } else if self.step == Step::Branch && can_send {
            self.show_texts(plan);
        }
    }

    fn holds(&self) -> Option<Deed> {
        // One that is kept and not shown yet would be lost too.
        let deed = self.deed().or_else(|| self.kept.clone())?;
        let is_changed = Some(&deed) != self.proposed.as_ref();
        (is_changed && deed.has_text()).then_some(deed)
    }

    /// Goes on with the branch for which it was written.
    fn on_kept(&mut self, deed: &Deed) -> bool {
        let Deed::Open { repo, branch, .. } = deed else {
            return false;
        };
        let typed = self.fields.text(BRANCH);
        let is_same = typed.is_empty() || typed == branch;
        let is_ours = is_same && self.repo.as_ref().is_none_or(|its| its == repo);
        if is_ours && (self.repo.is_some() || self.repos.choose(repo)) {
            self.take_repo(repo);
            self.fields.set(BRANCH, branch);
            self.kept = Some(deed.clone());
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_names_a_story_only_as_a_whole() {
        let is_in = |branch: &str, story: &str| names(branch, "shop/pay", &StoryKey(story.into()));
        for (branch, story) in [
            ("feat/pay-15-limit", "PAY-15"),
            ("feat/15-limit", "shop/pay#15"),
            ("feat/15-limit", "Shop/Pay#15"),
            ("feat/shop.web_15-limit", "shop/web#15"),
        ] {
            assert!(is_in(branch, story), "{branch} {story}");
        }
        for (branch, story) in [
            ("feat/pay-151-limit", "PAY-15"),
            ("feat/151-limit", "shop/pay#15"),
            ("feat/15-limit", "shop/web#15"),
            ("feat/shop.web_15-limit", "shop/pay#15"),
        ] {
            assert!(!is_in(branch, story), "{branch} {story}");
        }
    }
}
