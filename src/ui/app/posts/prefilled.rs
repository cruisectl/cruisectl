//! A comment that begins with the open questions about a story. An AI wrote them, so nothing
//! of it goes to Jira before the user has seen the whole text and said yes to it.

use super::{Around, Effect, Front, Posting, Posts, open_form, open_form_mut};
use crate::domain::{PostKind, PostPage, StoryKey, quoted};

impl Posting {
    /// Adds the questions, without a word of the user getting lost.
    pub(super) fn prefill(&mut self, page: &mut PostPage) {
        let Some(questions) = &self.prefilled else {
            return;
        };
        let text = &mut page.input.text;
        // A draft from before can have them already.
        if text.contains(questions.as_str()) {
            return;
        }
        if text.trim().is_empty() {
            text.clone_from(questions);
        } else {
            *text = format!("{}\n\n{questions}", text.trim_end());
        }
        (self.is_dirty, self.is_typed) = (true, true);
    }
}

impl Posts {
    pub(in crate::ui::app) fn write_questions(
        &mut self,
        key: StoryKey,
        questions: String,
        around: &mut Around,
    ) -> Vec<Effect> {
        let effects = self.start(key, PostKind::Comment, around);
        if let Some(posting) = open_form_mut(around.front) {
            posting.prefilled = Some(questions);
        }
        effects
    }
}

/// The question before a comment is sent. If words of an AI can be in the comment, it
/// shows all of it: the form has room for a few rows only. That holds for each draft from
/// before too, because nobody knows any more who wrote what in it.
pub(super) fn with_whole_text(question: String, front: &Front) -> String {
    let Some(posting) = open_form(front) else {
        return question;
    };
    let is_prefilled = posting.prefilled.is_some();
    let Some(sheet) = &posting.sheet else {
        return question;
    };
    if !is_prefilled && !sheet.page().is_kept {
        return question;
    }
    let text = sheet.input().text;
    if text.trim().is_empty() {
        return question;
    }
    // If the comment has changed in Jira, the question has both texts already.
    let whole = quoted(&text);
    if format!("\n{question}\n").contains(&format!("\n{whole}\n")) {
        return question;
    }
    format!("{question}\nThis is the whole text:\n{whole}")
}
