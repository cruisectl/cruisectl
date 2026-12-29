//! What stays on this computer: answers to remarks, links, and the notes of a
//! review that isn't sent yet.

use std::collections::HashMap;

use jiff::Timestamp;
use tokio::time::timeout;
use uuid::Uuid;

use super::unchanged;
use crate::domain::work::Noted;
use crate::domain::{
    Answered, Deed, DeedId, Errand, LineRemark, NotesOf, OwnAnswer, PrId, PrState, RemarkId,
    ReviewDraft, Sha,
};
use crate::engine::Engine;
use crate::engine::action_log::NOTE_LIMIT;
use crate::engine::disk::Disk;
use crate::engine::linking::keep_link;
use crate::engine::state::State;
use crate::engine::text::STOPPING;
use crate::engine::trouble::Source;
use crate::engine::works::AnswerChange;
use crate::protocol::{ActionOutcome, DraftRequest};
use crate::store::{DeedState, DraftChange, Store};

const OF_PERSON: &str = "Nothing was changed. A person wrote this. Answer it, or \
    mark it as seen.";
const NO_REASON: &str = "Nothing was changed. Say why you reject this, or nobody can tell later.";
const NOT_SAVED: &str = "Your answer counts for now, but it isn't saved yet. If the engine stops \
    before that, it is lost.";
const LINK_NOT_SAVED: &str = "This counts for now, but it isn't saved yet. If the engine stops \
    before that, it is lost.";
const OTHER_COMMIT: &str = "Your other notes are about another commit by now. Close this and open \
    it again.";
const OTHER_FILES: &str = "The files have changed since you looked. Your text is still here, so \
    save it again in a moment.";
const OTHER_TEXT: &str = "Another window has changed this note. Close this and open it again.";
const SENT: &str = "This note went out with your review. Change or delete it on GitHub.";
const OTHER_NOTES: &str = "Your notes have changed since. Close this and open it again.";
const GIVEN_OTHERS: &str = "Your notes have changed since the agent got them, so the changed ones stay \
    on the list.";
const NOTES_NOT_SAVED: &str = "Your notes are kept for now, but they aren't saved yet. If the \
    engine stops before that, they are lost.";

/// The answer to a [`DraftRequest`]: the notes as they are now.
type Notes = Result<Option<Box<ReviewDraft>>, String>;

/// Reviews that the user has not sent yet, and notes on work folders.
#[derive(Default)]
pub struct Reviews {
    drafts: Vec<ReviewDraft>,
    /// What the disk may lack, `None` for those that have to go.
    unsaved: Vec<DraftChange>,
}

impl Reviews {
    pub fn all(&self) -> &[ReviewDraft] {
        &self.drafts
    }

    fn of(&self, of: &NotesOf) -> Option<&ReviewDraft> {
        self.drafts.iter().find(|draft| draft.of == *of)
    }

    fn of_pr(&self, pr: &PrId) -> Option<&ReviewDraft> {
        self.drafts.iter().find(|draft| draft.pr() == Some(pr))
    }
}

impl Engine {
    pub(super) async fn do_here(&self, me: Option<&str>, deed: Deed) -> ActionOutcome {
        let (source, not_saved) = match deed {
            Deed::Answer { .. } | Deed::ForgetAnswer { .. } => (Source::SavedAnswers, NOT_SAVED),
            _ => (Source::SavedLinks, LINK_NOT_SAVED),
        };
        let disk = match self.keep_here(me, deed) {
            Ok(disk) => disk,
            Err(why) => return ActionOutcome::Failed(why),
        };
        if is_saved(&disk, source).await {
            ActionOutcome::Done(String::new())
        } else {
            ActionOutcome::Failed(not_saved.into())
        }
    }

