//! The question whether an agent may see the code of the chosen repo. It stands in the place of
//! the form as long as the settings allow none there.

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::draw::{CHANGE, TOO_SMALL, Value, draw_alone, named, with_ctrl};
use super::notes::HOW;
use super::{AgentSheet, AgentWish, Row};
use crate::clean::clean_lines;
use crate::domain::{AgentOffer, AgentToAllow, AgentYes, RepoToAllow};
use crate::ui::app::{Hint, place};
use crate::ui::forms::fields::beside_margin;
use crate::ui::hits::{Hits, Target};
use crate::ui::text::{clean, fit, listed, width, wrap};
use crate::ui::theme::Theme;

const NOT_CHOSEN: &str = "none may see this repo yet";
const NOTHING_YET: &str = "So no agent can start there. Choose one above to read what it would \
    see and who gets that. Nothing changes until you allow it.";
const CHOOSE: &str = "Choose an agent first.";
const CAN_SEE: &str = "It can then read the code, and change it in a work folder of its own. If you \
    start it for a story or ask it about a pull request, it also gets the text of that.";
const NOBODY_ELSE: &str = "As far as Ollama says, its model runs on this computer, so cruisectl \
    sends none of that to an AI service.";
const UNKNOWN: &str = "Nobody can say where its model runs, and so who gets that.";

impl AgentSheet {
    /// `None` if an agent may work in the chosen repo, or if a yes would help nothing there.
    pub(super) fn question(&self) -> Option<&RepoToAllow> {
        let repo = self.repo().filter(|repo| repo.agents.is_empty())?;
        let mut all = self.offer.to_allow.iter();
        all.find(|question| question.repo == repo.name)
    }

    /// Whether the user has to say first who may see the code.
    pub fn is_asking(&self) -> bool {
        self.question().is_some()
    }

    /// The one that the user has chosen, if any. None is chosen for them.
    fn candidate(&self) -> Option<&AgentToAllow> {
        let place = self.to_allow.checked_sub(1)?;
        self.question()?.agents.get(place)
    }

    /// Which question stands there, by the place of the agent. In another repo, none is chosen.
    pub fn asks_about(&self) -> Option<usize> {
        self.is_asking().then_some(self.to_allow)
    }

    /// Why a yes to this agent would help nothing. The engine doesn't ask Ollama for that.
    fn why_useless<'a>(&'a self, agent: &'a AgentToAllow) -> Option<&'a str> {
        let local = self.offer.local(&agent.id, agent.model.as_deref());
        let away = local.filter(|local| local.is_elsewhere);
        let away = away.and_then(|local| local.warning.as_deref());
        agent.why_not.as_deref().or(away)
    }

    /// For the arrows: "none" is one of the choices.
    pub(super) fn choices_to_allow(&self) -> usize {
        self.question().map_or(0, |asked| asked.agents.len() + 1)
    }

    /// What the user says yes to, once they have chosen somebody who can start.
    pub(super) fn allow(&mut self) -> AgentWish {
        if self.is_cut.get() {
            return AgentWish::Nothing;
        }
        let Some(agent) = self.candidate() else {
            self.say_problem(CHOOSE);
            return AgentWish::Nothing;
        };
        let seen = self
            .question()
            .filter(|_| self.why_useless(agent).is_none());
        seen.map_or(AgentWish::Nothing, |seen| {
            AgentWish::Allow(Box::new(AgentYes {
                story: self.offer.story.clone(),
                seen: seen.clone(),
                agent: agent.id.clone(),
                model: agent.model.clone(),
            }))
        })
    }

    fn can_allow(&self) -> bool {
        self.candidate()
            .is_some_and(|agent| self.why_useless(agent).is_none())
    }

    /// The settings allow this agent now, so the form goes on with it. What the user wrote and
    /// chose stays.
    pub fn allowed(&mut self, offer: AgentOffer, agent: &str) {
        self.take(offer);
        let agents = self.repo().map_or(&[][..], |repo| &repo.agents);
        let place = agents.iter().position(|other| other.id == agent);
        self.agent = place.unwrap_or(0);
        self.problem = None;
    }

