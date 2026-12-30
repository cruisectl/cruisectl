//! `:report text`: an AI program turns the open page into sentences, and the user goes on
//! with them.

use uuid::Uuid;

use super::{App, Effect, NOT_HERE};
use crate::domain::AiRequest;
use crate::domain::report::ToldPage;
use crate::ui::Cmd;
use crate::ui::app::posts::unsaved_hours;
use crate::ui::app::questions::{Answer, Question};
use crate::ui::hits::Target;
use crate::ui::screens::report::ReportScreen;
use crate::ui::screens::report::text::TurnToText;

const IS_THERE: &str = "This is the text. Press {reload} to let an AI write it anew.";
const HERE: &str = "Here is the text. The list stays: {back} goes back to it.";
const IS_WRITTEN: &str = "An AI is still writing. Type :report text to stop it.";
const EMPTY: &str = "An empty text isn't kept, so yours is as it was.";
const GONE: &str = "The login changed, so your text of the report is gone.";
const TOO_LATE: &str = "The login changed meanwhile, so the text of the report is gone.";

impl App {
    /// The same command shows a text, stops the AI that writes one, or starts it.
    pub(super) fn turn_to_text(&mut self) -> Vec<Effect> {
        if self.open_report().is_none() {
            self.say_not_open();
            return Vec::new();
        }
        let turned = self.report_screen().map(ReportScreen::turn_to_text);
        if let Some(TurnToText::Shown) = turned {
            return Vec::new();
        }
        if let Some(id) = self.text_under_way() {
            return self.stop_ai(id);
        }
        if let Some(TurnToText::WasShown) = turned {
            let text = self.with_keys(IS_THERE.into());
            self.front.messages.inform(&text);
            return Vec::new();
        }
        self.write_text()
    }

    fn text_under_way(&self) -> Option<Uuid> {
        self.request_under_way(|wanted| match wanted {
            AiRequest::Report { id, .. } => Some(*id),
            _ => None,
        })
    }

    /// The engine asks first if the user hasn't agreed yet.
    pub(in crate::ui::app) fn write_text(&mut self) -> Vec<Effect> {
        let Some(page) = self.open_report().and_then(ReportScreen::to_tell) else {
            self.front.messages.inform(NOT_HERE);
            return Vec::new();
        };
        let id = Uuid::new_v4();
        let request = AiRequest::Report {
            id,
            page: Box::new(page.clone()),
            agreed: None,
        };
        let account = self.account();
        let effects = self.send_to_ai(account, request);
        if !effects.is_empty()
            && let Some(screen) = self.report_screen()
        {
            screen.note_asked(id, page);
        }
        effects
    }

    /// Only for a text that is on the screen.
    pub(super) fn run_on_text(&mut self, cmd: Cmd) -> Vec<Effect> {
        if cmd == Cmd::Edit {
            return self.edit_report();
        }
        // Only one text at a time, so the user can stop it with the same command.
        if self.text_under_way().is_some() {
            self.front.messages.inform(IS_WRITTEN);
            return Vec::new();
        }
        let is_at_risk = |screen: &ReportScreen| screen.has_text_at_risk();
        if self.open_report().is_some_and(is_at_risk) {
            self.front.dialogs.push_back(Question::write_anew().into());
            return Vec::new();
        }
        self.write_text()
    }

    /// Not while it is written anew, or the changes would be gone a moment later.
    fn edit_report(&mut self) -> Vec<Effect> {
        let under_way = self.text_under_way();
        let Some(screen) = self.report_screen() else {
            return Vec::new();
        };
        if under_way.is_some_and(|id| screen.is_rewritten_by(id)) {
            self.front.messages.inform(IS_WRITTEN);
            return Vec::new();
        }
        let text = screen.edit_text();
        text.map(Effect::EditText).into_iter().collect()
    }

    pub(in crate::ui::app) fn on_told(&mut self, id: Option<Uuid>, told: ToldPage) {
        self.front.messages.forget_news();
        let is_open = self.open_report().is_some();
        let screen = self.report_screen();
        let placed = id
            .zip(screen)
            .and_then(|(id, screen)| screen.on_told(id, told));
        match placed {
            None => self.front.messages.fail(TOO_LATE),
            Some((_, true)) if is_open => {
                let text = self.with_keys(HERE.into());
                self.front.messages.inform(&text);
            }
            Some((days, _)) => {
                let text = format!("The text for {days} is ready. :report text shows it there.");
                let offer = (!is_open).then_some(Target::Typed(":report"));
                self.front.messages.inform_with(&text, offer);
            }
        }
    }

    /// What came back from the user's editor. `false` if it wasn't a report.
    pub(in crate::ui::app) fn on_report_text(&mut self, text: Option<&str>) -> bool {
        let screen = self.report_screen();
        let counts = screen.and_then(|screen| screen.on_text_edited(text));
        if counts == Some(false) {
            self.front.messages.fail(EMPTY);
        }
        counts.is_some()
    }

    /// The pages that the user worked on, and that the end of the program would lose.
    pub(in crate::ui::app) fn unsaved_pages(&self) -> [Option<String>; 3] {
        let mut pages = self.pages.iter();
        let screen = pages.find_map(|page| page.screen.report());
        let days = screen.and_then(ReportScreen::unsaved_text);
        let text = days.map(|days| format!("Your text for {days} is in no file yet."));
        [self.unsaved_slides(), screen.and_then(unsaved_hours), text]
    }

    pub(super) fn forget_report_texts(&mut self) {
        self.drop_waiting_reports();
        let screen = self.report_screen();
        if screen.is_some_and(ReportScreen::forget_texts) {
            self.front.messages.fail(GONE);
        }
    }
}

impl Question {
    pub(in crate::ui::app) fn write_anew() -> Self {
        let paragraphs = vec![
            "You have changed this text, and it is in no file yet.".into(),
            "Let an AI write it anew, without your changes?".into(),
        ];
        Self::new(paragraphs, Answer::WriteAnew).after_no("Your text stays as it is.")
    }
}
