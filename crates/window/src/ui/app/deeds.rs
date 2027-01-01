//! What the user does on GitHub: the open form, the engine's question about it and
//! the answer. A form stays until it's certain that its deed was done, so that
//! nobody has to type a text twice.

mod form;
mod offers;
mod part;
mod questions;
mod texts;

use crossterm::event::KeyEvent;
use jiff::Timestamp;

pub(super) use form::OpenForm;
pub(super) use offers::Offer;

use super::dialogs::{Dialog, NOT_FOR_THIS_ACCOUNT};
use super::front::{Around, Front, around};
use super::{App, Effect};
use crate::domain::{Deed, Errand, ItemRef, PrId, ReviewTrip, Subject};
use crate::protocol::{ActionOutcome, ToEngine};
use crate::ui::Cmd;
use crate::ui::editor::Edited;
use crate::ui::forms::{self, Form, FormStep, Opened, Place, Wanted, text};
use part::FormNext;

/// A deed that the engine knows by this number.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Asked {
    pub id: u64,
    /// The GitHub login that the user saw, which must not change on the way.
    pub me: Option<String>,
    pub errand: Errand,
    /// Whether the user has said yes, so that GitHub can have it.
    pub is_agreed: bool,
}

/// What the user does on GitHub, and what the engine hasn't said about it.
#[derive(Debug, Default)]
pub(super) struct Deeds {
    asked: Vec<Asked>,
    /// Forms that the user closed while an answer was on its way.
    aside: Vec<OpenForm>,
    /// What can follow the deeds that were done.
    offers: Vec<Offer>,
    /// What a deed has just made. It opens once the snapshot has it, if the user does nothing
    /// else before that.
    pub made: Option<ItemRef>,
    /// Whether the user has heard of the texts from before.
    told_texts: bool,
}

impl Deeds {
    /// All open forms, also those that wait aside.
    pub fn forms<'a>(&'a mut self, front: &'a mut Front) -> impl Iterator<Item = &'a mut OpenForm> {
        let open = front.dialogs.iter_mut().filter_map(|dialog| match dialog {
            Dialog::Form(form) => Some(&mut **form),
            _ => None,
        });
        open.chain(&mut self.aside)
    }

    /// Whether the engine is at something to which the user has said yes.
    pub fn is_under_way(&self) -> bool {
        self.asked.iter().any(|asked| asked.is_agreed)
    }

    /// The user can't see these stories any more.
    pub fn forget_stories(&mut self) {
        self.offers.retain(|offer| !offer.is_about_story());
    }

    fn take(&mut self, id: u64) -> Option<Asked> {
        let index = self.asked.iter().position(|asked| asked.id == id)?;
        Some(self.asked.remove(index))
    }

    /// Whether the end of the program could lose a text. What GitHub has taken is
    /// on disk.
    pub fn has_text_at_risk(&self, front: &Front) -> bool {
        let has_text = |form: &OpenForm| form.form.holds().is_some() || form.form.has_unkept_text();
        // One in an open form can only be lost in a window without room.
        let mut dialogs = front.dialogs.iter();
        let is_open = dialogs.any(|dialog| matches!(dialog, Dialog::Form(form) if has_text(form)));
        let mut agreed = self.asked.iter().filter(|asked| asked.is_agreed);
        let mut aside = self.aside.iter().filter(|form| form.taken.is_none());
        is_open || agreed.any(|asked| asked.errand.deed.has_text()) || aside.any(has_text)
    }
}

/// [`Deeds`] for one command, with what they need from the window.
pub(super) struct DeedPart<'a> {
    mine: &'a mut Deeds,
    pub around: Around<'a>,
}

