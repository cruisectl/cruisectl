//! Starting an agent for a story: the form, what the engine says about it, and what comes
//! after the start.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::dialogs::Dialog;
use super::pushing::AskedPush;
use super::questions::{Answer, Question, SecretsIn};
use super::shown::Shown;
use super::unheard::too_soon;
use super::way::not_here_yet;
use super::works::WorkWishes;
use super::{App, Around, Effect, Front, Panes, around};
use crate::domain::pr_text::shows_secret;
use crate::domain::work::{HandOver, OwnWords};
use crate::domain::{
    Action, AgentAnswer, AgentOffer, AgentRequest, AgentYes, ItemRef, JiraAccount, Person,
    Snapshot, StoryKey, Subject,
};
use crate::protocol::{ActionOutcome, ToEngine};
use crate::ui::Cmd;
use crate::ui::hits::Hits;
use crate::ui::screens::looks::Looks;
use crate::ui::screens::repos::gaps;
use crate::ui::screens::start_agent::{
    AgentSheet, AgentWish, Told, WayToWork, draw_waiting, why_it_rests,
};
use crate::ui::text::clean;
use crate::ui::theme::Theme;

const NO_STORY: &str = "Agents work on stories. Open one, or go to one in a list.";
const LOOKING: &str = "Asking Jira for the story.";
const STARTING: &str = "Starting. A new work folder can take some minutes.";
const SETTING_UP: &str = "Starting. The setup can take up to";
const HANDING_OVER: &str = "Handing it over.";
const STILL_HANDED: &str = "The story is still being handed over. You'll see here how that ends.";
const STARTED: &str = "The agent has started.";
const HANDED_OVER: &str = "The story is handed over.";
const IN_QUEUE: &str = ":queue shows how far it is.";
const NOTHING_STARTED: &str = "No agent has started.";
const KEPT: &str = "No agent has started. What you wrote is here again the next time.";
const SAVING: &str = "Saving it in your settings.";
const STILL_SAVES: &str = "Your settings are still being changed. You'll see here how that ends.";
const COPIED: &str = "Copied the command. Run it in a terminal, then start the agent again.";
const STILL_STARTS: &str = "The agent still starts. You'll see here how that ends.";

/// The form for one story.
#[derive(Debug)]
pub(super) struct Starting {
    /// Whose story it is.
    account: Option<JiraAccount>,
    story: StoryKey,
    /// The login on GitHub that the user sees on the form.
    me: Option<Person>,
    /// `None` until the engine has said what is possible.
    sheet: Option<AgentSheet>,
    /// The question whose answer the user has to wait for, and since when.
    waits_for: Option<(Awaited, Timestamp)>,
    shown: Shown,
    /// The same for the question about the chosen repo and agent, as a yes only counts once
    /// the user could read it.
    question: Shown,
    /// What the chosen repo lacks. The user never has to wait for it.
    looks: Looks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Awaited {
    /// About an agent in a terminal.
    Agent(u64),
    /// Whether a story can be handed over.
    Work(u64),
}

/// What the app knows about agents that start.
#[derive(Debug, Default)]
pub(super) struct Agents {
    /// What the engine hasn't answered.
    pub asked: Vec<Asked>,
    /// What the user wrote for a story before they closed its form.
    told: HashMap<(Option<JiraAccount>, StoryKey), Told>,
    /// What follows a start.
    to_move: Vec<Action>,
    /// Ended sessions that go on once their setup has run, with the longest time for that.
    pub set_up: Vec<(StoryKey, Uuid, u32)>,
    /// The pushes, and the looks before them.
    pub pushes: Vec<AskedPush>,
}

#[derive(Debug)]
pub(super) struct Asked {
    ask: u64,
    account: Option<JiraAccount>,
    pub story: StoryKey,
    /// The ended session that goes on.
    pub resumes: Option<Uuid>,
    /// Whether an agent starts. Otherwise it only looks.
    starts: bool,
    /// Where the story goes then.
    way: Option<WayToWork>,
    /// The words that the agent gets.
    told: Option<String>,
    /// What the user wants to allow, if that is it.
    allows: Option<Allows>,
}

/// An agent that may see the code of a repo from now on.
#[derive(Clone, Debug)]
struct Allows {
    /// Its ID.
    agent: String,
    name: String,
    /// As in the settings.
    repo: String,
}

impl Allows {
    fn of(yes: &AgentYes) -> Self {
        let mut agents = yes.seen.agents.iter();
        let agent = agents.find(|agent| agent.id == yes.agent);
        Self {
            agent: yes.agent.clone(),
            name: clean(agent.map_or(&yes.agent, |agent| &agent.name)),
            repo: yes.seen.repo.clone(),
        }
    }
}

impl Starting {
    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    /// Whether a key can start or allow what stands there.
    fn takes_yes(&self, now: Timestamp) -> bool {
        self.takes_answers(now) && self.question.takes_answers(now)
    }