    /// What was said here about the remarks of this pull request. `None` if a part of that
    /// isn't on the disk, also not after one more try: it would be lost at the next start.
    pub(in crate::engine) async fn saved_answers(
        &self,
        pr: &PrId,
    ) -> Option<HashMap<RemarkId, OwnAnswer>> {
        let read = || {
            let state = self.lock();
            let is_there = !state.store.lacks(Source::SavedAnswers);
            is_there.then(|| state.github.own_answers(pr))
        };
        if let Some(answers) = read() {
            return Some(answers);
        }
        let disk = {
            let mut state = self.lock();
            state.save_answers();
            self.publish(&mut state);
            state.store.clone()
        };
        is_saved(&disk, Source::SavedAnswers).await;
        read()
    }

    /// Changes what was said here about these remarks, if nobody has changed it meanwhile.
    /// Returns whether it is saved.
    pub(in crate::engine) async fn change_answers(
        &self,
        pr: &PrId,
        changes: Vec<AnswerChange>,
    ) -> bool {
        let disk = {
            let mut state = self.lock();
            for AnswerChange { remark, was, now } in changes {
                if state.github.own_answers(pr).get(&remark) == was.as_ref() {
                    state.keep_answer(pr.clone(), remark, now);
                }
            }
            self.publish(&mut state);
            state.store.clone()
        };
        is_saved(&disk, Source::SavedAnswers).await
    }

    /// Somebody else has these notes now. Returns whether that is saved.
    pub(in crate::engine) async fn drop_notes(&self, notes: &[LineRemark]) -> bool {
        let disk = {
            let mut state = self.lock();
            state.drop_notes(notes);
            self.publish(&mut state);
            state.store.clone()
        };
        is_saved(&disk, Source::SavedReviews).await
    }

    /// Returns the disk that saves it now.
    fn keep_here(&self, me: Option<&str>, deed: Deed) -> Result<Disk, String> {
        let mut state = self.lock();
        state.may_act(me).map_err(|why| match why {
            STOPPING => why.into(),
            why => unchanged(why),
        })?;
        let disk = match deed {
            Deed::Answer {
                pr,
                remark,
                answer,
                edited,
            } => {
                // It stays a matter between people. The user can only take it off
                // their own list.
                if answer != Answered::Seen && state.github.is_of_person(&pr, &remark) {
                    return Err(OF_PERSON.into());
                }
                if matches!(&answer, Answered::Rejected(why) if why.trim().is_empty()) {
                    return Err(NO_REASON.into());
                }
                let own = OwnAnswer {
                    answer,
                    at: Timestamp::now(),
                    edited,
                    by_agent: false,
                };
                state.keep_answer(pr, remark, Some(own));
                state.store.clone()
            }
            Deed::ForgetAnswer { pr, remark } => {
                for same in state.github.same_as(&pr, &remark) {
                    state.keep_answer(pr.clone(), same, None);
                }
                state.store.clone()
            }
            deed => keep_link(&mut state, &deed)?,
        };
        self.publish(&mut state);
        Ok(disk)
    }