    pub(super) fn value_to_allow(&self, rows: impl Fn(&str) -> Vec<String>) -> Value {
        let text = match (self.candidate(), self.question()) {
            (Some(agent), Some(asked)) => {
                let name = named(&agent.name, agent.model.as_deref());
                format!("{name} ({} of {})", self.to_allow, asked.agents.len())
            }
            _ => NOT_CHOSEN.into(),
        };
        Value {
            row: Row::Agent,
            name: "Agent",
            rows: rows(&text),
            why: Vec::new(),
            is_choice: true,
        }
    }

    /// `doing` stands in the place of the keys while the user waits.
    pub(super) fn draw_question(
        &self,
        frame: &mut Frame,
        inside: Rect,
        theme: Theme,
        hits: &Hits,
        doing: Option<&str>,
    ) {
        let [_, inner] = beside_margin(inside);
        let columns = usize::from(inner.width);
        let values = self.values(columns);
        let problem = self.why_not_allowed(columns);
        let of_values: usize = values.iter().map(Value::height).sum();
        // With an empty row above each text, and the row of the keys.
        let height = |texts: &[&Vec<Line>]| {
            let texts = texts.iter().filter(|text| !text.is_empty());
            of_values + 1 + texts.map(|text| text.len() + 1).sum::<usize>()
        };
        let room = usize::from(inside.height);
        // What went wrong can have a line that the user has to write into the settings.
        let mut texts = self.about_yes(columns, true);
        if height(&[&texts, &problem]) > room {
            texts = self.about_yes(columns, false);
        }
        let is_whole = height(&[&texts, &problem]) <= room;
        self.is_cut.set(!is_whole);
        let texts = if is_whole { texts } else { Vec::new() };
        if !is_whole && (problem.is_empty() || height(&[&problem]) > room) {
            return draw_alone(frame, inside, hits, (TOO_SMALL, theme.warning()), theme);
        }
        let rows = |rows: usize| Constraint::Length(u16::try_from(rows).unwrap_or(u16::MAX));
        let [top, question, below, _, keys] = Layout::vertical([
            rows(of_values + 1),
            rows(texts.len() + usize::from(!texts.is_empty())),
            rows(problem.len()),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(inside);
        let mut top = top.rows();
        for value in &values {
            self.draw_value(frame, &mut top, value, theme, hits);
        }
        let [_, question] = beside_margin(question);
        frame.render_widget(Paragraph::new(texts), question);
        if self.can_allow() {
            let first = Rect {
                height: question.height.min(1),
                ..question
            };
            frame.buffer_mut().set_style(first, theme.title());
        }
        let below = beside_margin(below)[1];
        frame.render_widget(Paragraph::new(problem).style(theme.danger()), below);
        self.draw_keys_to_allow(frame, (inside, keys), theme, hits, doing);
    }

    fn draw_keys_to_allow(
        &self,
        frame: &mut Frame,
        (inside, keys): (Rect, Rect),
        theme: Theme,
        hits: &Hits,
        doing: Option<&str>,
    ) {
        let mut hints = Vec::new();
        let mut at = keys;
        if let Some(doing) = doing {
            // Until there is an answer, a click on the form does nothing.
            hits.add(inside, Target::Nothing);
            hints.push(Hint::new("Esc", "Close", Target::key(KeyCode::Esc)));
            let text = fit(doing, usize::from(keys.width).saturating_sub(12)) + "   ";
            let used = u16::try_from(width(&text)).unwrap_or(0).min(keys.width);
            frame.render_widget(Line::raw(text), keys);
            at.x += used;
            at.width -= used;
        } else {
            hints.extend(
                (self.can_allow() && !self.is_cut.get()).then(|| with_ctrl('s', "Allow it")),
            );
            hints.push(Hint::new("\u{2192}", CHANGE, Target::key(KeyCode::Right)));
            if self.repos() > 1 {
                hints.push(Hint::new("Tab", "Next", Target::key(KeyCode::Tab)));
            }
            hints.push(Hint::new("Esc", "Cancel", Target::key(KeyCode::Esc)));
        }
        let line: Line = hints.iter().flat_map(|hint| hint.draw(theme)).collect();
        frame.render_widget(line, at);
        place(hits, at, &hints);
    }

    /// All that the user should know before the yes, in rows. What the agent still `needs` can be
    /// left out, as the form says it again before the start.
    fn about_yes(&self, columns: usize, needs: bool) -> Vec<Line<'static>> {
        let Some(question) = self.question() else {
            return Vec::new();
        };
        let texts = match self.candidate() {
            None => vec![NOTHING_YET.into()],
            // The reason is below.
            Some(agent) if self.why_useless(agent).is_some() => Vec::new(),
            Some(agent) => {
                let mut texts = self.of_agent(question, agent);
                let note = self.offer.note(&agent.id, agent.model.as_deref());
                let lacks = note.and_then(|note| note.needs.as_deref());
                texts.extend(
                    lacks
                        .filter(|_| needs)
                        .map(|x| format!("{} {HOW}", clean(x))),
                );
                texts
            }
        };
        let rows = texts.iter().flat_map(|text| wrap(text, columns));
        rows.map(Line::raw).collect()
    }

    fn of_agent(&self, question: &RepoToAllow, agent: &AgentToAllow) -> Vec<String> {
        let name = clean(&agent.name);
        let model = agent.model.as_deref();
        let local = self.offer.local(&agent.id, model);
        let note = self.offer.note(&agent.id, model);
        let receiver = note.and_then(|note| note.receiver.as_deref()).map(clean);
        let mut texts = vec![
            format!("May {name} see the code of {}?", clean(&question.repo)),
            CAN_SEE.into(),
        ];
        texts.push(match &receiver {
            _ if local.is_some_and(|local| local.is_here) => NOBODY_ELSE.into(),
            Some(receiver) => format!("All of that goes to {receiver}."),
            None => UNKNOWN.into(),
        });
        if let Some(local) = local {
            texts.extend(local.warning.iter().chain(&local.advice).map(|x| clean(x)));
        }
        let folders = names(&question.folders);
        texts.push(format!(
            "This is saved in your settings for {folders}, until you take it out there."
        ));
        texts.extend(lost(agent));
        if !agent.leaves_none.is_empty() {
            let projects = names(&agent.leaves_none);
            texts.push(format!(
                "No program is left then for stories of {projects}."
            ));
        }
        if !agent.takes_out.is_empty() {
            let projects = names(&agent.takes_out);
            let to = receiver.map_or(" out".into(), |to| format!(" to {to}"));
            texts.push(format!(
                "Another repo keeps the stories of {projects} on this computer. If you start \
                 {name} here for one of them, it still goes{to}."
            ));
        }
        texts
    }

    /// Why the last try didn't work, or why a yes to the chosen agent would help nothing. A line
    /// for the settings stays a line of its own.
    fn why_not_allowed(&self, columns: usize) -> Vec<Line<'static>> {
        // A command for a login is about an agent in another repo.
        let problem = self.problem.as_ref().filter(|x| x.command.is_none());
        let problem = problem.map(|problem| &*problem.why);
        let why = problem.or_else(|| self.why_useless(self.candidate()?));
        let why = clean_lines(why.unwrap_or_default());
        let rows = why.lines().flat_map(|line| wrap(line, columns));
        rows.map(Line::raw).collect()
    }
}

/// Which programs lose which stories. Those that lose the same ones share a sentence.
fn lost(agent: &AgentToAllow) -> Vec<String> {
    let mut all: Vec<(&[String], Vec<String>)> = Vec::new();
    for lost in &agent.loses {
        let program = clean(&lost.program);
        match all.iter_mut().find(|(those, _)| **those == lost.projects) {
            Some((_, programs)) => programs.push(program),
            None => all.push((&lost.projects, vec![program])),
        }
    }
    let sentence = |(projects, programs): (&[String], Vec<String>)| {
        format!(
            "{} then can't write or check stories of {} any more.",
            listed(&programs),
            names(projects)
        )
    };
    all.into_iter().map(sentence).collect()
}

fn names(all: &[String]) -> String {
    listed(&all.iter().map(|name| clean(name)).collect::<Vec<_>>())
}
