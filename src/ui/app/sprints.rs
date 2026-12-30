//! Creating, starting and completing sprints: what the user picks and fills in,
//! and what the engine says about it.

mod form;
mod words;

use crossterm::event::KeyEvent;
use jiff::Timestamp;

pub(super) use self::form::SprintBox;
use self::form::Wish;
use self::words::Named;
use super::dialogs::{Dialog, UNCHANGED};
use super::menu::Menu;
use super::questions::Question;
use super::subject::Subject;
use super::{App, Around, Effect, Front};
use crate::domain::{Right, Sprint, SprintAnswer, SprintReport, SprintRequest};
use crate::protocol::ToEngine;
use crate::ui::SprintCmd;
use crate::ui::hits::{SprintStep, Target};
use crate::ui::screens::{NO_SPRINTS, may_not, not_loaded};

const NONE_ACTIVE: &str = "No sprint is active, so there is none to complete.";
const NONE_TO_START: &str = "There is no sprint to start. Create one with :sprint create.";
const NO_DATA: &str = "There is no board yet. Try again in a moment.";
const STILL_ON_ITS_WAY: &str = "This is still on its way. You'll see here how it ends.";
const LOOK_AGAIN: &str = "Look at the sprint again?";

/// A question about a sprint that the engine hasn't answered.
#[derive(Debug)]
struct Asked {
    ask: u64,
    /// If it changes something: what is unclear without an answer.
    change: Option<String>,
}

/// What the user said yes to.
#[derive(Debug, Clone)]
pub(super) enum Yes {
    /// They know what is still open in the sprint.
    GoOn(Box<SprintReport>),
    Look(u64),
    /// The whole team sees that it starts.
    Start(Box<SprintRequest>),
}

/// What the engine hasn't answered about sprints.
#[derive(Debug, Default)]
pub(super) struct Sprints {
    asked: Vec<Asked>,
}

impl App {
    /// The sprints, and what they work with.
    pub(super) fn sprints(&mut self) -> (&mut Sprints, Around<'_>) {
        let around = Around {
            front: &mut self.front,
            snapshot: self.snapshot.as_ref(),
            time_zone: &self.time_zone,
            drawn_at: self.drawn_at.get(),
        };
        (&mut self.sprints, around)
    }
}

/// Everything that can be done with sprints, for the key and the hint.
pub(super) fn open(around: &mut Around, subject: Subject) {
    let Some(sprints) = to_change(around) else {
        return;
    };
    if let Some(why) = none_yet(around) {
        around.front.messages.inform(&why);
        return;
    }
    let create = ("Create a sprint".into(), Target::Sprint(SprintStep::Create));
    let steps = steps(sprints, true).chain(steps(sprints, false));
    let entries = steps.chain([create]).collect();
    let menu = Menu::new("Sprints", entries, subject);
    around.front.dialogs.extend(menu.map(Dialog::Menu));
}

impl Sprints {
    /// For a typed command. It asks which sprint only if there are several.
    pub(super) fn run(
        &mut self,
        cmd: SprintCmd,
        around: &mut Around,
        subject: Subject,
    ) -> Vec<Effect> {
        let Some(sprints) = to_change(around) else {
            return Vec::new();
        };
        let (is_active, none, title) = match cmd {
            SprintCmd::Create => return self.on_step(SprintStep::Create, around),
            SprintCmd::Start => (false, NONE_TO_START, "Start which sprint?"),
            SprintCmd::Close => (true, NONE_ACTIVE, "Complete which sprint?"),
        };
        let entries: Vec<_> = steps(sprints, is_active).collect();
        match &entries[..] {
            [] => {
                let text = none_yet(around);
                around
                    .front
                    .messages
                    .inform(text.as_deref().unwrap_or(none));
            }
            [(_, Target::Sprint(step))] => return self.on_step(*step, around),
            _ => {
                let menu = Menu::new(title, entries, subject);
                around.front.dialogs.extend(menu.map(Dialog::Menu));
            }
        }
        Vec::new()
    }

    pub(super) fn on_step(&mut self, step: SprintStep, around: &mut Around) -> Vec<Effect> {
        let known = all(around);
        let name = |id: u64| {
            let sprint = known.iter().find(|sprint| sprint.id == id);
            let name = sprint.map_or("the sprint", |sprint| &sprint.name);
            Named::new(id, name, known)
        };
        let (title, name, request) = match step {
            SprintStep::Create => {
                let name = words::next_name(known);
                show(SprintBox::create(&name), around.front);
                return Vec::new();
            }
            SprintStep::Start(id) => {
                let name = name(id);
                let request = SprintRequest::BeforeStart { sprint: id };
                (name.start(), name.in_text(), request)
            }
            SprintStep::Complete(id) => {
                let name = name(id);
                let request = SprintRequest::BeforeEnd { sprint: id };
                (name.complete(), name.in_text(), request)
            }
        };
        show(SprintBox::look(title), around.front);
        self.ask(request, format!("Looking at {name}..."), None, around)
    }

