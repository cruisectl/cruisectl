//! What of a comment is on its way to the engine, and what is still in the user's
//! editor.

use jiff::{SignedDuration, Timestamp};
use uuid::Uuid;

use super::answers::ask_user;
use super::{
    Around, Effect, Engine, Front, PostYes, Posts, Question, What, has_typed, open_form_mut,
    rest_of_open, say_alone,
};
use crate::domain::{FoundText, KnownText, PostRequest, Typing, start_of};
use crate::story_draft::{EditedPost, EditorFile};
use crate::ui::editor::Edited;

/// So often at most, a text that is being typed goes to the engine.
const PAUSE: SignedDuration = SignedDuration::from_millis(500);
const FOUND: &str = "A text for this was still in your editor when its window was closed:";
const WAITS: &str = "The other text waits. Open this again to use it.";

#[derive(Debug, Default)]
pub(super) struct Saves {
    /// The versions that this window knows, the newest last.
    seen: Vec<Uuid>,
    /// The last save on its way: the number of the question and the version.
    keeping: Option<(u64, Uuid)>,
    kept_at: Option<Timestamp>,
    carried: Vec<Carried>,
    offer: Option<Offer>,
}

/// A file of the editor whose text is in the form. It goes once the engine has
/// saved that.
#[derive(Debug)]
struct Carried {
    text: KnownText,
    /// Says that this window still needs it.
    _file: Option<EditorFile>,
    /// The first question that had its text.
    sent_in: Option<u64>,
}

/// A text that the user may want, or not.
#[derive(Debug)]
struct Offer {
    text: String,
    file: Option<KnownText>,
    guard: Option<EditorFile>,
}

impl Saves {
    pub fn begin(&mut self, version: Uuid) {
        self.seen = vec![version];
    }

    pub fn seen(&self) -> &[Uuid] {
        &self.seen
    }

    /// Names the text of the form anew. Goes with everything that saves it.
    pub fn typing(&mut self) -> Typing {
        let now = Uuid::new_v4();
        let seen = self.seen.clone();
        self.seen.push(now);
        Typing {
            seen,
            now,
            edited: self.carried.iter().map(|one| one.text).collect(),
            edits: None,
            noticed: None,
        }
    }

    /// This question has all that the form has.
    pub fn note_sent(&mut self, ask: u64) {
        for one in &mut self.carried {
            one.sent_in = one.sent_in.or(Some(ask));
        }
    }

    /// The engine has saved what this question had, and calls it `version`. Older ones
    /// can't come back. `false` if it was another question.
    pub fn note_kept(&mut self, ask: u64, version: Uuid) -> bool {
        let Some((_, named)) = self.keeping.take_if(|(number, _)| *number == ask) else {
            return false;
        };
        let at = self.seen.iter().position(|seen| *seen == named);
        self.seen.drain(..at.unwrap_or(0));
        if !self.seen.contains(&version) {
            self.seen.insert(0, version);
        }
        self.carried
            .retain(|one| one.sent_in.is_none_or(|number| number > ask));
        true
    }

    /// The question that has the newest text, until the engine has saved it.
    pub fn last(&self) -> Option<u64> {
        self.keeping.map(|(ask, _)| ask)
    }

    /// Whether this question was the save on its way, which is over now.
    pub fn has_failed(&mut self, ask: u64) -> bool {
        self.keeping.take_if(|(number, _)| *number == ask).is_some()
    }

    /// Nobody knows what the engine got.
    pub fn lose_answers(&mut self) {
        self.keeping = None;
        for one in &mut self.carried {
            one.sent_in = None;
        }
    }

    fn is_soon(&self, now: Timestamp) -> bool {
        let is_soon = |at| (SignedDuration::ZERO..PAUSE).contains(&now.duration_since(at));
        self.kept_at.is_some_and(is_soon)
    }
}

impl Posts {
    /// Saves what is new, if nothing is on its way and the last time is long
    /// enough ago.
    pub(in crate::ui::app) fn keep(
        &mut self,
        now: Timestamp,
        around: &mut Around,
    ) -> Option<Effect> {
        let posting = open_form_mut(around.front)?;
        let has_to_wait = posting.saves.keeping.is_some() || posting.waits_for.is_some();
        if has_to_wait || posting.saves.is_soon(now) {
            return None;
        }
        let effect = self.keep_now(around)?;
        if let Some(posting) = open_form_mut(around.front) {
            posting.saves.kept_at = Some(now);
        }
        Some(effect)
    }