    /// Reads or changes a text for GitHub that is only on this computer.
    pub async fn draft(&self, request: DraftRequest) -> Notes {
        let request = match request {
            DraftRequest::KeepText { text, me, deed } => {
                self.keep_for_later(&text, me, *deed).await;
                return Ok(None);
            }
            DraftRequest::DropText(text) => {
                self.throw_away(&text).await;
                return Ok(None);
            }
            request => request,
        };
        let (of, note, disk) = {
            let mut state = self.lock();
            if state.stop.is_on {
                return Err(STOPPING.into());
            }
            let (of, note) = match request {
                DraftRequest::Read(of) => {
                    let of = state.where_now(of, None);
                    return Ok(state.reviews.of(&of).cloned().map(Box::new));
                }
                DraftRequest::Note {
                    of,
                    head,
                    was,
                    now,
                    is_lost,
                } => {
                    let of = state.where_now(of, was.as_ref().map(|was| was.id));
                    let now = now.map(|now| *now);
                    // Without lines, no state of the files can have them.
                    let head = (&head, !is_lost);
                    let note = state.change_note(&of, head, was.as_deref(), now)?;
                    (of, note)
                }
                DraftRequest::Move { was, now } => {
                    state.move_notes(&was, *now);
                    let all = was.lines.iter().chain(&was.lost);
                    let mut all = all.chain(was.given.iter().map(|given| &given.note));
                    (was.of.clone(), all.next().map(|note| note.id))
                }
                DraftRequest::Give { of, session, notes } => {
                    let note = notes.first().map(|one| one.note.id);
                    let of = state.where_now(of, note);
                    state.give_notes(&of, session, &notes)?;
                    (of, note)
                }
                DraftRequest::Forget { of, note } => {
                    let of = state.where_now(of, Some(note));
                    state.forget_given(&of, note);
                    (of, None)
                }
                DraftRequest::KeepText { .. } | DraftRequest::DropText(_) => return Ok(None),
            };
            self.publish(&mut state);
            (of, note, state.store.clone())
        };
        if !is_saved(&disk, Source::SavedReviews).await {
            return Err(NOTES_NOT_SAVED.into());
        }
        // They can have moved while this waited.
        let state = self.lock();
        let of = state.where_now(of, note);
        Ok(state.reviews.of(&of).cloned().map(Box::new))
    }
}

impl State {
    /// Also takes out what GitHub has, because the engine can have ended before that.
    pub fn load_reviews(&mut self) {
        self.reviews.drafts = self.loaded(Source::SavedReviews, self.store.drafts());
        let is_unnamed = |note: &LineRemark| note.id.is_nil();
        let old = self.reviews.drafts.iter();
        let old = old.filter(|draft| draft.lines.iter().chain(&draft.lost).any(is_unnamed));
        for mut draft in old.cloned().collect::<Vec<_>>() {
            let notes = draft.lines.iter_mut().chain(&mut draft.lost);
            for note in notes.filter(|note| note.id.is_nil()) {
                note.id = Uuid::new_v4();
            }
            self.change_reviews([(draft.of.clone(), Some(draft))]);
        }
        let made = self.known.all().filter(|saved| !saved.notes.is_empty());
        let made = made.filter(|saved| saved.state == DeedState::Made);
        for id in made.map(|saved| saved.id.clone()).collect::<Vec<_>>() {
            self.notes_were_sent(&id);
        }
        self.move_folder_notes();
    }

    /// Notes on a work folder go on to the pull request that shows its changes now. If that is
    /// closed or gone, they go back first: the folder has its changes to itself again, until
    /// the next one opens.
    pub fn move_folder_notes(&mut self) {
        self.take_notes_back();
        let prs = &self.github.data.prs;
        let found = self.reviews.all().iter().filter_map(|draft| {
            let NotesOf::Folder(branch) = &draft.of else {
                return None;
            };
            let pr = branch.pr_for_notes(prs, draft.at)?;
            Some((draft.clone(), pr.clone()))
        });
        for (draft, pr) in found.collect::<Vec<_>>() {
            self.move_draft(draft, pr.into(), None);
        }
    }

    fn take_notes_back(&mut self) {
        let data = &self.github.data;
        let is_closed = |id: &PrId| match data.prs.iter().find(|pr| pr.id == *id) {
            Some(pr) => matches!(pr.state, PrState::Closed(_)),
            None => {
                let mut repos = data.repos.iter();
                repos.any(|repo| repo.id == id.repo && repo.knows_prs)
            }
        };
        let found = self.reviews.all().iter().filter_map(|draft| {
            let folder = draft.folder.clone()?;
            let is_to_go = draft.has_notes() && draft.pr().is_some_and(is_closed);
            is_to_go.then(|| (draft.clone(), NotesOf::Folder(folder)))
        });
        for (draft, folder) in found.collect::<Vec<_>>() {
            let rest = draft.clone().without_notes();
            self.move_draft(draft, folder, rest);
        }
    }

