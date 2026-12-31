//! The form before an agent starts: where it works, what the user tells it, and all that
//! it gets besides. It knows what was chosen and says what a key asks for.

mod allow;
mod draw;
mod local;
mod notes;
mod reader;
mod suggested;
mod told;

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub(in crate::ui) use self::draw::draw_waiting;
use self::reader::Reader;
use self::suggested::SetupChoice;
pub(in crate::ui) use self::told::Told;
use super::post::Area;
use super::words::how_tests_ended;
use crate::clean::in_one_line;
use crate::domain::work::{CLOSED_SOCKETS, HandOver, OwnWords, SeenTests, TestsEnd};
use crate::domain::{
    Action, AgentKind, AgentOffer, AgentRepo, AgentStart, AgentYes, RepoChecks, Snapshot, Story,
};
use crate::ui::forms::fields::types_beside;
use crate::ui::text::fit;

const UNKNOWN_LOGIN: &str = "It isn't known yet who is logged in to GitHub, and it would act there \
    for you. This goes on after the next sync.";
const OTHER_LOGIN: &str = "You are logged in to GitHub as somebody else now. Look at it again \
    first.";
const OTHER_QUESTION: &str = "Nothing was changed, because your settings or your programs are \
    different now. This is how it is.";
const START_FRESH: &str = "Start with a fresh Git folder (Ctrl+f)? The old one is kept, with all \
    that is in it. The branch and the files stay as they are.";

/// The exit code of a shell that can't find a program.
const NO_PROGRAM: i32 = 127;
/// Names in the reason for a failed setup.
const MOST_BLOCKED: usize = 3;
/// Letters of the command there. The form shows all of it.
const LONGEST_COMMAND: usize = 40;

/// What a key asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui) enum AgentWish {
    Nothing,
    Start,
    /// The same, after a yes to a fresh Git folder for this reason.
    StartFresh(String),
    /// Lets an agent see the code of the chosen repo from now on.
    Allow(Box<AgentYes>),
    /// Writes what the agent is told in the user's editor.
    Edit,
    /// Puts the command for the login into the clipboard.
    Copy(String),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Repo,
    Agent,
    /// Whether it works in a terminal or by itself, and then whether checks are planned.
    How,
    /// The setup that the repo suggests.
    Setup,
    Move,
    /// What the user tells the agent.
    Told,
    /// What it gets besides. It can only be read.
    Task,
    /// Starts it, for terminals that keep `Ctrl+s` for themselves.
    Send,
}

/// Where the story can go once its agent has started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ui) struct WayToWork {
    pub action: Action,
    /// The names of the columns.
    pub from: String,
    pub to: String,
}

#[derive(Debug)]
pub(in crate::ui) struct AgentSheet {
    offer: AgentOffer,
    /// The places of the chosen ones.
    repo: usize,
    agent: usize,
    /// The place among those that could be allowed in this repo, from 1 on. 0 is none.
    to_allow: usize,
    /// Whether the agent works by itself.
    is_alone: bool,
    /// What they want with the setup that this repo suggests.
    setup: SetupChoice,
    /// Whether agents agree first on how to check this story, if the user has chosen that. Else
    /// it is as the settings say.
    checks: Option<bool>,
    /// The name of the login on GitHub.
    me: Option<String>,
    way: Option<WayToWork>,
    is_moved: bool,
    /// Its column, if somebody else has moved it while the form was open.
    moved_to: Option<String>,
    /// Why it stays in the backlog, if it is there.
    rests: Option<&'static str>,
    told: Told,
    task: Reader,
    focus: Row,
    /// Why the last thing didn't work.
    problem: Option<Problem>,
    /// Whether the window has no room for all that the user agrees to.
    is_cut: Cell<bool>,
    /// Whether somebody has typed on the last row, see [`types_beside`].
    is_typed_beside: bool,
    /// The warning that the user has said yes to, where agents start without our sandbox.
    agreed: Option<String>,
}

#[derive(Debug)]
struct Command {
    text: String,
    /// What the agent needs, as in [`AgentNote::needs`].
    gets: Option<String>,
}

#[derive(Debug)]
struct Problem {
    why: String,
    /// What the user has to run in a terminal first.
    command: Option<Command>,
    /// Why the agent needs a fresh Git folder, exactly as the engine has said it. So the yes
    /// is only for this.
    fresh: Option<String>,
    /// What there is to know besides.
    more: String,
    /// What a setup wrote. It stands where the task is otherwise.
    written: Option<Reader>,
}