    /// Saves what is new at once. The engine does one after the other.
    pub(in crate::ui::app) fn keep_now(&mut self, around: &mut Around) -> Option<Effect> {
        let is_connected = around.front.engine == Engine::Connected;
        let posting = open_form_mut(around.front).filter(|x| x.is_dirty && is_connected)?;
        let (account, post) = (posting.account.clone(), posting.typed()?);
        let version = post.typing.now;
        let effect = self.ask(account, PostRequest::Keep(post), What::Keep, around);
        let ask = around.front.last_ask;
        let posting = open_form_mut(around.front)?;
        posting.is_dirty = false;
        posting.saves.keeping = Some((ask, version));
        posting.saves.note_sent(ask);
        Some(effect)
    }

    /// Saves the draft for a user who asks for it, and says so once the engine has it.
    pub(super) fn save(&mut self, around: &mut Around) -> Vec<Effect> {
        if around.front.engine != Engine::Connected {
            say_alone(around.front);
            return Vec::new();
        }
        let rest = rest_of_open(around.front, around.snapshot);
        if let Some(posting) = open_form_mut(around.front)
            && posting.is_typed
            && posting.saves.last().is_none()
            && rest.needs_save()
        {
            posting.is_dirty = true;
        }
        let saved = self.keep_now(around);
        if let Some(posting) = open_form_mut(around.front)
            && let Some(sheet) = &mut posting.sheet
        {
            match posting.saves.last() {
                Some(_) => sheet.say_saving(),
                None if posting.is_typed => sheet.say_kept(),
                None => sheet.say_nothing_new(),
            }
        }
        saved.into_iter().collect()
    }

    /// Lends the text to the user's editor. The rest is saved before.
    pub(super) fn edit(&mut self, around: &mut Around) -> Vec<Effect> {
        let saved = self.keep_now(around);
        let edit = open_form_mut(around.front).and_then(|posting| {
            let sheet = posting.sheet.as_ref()?;
            let about = EditedPost {
                draft: sheet.id,
                account: posting.account.clone(),
                key: sheet.page().key.clone(),
                kind: sheet.page().kind.clone(),
                input: sheet.input(),
            };
            posting.is_lent = true;
            Some(Effect::EditPost(Box::new(about)))
        });
        saved.into_iter().chain(edit).collect()
    }
}

/// Takes what became of the text in the user's editor, or gives it back if
/// it isn't about a comment.
pub(in crate::ui::app) fn on_edited(edited: Edited, front: &mut Front) -> Option<Edited> {
    let posting = open_form_mut(front).filter(|posting| posting.is_lent);
    let Some(posting) = posting else {
        return Some(edited);
    };
    posting.is_lent = false;
    let Edited { text, file, why } = edited;
    if let Some(sheet) = &mut posting.sheet {
        sheet.problem.clone_from(&why);
    }
    let text = text?;
    let start = start_of(&text);
    posting.saves.offer = Some(Offer {
        file: file.as_ref().map(|file| KnownText::of(file.id, &text)),
        text,
        guard: file,
    });
    match why {
        None => use_left_text(front),
        Some(why) => ask_about_left(
            &format!("{why}\nIt saved this:\n{start}\nUse what it saved?"),
            front,
        ),
    }
    None
}

/// Asks about a text that a closed window left.
pub(super) fn offer_left(found: FoundText, front: &mut Front) {
    let start = found.start();
    if let Some(posting) = open_form_mut(front) {
        posting.saves.offer = Some(Offer {
            file: Some(KnownText::of(found.file, &found.text)),
            text: found.text,
            guard: None,
        });
        let text = format!("{FOUND}\n{start}\nUse it instead of the one in the draft?");
        ask_about_left(&text, front);
    }
}

fn ask_about_left(text: &str, front: &mut Front) {
    let question = Question::post(text, PostYes::UseText).after_no(WAITS);
    ask_user(question, front);
}

pub(super) fn use_left_text(front: &mut Front) {
    let Some(posting) = open_form_mut(front) else {
        return;
    };
    let (Some(offer), Some(sheet)) = (posting.saves.offer.take(), posting.sheet.as_mut()) else {
        return;
    };
    sheet.problem = None;
    sheet.on_edited(offer.text);
    posting.saves.carried.extend(offer.file.map(|text| Carried {
        text,
        _file: offer.guard,
        sent_in: None,
    }));
    has_typed(front);
}
