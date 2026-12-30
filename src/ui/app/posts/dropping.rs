//! Throws a comment away, once the user knows what goes with it.

use super::{Around, Effect, Engine, Front, Posts, ReportHours, What, close_form, open_form};
use crate::domain::{PostKind, PostRequest};

const MAY_BE_THERE: &str = "Jira may have this already, because its answer got lost. Then it \
                            stays there.\nThrow the text away here?";

pub(super) fn question(hours: &ReportHours, around: &Around) -> String {
    let sheet = open_form(around.front).and_then(|posting| posting.sheet.as_ref());
    let open = sheet.map(|sheet| (sheet.id, sheet.page().may_be_there));
    if open.is_some_and(|(id, may_be_there)| may_be_there || hours.has_sent(id)) {
        around.says(MAY_BE_THERE)
    } else {
        "Throw this text away?".into()
    }
}

pub(super) fn question_if_emptied(around: &Around) -> String {
    let sheet = open_form(around.front).and_then(|posting| posting.sheet.as_ref());
    if sheet.is_some_and(|sheet| sheet.page().may_be_there) {
        around.says(MAY_BE_THERE)
    } else {
        "The text is empty now. Throw the draft away?".into()
    }
}

/// Whether nothing would be lost with the form. A comment that is in Jira stays there,
/// so a changed one is only thrown away after a question, also without any text.
pub(super) fn is_empty(front: &Front) -> bool {
    open_form(front).is_some_and(|posting| {
        let is_typed = posting.is_typed;
        posting.sheet.as_ref().is_some_and(|sheet| {
            let page = sheet.page();
            let input = sheet.input();
            // The form begins with the time of now. The start of a draft is the user's.
            let has_start = !input.started.trim().is_empty()
                && (page.is_kept || input.started != page.input.started);
            let is_edit = matches!(page.kind, PostKind::Edit(_));
            let is_blank = input.is_empty() && !has_start && !is_edit;
            !page.may_be_there && (!is_typed || is_blank)
        })
    })
}

impl Posts {
    pub(super) fn throw_away(&mut self, around: &mut Around) -> Vec<Effect> {
        // The user can still say no to what the engine says would be lost.
        let saved = self.keep_now(around);
        let Some(posting) = open_form(around.front) else {
            return Vec::new();
        };
        let (account, seen) = (posting.account.clone(), posting.saves.seen().to_vec());
        let sheet = posting.sheet.as_ref();
        let known = sheet.map(|sheet| (sheet.id, sheet.page().may_be_there));
        close_form(around.front);
        let is_connected = around.front.engine == Engine::Connected;
        let Some((id, confirmed)) = known.filter(|_| is_connected) else {
            return Vec::new();
        };
        let request = PostRequest::Drop {
            id,
            seen,
            confirmed,
            texts: Vec::new(),
        };
        let dropped = self.ask(account, request, What::Drop, around);
        saved.into_iter().chain([dropped]).collect()
    }

    pub(super) fn drop_known(&mut self, request: PostRequest, around: &mut Around) -> Vec<Effect> {
        if !around.front.finds_engine() {
            return Vec::new();
        }
        vec![self.ask(around.account(), request, What::Drop, around)]
    }
}