impl WayToWork {
    /// `None` if somebody works on the story already, or if nobody knows where such stories
    /// belong.
    pub fn of(story: &Story, s: &Snapshot) -> Option<Self> {
        let (from, to) = (s.column_of(story)?, s.column_of_work()?);
        let column = s.columns.get(to)?;
        let status = column.statuses.first()?;
        let is_before = from < to && !s.is_in_backlog(story);
        is_before.then(|| Self {
            action: Action::move_story(story.key.clone(), status.clone()),
            from: s.columns[from].name.clone(),
            to: column.name.clone(),
        })
    }
}

/// Why a story of the backlog stays there: nobody works on it before the team has planned it.
/// `None` if it isn't there.
pub(in crate::ui) fn why_it_rests(story: &Story, s: &Snapshot) -> Option<&'static str> {
    let why = if s.board.has_sprints() {
        "because it is in no sprint"
    } else {
        "until you move it to the board"
    };
    s.is_in_backlog(story).then_some(why)
}

impl AgentSheet {
    /// `told` is what the user wrote before, if they did.
    pub fn new(offer: AgentOffer, way: Option<WayToWork>, told: Option<Told>) -> Self {
        let mut told = told.unwrap_or_else(|| Told::new(offer.instructions.clone()));
        // They can have written it for an agent that works by itself, and would miss it here.
        told.go_to(false);
        let mut sheet = Self {
            repo: 0,
            agent: 0,
            to_allow: 0,
            is_alone: false,
            setup: SetupChoice::default(),
            checks: None,
            me: None,
            is_moved: way.is_some(),
            moved_to: None,
            rests: None,
            way,
            told,
            task: Reader::new(offer.task.clone()),
            focus: Row::Told,
            problem: None,
            is_cut: Cell::new(false),
            is_typed_beside: false,
            agreed: None,
            offer,
        };
        if sheet.repos() > 1 {
            sheet.focus = Row::Repo;
        }
        sheet.keep_focus();
        sheet
    }

    /// Whoever works by itself acts for this login.
    #[must_use]
    pub fn acting_as(self, me: Option<String>) -> Self {
        Self { me, ..self }
    }

    /// This is why the story stays in the backlog.
    #[must_use]
    pub fn resting(self, rests: Option<&'static str>) -> Self {
        Self { rests, ..self }
    }

    /// Something isn't as the user saw it. What they wrote and chose stays as far as it is
    /// still there.
    pub fn changed(&mut self, offer: AgentOffer) {
        let why = if self.is_asking() {
            OTHER_QUESTION.into()
        } else {
            let what = self.changes(&offer);
            format!(
                "Nothing has started, because {what} changed meanwhile. Look at it again first."
            )
        };
        self.take(offer);
        self.say_problem(&why);
    }

    /// Goes on with this offer.
    fn take(&mut self, offer: AgentOffer) {
        let (repo, agent) = (
            self.repo().map(|repo| repo.name.clone()),
            self.agent().map(|agent| agent.id.clone()),
        );
        let place = |repo: &String| offer.repos.iter().position(|other| other.name == *repo);
        self.repo = repo.as_ref().and_then(place).unwrap_or(0);
        self.agent = offer.repos.get(self.repo).map_or(0, |repo| {
            let found = |id: &String| repo.agents.iter().position(|other| other.id == *id);
            agent.as_ref().and_then(found).unwrap_or(0)
        });
        let is_new = offer.task != self.offer.task;
        self.task = Reader::new(offer.task.clone());
        if is_new {
            // Nobody should have to look for what they are told to look at.
            self.task.toggle();
        }
        self.is_alone &= offer.by_itself.is_some();
        self.offer = offer;
        // It can be another command by now.
        self.setup = SetupChoice::default();
        self.to_allow = 0;
        self.keep_focus();
    }

    fn changes(&self, now: &AgentOffer) -> String {
        let repo = self.repo().map(|repo| &repo.name);
        let other = repo.and_then(|name| now.repo(name));
        let has_repo = other.is_some();
        let is_same_branch = other.map(|repo| &repo.branch) == self.repo().map(|repo| &repo.branch);
        // The settings can have what the user said yes to, though nothing has started.
        let is_same_setup = other.is_some_and(|repo| repo.prepare == self.preparing());
        let agent = self.agent();
        let is_same_agent = other.zip(agent).and_then(|(repo, x)| repo.agent(&x.id)) == agent;
        let what = [
            (now.task != self.offer.task, "the story"),
            (!has_repo, "the repos in your settings"),
            (has_repo && !is_same_branch, "the branch"),
            (has_repo && !is_same_agent, "the agent in your settings"),
            (has_repo && !is_same_setup, "the setup or a copied file"),
        ];
        let what: Vec<_> = what.iter().filter(|(is_new, _)| *is_new).collect();
        match &what[..] {
            [] => "something".into(),
            all => {
                let names: Vec<_> = all.iter().map(|(_, name)| *name).collect();
                names.join(" and ")
            }
        }
    }

