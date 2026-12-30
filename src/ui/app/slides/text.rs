//! `:demo text`: an AI program writes what is on the slides, and the user goes on with it.

use uuid::Uuid;

use super::{NOT_HERE, SlidesPart, named, not_open};
use crate::domain::slides::SlidesByAi;
use crate::domain::{AiRequest, StoryKey};
use crate::ui::app::told::ToldWish;
use crate::ui::hits::Target;
use crate::ui::text::clean;

const WHICH: &str = "Which slides may an AI write?";
const OTHERS: &str = "Only those without my own text";
const TOO_LATE: &str = "The login changed meanwhile, so the texts of the slides are gone.";

impl SlidesPart<'_> {
    /// The same command stops the AI that writes them.
    pub(super) fn write_texts(&mut self) -> ToldWish {
        if let Some(id) = self.under_way {
            return ToldWish::StopAi(id);
        }
        let Some(screen) = self.open() else {
            return not_open();
        };
        if let Some(why) = screen.nothing_to_give() {
            return ToldWish::Say(why.into(), None);
        }
        let own = screen.with_own_text();
        if own.is_empty() {
            return self.let_ai_write(false);
        }
        let has_others = screen
            .deck()
            .is_some_and(|deck| deck.slides.len() > own.len());
        let all = format!("All, and replace my text for {}", names(&own));
        let others = (OTHERS.into(), Target::WriteSlides { also_own: false });
        let others = has_others.then_some(others);
        let all = (all, Target::WriteSlides { also_own: true });
        ToldWish::Choose(WHICH.into(), others.into_iter().chain([all]).collect())
    }

    /// The engine asks first if the user hasn't agreed yet.
    pub(in crate::ui::app) fn let_ai_write(&mut self, also_own: bool) -> ToldWish {
        let screen = self.screen.as_mut();
        let sent = screen.and_then(|screen| screen.send_to_ai(also_own));
        let Some((goal, stories)) = sent else {
            self.around.front.messages.inform(NOT_HERE);
            return ToldWish::Nothing;
        };
        ToldWish::LetAi(AiRequest::Slides {
            id: Uuid::new_v4(),
            goal,
            stories,
            agreed: None,
        })
    }

    /// Gives back what is left to say, which can name an action as `{action}`.
    pub(in crate::ui::app) fn on_written(
        &mut self,
        written: SlidesByAi,
    ) -> Option<(String, Option<Target>)> {
        self.around.front.messages.forget_news();
        let SlidesByAi {
            by,
            texts,
            left_out,
        } = written;
        let screen = self.screen.as_mut();
        let placed = screen.and_then(|screen| screen.on_texts(texts));
        let Some((placed, kept)) = placed else {
            self.around.front.messages.fail(TOO_LATE);
            return None;
        };
        let by = clean(&by);
        let mut said = if placed.is_empty() {
            format!("{by} wrote no text that is on a slide now.")
        } else {
            let placed = names(&placed);
            format!("{by} wrote the text for {placed}. Read it first: {{edit}} opens a slide.")
        };
        if !kept.is_empty() {
            let kept = names(&kept);
            said = format!("{said} You have changed {kept} meanwhile, so your text stays.");
        }
        if !left_out.is_empty() {
            let left_out = names(&left_out);
            said =
                format!("{said} It wrote nothing of use for {left_out}, so nothing changed there.");
        }
        let offer = (!self.is_open).then_some(Target::Typed(":demo"));
        Some((said, offer))
    }
}

/// Such as `PAY-1, PAY-2 and 3 others`.
fn names(keys: &[StoryKey]) -> String {
    named(keys.iter().map(|key| clean(&key.0)).collect())
}
