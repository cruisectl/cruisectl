//! What a push of an agent's branch would send. The user reads it before anything goes to
//! GitHub, the weakened checks first.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use uuid::Uuid;

use super::fields::{EDIT, Fields};
use super::reader::{Reader, is_plain};
use super::settle::{Text, of_change, ours, quoted};
use super::start::page::{LEAST_INSIDE, Page, hint};
use super::{Form, FormStep};
use crate::domain::{AgentRequest, PushOrder, ToPush};
use crate::ui::app::hints::Hint;
use crate::ui::screens::View;
use crate::ui::screens::words::count;
use crate::ui::text::clean;

/// For the reason, with a row above it that says who reads it, and an empty one.
const ROWS_OF_REASON: u16 = 4;
/// The name of the only field.
const REASON: &str = "Reason";
const SEND: &str = "Push";
/// For the title, the problem, the keys and an empty one.
const FIXED_ROWS: u16 = 4;

const LOOKING: &str = "Looking at the branch. Nothing is pushed yet.";
const PUSHING: &str = "Pushing. It is looked at once more before.";
/// How the engine begins the note with the step that runs.
const STEP: &str = "Push: ";
const ONLY_HERE: &str = "Your reason stays on this computer, with the agent in :agents.";

const AGAIN: &str = "The answer to an earlier push was lost. If somebody has deleted its commits on \
     GitHub since then, this push brings them back.";

const SAY_YES: &str = "Press y to push.";
const ACCEPT_FIRST: &str = "Press a to accept it. Then write why.";
const NOT_READ: &str = "Read it to the end first.";
const EMPTY: &str = "Write why this is fine.";
const TOO_LONG: &str = "A reason has at most 300 characters. Make it shorter.";
const CHANGED: &str = "Something else would be pushed now. Read it before you say yes.";

#[derive(Debug)]
struct PushForm {
    session: Uuid,
    /// The name of the session, which is safe to show.
    name: String,
    /// `None` until the engine has looked.
    facts: Option<ToPush>,
    /// What there is to read about them.
    texts: Vec<Text>,
    reader: Reader,
    /// Only the reason, and the row that sends it.
    reason: Fields,
    is_writing: bool,
    problem: Option<&'static str>,
    /// The user has to see it before their next key.
    is_new: bool,
}

/// `name` is the name of the session, and it is safe to show.
pub fn open(session: Uuid, name: String) -> Box<dyn Form> {
    Box::new(PushForm {
        session,
        name,
        facts: None,
        texts: Vec::new(),
        reader: Reader::default(),
        reason: Fields::default()
            .long_or(REASON, "", "Say why this is fine.")
            .and_send(),
        is_writing: false,
        problem: None,
        is_new: false,
    })
}

fn texts_about(facts: &ToPush) -> Vec<Text> {
    let mut texts = Vec::new();
    if facts.is_again {
        texts.extend([ours(AGAIN.to_string()), Text::Gap]);
    }
    let all = facts.weakened.len();
    if all > 0 {
        texts.push(ours(match all {
            1 => "The branch weakens a check, compared with the main branch. Is that fine?".into(),
            _ => format!(
                "The branch weakens {all} checks, compared with the main branch. Is that fine?"
            ),
        }));
    }
    for (at, change) in (1..).zip(&facts.weakened) {
        texts.push(Text::Gap);
        if all > 1 {
            texts.push(ours(format!("{at} of {all}:")));
        }
        texts.extend(of_change(change, Some(&facts.folder)));
    }
    if all > 0 {
        texts.push(Text::Gap);
    }
    let goes = count(facts.commits, "commit goes", "commits go");
    let repo = clean(&facts.repo);
    texts.push(ours(format!("{goes} to {repo} on GitHub:")));
    texts.extend(facts.titles.iter().flat_map(|title| quoted(title)));
    let more = facts.commits.saturating_sub(facts.titles.len());
    if more > 0 {
        texts.push(ours(format!("And {more} more.")));
    }
    if facts.files > 0 {
        let files = count(facts.files, "file has changes", "files have changes");
        let stay = format!("{files} that are in no commit. They stay in the work folder.");
        texts.extend([Text::Gap, ours(stay)]);
    }
    texts
}

impl PushForm {
    fn needs_reason(&self) -> bool {
        let facts = self.facts.as_ref();
        facts.is_some_and(|facts| !facts.weakened.is_empty())
    }

    fn title(&self) -> String {
        match &self.facts {
            Some(facts) => format!("Push the branch {}", clean(&facts.branch)),
            None => format!("Push the branch of {}", self.name),
        }
    }

    fn hints(&self) -> Vec<Hint> {
        let letter = |keys: &str, what, c| hint(keys, what, KeyCode::Char(c));
        let [below, above] = self.reader.hints();
        let hints = if self.facts.is_none() {
            vec![]
        } else if self.is_writing {
            [self.reason.send_hint(SEND), below, above]
                .into_iter()
                .chain(self.reason.hints().into_iter().map(Some))
                .chain([Some(hint("Esc", "Back", KeyCode::Esc))])
                .collect()
        } else {
            let yes = if self.needs_reason() {
                letter("a", "Accept", 'a')
            } else {
                letter("y", "Push", 'y')
            };
            let close = hint("Esc", "Close", KeyCode::Esc);
            vec![Some(yes), below, above, Some(close)]
        };
        hints.into_iter().flatten().collect()
    }