    /// The text for the agent as it works now.
    pub fn told(&self) -> &str {
        self.told.area(self.is_alone).text()
    }

    /// All that the user has written, for the next time.
    pub fn into_told(self) -> Told {
        self.told
    }

    /// The text from the editor.
    pub fn edited(&mut self, text: String) {
        *self.told.area_mut(self.is_alone) = Area::new(text);
        self.focus = Row::Told;
        self.settle();
    }

    pub fn say_problem(&mut self, why: &str) {
        self.problem = Some(Problem {
            why: why.into(),
            command: None,
            fresh: None,
            more: String::new(),
            written: None,
        });
    }

    /// The user has to run this first.
    pub fn say_login(&mut self, why: &str, command: String, notes: &[String]) {
        let agent = self.agent();
        let note = agent.and_then(|agent| self.offer.note(&agent.id, agent.model.as_deref()));
        let gets = note.and_then(|note| note.needs.clone());
        self.problem = Some(Problem {
            why: format!("{why} Run this in a terminal, then start the agent again:"),
            command: Some(Command {
                text: command,
                gets,
            }),
            fresh: None,
            more: notes.join(" "),
            written: None,
        });
    }

    /// The agent only starts if the user agrees to a fresh Git folder. `instead` is what else
    /// they can do.
    pub fn say_fresh(&mut self, why: String, instead: String) {
        self.problem = Some(Problem {
            why: format!("{why} {START_FRESH}"),
            command: None,
            fresh: Some(why),
            more: instead,
            written: None,
        });
        self.keep_focus();
    }

    /// The setup didn't work, so the user has to see what it wrote.
    pub fn say_unprepared(&mut self, run: &SeenTests, lost: Option<&str>, notes: &[String]) {
        let is_empty = run.output.trim().is_empty();
        let mut why = unprepared(run);
        // Nothing else tells the user, and the rest may be cut.
        if let Some(lost) = lost {
            why = format!("{lost} {why}");
        }
        if is_empty {
            why.push_str(" It wrote nothing.");
        }
        self.problem = Some(Problem {
            why,
            command: None,
            fresh: None,
            more: notes.join(" "),
            written: (!is_empty).then(|| Reader::at_end(run.output.clone())),
        });
        if !is_empty {
            self.focus = Row::Task;
        }
    }

    /// Whether what a setup wrote is shown.
    fn has_written(&self) -> bool {
        self.problem.as_ref().is_some_and(|x| x.written.is_some())
    }

    /// The text below the instructions.
    fn reader(&self) -> &Reader {
        let written = self.problem.as_ref().and_then(|x| x.written.as_ref());
        written.unwrap_or(&self.task)
    }

    fn reader_mut(&mut self) -> &mut Reader {
        let written = self.problem.as_mut().and_then(|x| x.written.as_mut());
        written.unwrap_or(&mut self.task)
    }

    /// The name of the chosen repo.
    pub fn repo_name(&self) -> Option<&str> {
        self.repo().map(|repo| &*repo.name)
    }

    /// How long the setup may take, if there is one.
    pub fn setup_minutes(&self) -> Option<u32> {
        let prepare = self.preparing();
        prepare.setup.map(|_| prepare.minutes)
    }

    /// The user goes on, so a problem is old. Only a command is still needed.
    fn settle(&mut self) {
        self.problem.take_if(|problem| problem.command.is_none());
    }

    /// The story may have been moved since the form was opened. Then this is its `way` now,
    /// its column, and why it `rests` in the backlog.
    pub fn follow(
        &mut self,
        way: Option<WayToWork>,
        column: Option<&str>,
        rests: Option<&'static str>,
    ) {
        let has_left = self.rests.is_some() && rests.is_none();
        self.rests = rests;
        if self.way.is_some() {
            self.way = way;
        } else if self.moved_to.is_none() && !has_left {
            return;
        }
        self.moved_to = column.filter(|_| self.way.is_none()).map(Into::into);
        self.keep_focus();
    }

