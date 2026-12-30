//! `:demo text`: an AI program writes what is on the slides, and the user goes on with it.

use uuid::Uuid;

use super::{App, Effect, NOT_HERE, NOT_OPEN, named};
use crate::domain::slides::SlidesByAi;
use crate::domain::{AiRequest, StoryKey};
use crate::ui::hits::Target;
use crate::ui::text::clean;

const WHICH: &str = "Which slides may an AI write?";
const OTHERS: &str = "Only those without my own text";
const TOO_LATE: &str = "The login changed meanwhile, so the texts of the slides are gone.";

impl App {
    /// The same command stops the AI that writes them.
    pub(super) fn write_slide_texts(&mut self) -> Vec<Effect> {
        if let Some(id) = self.slides_under_way() {
            return self.stop_ai(id);
        }
        let Some(screen) = self.open_slides() else {
            let offer = Target::Typed(":demo");
            self.front.messages.inform_with(NOT_OPEN, Some(offer));
            return Vec::new();
        };
        if let Some(why) = screen.nothing_to_give() {
            let text = self.with_keys(why.into());
            self.front.messages.inform(&text);
            return Vec::new();
        }
        let own = screen.with_own_text();
        if own.is_empty() {
            return self.let_ai_write_slides(false);
        }
        let has_others = screen
            .deck()
            .is_some_and(|deck| deck.slides.len() > own.len());
        let all = format!("All, and replace my text for {}", names(&own));
        let others = (OTHERS.into(), Target::WriteSlides { also_own: false });
        let others = has_others.then_some(others);
        let all = (all, Target::WriteSlides { also_own: true });
        self.list_choices(WHICH, others.into_iter().chain([all]).collect());
        Vec::new()
    }

    fn slides_under_way(&self) -> Option<Uuid> {
        self.request_under_way(|wanted| match wanted {
            AiRequest::Slides { id, .. } => Some(*id),
            _ => None,
        })
    }

    /// The engine asks first if the user hasn't agreed yet.
    pub(in crate::ui::app) fn let_ai_write_slides(&mut self, also_own: bool) -> Vec<Effect> {
        let id = Uuid::new_v4();
        let screen = self.slides_screen();
        let sent = screen.and_then(|screen| screen.send_to_ai(also_own));
        let Some((goal, stories)) = sent else {
            self.front.messages.inform(NOT_HERE);
            return Vec::new();
        };
        let request = AiRequest::Slides {
            id,
            goal,
            stories,
            agreed: None,
        };
        let account = self.account();
        self.send_to_ai(account, request)
    }

    pub(in crate::ui::app) fn on_slides_written(&mut self, written: SlidesByAi) {
        self.front.messages.forget_news();
        let is_open = self.open_slides().is_some();
        let SlidesByAi {
            by,
            texts,
            left_out,
        } = written;
        let screen = self.slides_screen();
        let placed = screen.and_then(|screen| screen.on_texts(texts));
        let Some((placed, kept)) = placed else {
            self.front.messages.fail(TOO_LATE);
            return;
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
        let text = self.with_keys(said);
        let offer = (!is_open).then_some(Target::Typed(":demo"));
        self.front.messages.inform_with(&text, offer);
    }
}

/// Such as `PAY-1, PAY-2 and 3 others`.
fn names(keys: &[StoryKey]) -> String {
    named(keys.iter().map(|key| clean(&key.0)).collect())
}