    pub fn draw(&self, frame: &mut Frame, body: Rect, theme: Theme, now: Timestamp, hits: &Hits) {
        self.shown.note(now);
        self.question.note(now);
        let seconds = self.waits_for.map(|(_, since)| {
            let seconds = now.duration_since(since).as_secs();
            // The clock may have gone back.
            seconds.max(0)
        });
        match &self.sheet {
            Some(sheet) => {
                let what = match self.waits_for {
                    Some((Awaited::Work(_), _)) => HANDING_OVER,
                    _ if sheet.is_asking() => SAVING,
                    _ => match sheet.setup_minutes() {
                        Some(minutes) => &format!("{SETTING_UP} {minutes} min."),
                        None => STARTING,
                    },
                };
                let doing = seconds.map(|seconds| format!("{what} ({seconds} s)"));
                let repo = sheet.repo_name();
                let gaps = repo.and_then(|repo| self.looks.repo(repo)).and_then(gaps);
                sheet.draw(
                    frame,
                    body,
                    theme,
                    hits,
                    (doing.as_deref(), gaps.as_deref()),
                );
            }
            None => {
                let doing = self.story.service().says(LOOKING);
                draw_waiting(frame, body, theme, hits, (&self.story.0, &doing));
            }
        }
    }
}

impl App {
    pub(super) fn agent_part(&mut self) -> AgentPart<'_> {
        AgentPart {
            agents: &mut self.agents,
            wishes: &mut self.work_wishes,
            panes: &self.panes,
            around: around!(self),
        }
    }

    pub(super) fn on_agent_answer(&mut self, ask: u64, answer: AgentAnswer) {
        if self.on_open_work(ask, &answer) {
            return;
        }
        if let Some(asked) = self.agents.take_push(ask) {
            return self.deed_part().on_push(&asked, &answer);
        }
        match self.agent_part().on_answer(ask, answer) {
            Some(AgentNews::Started {
                session,
                asked,
                is_awaited,
            }) => {
                if is_awaited {
                    // What the user still types was meant for the form.
                    self.open_pane(session, false);
                }
                self.agent_part().after_start(*asked, is_awaited);
            }
            Some(AgentNews::GoesOn { old, new, story }) => self.on_gone_on(old, new, &story),
            None => {}
        }
    }

    /// The story that an agent can begin now that its card was moved, if the key is for it.
    pub(super) fn offer_agent(&self, moved: &Action) -> Option<StoryKey> {
        let story = to_offer(moved, self.snapshot.as_ref()?)?;
        let is_possible = self.can_start_agent(&story) && self.gap(Cmd::StartAgent).is_none();
        is_possible.then_some(story)
    }

    /// Whether the key and a click are about this story now.
    pub(super) fn can_start_agent(&self, story: &StoryKey) -> bool {
        self.story_to_comment().as_ref() == Some(story)
            && self.panes.open().is_none()
            && self.front.dialogs.is_empty()
    }
}

/// The form, wherever it lies.
fn starting(front: &mut Front) -> Option<&mut Starting> {
    front.dialogs.iter_mut().find_map(|dialog| match dialog {
        Dialog::Agent(starting) => Some(&mut **starting),
        _ => None,
    })
}

/// The looks of the open form.
pub(super) fn looks_at_gaps(front: &mut Front) -> Option<&mut Looks> {
    starting(front).map(|starting| &mut starting.looks)
}

impl Agents {
    /// Where the stories go whose agents have just started.
    pub fn moves(&mut self) -> Vec<Effect> {
        let moves = std::mem::take(&mut self.to_move);
        moves.into_iter().map(Effect::act).collect()
    }

    /// Whether this form only waits to learn something. Then nothing goes on without it.
    pub fn only_looks(&self, form: u64) -> bool {
        let mut pushes = self.pushes.iter();
        pushes.any(|asked| asked.form == form && !asked.sends)
    }
}