    /// `waiting` is what the box says until the answer is there.
    fn ask(
        &mut self,
        request: SprintRequest,
        waiting: String,
        change: Option<String>,
        around: &mut Around,
    ) -> Vec<Effect> {
        if !around.front.finds_engine() {
            return Vec::new();
        }
        let ask = around.front.next_ask();
        self.asked.push(Asked { ask, change });
        if let Some(sprint) = open_box(around.front) {
            sprint.wait(ask, waiting, request.clone());
        }
        vec![Effect::Send(ToEngine::Sprint {
            ask,
            account: around.account(),
            request: Box::new(request),
        })]
    }

    pub(super) fn on_key(
        &mut self,
        event: KeyEvent,
        now: Timestamp,
        around: &mut Around,
    ) -> Vec<Effect> {
        let Some(sprint) = open_box(around.front) else {
            return Vec::new();
        };
        match sprint.on_key(event, now, around.time_zone) {
            Wish::Nothing => Vec::new(),
            Wish::Close => {
                let waits_for = sprint.waits_for();
                let mut asked = self.asked.iter();
                let is_under_way =
                    asked.any(|asked| Some(asked.ask) == waits_for && asked.change.is_some());
                close_box(around.front);
                around.front.messages.inform(if is_under_way {
                    STILL_ON_ITS_WAY
                } else {
                    UNCHANGED
                });
                Vec::new()
            }
            Wish::Send(request) => self.change(*request, around),
        }
    }

    fn change(&mut self, request: SprintRequest, around: &mut Around) -> Vec<Effect> {
        let (doing, name, done) = match &request {
            SprintRequest::Create { name, .. } => ("Creating", words::named(name), "created"),
            SprintRequest::Start { seen, .. } => {
                let name = Named::new(seen.id, &seen.name, all(around)).in_text();
                ("Starting", name, "started")
            }
            SprintRequest::Complete { seen, .. } => {
                let sprint = &seen.sprint;
                let name = Named::new(sprint.id, &sprint.name, all(around)).in_text();
                ("Completing", name, "completed")
            }
            // These only look.
            SprintRequest::BeforeStart { .. } | SprintRequest::BeforeEnd { .. } => {
                return Vec::new();
            }
        };
        let unclear = format!("It's unclear whether {name} was {done}. Look at the board first.");
        let waiting = format!("{doing} {name}...");
        self.ask(request, waiting, Some(unclear), around)
    }

    pub(super) fn on_yes(&mut self, yes: Yes, around: &mut Around) -> Vec<Effect> {
        around.front.dialogs.pop_front();
        match yes {
            Yes::GoOn(report) => {
                let form = SprintBox::complete(*report, all(around));
                show(form, around.front);
                Vec::new()
            }
            Yes::Look(id) => self.on_step(SprintStep::Complete(id), around),
            Yes::Start(request) => self.change(*request, around),
        }
    }

    pub(super) fn on_answer(&mut self, ask: u64, answer: SprintAnswer, around: &mut Around) {
        let at = self.asked.iter().position(|asked| asked.ask == ask);
        let Some(asked) = at.map(|at| self.asked.remove(at)) else {
            return;
        };
        let is_awaited =
            open_box(around.front).is_some_and(|sprint| sprint.waits_for() == Some(ask));
        if is_awaited {
            on_awaited(answer, around);
            return;
        }
        // The user has closed the box, so only what became of a change matters.
        if asked.change.is_none() {
            return;
        }
        let messages = &mut around.front.messages;
        match answer {
            SprintAnswer::Done(text) => messages.inform(&text),
            SprintAnswer::Failed(why) => messages.fail(&why),
            SprintAnswer::End {
                note: Some(note), ..
            } => messages.fail(&note),
            _ => messages.inform(UNCHANGED),
        }
    }

    /// Nobody will answer any more.
    pub(super) fn lose_answers(&mut self, front: &mut Front) {
        let asked = std::mem::take(&mut self.asked);
        for unclear in asked.into_iter().filter_map(|asked| asked.change) {
            front.messages.fail(&unclear);
        }
    }
}

