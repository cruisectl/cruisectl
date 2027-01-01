//! `:report text`: an AI program turns the open page into sentences, and the user goes on
//! with them.

use uuid::Uuid;

use super::{Effect, NOT_HERE, ReportPart};
use crate::domain::AiRequest;
use crate::domain::report::ToldPage;
use crate::ui::Cmd;
use crate::ui::app::questions::{Answer, Question};
use crate::ui::app::told::ToldWish;
use crate::ui::hits::Target;
use crate::ui::screens::report::ReportScreen;
use crate::ui::screens::report::text::TurnToText;

const IS_THERE: &str = "This is the text. Press {reload} to let an AI write it anew.";
const HERE: &str = "Here is the text. The list stays: {back} goes back to it.";
const IS_WRITTEN: &str = "An AI is still writing. Type :report text to stop it.";
const EMPTY: &str = "An empty text isn't kept, so yours is as it was.";
const GONE: &str = "The login changed, so your text of the report is gone.";
const TOO_LATE: &str = "The login changed meanwhile, so the text of the report is gone.";

impl ReportPart<'_> {
    /// The same command shows a text, stops the AI that writes one, or starts it.
    pub(super) fn turn_to_text(&mut self) -> ToldWish {
        if !self.is_open {
            self.say_not_open();
            return ToldWish::Nothing;
        }
        let turned = self.screen.as_mut().map(|screen| screen.turn_to_text());
        if let Some(TurnToText::Shown) = turned {
            return ToldWish::Nothing;
        }
        if let Some(id) = self.under_way {
            return ToldWish::StopAi(id);
        }
        if let Some(TurnToText::WasShown) = turned {
            return ToldWish::Say(IS_THERE.into(), None);
        }
        self.write_text()
    }

    /// The engine asks first if the user hasn't agreed yet.
    pub(in crate::ui::app) fn write_text(&mut self) -> ToldWish {
        let Some(page) = self.open().and_then(ReportScreen::to_tell) else {
            self.around.front.messages.inform(NOT_HERE);
            return ToldWish::Nothing;
        };
        if !self.around.front.finds_engine() {
            return ToldWish::Nothing;
        }
        let id = Uuid::new_v4();
        if let Some(screen) = &mut self.screen {
            screen.note_asked(id, page.clone());
        }
        ToldWish::LetAi(AiRequest::Report {
            id,
            page: Box::new(page),
            agreed: None,
        })
    }

    /// Only for a text that is on the screen.
    pub(super) fn run_on_text(&mut self, cmd: Cmd) -> ToldWish {
        if cmd == Cmd::Edit {
            return self.edit_text();
        }
        // Only one text at a time, so the user can stop it with the same command.
        if self.under_way.is_some() {
            self.around.front.messages.inform(IS_WRITTEN);
            return ToldWish::Nothing;
        }
        if self.open().is_some_and(ReportScreen::has_text_at_risk) {
            let question = Question::write_anew().into();
            self.around.front.dialogs.push_back(question);
            return ToldWish::Nothing;
        }
        self.write_text()
    }

    /// Not while it is written anew, or the changes would be gone a moment later.
    fn edit_text(&mut self) -> ToldWish {
        let Some(screen) = &mut self.screen else {
            return ToldWish::Nothing;
        };
        if self.under_way.is_some_and(|id| screen.is_rewritten_by(id)) {
            self.around.front.messages.inform(IS_WRITTEN);
            return ToldWish::Nothing;
        }
        let text = screen.edit_text().map(Effect::EditText);
        text.map_or(ToldWish::Nothing, ToldWish::Do)
    }

    /// Gives back what is left to say, which can name an action as `{action}`.
    pub(in crate::ui::app) fn on_told(
        &mut self,
        id: Option<Uuid>,
        told: ToldPage,
    ) -> Option<&'static str> {
        let messages = &mut self.around.front.messages;
        messages.forget_news();
        let placed = id
            .zip(self.screen.as_mut())
            .and_then(|(id, screen)| screen.on_told(id, told));
        match placed {
            None => messages.fail(TOO_LATE),
            Some((_, true)) if self.is_open => return Some(HERE),
            Some((days, _)) => {
                let text = format!("The text for {days} is ready. :report text shows it there.");
                let offer = (!self.is_open).then_some(Target::Typed(":report"));
                messages.inform_with(&text, offer);
            }
        }
        None
    }

    /// What came back from the user's editor. `false` if it wasn't a report.
    pub(in crate::ui::app) fn on_edited(&mut self, text: Option<&str>) -> bool {
        let screen = self.screen.as_mut();
        let counts = screen.and_then(|screen| screen.on_text_edited(text));
        if counts == Some(false) {
            self.around.front.messages.fail(EMPTY);
        }
        counts.is_some()
    }

    pub(super) fn forget_texts(&mut self) {
        let screen = self.screen.as_mut();
        if screen.is_some_and(|screen| screen.forget_texts()) {
            self.around.front.messages.fail(GONE);
        }
    }
}

/// Why the end of the program would lose something.
pub(in crate::ui::app) fn unsaved_text(screen: &ReportScreen) -> Option<String> {
    let days = screen.unsaved_text()?;
    Some(format!("Your text for {days} is in no file yet."))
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