/// What an answer of the engine leads to, outside of the form.
pub(super) enum AgentNews {
    Started {
        session: Uuid,
        asked: Box<Asked>,
        is_awaited: bool,
    },
    /// An ended session goes on as a new one.
    GoesOn {
        old: Uuid,
        new: Uuid,
        story: StoryKey,
    },
}

/// What starting an agent and going on with one work with.
pub(super) struct AgentPart<'a> {
    pub agents: &'a mut Agents,
    /// For a story that is handed over to an agent that works by itself.
    wishes: &'a mut WorkWishes,
    pub panes: &'a Panes,
    pub around: Around<'a>,
}

impl AgentPart<'_> {
    /// For the key and the command, on this story or on none.
    pub fn begin(&mut self, story: Option<StoryKey>) -> Vec<Effect> {
        let Some(story) = story else {
            self.around.front.messages.inform(NO_STORY);
            return Vec::new();
        };
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        // The engine would only say that it can't find the story.
        let is_here = |s: &&Snapshot| s.stories.iter().any(|known| known.key == story);
        let s = self.around.snapshot.filter(|s| !is_here(s));
        if let Some(text) = s.and_then(|s| not_here_yet(&ItemRef::Story(story.clone()), s)) {
            self.around.front.messages.inform(&text);
            return Vec::new();
        }
        let request = AgentRequest::Look(story.clone());
        let effect = self.ask(story.clone(), request, None);
        self.around
            .front
            .dialogs
            .push_front(Dialog::Agent(Box::new(Starting {
                account: self.around.account(),
                story,
                me: None,
                sheet: None,
                waits_for: Some((
                    Awaited::Agent(self.around.front.last_ask),
                    self.around.drawn_at,
                )),
                shown: Shown::default(),
                question: Shown::default(),
                looks: Looks::default(),
            })));
        vec![effect]
    }

    pub fn ask(
        &mut self,
        story: StoryKey,
        request: AgentRequest,
        way: Option<WayToWork>,
    ) -> Effect {
        let (told, resumes) = match &request {
            AgentRequest::Start(start) => (Some(start.instructions.clone()), None),
            AgentRequest::Resume(session) | AgentRequest::ResumeAfterSetup { session, .. } => {
                (None, Some(*session))
            }
            AgentRequest::Look(_)
            | AgentRequest::OpenWork(_)
            | AgentRequest::LookAtPush(_)
            | AgentRequest::Push(_)
            | AgentRequest::Allow(_) => (None, None),
        };
        let allows = match &request {
            AgentRequest::Allow(yes) => Some(Allows::of(yes)),
            _ => None,
        };
        let effect = self.send(request);
        self.agents.asked.push(Asked {
            ask: self.around.front.last_ask,
            account: self.around.account(),
            story,
            starts: told.is_some() || resumes.is_some(),
            resumes,
            way,
            told,
            allows,
        });
        effect
    }

    /// The answer comes with the number of [`Front::last_ask`].
    pub fn send(&mut self, request: AgentRequest) -> Effect {
        let ask = self.around.front.next_ask();
        Effect::Send(ToEngine::Agent {
            ask,
            account: self.around.account(),
            request: Box::new(request),
            size: self.panes.size(),
        })
    }

    fn starting(&mut self) -> Option<&mut Starting> {
        starting(self.around.front)
    }

    /// Asks what the chosen repo lacks. The engine answers only the last question, so
    /// whoever calls this gives up the others with `App::lose_other_looks`.
    pub fn ask_for_gaps(&mut self, now: Timestamp) -> Option<Effect> {
        let ask = self.around.front.last_ask + 1;
        let starting = self.starting()?;
        let repo = starting.sheet.as_ref()?.repo_name()?;
        let wanted = [Subject::Repo(repo.into())];
        let at = starting.looks.due(&wanted, now)?;
        starting.looks.ask(ask, at.clone(), &wanted, now);
        self.around.front.last_ask = ask;
        Some(Effect::Send(ToEngine::Look { ask, at }))
    }

    /// The form, unless the user has to wait.
    fn sheet(&mut self) -> Option<&mut AgentSheet> {
        let starting = self.starting()?;
        let is_free = starting.waits_for.is_none() && starting.shown.was_drawn();
        starting.sheet.as_mut().filter(|_| is_free)
    }

    /// Gives a key or a click to the form. If that leads to another question, the user has to
    /// see it first.
    fn on_sheet<T>(&mut self, act: impl FnOnce(&mut AgentSheet) -> T) -> Option<T> {
        let sheet = self.sheet()?;
        let before = sheet.asks_about();
        let done = act(sheet);
        let is_same = sheet.asks_about() == before;
        if let Some(starting) = self.starting().filter(|_| !is_same) {
            starting.question = Shown::default();
        }
        Some(done)
    }

    /// Keeps the words of the user for the next time.
    pub fn close_form(&mut self) -> bool {
        let place = self
            .around
            .front
            .dialogs
            .iter()
            .position(|dialog| matches!(dialog, Dialog::Agent(_)));
        let Some(Dialog::Agent(starting)) =
            place.and_then(|at| self.around.front.dialogs.remove(at))
        else {
            return false;
        };
        let Starting {
            account,
            story,
            sheet,
            ..
        } = *starting;
        let of = (account, story);
        let Some(told) = sheet.map(AgentSheet::into_told) else {
            return false;
        };
        let has_own = told.has_own();
        if has_own {
            self.agents.told.insert(of, told);
        } else {
            self.agents.told.remove(&of);
        }
        has_own
    }

    /// An agent has got these words. Later ones for the same story aren't used yet.
    fn forget_words(&mut self, of: &(Option<JiraAccount>, StoryKey), is_alone: bool, sent: &str) {
        if let Some(told) = self.agents.told.get_mut(of) {
            told.forget(is_alone, sent);
            if !told.has_own() {
                self.agents.told.remove(of);
            }
        }
    }

    pub fn on_wheel(&mut self, row: usize, key: KeyCode) {
        self.on_sheet(|sheet| sheet.on_wheel(row, key));
    }

    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        let wish = match self.on_sheet(|sheet| sheet.on_key(event)) {
            Some(wish) => wish,
            None if event.code == KeyCode::Esc => AgentWish::Close,
            None => AgentWish::Nothing,
        };
        let is_yes = matches!(
            wish,
            AgentWish::Start | AgentWish::StartFresh(_) | AgentWish::Allow(_)
        );
        let early = self.starting().filter(|x| is_yes && !x.takes_yes(now));
        if let Some(starting) = early {
            starting.shown.on_early_key(now);
            starting.question.on_early_key(now);
            self.around.front.messages.inform(&too_soon(event));
            return Vec::new();
        }
        // Whoever holds a key only wants to go on.
        let is_held = event.kind == KeyEventKind::Repeat;
        match wish {
            AgentWish::Start | AgentWish::StartFresh(_) | AgentWish::Allow(_) if is_held => {
                Vec::new()
            }
            AgentWish::Nothing => Vec::new(),
            AgentWish::Close => {
                let ask = self.starting().and_then(|starting| starting.waits_for);
                let mut asked = self.agents.asked.iter();
                let still = match ask {
                    Some((Awaited::Agent(ask), _)) => asked
                        .find(|asked| asked.ask == ask)
                        .and_then(|asked| match asked.allows {
                            Some(_) => Some(STILL_SAVES),
                            None => asked.starts.then_some(STILL_STARTS),
                        }),
                    Some((Awaited::Work(_), _)) => Some(STILL_HANDED),
                    None => None,
                };
                let has_words = self.close_form();
                let ended = if has_words { KEPT } else { NOTHING_STARTED };
                self.around.front.messages.inform(still.unwrap_or(ended));
                Vec::new()
            }
            AgentWish::Edit => {
                let text = self.sheet().map(|sheet| sheet.told().to_string());
                text.map(Effect::EditText).into_iter().collect()
            }
            AgentWish::Copy(command) => {
                self.around.front.messages.inform(COPIED);
                vec![Effect::Copy(command)]
            }
            AgentWish::Start => self.start(None, false, now),
            AgentWish::StartFresh(why) => self.start(Some(why), false, now),
            AgentWish::Allow(yes) => self.allow(yes, now),
        }
    }

    fn allow(&mut self, yes: Box<AgentYes>, now: Timestamp) -> Vec<Effect> {
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        let story = yes.story.clone();
        let effect = self.ask(story, AgentRequest::Allow(yes), None);
        let ask = self.around.front.last_ask;
        if let Some(starting) = self.starting() {
            starting.waits_for = Some((Awaited::Agent(ask), now));
        }
        vec![effect]
    }

    /// The engine has said whether the settings allow the agent now.
    fn on_allowed(&mut self, allows: &Allows, answer: AgentAnswer, is_awaited: bool) {
        let Allows { agent, name, repo } = allows;
        let shown = clean(repo);
        let may_see = format!("{name} may see {shown} now. Your settings say so.");
        match answer {
            AgentAnswer::Offer(offer) => {
                if let Some(starting) = self.starting().filter(|_| is_awaited) {
                    starting.waits_for = None;
                    // The same key starts the agent now.
                    starting.shown = Shown::after_key();
                    if let Some(sheet) = &mut starting.sheet {
                        sheet.allowed(*offer, agent);
                    }
                }
                self.around.front.messages.inform(&may_see);
            }
            AgentAnswer::Changed(offer) if is_awaited => self.on_other_offer(*offer),
            // Another window or the user has written the same into the settings.
            AgentAnswer::Changed(offer)
                if offer.repo(repo).is_some_and(|x| x.agent(agent).is_some()) =>
            {
                self.around.front.messages.inform(&may_see);
            }
            AgentAnswer::Failed(why) if is_awaited => self.on_failure(&why),
            AgentAnswer::Failed(why) => self.around.front.messages.fail(&why),
            // The engine answers with nothing else.
            _ => self.around.front.messages.fail(&format!(
                "{name} may not see {shown} yet, because something changed meanwhile. Look at the \
                 story again to see it."
            )),
        }
    }

    /// Something isn't as the user saw it on the form.
    fn on_other_offer(&mut self, offer: AgentOffer) {
        if let Some(starting) = self.starting() {
            starting.waits_for = None;
            // A key on its way was meant for what stood there before.
            starting.shown = Shown::after_key();
            if let Some(sheet) = &mut starting.sheet {
                sheet.changed(offer);
            }
        }
    }

    /// `fresh` is why the user has agreed to a fresh Git folder, if they have. `is_agreed` says
    /// that they have said yes to a secret that their words seem to show.
    pub fn start(&mut self, fresh: Option<String>, is_agreed: bool, now: Timestamp) -> Vec<Effect> {
        // The question about their words has waited for the user already.
        let takes_it = is_agreed
            || self
                .starting()
                .is_some_and(|starting| starting.takes_answers(now));
        let Some(sheet) = self.sheet().filter(|_| takes_it) else {
            return Vec::new();
        };
        if sheet.is_by_itself() {
            return self.hand_story_over(is_agreed, now);
        }
        let start = match sheet.start(fresh.clone()) {
            Ok(start) => start,
            Err(why) => {
                sheet.say_problem(&why);
                return Vec::new();
            }
        };
        if !is_agreed && self.asks_about_secret(&start.instructions, fresh) {
            return Vec::new();
        }
        let Some(sheet) = self.sheet() else {
            return Vec::new();
        };
        let way = sheet.way().cloned();
        if !self.around.front.finds_engine() {
            return Vec::new();
        }
        let story = start.story.clone();
        let effect = self.ask(story, AgentRequest::Start(Box::new(start)), way);
        let ask = self.around.front.last_ask;
        if let Some(starting) = self.starting() {
            starting.waits_for = Some((Awaited::Agent(ask), now));
        }
        vec![effect]
    }

    /// Asks first if a secret seems to be in the words of the user, since the agent gets them as
    /// they are.
    fn asks_about_secret(&mut self, words: &str, fresh: Option<String>) -> bool {
        if !shows_secret(words) {
            return false;
        }
        let question = Dialog::Question(Question::with_secrets(
            SecretsIn::Text,
            Answer::StartAsItIs(fresh),
        ));
        self.around.front.dialogs.push_front(question);
        true
    }

    /// To an agent that works by itself.
    fn hand_story_over(&mut self, is_agreed: bool, now: Timestamp) -> Vec<Effect> {
        let Some(sheet) = self.sheet() else {
            return Vec::new();
        };
        let order = match sheet.hand_over() {
            Ok(order) => order,
            Err(why) => {
                sheet.say_problem(&why);
                return Vec::new();
            }
        };
        let way = sheet.way().cloned();
        let words = order.words.as_ref().map_or("", OwnWords::as_str);
        if !is_agreed && self.asks_about_secret(words, None) {
            return Vec::new();
        }
        let me = self.starting().and_then(|starting| starting.me.clone());
        let order = HandOver {
            account: self.around.account(),
            me: me.map(|me| me.id),
            ..order
        };
        let (effects, id) = self.wishes.hand_over(order, way, &mut self.around);
        if let Some((starting, id)) = self.starting().zip(id) {
            starting.waits_for = Some((Awaited::Work(id), now));
        }
        effects
    }

    /// The engine has said whether the story is handed over.
    pub fn on_handed_over(
        &mut self,
        id: u64,
        order: &HandOver,
        way: Option<WayToWork>,
        outcome: ActionOutcome,
    ) {
        let is_awaited = self.waits_for(Awaited::Work(id));
        match outcome {
            ActionOutcome::Done(text) => {
                if is_awaited {
                    self.close_form();
                }
                let words = order.words.as_ref().map_or("", OwnWords::as_str);
                let of = (order.account.clone(), order.story.clone());
                self.forget_words(&of, true, words);
                self.around
                    .front
                    .messages
                    .inform(&format!("{text} {IN_QUEUE}"));
                self.move_after(HANDED_OVER, &order.story, order.account.as_ref(), way);
            }
            ActionOutcome::Failed(why) | ActionOutcome::Busy(why) if is_awaited => {
                self.on_failure(&why);
            }
            ActionOutcome::Failed(why) | ActionOutcome::Busy(why) => {
                let story = &order.story;
                self.around
                    .front
                    .messages
                    .fail(&format!("{story} isn't handed over. {why}"));
            }
            // The engine asks nothing about it.
            _ => {
                if let Some(starting) = self.starting().filter(|_| is_awaited) {
                    starting.waits_for = None;
                }
                self.around.front.messages.fail(&unclear_work(&order.story));
            }
        }
    }

    fn waits_for(&mut self, question: Awaited) -> bool {
        self.starting()
            .is_some_and(|starting| starting.waits_for.is_some_and(|(its, _)| its == question))
    }

    pub fn on_paste(&mut self, text: &str) {
        if let Some(sheet) = self.sheet() {
            sheet.on_paste(text);
        }
    }

    pub fn on_choice(&mut self, id: &str) {
        self.on_sheet(|sheet| sheet.on_choice(id));
    }

    pub fn on_click(&mut self, row: usize, column: usize) {
        if let Some(sheet) = self.sheet() {
            sheet.on_click(row, column);
        }
    }

    /// What came back from the user's editor. `false` if the form isn't open.
    pub fn on_text(&mut self, text: Option<&str>) -> bool {
        let Some(sheet) = self.sheet() else {
            return false;
        };
        if let Some(text) = text {
            sheet.edited(text.into());
        }
        true
    }

    /// Returns what only the window can show.
    pub fn on_answer(&mut self, ask: u64, answer: AgentAnswer) -> Option<AgentNews> {
        let mut asked = self.agents.asked.iter();
        let place = asked.position(|asked| asked.ask == ask)?;
        let asked = self.agents.asked.remove(place);
        let is_awaited = self.waits_for(Awaited::Agent(ask));
        if let Some(allows) = &asked.allows {
            self.on_allowed(allows, answer, is_awaited);
            return None;
        }
        match answer {
            AgentAnswer::Offer(offer) if is_awaited => self.show_offer(*offer),
            AgentAnswer::Changed(offer) if is_awaited => self.on_other_offer(*offer),
            AgentAnswer::Failed(why) if is_awaited => self.on_failure(&why),
            AgentAnswer::NeedsLogin {
                why,
                command,
                notes,
            } if is_awaited => self.say_in_form(|sheet| sheet.say_login(&why, command, &notes)),
            AgentAnswer::NeedsFresh { why, instead } if is_awaited => {
                if let Some(starting) = self.starting() {
                    starting.waits_for = None;
                    // The same key may have been meant for the question before.
                    starting.shown = Shown::after_key();
                    if let Some(sheet) = &mut starting.sheet {
                        sheet.say_fresh(why, instead);
                    }
                }
            }
            AgentAnswer::NotPrepared { run, lost, notes } if is_awaited => {
                self.say_in_form(|sheet| sheet.say_unprepared(&run, lost.as_deref(), &notes));
            }
            AgentAnswer::NeedsLogin {
                why,
                command,
                notes,
            } if asked.resumes.is_some() => self.on_no_login(&why, command, &notes),
            AgentAnswer::SetsUp { minutes } if asked.resumes.is_some() => {
                let session = asked.resumes.unwrap_or_default();
                self.on_sets_up(asked.story, session, minutes);
            }
            AgentAnswer::Started(new) => {
                if let Some(old) = asked.resumes {
                    let story = asked.story;
                    return Some(AgentNews::GoesOn { old, new, story });
                }
                if is_awaited {
                    self.close_form();
                }
                return Some(AgentNews::Started {
                    session: new,
                    asked: Box::new(asked),
                    is_awaited,
                });
            }
            // The user has closed the form, so only what became of a start matters.
            AgentAnswer::Changed(_) if asked.starts => self.around.front.messages.fail(&format!(
                "No agent has started for {}: something changed meanwhile. Start it again to see \
                 it.",
                asked.story
            )),
            AgentAnswer::NeedsLogin { why, notes, .. } if asked.starts => {
                let text = format!(
                    "No agent has started for {}. Start it again to get the command for the login. {why} {}",
                    asked.story,
                    notes.join(" ")
                );
                self.around.front.messages.fail(text.trim_end());
            }
            AgentAnswer::NeedsFresh { why, .. } if asked.starts => {
                self.around.front.messages.fail(&format!(
                    "No agent has started for {}. {why} Start it again to go on without that.",
                    asked.story
                ));
            }
            AgentAnswer::NotPrepared { lost, notes, .. } if asked.starts => {
                let lost = lost.map_or_else(String::new, |lost| format!("{lost} "));
                let text = format!(
                    "{lost}No agent has started for {}, because the setup failed. Start it again \
                     to run that once more and see what it writes. {}",
                    asked.story,
                    notes.join(" ")
                );
                self.around.front.messages.fail(text.trim_end());
            }
            AgentAnswer::Failed(why) if asked.starts => self
                .around
                .front
                .messages
                .fail(&format!("No agent has started for {}. {why}", asked.story)),
            AgentAnswer::Offer(_)
            | AgentAnswer::Changed(_)
            | AgentAnswer::NeedsLogin { .. }
            | AgentAnswer::NeedsFresh { .. }
            | AgentAnswer::NotPrepared { .. }
            | AgentAnswer::SetsUp { .. }
            | AgentAnswer::Failed(_)
            | AgentAnswer::OpenWork(_)
            | AgentAnswer::ToPush(_)
            | AgentAnswer::Pushed { .. } => {}
        }
        None
    }

    /// The user can go on in the form after that.
    fn say_in_form(&mut self, say: impl FnOnce(&mut AgentSheet)) {
        if let Some(starting) = self.starting() {
            starting.waits_for = None;
            if let Some(sheet) = &mut starting.sheet {
                say(sheet);
            }
        }
    }

    fn show_offer(&mut self, offer: AgentOffer) {
        let s = self.around.snapshot;
        let way = s.and_then(|s| way_to_work(&offer.story, s));
        let rests = s.and_then(|s| {
            let mut stories = s.stories.iter();
            why_it_rests(stories.find(|story| story.key == offer.story)?, s)
        });
        let told = self
            .starting()
            .map(|starting| (starting.account.clone(), starting.story.clone()));
        let told = told.and_then(|of| self.agents.told.get(&of).cloned());
        let me = s.and_then(|s| s.github_me.clone());
        if let Some(starting) = self.starting() {
            let name = me.as_ref().map(|me| me.name.clone());
            starting.me = me;
            starting.waits_for = None;
            starting.shown = Shown::default();
            let sheet = AgentSheet::new(offer, way, told).acting_as(name);
            starting.sheet = Some(sheet.resting(rests));
        }
    }

    /// What is written stays for another try.
    fn on_failure(&mut self, why: &str) {
        let Some(starting) = self.starting() else {
            return;
        };
        starting.waits_for = None;
        if let Some(sheet) = &mut starting.sheet {
            sheet.say_problem(why);
            return;
        }
        self.close_form();
        self.around.front.messages.fail(why);
    }

    /// After the user sees the new agent, if they waited for it.
    pub fn after_start(&mut self, asked: Asked, is_awaited: bool) {
        if !is_awaited {
            let text = format!("An agent works on {} now. It's in :agents.", asked.story);
            self.around.front.messages.inform(&text);
        }
        let of = (asked.account.clone(), asked.story.clone());
        self.forget_words(&of, false, asked.told.as_deref().unwrap_or_default());
        self.move_after(STARTED, &asked.story, asked.account.as_ref(), asked.way);
    }

    /// Moves the story as the user has seen it on the form. `what` has happened before.
    fn move_after(
        &mut self,
        what: &str,
        key: &StoryKey,
        account: Option<&JiraAccount>,
        way: Option<WayToWork>,
    ) {
        // Another account would mean another story.
        let way = way.filter(|_| account == self.around.account().as_ref());
        let now = self.around.snapshot.and_then(|s| way_to_work(key, s));
        // Somebody can have moved it meanwhile.
        let is_moved = way.as_ref().is_some_and(|way| {
            let s = self.around.snapshot;
            let story = s.and_then(|s| s.stories.iter().find(|story| story.key == *key));
            let column = s
                .zip(story)
                .and_then(|(s, story)| Some(&s.columns[s.column_of(story)?]));
            now.as_ref() != Some(way) && column.is_none_or(|column| column.name != way.to)
        });
        if is_moved {
            let story = clean(&key.0);
            self.around.front.messages.inform(&format!(
                "{what} Somebody has moved {story}, so it stays there."
            ));
        }
        let way = way.filter(|way| now.as_ref() == Some(way));
        self.agents.to_move.extend(way.map(|way| way.action));
    }

    /// The form says where its story goes and for whom its agent acts on GitHub. Both can
    /// change meanwhile.
    pub fn follow_story(&mut self) {
        let Some(snapshot) = self.around.snapshot else {
            return;
        };
        if let Some(starting) = self.starting() {
            let key = starting.story.clone();
            let mut stories = snapshot.stories.iter();
            let story = stories.find(|story| story.key == key);
            let column = story.and_then(|story| snapshot.column_of(story));
            let column = column.map(|at| &*snapshot.columns[at].name);
            let rests = story.and_then(|story| why_it_rests(story, snapshot));
            if let Some(sheet) = &mut starting.sheet {
                sheet.follow(way_to_work(&key, snapshot), column, rests);
                if starting.me != snapshot.github_me {
                    let before = std::mem::replace(&mut starting.me, snapshot.github_me.clone());
                    let both = before.as_ref().zip(starting.me.as_ref());
                    let is_other = both.is_some_and(|(before, me)| before.id != me.id);
                    sheet.follow_login(starting.me.as_ref().map(|me| me.name.clone()), is_other);
                    if sheet.is_by_itself() {
                        // A key on its way was meant for the other login.
                        starting.shown = Shown::default();
                    }
                }
            }
        }
    }

    /// Nobody will answer any more.
    pub fn lose_answers(&mut self) {
        for asked in std::mem::take(&mut self.agents.asked) {
            if asked.starts {
                self.around.front.messages.fail(&format!(
                    "It's unclear whether an agent has started for {}. Look at :agents first.",
                    clean(&asked.story.0)
                ));
            }
            if let Some(Allows { name, repo, .. }) = asked.allows {
                self.around.front.messages.fail(&format!(
                    "It's unclear whether {name} may see {repo} now. Look at the story again to \
                     see it."
                ));
            }
        }
        if let Some(starting) = self.starting() {
            starting.waits_for = None;
            starting.looks.forget_question();
            if starting.sheet.is_none() {
                self.close_form();
            }
        }
    }
}