    fn move_draft(&mut self, draft: ReviewDraft, of: NotesOf, rest: Option<ReviewDraft>) {
        let was = draft.of.clone();
        let there = self.reviews.of(&of).cloned();
        let moved = draft.moved_onto(of, there);
        // Both in one go. The disk can have begun with the first of two saves when it hears of
        // the second one, and a crash between them would lose the notes.
        self.change_reviews([(was, rest), (moved.of.clone(), Some(moved))]);
    }

    /// Where notes about this are kept, or this note of them. A window can still show the work
    /// folder, or a pull request from which they went back there.
    fn where_now(&self, of: NotesOf, note: Option<Uuid>) -> NotesOf {
        let mut all = self.reviews.all().iter();
        let note = note.filter(|note| !note.is_nil());
        if let Some(draft) = note.and_then(|note| all.find(|draft| draft.holds(note))) {
            return draft.of.clone();
        }
        let pr = match &of {
            NotesOf::Folder(branch) => branch.open_pr(&self.github.data.prs),
            NotesOf::Pr(_) => None,
        };
        pr.cloned().map_or(of, NotesOf::Pr)
    }

    fn change_reviews<const N: usize>(&mut self, changes: [DraftChange; N]) {
        for (of, draft) in changes {
            self.reviews.drafts.retain(|known| known.of != of);
            self.reviews.drafts.extend(draft.clone());
            self.reviews.unsaved.retain(|(known, _)| *known != of);
            self.reviews.unsaved.push((of, draft));
        }
        // A new save replaces one that still waits, so it needs all that is unsaved.
        let all = self.reviews.unsaved.clone();
        let save = move |store: &mut Store| store.save_drafts(&all);
        self.store
            .save(Source::SavedReviews, "the notes of your review", save);
    }

    pub fn reviews_are_saved(&mut self) {
        self.reviews.unsaved.clear();
    }