/// Those of the board. `None` if nothing can be done with them, which the user
/// then knows.
fn to_change<'a>(around: &mut Around<'a>) -> Option<&'a [Sprint]> {
    if !around.front.finds_engine() {
        return None;
    }
    let why = match around.snapshot {
        None => NO_DATA.into(),
        Some(s) if !s.board.has_sprints() => NO_SPRINTS.into(),
        Some(s) => match s.denies_sprints() {
            Some(project) => may_not(Right::Sprints, project),
            None => return Some(&s.sprints),
        },
    };
    around.front.messages.inform(&why);
    None
}

/// What to say as long as Jira hasn't told whether there are any.
fn none_yet(around: &Around) -> Option<String> {
    not_loaded("The sprints aren't", around.snapshot?)
}

/// All of the board, as far as they are known.
fn all<'a>(around: &Around<'a>) -> &'a [Sprint] {
    around.snapshot.map_or(&[], |s| &s.sprints)
}

fn show(sprint: SprintBox, front: &mut Front) {
    close_box(front);
    front.dialogs.push_front(Dialog::Sprint(Box::new(sprint)));
}

fn open_box(front: &mut Front) -> Option<&mut SprintBox> {
    front.dialogs.iter_mut().find_map(|dialog| match dialog {
        Dialog::Sprint(sprint) => Some(&mut **sprint),
        _ => None,
    })
}

fn close_box(front: &mut Front) {
    let is_other = |dialog: &Dialog| !matches!(dialog, Dialog::Sprint(_));
    front.dialogs.retain(is_other);
}

fn on_awaited(answer: SprintAnswer, around: &mut Around) {
    let known = all(around);
    match answer {
        SprintAnswer::Start { sprint, active } => {
            let zone = around.time_zone;
            let today = zone.to_datetime(around.drawn_at).date();
            let name = Named::new(sprint.id, &sprint.name, known);
            let form = SprintBox::start(&name, sprint, &active, today, zone);
            show(form, around.front);
        }
        SprintAnswer::End { report, note } => {
            let name = Named::new(report.sprint.id, &report.sprint.name, known);
            let text = words::report(&name, &report, note.as_deref());
            let yes = if report.blocking.is_empty() {
                Yes::GoOn(Box::new(report))
            } else {
                Yes::Look(report.sprint.id)
            };
            ask_user(&text, yes, around.front);
            close_box(around.front);
        }
        SprintAnswer::NeedsConfirmation { question, active } => {
            let sprint = open_box(around.front);
            let Some(SprintRequest::Start {
                seen,
                goal,
                starts,
                ends,
                ..
            }) = sprint.and_then(SprintBox::stop_waiting)
            else {
                return;
            };
            let request = SprintRequest::Start {
                seen,
                goal,
                starts,
                ends,
                agreed: Some(active),
            };
            ask_user(&[question], Yes::Start(Box::new(request)), around.front);
        }
        SprintAnswer::Done(text) => {
            close_box(around.front);
            around.front.messages.inform(&text);
        }
        SprintAnswer::Failed(why) => on_failed(&why, around.front),
    }
}

/// What is typed stays for another try. For the end of a sprint, the user
/// needs to see first what is left in it.
fn on_failed(why: &str, front: &mut Front) {
    let Some(sprint) = open_box(front) else {
        return;
    };
    let request = sprint.stop_waiting();
    if let Some(SprintRequest::Complete { seen, .. }) = request {
        let text = [why.into(), String::new(), LOOK_AGAIN.into()];
        ask_user(&text, Yes::Look(seen.sprint.id), front);
        close_box(front);
    } else if !sprint.say_problem(why) {
        close_box(front);
        front.messages.fail(why);
    }
}

fn ask_user(text: &[String], yes: Yes, front: &mut Front) {
    let question = Question::sprint(text, yes);
    front.ask_before(question, |dialog| matches!(dialog, Dialog::Sprint(_)));
}

/// What can be done with those that are active, or with the others.
fn steps(sprints: &[Sprint], is_active: bool) -> impl Iterator<Item = (String, Target)> {
    let listed = sprints.iter().filter(move |x| x.active == is_active);
    listed.map(|sprint| {
        let name = Named::new(sprint.id, &sprint.name, sprints);
        let (label, step) = if sprint.active {
            (name.complete(), SprintStep::Complete(sprint.id))
        } else {
            (name.start(), SprintStep::Start(sprint.id))
        };
        (label, Target::Sprint(step))
    })
}