/// After a card was moved to where the board has the work: an agent is offered there, but never
/// starts by itself. `None` if that isn't about this move.
pub(super) fn to_offer(moved: &Action, s: &Snapshot) -> Option<StoryKey> {
    let Action::MoveStory { key, .. } = moved else {
        return None;
    };
    let story = s.stories.iter().find(|story| story.key == *key)?;
    let is_there = s.column_of(story) == Some(s.column_of_work()?);
    let is_worked_on = s
        .sessions
        .iter()
        .any(|session| session.story == *key && !session.state.is_over());
    let mut works = s.works.iter().flatten();
    let is_built = works.any(|work| {
        let is_open = !work.phase.is_over();
        work.story == *key && s.is_same_site(work.account.as_ref()) && is_open
    });
    let fits = is_there && !is_worked_on && !is_built && !s.repos.is_empty();
    fits.then(|| key.clone())
}

/// Nobody has said whether it is handed over.
pub(super) fn unclear_work(story: &StoryKey) -> String {
    format!(
        "It's unclear whether {} is handed over. Look at :queue first.",
        clean(&story.0)
    )
}

fn way_to_work(key: &StoryKey, s: &Snapshot) -> Option<WayToWork> {
    let story = s.stories.iter().find(|story| story.key == *key)?;
    WayToWork::of(story, s)
}