    /// The row with the keys may be gone. Those for a start go to what the user can still write.
    fn keep_focus(&mut self) {
        if !self.rows().contains(&self.focus) {
            self.focus = match () {
                () if self.is_asking() => Row::Agent,
                // A key there would answer the question about the Git folder with a change.
                () if self.is_asked() => Row::Task,
                () => Row::Told,
            };
        }
    }

    /// This is the name of the login on GitHub now, and whether it is somebody else than before.
    pub fn follow_login(&mut self, me: Option<String>, is_other: bool) {
        self.me = me;
        self.keep_focus();
        if !self.is_alone {
            return;
        }
        self.settle();
        if is_other {
            self.say_problem(OTHER_LOGIN);
        }
    }

    /// Whether the agent that the user has chosen works by itself.
    pub fn is_by_itself(&self) -> bool {
        self.is_alone
    }

    /// Where the story goes afterwards, if the user wants that.
    pub fn way(&self) -> Option<&WayToWork> {
        self.way.as_ref().filter(|_| self.is_moved)
    }

    /// What the user agrees to, or why that isn't possible. `fresh` is why the agent gets a
    /// fresh Git folder, if they agree to that too.
    pub fn start(&self, fresh: Option<String>) -> Result<AgentStart, String> {
        if let Some(why) = self.why_not() {
            return Err(why.into());
        }
        let both = self.repo().zip(self.agent());
        let (repo, agent) = both.ok_or("There is nothing to start.")?;
        Ok(AgentStart {
            story: self.offer.story.clone(),
            repo: repo.name.clone(),
            agent: agent.id.clone(),
            model: agent.model.clone(),
            branch: repo.branch.clone()?,
            instructions: self.told().into(),
            task: self.offer.task.clone(),
            prepare: self.preparing(),
            setup: self.setup_answer(),
            fresh,
            without_sandbox: self.agreed.clone(),
        })
    }

    /// From now on, the start says that the user has agreed to this warning.
    pub fn agree_to(&mut self, warning: String) {
        self.agreed = Some(warning);
    }

    /// The same for an agent that works by itself. The caller adds the accounts.
    pub fn hand_over(&self) -> Result<HandOver, String> {
        if let Some(why) = self.why_not() {
            return Err(why.into());
        }
        let both = self.repo().zip(self.agent());
        let (repo, agent) = both.ok_or("There is nothing to start.")?;
        let alone = agent.by_itself.clone()?;
        let words = OwnWords::of(self.told())?;
        Ok(HandOver {
            story: self.offer.story.clone(),
            account: None,
            me: None,
            repo: repo.name.clone(),
            agent: Some(agent.id.clone()),
            model: alone.model,
            branch: repo.branch.clone()?,
            reviewer: alone.reviewer,
            words,
            asks_copilot: repo.asks_copilot,
            plans_checks: self.plans_checks(),
            only_here: self.is_only_here(),
            prepare: self.preparing(),
            setup: self.setup_answer(),
        })
    }

    fn repos(&self) -> usize {
        self.offer.repos.len()
    }

    fn repo(&self) -> Option<&AgentRepo> {
        self.offer.repos.get(self.repo)
    }

    fn agents(&self) -> usize {
        self.repo().map_or(0, |repo| repo.agents.len())
    }

    fn agent(&self) -> Option<&AgentKind> {
        self.repo()?.agents.get(self.agent)
    }

    /// Whether agents agree on how to check each criterion before one builds.
    fn plans_checks(&self) -> bool {
        self.checks.unwrap_or_else(|| self.plans_as_set())
    }

    fn plans_as_set(&self) -> bool {
        self.repo()
            .is_none_or(|repo| repo.checks == RepoChecks::Planned)
    }