impl App {
    pub(super) fn deed_part(&mut self) -> DeedPart<'_> {
        DeedPart {
            mine: &mut self.deeds,
            around: around!(self),
        }
    }

    /// `None` if the command has nothing to do with GitHub here.
    pub(super) fn run_on_github(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let snapshot = self.snapshot.as_ref()?;
        let wanted = forms::wanted(cmd, &self.place_for(cmd), snapshot)?;
        let me = snapshot.github_me.as_ref().map(|me| me.id.clone());
        if let Wanted::Text(pr, text::Wish::Whole(why), _) = &wanted {
            let form = text::whole(pr, &self.reason_with_keys(why));
            return Some(self.show_form(form, me));
        }
        match forms::open(&wanted, snapshot) {
            Ok(Opened::Form(form)) => return Some(self.show_form(form, me)),
            Ok(Opened::Page(page)) => self.show_on_top(page),
            Ok(Opened::Deed(errand)) => return Some(self.deed_part().send_new(me, *errand)),
            Err(why) => {
                if why == text::BEGUN {
                    // They can have sent it by now.
                    if let Wanted::Text(pr, ..) = &wanted {
                        self.read_talk_again(pr);
                    }
                }
                let is_wait = forms::says_to_wait(&wanted, &why);
                if is_wait && !self.front.finds_engine() {
                    return Some(Vec::new());
                }
                let offer = self.offer_in(&why);
                let why = self.with_keys(why);
                self.front.messages.inform_with(&why, offer);
            }
        }
        Some(Vec::new())
    }

    pub(in crate::ui) fn show_form(
        &mut self,
        form: Box<dyn Form>,
        me: Option<String>,
    ) -> Vec<Effect> {
        self.deed_part().show(form, me)
    }

    pub(super) fn form_place(&self) -> Place {
        let Some(snapshot) = &self.snapshot else {
            return Place::default();
        };
        if let Some(detail) = &self.detail {
            return detail.form_place(snapshot);
        }
        let page = self.pages.get(self.open);
        let item = page.and_then(|page| page.screen.current(snapshot));
        Place {
            pr: match &item {
                Some(ItemRef::Pr(pr)) => Some(pr.clone()),
                _ => None,
            },
            run: match &item {
                Some(ItemRef::Run(id)) => Some(*id),
                _ => None,
            },
            folder: None,
            seen: None,
            tab: None,
            said: None,
            criterion: None,
            merge: None,
            item,
        }
    }

    /// The same for this command. The work under the cursor goes to the team with its own pull
    /// request, whichever is in front.
    fn place_for(&self, cmd: Cmd) -> Place {
        let place = self.form_place();
        let its = self.pr_of_work().filter(|_| cmd == Cmd::SendToTeam);
        match its {
            Some(pr) if place.pr.as_ref() != Some(pr) => Place {
                pr: Some(pr.clone()),
                ..place
            },
            _ => place,
        }
    }

    /// Whether the check of the criterion under the cursor can be changed. `None` if there is
    /// no criterion.
    pub(super) fn may_set_check(&self) -> Option<bool> {
        self.detail.as_ref()?.may_set_check(self.snapshot.as_ref()?)
    }

    pub(super) fn has_checks_to_set(&self) -> bool {
        let at = self.detail.as_ref().zip(self.snapshot.as_ref());
        at.is_some_and(|(detail, s)| detail.has_checks_to_set(s))
    }

    /// Whether there is a pull request whose story can be another one.
    pub(super) fn can_link(&self) -> bool {
        let snapshot = self.snapshot.as_ref();
        snapshot.is_some_and(|s| forms::wanted(Cmd::Link, &self.form_place(), s).is_some())
    }

    /// Whether the command does something with the workflow run or the pull request
    /// that is open or under the cursor.
    pub(super) fn works_on_runs(&self, cmd: Cmd) -> bool {
        let Some(snapshot) = self.snapshot.as_ref().filter(|_| !self.shows_no_item()) else {
            return false;
        };
        if self.is_for_work(cmd) {
            return false;
        }
        let place = self.form_place();
        let is_there = place.run.is_some() || place.pr.is_some();
        let wanted = forms::wanted(cmd, &place, snapshot).filter(|_| is_there);
        let is_for_run = |wanted: &Wanted| matches!(wanted, Wanted::Start(_) | Wanted::Deploy(..));
        let wanted = wanted.filter(is_for_run);
        wanted.is_some_and(|wanted| forms::open(&wanted, snapshot).is_ok())
    }

    /// Whether a comment here is a note on lines of code or a part of a review, and not for the
    /// story.
    pub(super) fn is_in_code(&self) -> bool {
        let snapshot = self.snapshot.as_ref();
        let wanted = snapshot.and_then(|s| forms::wanted(Cmd::Comment, &self.form_place(), s));
        !self.shows_no_item()
            && matches!(
                wanted,
                Some(
                    forms::Wanted::Review(..)
                        | forms::Wanted::FolderNote(..)
                        | forms::Wanted::Nothing(_)
                )
            )
    }

    /// What the command opens for a pull request here, if it opens anything.
    pub(super) fn wants_on_pr(&self, cmd: Cmd) -> Option<forms::Wanted> {
        if self.is_for_work(cmd) {
            return None;
        }
        let snapshot = self.snapshot.as_ref().filter(|_| !self.shows_no_item())?;
        let wanted = forms::wanted(cmd, &self.place_for(cmd), snapshot)?;
        forms::open(&wanted, snapshot).is_ok().then_some(wanted)
    }

    /// Whether a comment here is for all of the pull request or for what was said there: in the
    /// Review tab, and in Changes where no note is possible.
    pub(super) fn is_in_talk(&self) -> bool {
        let snapshot = self.snapshot.as_ref();
        let wanted = snapshot.and_then(|s| forms::wanted(Cmd::Comment, &self.form_place(), s));
        !self.shows_no_item() && matches!(wanted, Some(Wanted::Text(..)))
    }

    /// What is on the screen is old now, and the next key must not be about that.
    fn read_talk_again(&mut self, pr: &PrId) {
        self.read_in_all(&Subject::Talk(pr.clone()));
    }

    /// Asks for it again wherever it shows, also in stories that aren't in front.
    pub(super) fn read_in_all(&mut self, at: &Subject) {
        self.looks.read_again(at);
        let others = self.panes.other_stories_mut();
        for detail in self.detail.iter_mut().chain(others) {
            detail.looks_mut().read_again(at);
        }
    }

    /// Whether a command has nothing that it could be for.
    pub(super) fn shows_no_item(&self) -> bool {
        self.is_covered() || self.panes.open().is_some() || self.snapshot.is_none()
    }

    pub(super) fn on_form_key(&mut self, event: KeyEvent, now: Timestamp) -> Vec<Effect> {
        let waits_for = self.front.form().and_then(|form| form.waits_for);
        let only_looks = waits_for.is_some_and(|id| self.agents.only_looks(id));
        match self.deed_part().on_key(event, now, only_looks) {
            FormNext::Step(step) => self.on_form_step(step),
            FormNext::Sync => self.sync(),
        }
    }

    pub(super) fn on_form_step(&mut self, step: FormStep) -> Vec<Effect> {
        match step {
            FormStep::Stay => {}
            FormStep::Close => self.deed_part().leave(),
            FormStep::Look(at) => {
                if let Some(form) = self.front.form() {
                    form.wanted = vec![at];
                }
            }
            FormStep::LookNow(at) => {
                if let Some(form) = self.front.form() {
                    if form.looks.awaited() != Some(&at) {
                        form.looks.read_again(&at);
                    }
                    form.wanted = vec![at];
                }
            }
            FormStep::Edit(text) => return vec![Effect::EditText(text)],
            FormStep::Draft(request) => return self.deed_part().ask_for_notes(request),
            FormStep::Done => {
                if let Some(detail) = &mut self.detail {
                    detail.end_selection();
                }
                return self.deed_part().drop_text();
            }
            FormStep::Tell(request) => {
                return self
                    .work_wishes
                    .tell_from_form(*request, false, &mut around!(self));
            }
            FormStep::AskAgent(request) => return self.agent_part().ask_for_form(*request),
            FormStep::Give(giving) => return self.ask_to_give(*giving),
            FormStep::Send(errand) => return self.deed_part().send_from_form(*errand),
            FormStep::KeepSplit(change) => return self.keep_split(*change),
            FormStep::Move(trip) => return self.move_from_form(&trip),
        }
        Vec::new()
    }

    /// Whatever Jira asks about it, the user hears like after a move on the board.
    fn move_from_form(&mut self, trip: &ReviewTrip) -> Vec<Effect> {
        if !self.front.finds_engine() {
            return Vec::new();
        }
        if trip.account != self.account() {
            self.front.messages.fail(NOT_FOR_THIS_ACCOUNT);
            return Vec::new();
        }
        self.front.close_form();
        self.dispatch(vec![Effect::act(trip.action())])
    }

    /// What became of the text in the user's editor.
    pub fn on_edited_text(&mut self, edited: Edited) {
        self.redraws += 1;
        if let Some(why) = &edited.why {
            self.front.messages.fail(why);
        }
        let text = edited.text.as_deref();
        if self.slides().on_edited(text) || self.report().on_edited(text) {
            return;
        }
        if self.agent_part().on_text(text) {
            return;
        }
        if let Some((form, text)) = self.front.form().zip(edited.text) {
            form.form.on_text(text);
        }
    }

    /// What the open form shows is asked for before anything behind it, because
    /// the engine answers only the last question for sure.
    pub(super) fn ask_for_form(&mut self, now: Timestamp) -> Option<Effect> {
        let ask = self.front.last_ask + 1;
        let form = self.front.form()?;
        let at = form.looks.due(form.wanted.as_slice(), now)?;
        form.looks.ask(ask, at.clone(), form.wanted.as_slice(), now);
        self.front.last_ask = ask;
        self.lose_other_looks(ask);
        Some(Effect::Send(ToEngine::Look { ask, at }))
    }

    /// What the form wants after an answer of the engine.
    pub(super) fn go_on_with_form(&mut self) -> Vec<Effect> {
        let step = self.front.form().and_then(|form| form.next.take());
        self.on_form_step(step.unwrap_or(FormStep::Stay))
    }

    pub(super) fn on_deed_outcome(&mut self, id: u64, outcome: ActionOutcome) {
        let Some(asked) = self.deeds.take(id) else {
            return;
        };
        if let Some(pr) = talked_about(&asked.errand.deed) {
            self.read_talk_again(pr);
        }
        let is_taken = matches!(outcome, ActionOutcome::Taken { .. });
        self.deed_part().on_outcome(asked, outcome);
        if is_taken {
            // It can have ended before we heard of this.
            self.follow_deeds();
        }
    }

    /// Goes by a new snapshot.
    pub(super) fn follow_deeds(&mut self) {
        self.deed_part().follow();
        if let Some(item) = self.deeds.made.clone()
            && self.front.dialogs.is_empty()
            && !self.is_elsewhere()
            && self.open_item(&item)
        {
            self.deeds.made = None;
        }
    }

    /// Asks the next question about what can follow a deed, unless the user is in the middle of
    /// something.
    pub(super) fn make_offer(&mut self) -> Vec<Effect> {
        if self.is_elsewhere() {
            return Vec::new();
        }
        let Some(effects) = self.deed_part().make_offer() else {
            return Vec::new();
        };
        self.last_click = None;
        effects
    }

    /// Whether the user types a command or a filter, a terminal is open, or something covers the
    /// page.
    fn is_elsewhere(&self) -> bool {
        self.prompt.is_some() || self.is_covered() || self.panes.open().is_some()
    }
}

/// The pull request, if the deed changes what was said about it.
fn talked_about(deed: &Deed) -> Option<&PrId> {
    match deed {
        Deed::Answer { pr, .. }
        | Deed::ForgetAnswer { pr, .. }
        | Deed::Comment { pr, .. }
        | Deed::Reply { pr, .. }
        | Deed::Resolve { pr, .. }
        | Deed::Review { pr, .. } => Some(pr),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
