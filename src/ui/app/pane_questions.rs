//! What to ask before something happens with a terminal.
//!
//! Texts and addresses come from programs, so the user sees all of them, with a
//! name for each sign that would be hidden.

use uuid::Uuid;

use super::App;
use super::dialogs::Dialog;
use super::pane_input::{amount, judged};
use super::panes::Panes;
use super::pasted::Texts;
use super::pasting::with_hidden_shown;
use super::questions::{Answer, Question};
use super::stopping::about_stop;
use crate::terminal::link_host;
use crate::ui::text::clean;

impl Question {
    /// For a program that would take each line for Enter, or a text with signs
    /// that nobody can see.
    /// `names` are those of all the programs that would get it. Without any, there
    /// is no doubt about the program.
    pub fn paste(texts: Texts, names: &[String]) -> Self {
        let (paragraphs, is_odd) = about_paste(&texts, names);
        let after_no = if texts.are_notes {
            "Nothing was pasted. C lists your notes as given."
        } else {
            "Nothing was pasted."
        };
        Self::new(paragraphs, Answer::Paste(texts))
            .needs_reading(is_odd)
            .after_no(after_no)
    }

    pub fn copy(session: Uuid, name: &str, text: String) -> Self {
        let (paragraphs, is_odd) = about_copy(name, &text);
        Self::new(paragraphs, Answer::Copy(session, text))
            .needs_reading(is_odd)
            .after_no("The clipboard stays as it is.")
    }

    /// `None` if it isn't an address of the web.
    pub fn link(address: String) -> Option<Self> {
        let host = link_host(&address)?;
        let (lines, _) = judged(&address);
        let mut paragraphs = vec![format!("Open a page of {} in the browser?", clean(&host))];
        paragraphs.push(String::new());
        paragraphs.extend(lines);
        Some(Self::new(paragraphs, Answer::Link(address)))
    }
}

impl App {
    /// After a snapshot, a session can have another name than in a question that
    /// is open. One that is gone keeps its name there.
    pub(super) fn follow_names(&mut self) {
        let mut dialogs = std::mem::take(&mut self.front.dialogs);
        for dialog in &mut dialogs {
            let Dialog::Question(question) = dialog else {
                continue;
            };
            let paragraphs = match &question.yes {
                Answer::Paste(texts) if self.panes.are_named(&texts.sessions) => {
                    Some(about_paste(texts, &self.panes.names_for(texts)).0)
                }
                Answer::Copy(id, text) => self
                    .panes
                    .current_name(*id)
                    .map(|name| about_copy(&name, text).0),
                Answer::Stop(id, unsaved) => self
                    .panes
                    .current_name(*id)
                    .map(|name| about_stop(&name, unsaved)),
                _ => None,
            };
            if let Some(paragraphs) = paragraphs {
                question.say(paragraphs);
            }
        }
        self.front.dialogs = dialogs;
    }
}

fn with_text(first: String, lines: Vec<String>) -> Vec<String> {
    let mut paragraphs = vec![first, String::new()];
    paragraphs.extend(lines);
    paragraphs
}

/// Whether the text has hidden signs comes with it.
fn about_paste(texts: &Texts, names: &[String]) -> (Vec<String>, bool) {
    let (lines, is_odd) = with_hidden_shown(&texts.text);
    let (into, who) = match names {
        [] => (String::new(), "The program"),
        [name] => (format!(" into {name}"), "The program"),
        names => (format!(" into {} sessions", names.len()), "The programs"),
    };
    let what = match lines.len() {
        _ if is_odd => "this text".into(),
        1 => "1 line".into(),
        lines => format!("{lines} lines"),
    };
    let first = if is_odd {
        format!("Paste {what}{into}? It has hidden signs, shown as <U+...>.")
    } else {
        format!("Paste {what}{into}? {who} may run each of them at once.")
    };
    let mut paragraphs = vec![first];
    if names.len() > 1 {
        paragraphs.extend(names.iter().map(|name| format!("- {name}")));
    }
    paragraphs.push(String::new());
    paragraphs.extend(lines);
    (paragraphs, is_odd)
}

/// Whether the text has hidden signs comes with it.
fn about_copy(name: &str, text: &str) -> (Vec<String>, bool) {
    let (lines, is_odd) = judged(text);
    let first = format!(
        "May {name} put texts into your clipboard until it ends? The first has {}:",
        amount(text)
    );
    (with_text(first, lines), is_odd)
}

impl Panes {
    fn are_named(&self, sessions: &[Uuid]) -> bool {
        sessions.iter().all(|id| self.current_name(*id).is_some())
    }
}