    /// The place of the way in which it works: in a terminal, by itself as the settings say,
    /// and by itself with the other choice about the checks. That has no row of its own, since
    /// a small window needs each one for what the user agrees to.
    fn how(&self) -> usize {
        match (self.is_alone, self.plans_checks() == self.plans_as_set()) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => 2,
        }
    }

    fn choose_how(&mut self, place: usize) {
        self.is_alone = place > 0;
        self.checks = (place == 2).then(|| !self.plans_as_set());
        self.told.go_to(self.is_alone);
    }

    /// Why the chosen agent can't start in the chosen repo.
    fn why_not(&self) -> Option<&str> {
        let repo = self.repo()?;
        let of_agent = self.agent().and_then(|agent| {
            if self.is_alone {
                agent.by_itself.as_ref().err().map(String::as_str)
            } else {
                agent.why_not.as_deref()
            }
        });
        match &repo.branch {
            Err(why) => Some(why),
            Ok(_) if self.is_alone && !repo.agents.is_empty() => {
                of_agent.or_else(|| self.me.is_none().then_some(UNKNOWN_LOGIN))
            }
            Ok(_) => of_agent.or_else(|| repo.why_not()),
        }
    }

    /// Whether the user can start it at all.
    fn can_start(&self) -> bool {
        self.why_not().is_none()
    }

    /// Whether a last row starts it. The question about a fresh Git folder has a key of its own,
    /// so that nobody agrees with one `Enter` too much.
    fn has_send(&self) -> bool {
        self.can_start() && !self.is_asked()
    }

    /// The rows that the keys can go to.
    fn rows(&self) -> Vec<Row> {
        if self.is_asking() {
            let repo = (self.repos() > 1).then_some(Row::Repo);
            return repo.into_iter().chain([Row::Agent]).collect();
        }
        let has_way = self.way.is_some();
        let all = [
            (self.repos() > 1, Row::Repo),
            (self.agents() > 1, Row::Agent),
            (self.offer.by_itself.is_some(), Row::How),
            (self.suggested().is_some(), Row::Setup),
            (has_way, Row::Move),
            (true, Row::Told),
            (!self.is_alone, Row::Task),
            (self.has_send(), Row::Send),
        ];
        let all = all.into_iter().filter(|(is_there, _)| *is_there);
        all.map(|(_, row)| row).collect()
    }

    fn go(&mut self, forward: bool) {
        let rows = self.rows();
        let here = rows.iter().position(|row| *row == self.focus).unwrap_or(0);
        let step = if forward { 1 } else { rows.len() - 1 };
        self.focus = rows[(here + step) % rows.len()];
    }

    /// Not after a letter there, because whoever types on doesn't look where the keys go.
    fn starts_with_enter(&self) -> bool {
        self.focus == Row::Send && !self.is_typed_beside
    }

    pub fn on_key(&mut self, event: KeyEvent) -> AgentWish {
        if event.modifiers == KeyModifiers::CONTROL && self.is_asking() {
            return match event.code {
                KeyCode::Char('s') => self.allow(),
                _ => AgentWish::Nothing,
            };
        }
        if event.modifiers == KeyModifiers::CONTROL {
            match event.code {
                KeyCode::Char('s') if self.is_cut.get() => return AgentWish::Nothing,
                KeyCode::Char('s') => return AgentWish::Start,
                KeyCode::Char('f') => {
                    let problem = self.problem.as_ref().filter(|_| !self.is_cut.get());
                    let why = problem.and_then(|problem| problem.fresh.clone());
                    return why.map_or(AgentWish::Nothing, AgentWish::StartFresh);
                }
                KeyCode::Char('y') => {
                    let problem = self.problem.as_ref();
                    let command = problem.and_then(|problem| problem.command.as_ref());
                    return command.map_or(AgentWish::Nothing, |command| {
                        AgentWish::Copy(command.text.clone())
                    });
                }
                KeyCode::Char('e') => return AgentWish::Edit,
                _ => {}
            }
        }
        self.is_typed_beside = self.focus == Row::Send && types_beside(event, self.is_typed_beside);
        match (event.code, self.focus) {
            (KeyCode::Esc, _) => return AgentWish::Close,
            (KeyCode::Tab, _) => self.go(true),
            (KeyCode::BackTab, _) | (KeyCode::Up, Row::Send) => self.go(false),
            (KeyCode::Up, Row::Told) if self.told.area(self.is_alone).place().row == 0 => {
                self.go_up();
            }
            (KeyCode::Up, Row::Task) if self.reader().is_at_top() => self.go(false),
            (KeyCode::Down, Row::Task) if !self.reader().is_open() => self.go(true),
            (KeyCode::Enter, Row::Send) if self.starts_with_enter() => {
                let is_enter = event.modifiers.is_empty() && !self.is_cut.get();
                return if is_enter {
                    AgentWish::Start
                } else {
                    AgentWish::Nothing
                };
            }
            (_, Row::Send) => {}
            (_, Row::Told) => {
                let before = self.told().len();
                self.told.area_mut(self.is_alone).on_key(event);
                if self.told().len() != before {
                    self.settle();
                }
            }
            (_, Row::Task) => self.reader_mut().on_key(event),
            (KeyCode::Down | KeyCode::Enter, _) => self.go(true),
            (KeyCode::Up, _) => self.go_up(),
            (KeyCode::Right | KeyCode::Char(' '), row) => self.choose(row, true),
            (KeyCode::Left, row) => self.choose(row, false),
            _ => {}
        }
        AgentWish::Nothing
    }

    /// Stops at the first row.
    fn go_up(&mut self) {
        if self.rows().first() != Some(&self.focus) {
            self.go(false);
        }
    }

    fn choose(&mut self, row: Row, forward: bool) {
        let next = |at: usize, all: usize| {
            let all = all.max(1);
            (at + if forward { 1 } else { all - 1 }) % all
        };
        match row {
            Row::Repo => {
                self.repo = next(self.repo, self.repos());
                self.agent = 0;
                self.to_allow = 0;
                self.setup = SetupChoice::default();
                self.checks = None;
            }
            Row::Agent if self.is_asking() => {
                self.to_allow = next(self.to_allow, self.choices_to_allow());
            }
            Row::Agent => self.agent = next(self.agent, self.agents()),
            Row::How => self.choose_how(next(self.how(), 3)),
            Row::Setup => self.setup = self.setup.next(forward),
            Row::Move => self.is_moved = !self.is_moved,
            // Whoever only looks has settled nothing.
            Row::Task => return self.reader_mut().toggle(),
            Row::Told | Row::Send => return,
        }
        self.settle();
    }

    /// Goes to the text of the user, wherever the keys are. They go there too.
    pub fn on_paste(&mut self, text: &str) {
        if self.is_asking() {
            return;
        }
        self.focus = Row::Told;
        self.told.area_mut(self.is_alone).insert(text);
        self.settle();
    }

    /// Scrolls the text with this row under the pointer. The keys stay where they are, because
    /// whoever reads on doesn't look where they go.
    pub fn on_wheel(&mut self, row: usize, key: KeyCode) {
        if draw::of_field(row).is_some() {
            self.told.area_mut(self.is_alone).on_key(key.into());
        } else {
            self.reader_mut().on_key(key.into());
        }
    }

    /// A click on something to choose.
    pub fn on_choice(&mut self, id: &str) {
        let Some((row, forward)) = draw::of_choice(id) else {
            return;
        };
        if self.rows().contains(&row) {
            self.focus = row;
            self.choose(row, forward);
        }
    }

    /// A click into one of the texts.
    pub fn on_click(&mut self, row: usize, column: usize) {
        match draw::of_field(row) {
            Some(row) => {
                self.focus = Row::Told;
                self.told.area_mut(self.is_alone).point(row, column);
            }
            None => self.focus = Row::Task,
        }
    }
}