    /// `head` is what the user sees, and whether it has the lines of the note. Returns the note
    /// as it is known from now on, unless it is gone.
    fn change_note(
        &mut self,
        of: &NotesOf,
        (head, has_lines): (&Sha, bool),
        was: Option<&LineRemark>,
        now: Option<LineRemark>,
    ) -> Result<Option<Uuid>, &'static str> {
        let known = self.reviews.of(of).cloned();
        let mut draft = known.unwrap_or_else(|| ReviewDraft {
            of: of.clone(),
            head: head.clone(),
            verdict: None,
            body: String::new(),
            lines: Vec::new(),
            lost: Vec::new(),
            given: Vec::new(),
            folder: None,
            at: Timestamp::now(),
        });
        // Those that an agent got know their own commit.
        if draft.lines.is_empty() && draft.lost.is_empty() && draft.body.is_empty() {
            draft.head = head.clone();
        }
        let find = |notes: &[LineRemark]| {
            let was = was?;
            notes.iter().position(|note| note.is_same(was))
        };
        // Its lines are gone, so it has only its text to change.
        if let Some(at) = find(&draft.lost) {
            let id = draft.lost[at].id;
            draft.lost[at].body = now.map(|now| now.body).unwrap_or_default();
            let note = &draft.lost[at];
            if note.body.is_empty() || self.known.has_sent(note) {
                draft.lost.remove(at);
            }
            self.keep_review(draft);
            return Ok(Some(id));
        }
        let place = find(&draft.lines);
        let is_older = draft.head != *head;
        // One that is there needs no other place for a new text.
        if is_older && has_lines && place.is_none() && now.is_some() {
            return Err(match of {
                NotesOf::Pr(_) => OTHER_COMMIT,
                NotesOf::Folder(_) => OTHER_FILES,
            });
        }
        let is_new = |now: &LineRemark| was.is_none_or(|was| was.body.trim() != now.body.trim());
        if let (None, Some(was)) = (place, was)
            && !now.as_ref().is_some_and(is_new)
        {
            // The window has nothing of its own to save, only what was there before.
            let mut all = draft.lines.iter().chain(&draft.lost);
            if all.any(|note| note.id == was.id) {
                return Err(OTHER_TEXT);
            } else if self.known.has_sent(was) {
                return Err(SENT);
            }
        }
        let mut kept = None;
        match (place, now) {
            (Some(at), Some(now)) => {
                let id = draft.lines[at].id;
                kept = Some(id);
                let now = if is_older || !has_lines {
                    let body = now.body;
                    LineRemark {
                        body,
                        ..draft.lines[at].clone()
                    }
                } else {
                    LineRemark { id, ..now }
                };
                // The user has changed it back to what is on GitHub already.
                if self.known.has_sent(&now) {
                    draft.lines.remove(at);
                } else {
                    draft.lines[at] = now;
                }
            }
            (Some(at), None) => {
                draft.lines.remove(at);
            }
            // The old text was sent, or another window has changed it. The new one must not
            // get lost with it.
            (None, Some(now)) => {
                let is_it = |note: &LineRemark| note.is_at(&now) && note.body == now.body;
                let there = if has_lines { &draft.lines } else { &draft.lost };
                if !there.iter().any(is_it) {
                    // It stays the same note, so that its old text is known if that went out.
                    let old = was.map(|was| was.id).filter(|id| !id.is_nil());
                    let given = draft.given.iter().map(|given| &given.note);
                    let mut all = draft.lines.iter().chain(&draft.lost).chain(given);
                    let is_free = |id: &Uuid| !all.any(|note| note.id == *id);
                    let id = old.filter(is_free).unwrap_or_else(Uuid::new_v4);
                    kept = Some(id);
                    let now = LineRemark { id, ..now };
                    // At its old line, one without lines would stand below other code or nowhere.
                    let there = if has_lines {
                        &mut draft.lines
                    } else {
                        &mut draft.lost
                    };
                    if !self.known.has_sent(&now) {
                        there.push(now);
                    }
                }
            }
            (None, None) => {}
        }
        self.keep_review(draft);
        Ok(kept)
    }

    fn move_notes(&mut self, was: &ReviewDraft, now: ReviewDraft) {
        let is_same = |known: &ReviewDraft| {
            known.head == was.head
                && known.lines == was.lines
                && known.lost == was.lost
                && known.given == was.given
        };
        if self.reviews.of(&was.of).is_some_and(is_same) {
            self.keep_review(now);
        }
    }

    /// Without anything in it, it goes.
    fn keep_review(&mut self, draft: ReviewDraft) {
        let is_empty = !draft.has_notes() && draft.body.is_empty();
        let of = draft.of.clone();
        let at = Timestamp::now();
        let draft = (!is_empty).then_some(ReviewDraft { at, ..draft });
        self.change_reviews([(of, draft)]);
    }

    /// The words of these are in a text now that is on disk.
    pub fn drop_lost_notes(&mut self, notes: &[LineRemark]) {
        self.take_notes(|draft| retain_others(&mut draft.lost, notes));
    }

    fn drop_notes(&mut self, notes: &[LineRemark]) {
        self.take_notes(|draft| {
            retain_others(&mut draft.lines, notes);
            retain_others(&mut draft.lost, notes);
        });
    }

    /// An agent has these in its terminal now. They leave the review, but not the computer.
    fn give_notes(
        &mut self,
        of: &NotesOf,
        session: Uuid,
        notes: &[Noted],
    ) -> Result<(), &'static str> {
        let draft = self.reviews.of(of).cloned();
        let has = |draft: &ReviewDraft, note: &LineRemark| {
            let given = draft.given.iter().map(|given| &given.note);
            let mut all = draft.lines.iter().chain(&draft.lost).chain(given);
            all.any(|its| its.is_same(note))
        };
        let draft = draft.ok_or(GIVEN_OTHERS)?;
        let is_whole = notes.iter().all(|one| has(&draft, &one.note));
        self.keep_review(draft.with_given(notes, session, Timestamp::now()));
        if is_whole { Ok(()) } else { Err(GIVEN_OTHERS) }
    }

    fn forget_given(&mut self, of: &NotesOf, note: Uuid) {
        if let Some(mut draft) = self.reviews.of(of).cloned() {
            draft.given.retain(|given| given.note.id != note);
            self.keep_review(draft);
        }
    }

    /// They can have gone back to their work folder since, or on to the next pull request, so
    /// this looks at all drafts.
    fn take_notes(&mut self, take: impl Fn(&mut ReviewDraft)) {
        let count = |draft: &ReviewDraft| draft.lines.len() + draft.lost.len();
        for mut draft in self.reviews.all().to_vec() {
            let before = count(&draft);
            take(&mut draft);
            if count(&draft) < before {
                self.keep_review(draft);
            }
        }
    }

    /// Whether the user still has each of these with the same text, wherever it stands by now.
    pub fn has_notes(&self, of: &NotesOf, notes: &[LineRemark]) -> bool {
        let known = self
            .reviews
            .of(&self.where_now(of.clone(), None))
            .into_iter();
        let known: Vec<_> = known
            .flat_map(|draft| draft.lines.iter().chain(&draft.lost))
            .collect();
        let is_known = |note: &LineRemark| known.iter().any(|its| its.is_same(note));
        notes.iter().all(is_known)
    }

    /// The notes that this review had are on GitHub now, wherever new commits have moved
    /// them here. What the user has written or changed since stays.
    pub fn notes_were_sent(&mut self, id: &DeedId) {
        let Some(saved) = self.known.get(id) else {
            return;
        };
        let notes = saved.notes.clone();
        let was_sent = |note: &LineRemark| !note.id.is_nil() && notes.contains(&note.as_sent());
        self.take_notes(|draft| {
            draft.lines.retain(|note| !was_sent(note));
            draft.lost.retain(|note| !was_sent(note));
        });
    }

    /// A review has the notes that the user saw in its window. They can be on GitHub by
    /// now, or changed.
    pub fn objection_to_notes(&self, errand: &Errand) -> Option<String> {
        let Deed::Review {
            pr, head, lines, ..
        } = &errand.deed
        else {
            return None;
        };
        let draft = self.reviews.of_pr(pr);
        let here = draft.filter(|draft| draft.head == *head);
        let has = |note: &LineRemark| here.is_some_and(|draft| draft.lines.contains(note));
        // Those in a text that is kept have left the draft with that.
        let text = errand.text.as_ref();
        let mut lost = text.into_iter().flat_map(|text| &text.notes);
        let kept = self.texts.0.iter();
        let kept = kept.filter(|kept| text.is_some_and(|text| text.names(kept.id)));
        let of_text: Vec<_> = kept.flat_map(|kept| &kept.notes).collect();
        let is_lost = |note: &LineRemark| {
            let of_draft = draft.into_iter().flat_map(|draft| &draft.lost);
            let mut all = of_draft.chain(of_text.iter().copied());
            all.any(|its| its.is_same(note))
        };
        let is_as_seen = lines.iter().all(has) && lost.all(is_lost);
        (!is_as_seen).then(|| OTHER_NOTES.into())
    }
}

fn retain_others(all: &mut Vec<LineRemark>, notes: &[LineRemark]) {
    all.retain(|note| !notes.iter().any(|its| its.is_same(note)));
}

async fn is_saved(disk: &Disk, source: Source) -> bool {
    // What the disk still lacks then says enough.
    let _ = timeout(NOTE_LIMIT, disk.until_idle()).await;
    !disk.lacks(source)
}