    fn push(&mut self) -> FormStep {
        let Some(facts) = &self.facts else {
            return FormStep::Stay;
        };
        let reason = self.reason.text(REASON).trim();
        self.problem = if !self.reader.is_read() {
            Some(NOT_READ)
        } else if !self.needs_reason() {
            None
        } else if !clean(reason).contains(char::is_alphanumeric) {
            Some(EMPTY)
        } else if reason.chars().count() > PushOrder::LONGEST_REASON {
            Some(TOO_LONG)
        } else {
            None
        };
        if self.problem.is_some() {
            return FormStep::Stay;
        }
        FormStep::AskAgent(Box::new(AgentRequest::Push(Box::new(PushOrder {
            session: self.session,
            commit: facts.commit.clone(),
            weakened: facts.weak_ids(),
            is_again: facts.is_again,
            reason: self.needs_reason().then(|| reason.into()),
        }))))
    }

    fn on_reason_key(&mut self, key: KeyEvent) -> FormStep {
        if self.reason.sends(key) {
            return self.push();
        }
        match key.code {
            _ if key == EDIT => return FormStep::Edit(self.reason.text(REASON).into()),
            KeyCode::Esc => self.is_writing = false,
            KeyCode::PageDown | KeyCode::PageUp => self.reader.scroll(key),
            _ => self.reason.on_key(key),
        }
        FormStep::Stay
    }

    /// What the engine does right now, if it has said so.
    fn step(&self, view: &View) -> Option<String> {
        let mut sessions = view.snapshot.sessions.iter();
        let session = sessions.find(|session| session.id == self.session)?;
        let note = session.notes.iter().find(|note| note.starts_with(STEP))?;
        Some(clean(note))
    }
}

impl Form for PushForm {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        // A blank one stands above it, and below it the one that sends it.
        let (for_reason, to_send) = if self.is_writing {
            (ROWS_OF_REASON + 2, 1)
        } else {
            (0, 0)
        };
        let step: Vec<String> = self.step(view).into_iter().collect();
        let rows_of_step = u16::try_from(step.len()).unwrap_or(0);
        // The hints name what can be scrolled, so the rows have to be known before.
        let visible = self.reader.visible(
            &self.texts,
            Rect {
                height: area
                    .height
                    .saturating_sub(FIXED_ROWS + rows_of_step + for_reason + to_send),
                ..area
            },
        );
        let page = Page {
            title: &self.title(),
            about: &step,
            least_inside: LEAST_INSIDE,
            problem: self.problem,
            send: self
                .is_writing
                .then(|| self.reason.send_row(SEND))
                .flatten(),
            hints: &self.hints(),
        };
        let inside = page.draw(frame, area, view);
        let rows = [Constraint::Fill(1), Constraint::Length(for_reason)];
        let [text, below] = Layout::vertical(rows).areas(inside);
        // The arrows scroll it, and the first row is where one reads on.
        view.hits.choose(text);
        for (row, line) in visible.into_iter().zip(text.rows()) {
            frame.render_widget(Line::raw(row), line);
        }
        if self.is_writing {
            let row = Constraint::Length(1);
            let [_, above, reason] = Layout::vertical([row, row, Constraint::Fill(1)]).areas(below);
            frame.render_widget(Line::styled(ONLY_HERE, view.theme.dim()), above);
            self.reason.draw(frame, reason, view);
        }
    }

    fn on_key(&mut self, key: KeyEvent) -> FormStep {
        self.problem = self
            .problem
            .filter(|why| *why == CHANGED && self.is_writing);
        if self.is_writing {
            return self.on_reason_key(key);
        }
        if !is_plain(key) {
            self.reader.scroll(key);
            return FormStep::Stay;
        }
        match key.code {
            KeyCode::Esc => return FormStep::Close,
            KeyCode::Char('y') if !self.needs_reason() => return self.push(),
            // Who hasn't read all of it can write too, but not send. If the field stayed closed,
            // the letters of who types on would be keys.
            KeyCode::Char('a') if self.needs_reason() => {
                self.is_writing = true;
                self.reason.begin();
                self.problem = (!self.reader.is_read()).then_some(NOT_READ);
            }
            KeyCode::Enter | KeyCode::Char('y' | 'a') if self.facts.is_some() => {
                self.problem = Some(if self.needs_reason() {
                    ACCEPT_FIRST
                } else {
                    SAY_YES
                });
            }
            _ => self.reader.scroll(key),
        }
        FormStep::Stay
    }

    fn is_answer(&self, key: KeyEvent) -> bool {
        if self.is_writing {
            self.reason.sends(key)
        } else {
            key.code == KeyCode::Char('y')
        }
    }

    fn asks_anew(&mut self) -> bool {
        std::mem::take(&mut self.is_new)
    }

    fn on_point(&mut self, text: &str, limit: usize, column: usize) {
        self.reason.on_point(text, limit, column);
    }

    fn on_paste(&mut self, text: &str) {
        if self.is_writing {
            self.reason.paste_long(text);
        }
    }

    fn on_text(&mut self, text: String) {
        self.reason.edited(text);
    }

    fn has_unkept_text(&self) -> bool {
        !self.reason.text(REASON).trim().is_empty()
    }

    fn on_to_push(&mut self, facts: &ToPush) {
        self.problem = self.facts.is_some().then_some(CHANGED);
        self.texts = texts_about(facts);
        self.facts = Some(facts.clone());
        self.reader.start_anew();
        self.is_writing &= self.needs_reason();
        self.is_new = true;
    }

    fn waits_for(&self) -> &'static str {
        if self.facts.is_none() {
            LOOKING
        } else {
            PUSHING
        }
    }
}