/// How the setup ended, and what the user can do. What it wrote is shown besides.
fn unprepared(run: &SeenTests) -> String {
    let command = run.command.as_deref().unwrap_or_default();
    let how = match run.how {
        TestsEnd::NotRun | TestsEnd::Passed => "didn't work".into(),
        how => how_tests_ended(how, true),
    };
    let mut text = format!(
        "The setup \"{}\" {how}, so no agent has started.",
        fit(&in_one_line(command), LONGEST_COMMAND)
    );
    if run.how == TestsEnd::TimeUp {
        text.push_str(" If it needs longer, raise \"setup_minutes\" in your settings.");
    }
    if let TestsEnd::OutOfMemory(full) = run.how {
        text.extend([" ", &full.advice("It"), "."]);
    }
    if run.how == TestsEnd::Code(NO_PROGRAM) {
        text.push_str(
            " A program was missing. If it is in your home folder, add its folder to \"tools\" in \
             your settings.",
        );
    }
    let is_socket = |text: &String| text == CLOSED_SOCKETS;
    let (sockets, mut blocked): (Vec<_>, Vec<_>) = run.blocked.iter().cloned().partition(is_socket);
    if !blocked.is_empty() {
        let more = blocked.len().saturating_sub(MOST_BLOCKED);
        blocked.truncate(MOST_BLOCKED);
        if more > 0 {
            blocked.push(format!("{more} more"));
        }
        text.extend([
            " It could not reach everything: ",
            &blocked.join(", "),
            ". If it needs a server, add it to \"package_servers\" in your settings.",
        ]);
    }
    for sentence in sockets {
        text.extend([" ", &sentence, "."]);
    }
    text
}
