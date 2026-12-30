//! What reviews have found in a work, as it is kept, and what became of it since.
//!
//! The newest review is one note, with all that is known from the ones before. Only a
//! review writes it. What the user decides about a finding is a note of its own, so that
//! none of the two can take back what the other has saved. What the writer has rejected
//! is in the work itself.
//!
//! A comment of another AI that the writer has rejected is treated like a finding: our
//! reviewer has to agree, or the user decides. One that the writer calls fixed goes to our
//! reviewer too. Its answer is kept, but as long as nobody has rejected the comment, GitHub
//! and the answers on this computer say whether it is open.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::answers::{Settlement, Texts, fixed_in};
use super::people::Heard;
use super::questions::{Question, Questions};
use super::try_app::Seen;
use crate::domain::agreed::Way;
use crate::domain::proof::CriterionId;
use crate::domain::review::{
    About, AiFinding, Decision, FindingPlace, FindingState, LeftOut, Reply, ReviewAnswer, Said,
    Weight,
};
use crate::domain::trial::{TrialAnswer, TrialFinding};
use crate::domain::work::{
    Answer, AskedPoint, Dispute, Echo, FindingId, FixAnswers, Hold, Need, Open, PersonsAnswers,
    Rejection, SeenFinding, SeenReview, Settled, TrialFacts, Work, settle_findings,
};
use crate::domain::{Answered, Fingerprint, RemarkId, SeenRemark, Sha};
use crate::store::{Loaded, Note};

/// The ID of a finding is a hash, so none is called like these.
const REVIEW: &str = "review";
/// The newest trial of the app, with what is known from the ones before. The findings in it have
/// IDs that begin with this and more.
const TRIAL: &str = "trial";
const FIXED: &str = "fixed";
const ANSWERS: &str = "answers";
/// The comments that the user has to decide about, since a colleague has answered them.
const ASKED: &str = "asked";
const VERSION: u32 = 1;
/// Before the ID of a comment that is treated like a finding.
const COMMENT: &str = "comment/";
/// Which program reviewed, beside the review itself. An older note has none.
const BY: &str = "by";
/// In the same place, by the ID of each. The answer has only the IDs.
const WORDS: &str = "words_of_criteria";
/// Also there: when the texts of the comments were changed that the reviewer has read.
const TEXTS: &str = "texts";
/// Also there: which story it was about.
const STORY: &str = "story";
/// Also there: the comments that it only got because they were fixed in an older commit.
const FIXED_BEFORE: &str = "fixed_before";
/// Also there: the planned check of each criterion, as the reviewer was told. The user can set
/// another one later.
const CHECKS: &str = "checks";
/// Beside a trial: what we know of it by ourselves.
const SEEN: &str = "seen";

const NOT_KNOWN: &str =
    "Nobody has asked about this, so nothing was changed. Look at the work again.";
const NO_WORDS_LEFT: &str = "The words of this finding can't be read any more, so no agent can fix \
     it. Leave it for a reason, or take the work over. Nothing was changed.";

/// Instead of the words of a comment. It is saved with the finding, and that a comment has no
/// words is known by it, so it has to stay the same.
const NOT_THERE: &str = "Nobody could read this comment: it is deleted, or GitHub doesn't show it.";

const IS_ANSWERED: &str = "This is decided already, so nothing was changed. If you want to \
     change it, decide the other points first.";
const IS_GONE: &str = "The reviewer doesn't see this any more, so nothing was changed. If it is \
     still wrong, write what, and send the work back.";

/// A comment on the pull request that another AI wrote and the writer has said something
/// about.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Comment {
    pub id: RemarkId,
    pub place: Option<FindingPlace>,
    /// `None` if nobody could read them.
    pub words: Option<Said>,
    /// Which text of it these are. `None` if it isn't there.
    pub seen: Option<SeenRemark>,
}

/// What the user has decided about a finding.
#[derive(Clone, Serialize, Deserialize)]
struct Decided {
    decision: Decision,
    /// An older note doesn't have it.
    at: Option<Timestamp>,
    /// The comment as they have read it. `None` if it isn't one, or if nobody could read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seen: Option<SeenRemark>,
    /// The answers below it that were there to read then.
    #[serde(flatten)]
    heard: Heard,
}

impl Decided {
    fn read(json: &serde_json::Value) -> Option<Self> {
        let old = || {
            let decision = Decision::deserialize(json).ok()?;
            Some(Self {
                decision,
                at: None,
                seen: None,
                heard: Heard::default(),
            })
        };
        Self::deserialize(json).ok().or_else(old)
    }

    /// To leave a comment is a word about one text only. A wish stays.
    fn counts(&self, texts: &Texts) -> bool {
        let is_same = |seen: &SeenRemark| texts.get(&seen.id).is_none_or(|now| *now == seen.edited);
        self.decision == Decision::Wants || self.seen.as_ref().is_none_or(is_same)
    }
}

/// What the writer says about the points that the work doesn't keep by itself. That is only
/// a claim until the next review.
#[derive(Serialize, Deserialize)]
struct Claims {
    /// The commit that was pushed when it was told of them. In that one, they aren't fixed.
    at: Sha,
    points: Vec<Open>,
    /// The findings that it calls wrong and that nobody would start an agent for. The work
    /// doesn't know them, since they must not ask for a review or for the user. Their reasons
    /// go to the next reviewer with the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rejected: Vec<Rejection>,
}

/// The newest trial of the app, with what was said about its findings since.
pub(super) struct Trial {
    pub answer: TrialAnswer,
    /// The program that tried, if it is known.
    pub by: Option<String>,
    /// The words of its criteria, as far as they are known.
    pub words: HashMap<CriterionId, String>,
    /// `None` if nobody can read it.
    pub seen: Option<Seen>,
}

impl Trial {
    fn read(json: serde_json::Value) -> Option<Self> {
        Some(Self {
            by: json[BY].as_str().map(Into::into),
            words: serde_json::from_value(json[WORDS].clone()).unwrap_or_default(),
            seen: serde_json::from_value(json[SEEN].clone()).ok(),
            answer: serde_json::from_value(json).ok()?,
        })
    }

    fn findings(&self) -> impl Iterator<Item = &AiFinding> + Clone {
        self.answer.findings.iter().map(|one| &one.finding)
    }
}

/// What is known about a work, with all that was said since its newest review.
pub(super) struct Findings {
    /// `None` if there is none, or if nobody can read it.
    review: Option<ReviewAnswer>,
    /// The same for a trial of the app.
    trial: Option<Trial>,
    /// The program that reviewed, if it is known.
    by: Option<String>,
    /// The story that the reviewer has read. An older note doesn't have it.
    story: Option<Fingerprint>,
    /// The words of the criteria that its findings name, as far as they are known.
    words: HashMap<CriterionId, String>,
    /// The planned checks that the reviewer was told. An older note says nothing about them, so
    /// nobody knows that it was told any.
    checks: BTreeMap<CriterionId, Way>,
    /// What the writer has rejected and no reviewer can judge: the review doesn't have it,
    /// or the reason says nothing. The user hasn't left it either.
    lost: Vec<FindingId>,
    /// What the user has decided about these can't be read any more, so they have to be asked
    /// again.
    unread: Vec<FindingId>,
    /// What the user has decided about, as far as it can be read.
    answered: Vec<FindingId>,
    /// Comments that the writer has rejected and no review has seen.
    unseen: Vec<RemarkId>,
    /// Comments that the user wants to be fixed.
    wanted: Vec<RemarkId>,
    /// When the user has said that of a comment or a finding, as far as it is known.
    wanted_since: HashMap<FindingId, Timestamp>,
    /// What the user leaves as it is.
    left: Vec<FindingId>,
    /// `None` if there are none, or if nobody can read them. Then the next reviewer hears that
    /// the findings are open, and looks at them all the same.
    claims: Option<Claims>,
    /// When the texts of the comments in the review were changed, as the reviewer read them.
    texts: Texts,
    /// Comments that were fixed in an older commit, as our reviewer has seen. Only the next
    /// review can tell whether the new commit still has that.
    fixed_before: Vec<RemarkId>,
    /// Those that the newest review got only for that.
    confirmed: Vec<RemarkId>,
    /// The comments that are settled by now.
    settled: Vec<Settlement>,
    /// What of that was saved as an answer already. `None` if nobody can read it.
    written: Option<BTreeMap<RemarkId, String>>,
    /// What the user is asked about comments that a colleague has answered.
    questions: Questions,
    /// What the user has read of each comment that they have decided about, and below it.
    read: HashMap<RemarkId, Heard>,
    /// Whether everything could be read.
    pub is_complete: bool,
    /// The same for the review alone and what was said about it, without the trial.
    pub is_review_whole: bool,
}

/// What stands in the way of a commit.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Standing {
    /// What the writer has to do something about. `None` if nobody has reviewed the
    /// commit, as far as we know.
    pub findings: Option<Vec<FindingId>>,
    /// What only the user can settle.
    pub disputes: Vec<Open>,
    /// What the writer has rejected and no reviewer has judged since.
    pub unjudged: Vec<Open>,
    pub wants_review: bool,
    /// What the app has shown. It counts only if the settings say how the app starts.
    pub trial: TrialFacts,
}

impl Findings {
    pub fn of(notes: &Loaded<Note>, work: &Work) -> Self {
        Self::with_texts(notes, work, &Texts::new())
    }

    /// `texts` are those of the comments as far as somebody has read them just now. What was
    /// said about an older text of a comment doesn't count any more.
    pub fn with_texts(notes: &Loaded<Note>, work: &Work, texts: &Texts) -> Self {
        let (mut found, mut decisions) = Self::read(notes);
        decisions.retain(|(_, decided)| decided.counts(texts));
        for (id, decided) in &decisions {
            found.answered.push(id.clone());
            let point = point_of(id);
            if let Open::Remark(remark) = &point {
                let heard = Heard {
                    comment: decided.seen.clone(),
                    ..decided.heard.clone()
                };
                found.read.insert(remark.clone(), heard);
            }
            if let (Decision::Wants, Some(at)) = (&decided.decision, decided.at) {
                found.wanted_since.insert(id.clone(), at);
            }
            match (&decided.decision, point) {
                (Decision::Rejects(_), _) => found.left.push(id.clone()),
                (Decision::Wants, Open::Remark(remark)) => found.wanted.push(remark),
                (Decision::Wants, _) => {}
            }
        }
        let fixed = found.take_fixed(work, texts);
        found.hear(work, &decisions);
        found.settled = found.settlements(&decisions, &fixed);
        found
    }

    /// The notes as they are, and what the user has decided.
    fn read(notes: &Loaded<Note>) -> (Self, Vec<(FindingId, Decided)>) {
        let mut found = Self {
            review: None,
            trial: None,
            by: None,
            story: None,
            words: HashMap::new(),
            checks: BTreeMap::new(),
            lost: Vec::new(),
            unread: Vec::new(),
            answered: Vec::new(),
            unseen: Vec::new(),
            wanted: Vec::new(),
            wanted_since: HashMap::new(),
            left: Vec::new(),
            claims: None,
            texts: Texts::new(),
            fixed_before: Vec::new(),
            confirmed: Vec::new(),
            settled: Vec::new(),
            written: notes.problems.is_empty().then(BTreeMap::new),
            questions: Questions::new(),
            read: HashMap::new(),
            is_complete: notes.problems.is_empty(),
            is_review_whole: true,
        };
        let mut decisions = Vec::new();
        for note in &notes.items {
            let json = (note.version == VERSION).then(|| note.json.clone());
            let json = json.unwrap_or_default();
            let is_of_trial = note.id == TRIAL || FindingId(note.id.clone()).is_of_trial();
            let is_lost = json.is_null() && !notes.problems.is_empty();
            found.is_review_whole &= is_of_trial || !is_lost;
            if note.id == REVIEW {
                found.by = json[BY].as_str().map(Into::into);
                found.story = serde_json::from_value(json[STORY].clone()).ok();
                found.words = serde_json::from_value(json[WORDS].clone()).unwrap_or_default();
                found.texts = serde_json::from_value(json[TEXTS].clone()).unwrap_or_default();
                found.checks = serde_json::from_value(json[CHECKS].clone()).unwrap_or_default();
                let before = json[FIXED_BEFORE].clone();
                found.confirmed = serde_json::from_value(before).unwrap_or_default();
                found.review = serde_json::from_value(json).ok();
                found.is_complete &= found.review.is_some();
                found.is_review_whole &= found.review.is_some();
            } else if note.id == TRIAL {
                found.trial = Trial::read(json);
                found.is_complete &= found.trial.is_some();
            } else if note.id == FIXED {
                found.claims = serde_json::from_value(json).ok();
            } else if note.id == ANSWERS {
                found.written = serde_json::from_value(json).ok();
            } else if note.id == ASKED {
                // They are asked again if nobody can read them.
                found.questions = serde_json::from_value(json).unwrap_or_default();
            } else if let Some(decided) = Decided::read(&json) {
                decisions.push((FindingId(note.id.clone()), decided));
            } else {
                found.unread.push(FindingId(note.id.clone()));
                found.is_complete = false;
                found.is_review_whole &= is_of_trial;
            }
        }
        (found, decisions)
    }

    /// Takes the comments out of the review that it says nothing about any more, and gives
    /// those that are fixed, each with the commit.
    fn take_fixed(&mut self, work: &Work, texts: &Texts) -> Vec<(RemarkId, Sha)> {
        let mut fixed = Vec::new();
        let Some(review) = &mut self.review else {
            return fixed;
        };
        let is_rejected = |point: &Open| work.rejected.iter().any(|old| old.point == *point);
        review.findings.retain(|finding| {
            let point = point_of(&finding.id);
            let Open::Remark(remark) = &point else {
                return true;
            };
            let now = texts.get(remark);
            let is_changed = now.is_some_and(|now| self.texts.get(remark) != Some(now));
            let has_words = finding.words.as_str() != NOT_THERE;
            match &finding.state {
                FindingState::Gone { fixed: commit } => {
                    let is_known = has_words && !is_rejected(&point);
                    let commit = commit.iter().filter(|_| is_known);
                    fixed.extend(commit.map(|commit| (remark.clone(), commit.clone())));
                    // If the writer rejects it after all, that has to be judged anew,
                    // unless nobody can.
                    is_rejected(&point) && !has_words
                }
                // A comment is only about its rejection. Without that, GitHub says how it
                // stands.
                _ => is_rejected(&point) && !is_changed,
            }
        });
        fixed
    }

    /// What the user and the writer have said since the review.
    fn hear(&mut self, work: &Work, decisions: &[(FindingId, Decided)]) {
        let decided = |id: &FindingId| {
            let known = decisions.iter().find(|(its, _)| its == id);
            known.map(|(_, decided)| decided.decision.clone())
        };
        let known = self.review.as_mut().map(|review| &mut review.findings);
        let tried = self.trial.as_mut().map(|trial| &mut trial.answer.findings);
        let tried = tried.into_iter().flatten().map(|one| &mut one.finding);
        let mut known: Vec<&mut AiFinding> = known.into_iter().flatten().chain(tried).collect();
        for finding in &mut known {
            let point = point_of(&finding.id);
            let rejection = work.rejected.iter().find(|old| old.point == point);
            let reason = rejection.and_then(|old| Said::of(&old.reason));
            finding.decision = decided(&finding.id);
            finding.state = state_now(finding, reason);
        }
        for old in &work.rejected {
            let Some(id) = id_of(&old.point) else {
                continue;
            };
            let is_open = !matches!(decided(&id), Some(Decision::Rejects(_)));
            if !is_open || known.iter().any(|finding| finding.id == id) {
                continue;
            }
            match &old.point {
                Open::Remark(remark) if Said::of(&old.reason).is_some() => {
                    self.unseen.push(remark.clone());
                }
                _ => self.lost.push(id),
            }
        }
    }

    /// How each comment is settled by now. The user has the last word.
    fn settlements(
        &self,
        decisions: &[(FindingId, Decided)],
        fixed: &[(RemarkId, Sha)],
    ) -> Vec<Settlement> {
        let of_user = decisions.iter().filter_map(|(id, decided)| {
            let Open::Remark(remark) = point_of(id) else {
                return None;
            };
            let answer = match &decided.decision {
                // What was fixed since is settled by that.
                Decision::Wants if fixed.iter().any(|(id, _)| *id == remark) => return None,
                Decision::Wants => None,
                Decision::Rejects(reason) => Some(Answered::Rejected(reason.as_str().into())),
            };
            let at = decided.at.map(|at| at.to_string());
            Some(Settlement {
                remark,
                token: format!("user/{}", at.unwrap_or_default()),
                answer,
                by_agent: false,
                confirms: false,
                at: decided.at,
                seen: decided.seen.clone(),
            })
        });
        let mut settled: Vec<Settlement> = of_user.collect();
        let known = self.review.iter().flat_map(|review| &review.findings);
        let agreed = known.filter_map(|finding| {
            let Open::Remark(remark) = point_of(&finding.id) else {
                return None;
            };
            let FindingState::Rejected { reason, reply } = &finding.state else {
                return None;
            };
            let reason = reason.as_str().to_owned();
            let token = format!("rejected/{reason}");
            let answer = Answered::Rejected(reason);
            (*reply == Reply::Agrees).then_some((remark, token, answer, false))
        });
        let fixed = fixed.iter().map(|(remark, commit)| {
            let token = format!("fixed/{}", commit.0);
            let confirms = self.confirmed.contains(remark);
            (remark.clone(), token, fixed_in(commit), confirms)
        });
        for (remark, token, answer, confirms) in agreed.chain(fixed) {
            if settled.iter().any(|one| one.remark == remark) {
                continue;
            }
            // A review of an older version doesn't tell which text it has read.
            let Some(seen) = self.seen(&Open::Remark(remark.clone())) else {
                continue;
            };
            let edited = seen.edited.map(|at| at.to_string());
            settled.push(Settlement {
                remark,
                token: format!("{token}/{}", edited.unwrap_or_default()),
                answer: Some(answer),
                by_agent: true,
                confirms,
                at: None,
                seen: Some(seen),
            });
        }
        settled
    }

    /// With the fixes in older commits, each with the text that it was for. One for another
    /// text says nothing.
    #[must_use]
    pub fn with_fixes(mut self, fixes: &Texts, texts: &Texts) -> Self {
        let is_same = |id: &&RemarkId| texts.get(*id) == fixes.get(*id);
        self.fixed_before = fixes.keys().filter(is_same).cloned().collect();
        self
    }

    pub fn settled(&self) -> &[Settlement] {
        &self.settled
    }

    pub fn written(&self) -> Option<&BTreeMap<RemarkId, String>> {
        self.written.as_ref()
    }

    /// Without comments that no reviewer has to judge: an answer has settled them, or the user
    /// has to read them first.
    #[must_use]
    pub fn without(mut self, comments: &HashSet<&RemarkId>) -> Self {
        let is_open = |point: &Open| !matches!(point, Open::Remark(id) if comments.contains(id));
        self.unseen.retain(|id| !comments.contains(id));
        self.lost.retain(|id| is_open(&point_of(id)));
        if let Some(review) = &mut self.review {
            (review.findings).retain(|finding| is_open(&point_of(&finding.id)));
        }
        self
    }

    /// The comments in the newest review. Their words can have changed since.
    pub fn reviewed_comments(&self) -> Vec<RemarkId> {
        let known = self.review.iter().flat_map(|review| &review.findings);
        let points = known.map(|finding| point_of(&finding.id));
        let comments = points.filter_map(|point| match point {
            Open::Remark(remark) => Some(remark),
            _ => None,
        });
        comments.collect()
    }

    /// The comment as the reviewer has read it. `None` for all else.
    fn seen(&self, point: &Open) -> Option<SeenRemark> {
        let Open::Remark(id) = point else {
            return None;
        };
        let edited = *self.texts.get(id)?;
        let id = id.clone();
        Some(SeenRemark { id, edited })
    }

    pub fn questions(&self) -> &Questions {
        &self.questions
    }

    /// What the user has read of the comments that they want fixed. To leave one is no wish:
    /// once they take that back, they have to be asked before an agent starts for it.
    pub fn heard(&self) -> HashMap<RemarkId, Heard> {
        let mut heard = self.read.clone();
        heard.retain(|comment, _| self.wanted.contains(comment));
        heard
    }

    /// Also of those that they have left. A reviewer may know them all.
    pub fn read_by_user(&self) -> &HashMap<RemarkId, Heard> {
        &self.read
    }

    /// The newest review with all that was said since, if it is about this commit. `None` too
    /// if a part of that can't be read or is lost, since the rest would look like all of it.
    pub fn whole_review(&self, head: &Sha) -> Option<&ReviewAnswer> {
        let is_whole = self.is_complete && self.lost.is_empty();
        let review = self.review.as_ref();
        review.filter(|review| is_whole && review.commit == *head)
    }

    /// The commit of the newest review, if the next one only has to look at what has changed
    /// since: all of the change was reviewed by then for this story, and nothing of what was
    /// found is missing.
    pub fn reviewed_for(&self, story: &Fingerprint) -> Option<&Sha> {
        let is_same = (self.story.as_ref()).is_some_and(|its| its.has_same_text(story));
        let is_whole = is_same && self.is_complete && self.lost.is_empty();
        let review = self.review.as_ref().filter(|_| is_whole)?;
        (review.left_out.high == 0).then_some(&review.commit)
    }

    /// The comments whose words a review of `head` needs.
    pub fn for_review(&self, work: &Work, head: &Sha) -> Vec<RemarkId> {
        let unseen = self.unseen.iter().cloned();
        unseen.chain(self.called_fixed(work, head)).collect()
    }

    /// What the writer calls fixed since the newest review.
    fn claimed<'a>(&'a self, head: &'a Sha) -> impl Iterator<Item = &'a Open> {
        let is_newer = move |claims: &&Claims| {
            let review = self.review.as_ref();
            // In the commit that it was told about, nothing is fixed.
            claims.at != *head && review.is_none_or(|review| review.commit == claims.at)
        };
        let claims = self.claims.iter().filter(is_newer);
        claims.flat_map(|claims| &claims.points)
    }

    /// The comments that were fixed in an older commit, and that the writer hasn't fixed once
    /// more since.
    pub fn only_fixed_before(&self, head: &Sha) -> Vec<RemarkId> {
        let is_claimed = |id: &RemarkId| {
            let mut claimed = self.claimed(head);
            claimed.any(|point| matches!(point, Open::Remark(its) if its == id))
        };
        let before = self.fixed_before.iter().filter(|id| !is_claimed(id));
        before.cloned().collect()
    }

    /// The comments that the writer calls fixed since the newest review, and those that were
    /// fixed before. What the user has left meanwhile is settled, and what was rejected is a
    /// question of its own.
    fn called_fixed(&self, work: &Work, head: &Sha) -> Vec<RemarkId> {
        let is_open = |point: &Open| {
            !self.is_left(point) && !work.rejected.iter().any(|old| old.point == *point)
        };
        let before = self.fixed_before.iter().cloned().map(Open::Remark);
        let points = self.claimed(head).cloned().chain(before);
        let remarks = points.filter(is_open).filter_map(|point| match point {
            Open::Remark(remark) => Some(remark),
            _ => None,
        });
        remarks.collect()
    }

    /// The newest review, with what was decided and rejected since.
    pub fn review(&self) -> Option<&ReviewAnswer> {
        self.review.as_ref()
    }

    /// The planned check of this criterion that the reviewer knew.
    pub fn told(&self, criterion: &CriterionId) -> Option<&Way> {
        self.checks.get(criterion)
    }

    pub fn wanted(&self) -> &[RemarkId] {
        &self.wanted
    }

    /// Whether the user wants a point to be fixed, or may have said so.
    pub fn has_wishes(&self) -> bool {
        let mut answered = self.answered.iter();
        !self.unread.is_empty() || answered.any(|id| !self.left.contains(id))
    }

    /// Whether the user has said after `then` that one of these has to be fixed.
    pub fn is_wanted_since(&self, points: &[Open], then: Timestamp) -> bool {
        let mut ids = points.iter().filter_map(id_of);
        ids.any(|id| self.wanted_since.get(&id).is_some_and(|at| *at > then))
    }

    /// What to keep once the writer has given these `answers` about the points that it was
    /// `asked` about. `None` if that says nothing new.
    pub fn claims_note(&self, head: &Sha, asked: &[Open], answers: &[Answer]) -> Option<Note> {
        let mut claims = Claims {
            at: head.clone(),
            points: Vec::new(),
            rejected: Vec::new(),
        };
        if let Some(old) = self.claims.as_ref().filter(|old| old.at == *head) {
            // The newest word counts, also if it is none.
            let is_kept = |point: &Open| !asked.contains(point);
            let points = old.points.iter().filter(|point| is_kept(point));
            claims.points.extend(points.cloned());
            let rejected = old.rejected.iter().filter(|old| is_kept(&old.point));
            claims.rejected.extend(rejected.cloned());
        }
        for Answer { point, how } in answers {
            // What a merge lacks is no comment.
            if id_of(point).is_none() {
                continue;
            }
            let point = point.clone();
            match how {
                Settled::Fixed => claims.points.push(point),
                Settled::Rejected(reason) if self.is_small(&point) => {
                    let reason = reason.clone();
                    claims.rejected.push(Rejection { point, reason });
                }
                Settled::Rejected(_) | Settled::Changed(_) => {}
            }
        }
        let is_empty = claims.points.is_empty() && claims.rejected.is_empty();
        let is_new = !asked.is_empty() && (self.claims.is_some() || !is_empty);
        is_new.then(|| note(FIXED, json!(claims)))
    }

    /// Whether it is a finding that the work itself doesn't ask anybody about.
    fn is_small(&self, point: &Open) -> bool {
        self.all()
            .any(|one| point_of(&one.id) == *point && !one.starts_round())
    }

    /// What reviews and trials have found, and the comments that a reviewer was asked about.
    pub fn all(&self) -> impl Iterator<Item = &AiFinding> + Clone {
        let reviewed = self.review.iter().flat_map(|review| &review.findings);
        reviewed.chain(self.trial.iter().flat_map(Trial::findings))
    }

    /// These findings about the commit `at`, for whoever looks at `head` next.
    fn with_claims(&self, findings: &[AiFinding], at: &Sha, head: &Sha) -> Vec<AiFinding> {
        let claims = self.claims.iter().filter(|it| it.at == *at);
        let answers = claims.flat_map(|claims| {
            let fixed = claims.points.iter().map(|point| Answer {
                point: point.clone(),
                how: Settled::Fixed,
            });
            let rejected = claims.rejected.iter().map(|one| Answer {
                point: one.point.clone(),
                how: Settled::Rejected(one.reason.clone()),
            });
            fixed.chain(rejected)
        });
        let answers = FixAnswers {
            answers: answers.collect(),
            against_user: Vec::new(),
        };
        settle_findings(findings, &answers, Some(head))
    }

    /// All that the next trial has to say something about.
    pub fn earlier_trials(&self, head: &Sha) -> Vec<TrialFinding> {
        let Some(trial) = &self.trial else {
            return Vec::new();
        };
        let findings: Vec<AiFinding> = trial.findings().cloned().collect();
        let now = self.with_claims(&findings, &trial.answer.commit, head);
        let known = trial.answer.findings.iter().zip(now);
        let known = known.map(|(old, finding)| TrialFinding {
            finding,
            ..old.clone()
        });
        known.collect()
    }

    /// All that the next review has to say something about.
    pub fn earlier(&self, work: &Work, head: &Sha, comments: Vec<Comment>) -> Vec<AiFinding> {
        let known = self.review.iter();
        let known = known.flat_map(|it| self.with_claims(&it.findings, &it.commit, head));
        let fixed = self.called_fixed(work, head);
        // The user can have left one of them since its words were read.
        let new = comments.into_iter().filter_map(|comment| {
            let point = Open::Remark(comment.id.clone());
            let state = if self.unseen.contains(&comment.id) {
                let rejection = work.rejected.iter().find(|old| old.point == point)?;
                FindingState::Rejected {
                    reason: Said::of(&rejection.reason)?,
                    reply: Reply::NotYet,
                }
            } else if fixed.contains(&comment.id) {
                FindingState::Fixed(head.clone())
            } else {
                return None;
            };
            let is_wanted = self.wanted.contains(&comment.id);
            Some(AiFinding {
                id: id_of(&point)?,
                about: About::Code,
                criterion: None,
                place: comment.place,
                words: comment.words.or_else(|| Said::of(NOT_THERE))?,
                weight: Weight::High,
                state,
                decision: is_wanted.then_some(Decision::Wants),
                seen: head.clone(),
                more: None,
            })
        });
        known.chain(new).collect()
    }

    pub fn standing(&self, head: &Sha) -> Standing {
        let mut standing = self.reviewed(head);
        if let Some(trial) = &self.trial {
            self.add_trial(&mut standing, trial, head);
        }
        standing
    }

    /// What a trial has found goes the way of a finding of the review, but only another trial can
    /// say what became of it.
    fn add_trial(&self, standing: &mut Standing, trial: &Trial, head: &Sha) {
        let is_unread = |one: &AiFinding| self.unread.contains(&one.id);
        let is_there = |one: &AiFinding| !matches!(one.state, FindingState::Gone { .. });
        let unread = trial
            .findings()
            .filter(|one| is_unread(one) && is_there(one));
        let known = trial.findings().filter(|one| !is_unread(one));
        let disputes = known.clone().filter(|one| one.is_disputed()).chain(unread);
        standing
            .disputes
            .extend(disputes.map(|one| point_of(&one.id)));
        let unjudged = known.clone().filter(|one| one.is_unanswered());
        let unjudged: Vec<Open> = unjudged.map(|one| point_of(&one.id)).collect();
        let open = known.filter(|one| one.starts_round());
        let open = open.map(|one| one.id.clone()).collect();
        standing.trial = TrialFacts {
            findings: (trial.answer.commit == *head).then_some(open),
            wants_another: !unjudged.is_empty() || trial.answer.left_out.high > 0,
        };
        standing.unjudged.extend(unjudged);
    }

    fn reviewed(&self, head: &Sha) -> Standing {
        let unseen = self.unseen.iter().cloned().map(Open::Remark);
        let Some(review) = &self.review else {
            let lost = self.lost.iter().map(point_of);
            return Standing {
                unjudged: lost.chain(unseen).collect(),
                ..Standing::default()
            };
        };
        let is_unread = |id: &FindingId| self.unread.contains(id);
        // A comment is here only if the writer has rejected it. If it is open all the
        // same, the user wants it fixed.
        let open = review.open_for(head);
        let (findings, comments): (Vec<_>, Vec<_>) = (open.iter().flatten())
            .filter(|id| !is_unread(id))
            .cloned()
            .partition(|id| matches!(point_of(id), Open::Finding(_)));
        let is_there = |one: &&AiFinding| !matches!(one.state, FindingState::Gone { .. });
        let unread = review.findings.iter().filter(is_there);
        let unread = unread.map(|one| &one.id).filter(|id| is_unread(id));
        let disputes = review.disputes().into_iter().map(|one| &one.id);
        let disputes = disputes.filter(|id| !is_unread(id));
        let disputes = disputes.chain(&comments).chain(&self.lost).chain(unread);
        let unjudged = review.unanswered().into_iter().map(|one| point_of(&one.id));
        let unjudged: Vec<Open> = unjudged.chain(unseen).collect();
        Standing {
            disputes: disputes.map(point_of).collect(),
            findings: open.is_some().then_some(findings),
            wants_review: !unjudged.is_empty() || review.left_out.high > 0,
            unjudged,
            trial: TrialFacts::default(),
        }
    }

    /// All of the newest review and the newest trial, also what is settled by now.
    pub fn known(&self) -> impl Iterator<Item = (Open, &AiFinding)> {
        self.all().map(|finding| (point_of(&finding.id), finding))
    }

    pub fn trial(&self) -> Option<&TrialAnswer> {
        self.newest_trial().map(|trial| &trial.answer)
    }

    pub fn newest_trial(&self) -> Option<&Trial> {
        self.trial.as_ref()
    }

    /// Whether the user leaves it as it is.
    pub fn is_left(&self, point: &Open) -> bool {
        id_of(point).is_some_and(|id| self.left.contains(&id))
    }

    /// Whether nobody can read some of what the user or the writer has said about a trial.
    pub fn has_lost_words_about_trial(&self) -> bool {
        let mut lost = self.unread.iter().chain(&self.lost);
        lost.any(FindingId::is_of_trial)
    }

    /// What our own reviewer has found, without the comments of others that it was asked about.
    pub fn own(&self) -> impl Iterator<Item = &AiFinding> {
        let own = self.review.iter().flat_map(|review| &review.findings);
        own.filter(|finding| matches!(point_of(&finding.id), Open::Finding(_)))
    }

    /// The newest review of our own reviewer for somebody who opens the work. `None` if there
    /// is none. Its texts can still be damaged.
    pub fn seen_review(&self, work: &Work) -> Option<SeenReview> {
        let is_ours =
            |id: &&FindingId| matches!(point_of(id), Open::Finding(_)) && !id.is_of_trial();
        let has_lost_parts = !self.is_review_whole || self.lost.iter().any(|id| is_ours(&id));
        let Some(review) = &self.review else {
            return has_lost_parts.then(|| SeenReview {
                has_lost_parts,
                ..SeenReview::default()
            });
        };
        let pushed = work.pushed.as_ref();
        let findings = self
            .with_claims(
                &review.findings,
                &review.commit,
                pushed.unwrap_or(&review.commit),
            )
            .into_iter();
        let findings = findings.filter(|one| is_ours(&&one.id)).map(|finding| {
            let criterion = finding.criterion.as_ref();
            SeenFinding {
                criterion: criterion.and_then(|id| self.words.get(id)).cloned(),
                finding,
            }
        });
        Some(SeenReview {
            by: self.by.clone(),
            commit: Some(review.commit.short()),
            is_old: pushed.is_some_and(|pushed| *pushed != review.commit),
            findings: findings.collect(),
            description: review.description,
            left_out: review.left_out,
            has_lost_parts,
        })
    }

    /// `None` if they can't be read.
    pub fn words_of(&self, point: &Open) -> Option<String> {
        let (_, finding) = self.known().find(|(known, _)| known == point)?;
        let words = finding.words.as_str();
        (words != NOT_THERE).then(|| words.into())
    }

    fn words_of_criterion(&self, id: &CriterionId) -> Option<String> {
        let tried = || self.trial.as_ref()?.words.get(id);
        self.words.get(id).or_else(tried).cloned()
    }

    /// What the user has to read about these points before they settle them.
    pub fn dispute(self, work: &Work, points: &[Open]) -> Dispute {
        let known = self.all();
        // Our own words in place of a comment must not pass for its words.
        let known: Vec<&AiFinding> = known
            .filter(|one| one.words.as_str() != NOT_THERE)
            .collect();
        let asked = points.iter().map(|point| {
            let id = id_of(point);
            let mut known = known.iter().copied();
            let rejection = work.rejected.iter().find(|old| old.point == *point);
            let question = match point {
                Open::Remark(remark) => self.questions.get(remark),
                _ => None,
            };
            // The reviewer can have read an older text of the comment than the user is asked
            // about.
            let read = self.seen(point);
            let is_same = question.is_none_or(|it| read.as_ref() == Some(&it.seen));
            // Nobody keeps which text the writer has rejected. If no reviewer has read this
            // one and it was changed at some time, the reason can be about an older one.
            let is_first = read.is_none() && question.is_some_and(|it| it.seen.edited.is_none());
            let reason = rejection.filter(|_| is_same || is_first);
            let finding = known.find(|one| is_same && Some(&one.id) == id.as_ref());
            let criterion = finding.and_then(|one| one.criterion.as_ref());
            let mut asked = AskedPoint {
                point: point.clone(),
                finding: finding.cloned(),
                criterion: criterion.and_then(|id| self.words_of_criterion(id)),
                reason: reason.map(|old| old.reason.clone()),
                trial: id.as_ref().and_then(|id| self.trial.as_ref()?.asked(id)),
                is_answer_lost: id.as_ref().is_some_and(|id| self.unread.contains(id)),
                answers: PersonsAnswers::default(),
                echo: Echo::default(),
            };
            if let (Some(question), Some(id)) = (question, id) {
                question.add_to(&mut asked, id);
            }
            asked
        });
        let points = asked.collect();
        let Some(review) = self.review else {
            return Dispute {
                by: self.by,
                points,
                description: None,
                checked: Vec::new(),
                left_out: LeftOut::default(),
            };
        };
        let checked = review.checked.iter().map(|one| one.as_str().to_owned());
        Dispute {
            by: self.by,
            points,
            description: review.description,
            checked: checked.collect(),
            left_out: review.left_out,
        }
    }

    /// What the user has decided about this point, with what they could read about it.
    pub fn decision_note(
        &self,
        point: &Open,
        id: &FindingId,
        decision: Decision,
        at: Timestamp,
    ) -> Note {
        let question = match point {
            Open::Remark(remark) => self.questions.get(remark),
            _ => None,
        };
        let seen = question.map(|question| question.seen.clone());
        let decided = Decided {
            decision,
            at: Some(at),
            seen: seen.or_else(|| self.seen(point)),
            heard: question.map(Question::heard).unwrap_or_default(),
        };
        note(&id.0, json!(decided))
    }

    /// The finding that this decision of the user is about. An error is for the user.
    pub fn decided(
        &self,
        work: &Work,
        point: &Open,
        decision: &Decision,
    ) -> Result<FindingId, String> {
        let id = id_of(point).ok_or(NOT_KNOWN)?;
        let known = self.all().find(|finding| finding.id == id);
        let is_gone = known.is_some_and(|one| matches!(one.state, FindingState::Gone { .. }));
        let is_rejected = work.rejected.iter().any(|old| old.point == *point);
        // While other points are still asked about, a window can show the question as it was
        // before this answer.
        let is_answered = self.answered.contains(&id)
            && matches!(&work.hold, Some(Hold::Needs(Need::Disputed(open))) if !open.contains(point));
        let is_asked = matches!(&work.hold, Some(Hold::Needs(Need::Disputed(open))) if open.contains(point))
            && matches!(point, Open::Remark(remark) if self.questions.contains_key(remark));
        match point {
            _ if is_answered => Err(IS_ANSWERED.into()),
            _ if is_gone && *decision == Decision::Wants => Err(IS_GONE.into()),
            Open::Finding(_) if known.is_some() => Ok(id),
            Open::Finding(_) if is_rejected && *decision == Decision::Wants => {
                Err(NO_WORDS_LEFT.into())
            }
            _ if is_rejected || is_asked => Ok(id),
            _ => Err(NOT_KNOWN.into()),
        }
    }
}

/// With what the writer and the user have said since the review.
fn state_now(finding: &AiFinding, reason: Option<Said>) -> FindingState {
    let is_wanted = finding.decision == Some(Decision::Wants);
    let has_no_words = finding.words.as_str() == NOT_THERE;
    match (&finding.state, reason) {
        // Whatever a reviewer has said about it, it didn't know what it is about. So the
        // user decides.
        (_, Some(_)) if is_wanted && has_no_words => FindingState::Open,
        (_, Some(reason)) if has_no_words => {
            let reply = Reply::No;
            FindingState::Rejected { reason, reply }
        }
        (FindingState::Gone { .. }, _) => finding.state.clone(),
        // The user has overruled the writer, whatever it says again.
        (FindingState::Rejected { .. }, _) | (_, Some(_)) if is_wanted => FindingState::Open,
        (FindingState::Rejected { reason: old, .. }, Some(new)) if *old == new => {
            finding.state.clone()
        }
        (_, Some(reason)) => FindingState::Rejected {
            reason,
            reply: Reply::NotYet,
        },
        (state, None) => state.clone(),
    }
}

fn point_of(id: &FindingId) -> Open {
    match id.0.strip_prefix(COMMENT) {
        Some(remark) => Open::Remark(RemarkId(remark.into())),
        None => Open::Finding(id.clone()),
    }
}

/// `None` if it is nothing that a reviewer can agree with.
fn id_of(point: &Open) -> Option<FindingId> {
    match point {
        Open::Finding(id) => Some(id.clone()),
        Open::Remark(RemarkId(id)) => Some(FindingId(format!("{COMMENT}{id}"))),
        _ => None,
    }
}

/// The same note with the story that the reviewer has read.
pub(super) fn with_story(mut review: Note, story: &Fingerprint) -> Note {
    review.json[STORY] = json!(story);
    review
}

/// `by` is the program that reviewed, and `criteria` are those that it was given.
/// `texts` are those of the comments that it was given, and `fixed_before` those among them
/// that nobody has called fixed since the review before.
pub(super) fn review_note(
    review: &ReviewAnswer,
    by: &str,
    criteria: &[String],
    texts: &Texts,
    fixed_before: &[RemarkId],
) -> Note {
    let mut json = json!(review);
    json[BY] = by.into();
    json[WORDS] = words_for(review.findings.iter(), criteria);
    json[TEXTS] = json!(texts);
    json[FIXED_BEFORE] = json!(fixed_before);
    note(REVIEW, json)
}

/// The same note with the planned checks that the reviewer was told.
pub(super) fn with_checks(mut review: Note, checks: &BTreeMap<CriterionId, Way>) -> Note {
    review.json[CHECKS] = json!(checks);
    review
}

/// The words of the criteria that these name.
fn words_for<'a>(
    findings: impl Iterator<Item = &'a AiFinding>,
    criteria: &[String],
) -> serde_json::Value {
    let named: HashSet<_> = findings.filter_map(|it| it.criterion.as_ref()).collect();
    let words = criteria.iter().map(|text| (CriterionId::of(text), text));
    let words: HashMap<_, _> = words.filter(|(id, _)| named.contains(id)).collect();
    json!(words)
}

/// `by` is the program that tried the app, and `criteria` are those that it was given.
pub(super) fn trial_note(trial: &TrialAnswer, by: &str, criteria: &[String], seen: &Seen) -> Note {
    let mut json = json!(trial);
    json[BY] = by.into();
    // All of them, since the page of the work shows what became of each.
    let words = criteria.iter().map(|text| (CriterionId::of(text), text));
    json[WORDS] = json!(words.collect::<HashMap<_, _>>());
    json[SEEN] = json!(seen);
    note(TRIAL, json)
}

pub(super) fn questions_note(questions: &Questions) -> Note {
    note(ASKED, json!(questions))
}

pub(super) fn answers_note(written: &BTreeMap<RemarkId, String>) -> Note {
    note(ANSWERS, json!(written))
}

fn note(id: &str, json: serde_json::Value) -> Note {
    Note {
        id: id.into(),
        version: VERSION,
        json,
    }
}

#[cfg(test)]
mod tests {
    use std::slice::from_ref;

    use super::*;
    use crate::domain::fixtures;
    use crate::domain::trial::TrialLeftOut;
    use crate::domain::work::WorkId;

    const WHY: &str = "Nobody pays in yen";

    fn sha() -> Sha {
        Sha("a1".into())
    }

    fn said(text: &str) -> Said {
        Said::of(text).expect("words")
    }

    fn finding(id: &str, state: FindingState) -> AiFinding {
        AiFinding {
            id: FindingId(id.into()),
            about: About::Code,
            criterion: None,
            place: None,
            words: said("It forgets yen"),
            weight: Weight::High,
            state,
            decision: None,
            seen: sha(),
            more: None,
        }
    }

    fn rejected(reason: &str, reply: Reply) -> FindingState {
        let reason = said(reason);
        FindingState::Rejected { reason, reply }
    }

    fn review(findings: Vec<AiFinding>) -> Note {
        let review = ReviewAnswer {
            commit: sha(),
            criteria: Vec::new(),
            description: None,
            findings,
            checked: vec![said("The form")],
            left_out: LeftOut::default(),
        };
        review_note(&review, "claude", &[], &Texts::new(), &[])
    }

    fn decision_note(id: &FindingId, decision: &Decision) -> Note {
        let decided = Decided {
            decision: decision.clone(),
            at: Some(fixtures::at(5)),
            seen: None,
            heard: Heard::default(),
        };
        note(&id.0, json!(decided))
    }

    fn loaded(items: Vec<Note>) -> Loaded<Note> {
        let problems = Vec::new();
        Loaded { items, problems }
    }

    /// A work whose writer has rejected these.
    fn work(points: &[(Open, &str)]) -> Work {
        let id = WorkId(uuid::Uuid::nil());
        let (story, repo) = (fixtures::key("PAY-1"), "shop/pay".into());
        let new = Work::new(id, story, repo, "feat/pay-1".into(), fixtures::at(1));
        let rejected = points.iter().map(|(point, reason)| Rejection {
            point: point.clone(),
            reason: (*reason).into(),
        });
        Work {
            rejected: rejected.collect(),
            ..new
        }
    }

    fn ours(id: &str) -> Open {
        Open::Finding(FindingId(id.into()))
    }

    fn comment(id: &str) -> Open {
        Open::Remark(RemarkId(id.into()))
    }

    fn standing(notes: Vec<Note>, work: &Work) -> Standing {
        Findings::of(&loaded(notes), work).standing(&sha())
    }

    fn settled() -> Standing {
        Standing {
            findings: Some(Vec::new()),
            ..Standing::default()
        }
    }

    fn disputed(point: Open) -> Standing {
        Standing {
            disputes: vec![point],
            ..settled()
        }
    }

    #[test]
    fn without_a_review_of_the_commit_nothing_is_known() {
        let notes = vec![review(vec![finding("f1", FindingState::Open)])];
        let known = Findings::of(&loaded(notes), &work(&[]));
        assert_eq!(known.standing(&Sha("b2".into())), Standing::default());
        assert_eq!(standing(Vec::new(), &work(&[])), Standing::default());
    }

    /// Whoever takes it for no finding would let the work pass.
    #[test]
    fn a_review_that_can_not_be_read_is_none() {
        let odd = Note {
            version: 2,
            ..review(Vec::new())
        };
        let broken = Note {
            json: json!({ "commit": "a1" }),
            ..review(Vec::new())
        };
        let lost = Loaded {
            items: Vec::new(),
            problems: vec!["One note can't be read.".into()],
        };
        for notes in [loaded(vec![odd]), loaded(vec![broken]), lost] {
            let known = Findings::of(&notes, &work(&[]));
            assert!(!known.is_complete);
            assert_eq!(known.standing(&sha()), Standing::default());
        }
    }

    fn tried(finding: AiFinding) -> TrialAnswer {
        let one = TrialFinding {
            finding,
            steps: vec![said("Pay in yen")],
            output: None,
            picture: None,
        };
        TrialAnswer {
            commit: sha(),
            criteria: Vec::new(),
            findings: vec![one],
            checked: vec![said("The form")],
            left_out: TrialLeftOut::default(),
        }
    }

    fn trial(answer: &TrialAnswer, criteria: &[String]) -> Note {
        trial_note(answer, "claude", criteria, &Seen::default())
    }

    const TRIED: &str = "trial/1";

    #[test]
    fn a_trial_that_can_not_be_read_is_missing() {
        let whole = trial(&tried(finding(TRIED, FindingState::Open)), &[]);
        let broken = Note {
            json: json!({ "commit": "a1" }),
            ..whole.clone()
        };
        for (note, is_complete) in [(whole, true), (broken, false)] {
            let known = Findings::of(&loaded(vec![note]), &work(&[]));
            assert_eq!(known.is_complete, is_complete);
            assert_eq!(known.trial().is_some(), is_complete);
        }
    }

    /// The user is asked again, but not about something that isn't there any more.
    #[test]
    fn a_decision_about_a_trial_that_can_not_be_read_is_asked_for_again() {
        let gone = FindingState::Gone { fixed: None };
        for (state, is_asked) in [(FindingState::Open, true), (gone, false)] {
            let odd = note(TRIED, json!("odd"));
            let notes = vec![trial(&tried(finding(TRIED, state)), &[]), odd];
            let expected = is_asked.then(|| ours(TRIED));
            let disputes = standing(notes, &work(&[])).disputes;
            assert_eq!(disputes, expected.into_iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_rejection_since_the_trial_wants_another_one() {
        let notes = || vec![trial(&tried(finding(TRIED, FindingState::Open)), &[])];
        let quiet = standing(notes(), &work(&[]));
        assert!(!quiet.trial.wants_another);
        let standing = standing(notes(), &work(&[(ours(TRIED), WHY)]));
        assert!(standing.trial.wants_another);
        assert_eq!(standing.unjudged, [ours(TRIED)]);
    }

    /// Nobody knows what they are about.
    #[test]
    fn findings_that_had_no_room_want_another_trial() {
        let mut answer = tried(finding(TRIED, FindingState::Fixed(sha())));
        for (high, low, is_wanted) in [(0, 0, false), (0, 1, false), (1, 0, true)] {
            (answer.left_out.high, answer.left_out.low) = (high, low);
            let standing = standing(vec![trial(&answer, &[])], &work(&[]));
            assert_eq!(standing.trial.wants_another, is_wanted, "{high} {low}");
        }
    }

    #[test]
    fn who_tried_the_app_is_no_reviewer() {
        let work = work(&[(ours(TRIED), WHY)]);
        let notes = vec![trial(&tried(finding(TRIED, rejected(WHY, Reply::No))), &[])];
        let dispute = Findings::of(&loaded(notes), &work).dispute(&work, &[ours(TRIED)]);
        assert_eq!(dispute.by, None);
        let trial = dispute.points[0].trial.as_ref().expect("a trial");
        assert_eq!(trial.by.as_deref(), Some("claude"));
    }

    #[test]
    fn the_criterion_of_a_trial_has_its_words() {
        let words = "Yen can be paid".to_string();
        let mut one = finding(TRIED, FindingState::Open);
        let id = CriterionId::of(&words);
        one.criterion = Some(id.clone());
        let note = trial(&tried(one), from_ref(&words));
        let known = Findings::of(&loaded(vec![note]), &work(&[]));
        assert_eq!(known.words_of_criterion(&id), Some(words));
    }

    #[test]
    fn a_rejection_since_the_review_has_to_be_reviewed() {
        let work = work(&[(ours("f1"), WHY)]);
        let unseen = Standing {
            unjudged: vec![ours("f1")],
            wants_review: true,
            ..settled()
        };
        for (state, expected) in [
            (FindingState::Open, &unseen),
            (FindingState::Fixed(sha()), &unseen),
            // The writer has found another reason.
            (rejected("It is slow", Reply::No), &unseen),
            (rejected("It is slow", Reply::Agrees), &unseen),
            (rejected(WHY, Reply::No), &disputed(ours("f1"))),
            (rejected(WHY, Reply::Agrees), &settled()),
            (FindingState::Gone { fixed: None }, &settled()),
        ] {
            let notes = vec![review(vec![finding("f1", state.clone())])];
            assert_eq!(standing(notes, &work), *expected, "{state:?}");
        }
    }

    /// Otherwise something that nobody has read, or that got lost, would never be looked at.
    #[test]
    fn only_a_whole_review_of_the_same_story_makes_the_next_one_smaller() {
        let story = |text: &str| -> Fingerprint {
            serde_json::from_value(json!({ "text": text, "all": "with comments" })).expect("one")
        };
        let of = |notes: Loaded<Note>| {
            let known = Findings::of(&notes, &work(&[]));
            known.reviewed_for(&story("yen")).cloned()
        };
        let whole = || with_story(review(Vec::new()), &story("yen"));
        let lacks = |left_out: &serde_json::Value| {
            let mut note = whole();
            note.json["left_out"] = left_out.clone();
            loaded(vec![note])
        };
        assert_eq!(of(loaded(vec![whole()])), Some(sha()));
        let small = json!({ "high": 0, "low": 2, "needless": 0, "checked": 1 });
        assert_eq!(of(lacks(&small)), Some(sha()));

        let large = json!({ "high": 1, "low": 0, "needless": 0, "checked": 0 });
        let other = with_story(review(Vec::new()), &story("pounds"));
        let unread = Note {
            version: 2,
            ..decision_note(&FindingId("f1".into()), &Decision::Wants)
        };
        let gone = Loaded {
            items: vec![whole()],
            problems: vec!["One note can't be read.".into()],
        };
        for notes in [
            loaded(Vec::new()),
            loaded(vec![review(Vec::new())]),
            loaded(vec![other]),
            loaded(vec![whole(), unread]),
            lacks(&large),
            gone,
        ] {
            let said = format!("{:?}", notes.items);
            assert_eq!(of(notes), None, "{said}");
        }
        // The writer objects to a finding that isn't there any more.
        let known = Findings::of(&loaded(vec![whole()]), &work(&[(ours("f1"), WHY)]));
        assert_eq!(known.reviewed_for(&story("yen")), None);
    }

    #[test]
    fn the_word_of_the_user_counts_more_than_all_others() {
        let (id, leaves) = (FindingId("f1".into()), Decision::Rejects(said("Later")));
        let still_open = Standing {
            findings: Some(vec![id.clone()]),
            ..Standing::default()
        };
        let its = |state, decision| {
            vec![
                decision_note(&id, decision),
                review(vec![finding("f1", state)]),
            ]
        };
        let (rejected_by, nobody) = (work(&[(ours("f1"), WHY)]), work(&[]));
        for state in [FindingState::Open, rejected(WHY, Reply::No)] {
            for work in [&rejected_by, &nobody] {
                assert_eq!(standing(its(state.clone(), &leaves), work), settled());
                let wanted = its(state.clone(), &Decision::Wants);
                assert_eq!(standing(wanted, work), still_open);
            }
        }
    }

    /// If it stayed rejected, a review that no longer sees it would only agree with the
    /// writer, and it would be open for ever.
    #[test]
    fn what_the_user_wants_fixed_is_not_rejected_whatever_the_writer_says() {
        let wants = decision_note(&FindingId("f1".into()), &Decision::Wants);
        for state in [
            FindingState::Open,
            rejected(WHY, Reply::No),
            rejected(WHY, Reply::Agrees),
            rejected("It is slow", Reply::NotYet),
        ] {
            for work in [work(&[]), work(&[(ours("f1"), WHY)])] {
                let notes = vec![wants.clone(), review(vec![finding("f1", state.clone())])];
                let earlier = Findings::of(&loaded(notes), &work).earlier(&work, &sha(), vec![]);
                assert_eq!(earlier[0].state, FindingState::Open, "{state:?}");
            }
        }
    }

    /// Nobody knows any more whether the user wants it fixed.
    #[test]
    fn a_decision_that_can_not_be_read_is_asked_for_again() {
        let id = FindingId("f1".into());
        let odd = Note {
            version: 2,
            ..decision_note(&id, &Decision::Wants)
        };
        let gone = FindingState::Gone { fixed: None };
        for (state, expected) in [
            (FindingState::Open, vec![ours("f1")]),
            (rejected(WHY, Reply::No), vec![ours("f1")]),
            (rejected(WHY, Reply::Agrees), vec![ours("f1")]),
            (gone, Vec::new()),
        ] {
            for work in [work(&[]), work(&[(ours("f1"), WHY)])] {
                let notes = vec![review(vec![finding("f1", state.clone())]), odd.clone()];
                let known = standing(notes, &work);
                assert_eq!(known.disputes, expected, "{state:?}");
                assert_eq!(known.findings, Some(Vec::new()), "{state:?}");
            }
        }
        let others = vec![review(vec![finding("f2", FindingState::Open)]), odd];
        let open = Some(vec![FindingId("f2".into())]);
        assert_eq!(standing(others, &work(&[])).findings, open);
    }

    /// Somebody can mark the pull request as ready before the next review.
    #[test]
    fn a_dispute_is_known_while_the_newest_commit_has_no_review() {
        let notes = vec![review(vec![finding("f1", rejected(WHY, Reply::No))])];
        let work = work(&[(ours("f1"), WHY)]);
        let known = Findings::of(&loaded(notes), &work).standing(&Sha("b2".into()));
        let expected = Standing {
            findings: None,
            ..disputed(ours("f1"))
        };
        assert_eq!(known, expected);
    }

    /// Once the pull request is ready, no other review comes, and only this tells the user.
    #[test]
    fn what_was_rejected_is_named_without_a_review_too() {
        let odd = Note {
            version: 2,
            ..review(Vec::new())
        };
        let points = [ours("f1"), comment("r1")];
        let work = work(&[(ours("f1"), WHY), (comment("r1"), WHY)]);
        let expected = Standing {
            unjudged: points.to_vec(),
            ..Standing::default()
        };
        assert_eq!(standing(vec![odd.clone()], &work), expected);
        // What the user has left is settled.
        let leaves = decision_note(&FindingId("f1".into()), &Decision::Rejects(said("Later")));
        let left = standing(vec![odd, leaves], &work);
        assert_eq!(left.unjudged, points[1..]);
    }

    /// Nobody can judge it, and the writer must not settle it alone.
    #[test]
    fn a_rejected_finding_that_got_lost_is_for_the_user() {
        let work = work(&[(ours("f1"), WHY)]);
        assert_eq!(
            standing(vec![review(Vec::new())], &work),
            disputed(ours("f1"))
        );
        let known = Findings::of(&loaded(vec![review(Vec::new())]), &work);
        let wants = known.decided(&work, &ours("f1"), &Decision::Wants);
        assert_eq!(wants, Err(NO_WORDS_LEFT.into()));
        let (id, leaves) = (FindingId("f1".into()), Decision::Rejects(said("Later")));
        assert_eq!(known.decided(&work, &ours("f1"), &leaves), Ok(id.clone()));

        let notes = vec![review(Vec::new()), decision_note(&id, &leaves)];
        assert_eq!(standing(notes, &work), settled());
    }

    /// Nobody can judge the rejection, but the user has settled the comment in the pull request.
    #[test]
    fn a_comment_that_got_lost_is_no_question_once_it_is_settled() {
        let work = work(&[(comment("r1"), " "), (comment("r2"), " ")]);
        let known = Findings::of(&loaded(vec![review(Vec::new())]), &work);
        assert_eq!(known.standing(&sha()).disputes.len(), 2);
        let known = known.without(&HashSet::from([&RemarkId("r1".into())]));
        assert_eq!(known.standing(&sha()), disputed(comment("r2")));
    }

    #[test]
    fn a_rejected_comment_needs_the_reviewer_too() {
        let work = work(&[(comment("r1"), WHY)]);
        let notes = loaded(vec![review(Vec::new())]);
        let known = Findings::of(&notes, &work);
        assert_eq!(known.for_review(&work, &sha()), [RemarkId("r1".into())]);
        assert!(known.standing(&sha()).wants_review);
        let words = Comment {
            id: RemarkId("r1".into()),
            place: None,
            words: Some(said("Round it")),
            seen: None,
        };

        let earlier = known.earlier(&work, &sha(), vec![words]);

        let [asked] = &earlier[..] else {
            panic!("one comment");
        };
        assert_eq!(asked.state, rejected(WHY, Reply::NotYet));
        assert_eq!(asked.words, said("Round it"));
        // The reviewer has answered.
        for (reply, expected) in [
            (Reply::No, disputed(comment("r1"))),
            (Reply::Agrees, settled()),
        ] {
            let answered = AiFinding {
                state: rejected(WHY, reply),
                ..asked.clone()
            };
            let notes = vec![review(vec![answered.clone()])];
            assert_eq!(standing(notes.clone(), &work), expected, "{reply:?}");
            let known = Findings::of(&loaded(notes), &work);
            assert_eq!(known.for_review(&work, &sha()), []);

            // The user wants it fixed. As long as the writer still says no, it is asked again.
            let wants = decision_note(&asked.id, &Decision::Wants);
            let notes = vec![review(vec![answered]), wants];
            assert_eq!(standing(notes.clone(), &work), disputed(comment("r1")));
            // Then GitHub says whether it is open.
            assert_eq!(standing(notes, &self::work(&[])), settled());
        }
    }

    /// It would be reviewed again and again.
    #[test]
    fn a_comment_that_was_rejected_without_words_is_for_the_user() {
        let work = work(&[(comment("r1"), "...")]);
        let notes = vec![review(Vec::new())];
        assert_eq!(standing(notes, &work), disputed(comment("r1")));
    }

    /// Its words are read before the story, which can take minutes.
    #[test]
    fn a_comment_that_the_user_has_left_meanwhile_is_no_question_to_the_reviewer() {
        let work = work(&[(comment("r1"), WHY)]);
        let words = Comment {
            id: RemarkId("r1".into()),
            place: None,
            words: Some(said("Round it")),
            seen: None,
        };
        let leaves = Decision::Rejects(said("Later"));
        let id = id_of(&comment("r1")).expect("an ID");
        let notes = vec![review(Vec::new()), decision_note(&id, &leaves)];
        let known = Findings::of(&loaded(notes), &work);
        assert_eq!(known.earlier(&work, &sha(), vec![words]), []);
        assert_eq!(known.wanted(), [], "that is the other answer");
    }

    fn fixed(notes: Vec<Note>, at: &str, asked: &[&str], fixed: &[&str]) -> Option<Note> {
        let asked: Vec<Open> = asked.iter().map(|id| ours(id)).collect();
        let fixed = fixed.iter().map(|id| Answer {
            point: ours(id),
            how: Settled::Fixed,
        });
        let known = Findings::of(&loaded(notes), &work(&[]));
        known.claims_note(&Sha(at.into()), &asked, &fixed.collect::<Vec<_>>())
    }

    /// The claims that the reviewer of a later commit hears of.
    fn claimed(notes: Vec<Note>, head: &str) -> Vec<String> {
        let work = work(&[]);
        let known = Findings::of(&loaded(notes), &work);
        assert!(known.is_complete);
        let earlier = known.earlier(&work, &Sha(head.into()), vec![]);
        let claimed = earlier
            .into_iter()
            .filter(|one| one.state == FindingState::Fixed(Sha(head.into())));
        claimed.map(|one| one.id.0).collect()
    }

    fn two() -> Note {
        let open = |id| finding(id, FindingState::Open);
        review(vec![open("f1"), open("f2")])
    }

    #[test]
    fn a_claim_counts_only_for_the_next_commit() {
        let note = fixed(vec![two()], "a1", &["f1", "f2"], &["f1"]).expect("a claim");
        assert_eq!(claimed(vec![two(), note.clone()], "b2"), ["f1"]);
        // Nothing was changed.
        assert_eq!(
            claimed(vec![two(), note.clone()], "a1"),
            Vec::<String>::new()
        );
        // It was about an older review, and the newest one still sees the finding.
        let old = fixed(vec![two()], "z9", &["f1"], &["f1"]).expect("a claim");
        assert_eq!(claimed(vec![two(), old], "b2"), Vec::<String>::new());
        // It is no word of the user.
        let known = Findings::of(&loaded(vec![two(), note]), &work(&[]));
        assert_eq!(known.standing(&sha()).disputes, []);
    }

    /// An agent can be asked twice before anything is pushed.
    #[test]
    fn the_newest_word_of_the_writer_counts() {
        let first = fixed(vec![two()], "a1", &["f1", "f2"], &["f1", "f2"]).expect("a claim");
        let second = fixed(vec![two(), first.clone()], "a1", &["f1"], &[]).expect("a claim");
        assert_eq!(claimed(vec![two(), second.clone()], "b2"), ["f2"]);
        // It was only asked to repair the tests.
        assert_eq!(fixed(vec![two(), first.clone()], "a1", &[], &[]), None);
        assert_eq!(fixed(vec![two()], "a1", &["f1"], &[]), None);
        // After the next push, all of it is about older files.
        let later = fixed(vec![two(), first], "b2", &["f2"], &["f2"]).expect("a claim");
        assert_eq!(later.json, json!({ "at": "b2", "points": [ours("f2")] }));
    }

    fn answer(point: Open, how: Settled) -> Answer {
        Answer { point, how }
    }

    fn words_of(id: &str) -> Comment {
        Comment {
            id: RemarkId(id.into()),
            place: None,
            words: Some(said("Round it")),
            seen: None,
        }
    }

    #[test]
    fn a_comment_that_is_called_fixed_goes_to_the_next_review_once() {
        let nobody = work(&[]);
        let known = Findings::of(&loaded(vec![two()]), &nobody);
        let answers = [answer(comment("r1"), Settled::Fixed)];
        let claim = known.claims_note(&sha(), &[comment("r1")], &answers);
        let claim = claim.expect("a claim");
        let asked = |notes: Vec<Note>, work: &Work, head: &str| {
            let (known, head) = (Findings::of(&loaded(notes), work), Sha(head.into()));
            let earlier = known.earlier(work, &head, vec![words_of("r1")]);
            let earlier = earlier.into_iter().skip(2);
            let states = earlier.map(|one| (one.state, one.decision));
            (known.for_review(work, &head), states.collect::<Vec<_>>())
        };
        let nothing = (Vec::new(), Vec::new());
        let fixed = FindingState::Fixed(Sha("b2".into()));
        let r1 = || vec![RemarkId("r1".into())];
        let notes = || vec![two(), claim.clone()];
        assert_eq!(
            asked(notes(), &nobody, "b2"),
            (r1(), vec![(fixed.clone(), None)])
        );
        // Without a review that can be read, the claim is all that is left.
        let alone = Findings::of(&loaded(vec![claim.clone()]), &nobody);
        assert_eq!(alone.for_review(&nobody, &Sha("b2".into())), r1());
        // Nothing was changed.
        assert_eq!(asked(notes(), &nobody, "a1"), nothing);
        // A newer review has seen it.
        let mut review = Findings::of(&loaded(vec![two()]), &nobody)
            .review
            .expect("one");
        review.commit = Sha("b2".into());
        let seen = vec![
            review_note(&review, "claude", &[], &Texts::new(), &[]),
            claim.clone(),
        ];
        assert_eq!(asked(seen, &nobody, "c3"), nothing);

        let id = id_of(&comment("r1")).expect("an ID");
        let with = |decision| [notes(), vec![decision_note(&id, &decision)]].concat();
        let wants = asked(with(Decision::Wants), &nobody, "b2");
        assert_eq!(wants, (r1(), vec![(fixed, Some(Decision::Wants))]));
        let leaves = asked(with(Decision::Rejects(said("Later"))), &nobody, "b2");
        assert_eq!(leaves, nothing);
        // The writer has changed its mind, and is asked about that alone.
        let rejects = asked(notes(), &work(&[(comment("r1"), WHY)]), "b2");
        assert_eq!(rejects, (r1(), vec![(rejected(WHY, Reply::NotYet), None)]));
    }

    /// Only GitHub says whether it is open, whatever the reviewer thinks.
    #[test]
    fn the_answer_about_a_comment_that_is_called_fixed_settles_nothing() {
        for state in [FindingState::Open, FindingState::Gone { fixed: None }] {
            let id = id_of(&comment("r1")).expect("an ID");
            let answered = finding(&id.0, state);
            assert_eq!(
                standing(vec![review(vec![answered])], &work(&[])),
                settled()
            );
        }
    }

    fn seen(notes: Vec<Note>, work: &Work) -> Option<SeenReview> {
        Findings::of(&loaded(notes), work).seen_review(work)
    }

    fn pushed(head: &str) -> Work {
        Work {
            pushed: Some(Sha(head.into())),
            ..work(&[])
        }
    }

    /// Until the next review, nobody has looked whether that is true.
    #[test]
    fn the_seen_review_tells_what_the_writer_calls_fixed() {
        let claim = fixed(vec![two()], "a1", &["f1", "f2"], &["f1"]).expect("a claim");
        let states = |head: &str| {
            let seen = seen(vec![two(), claim.clone()], &pushed(head)).expect("a review");
            let states = seen.findings.into_iter().map(|one| one.finding.state);
            (seen.is_old, states.collect::<Vec<_>>())
        };
        let open = FindingState::Open;
        assert_eq!(states("a1"), (false, vec![open.clone(); 2]));
        let fixed = FindingState::Fixed(Sha("b2".into()));
        assert_eq!(states("b2"), (true, vec![fixed, open]));
    }

    /// They stand among the comments, and GitHub says how they stand.
    #[test]
    fn the_seen_review_has_no_comments_of_others() {
        let id = id_of(&comment("r1")).expect("an ID");
        let theirs = finding(&id.0, rejected(WHY, Reply::No));
        let notes = vec![review(vec![theirs, finding("f1", FindingState::Open)])];
        let seen = seen(notes, &work(&[(comment("r1"), WHY)])).expect("a review");
        let ids: Vec<_> = seen.findings.iter().map(|one| &one.finding.id.0).collect();
        assert_eq!(ids, ["f1"]);
    }

    /// Otherwise it would look as if nobody had found anything.
    #[test]
    fn the_seen_review_says_that_parts_of_it_are_lost() {
        assert_eq!(seen(Vec::new(), &work(&[])), None);
        let whole = seen(vec![two()], &work(&[])).expect("a review");
        assert!(!whole.has_lost_parts);

        let broken = Note {
            json: json!({ "commit": "a1" }),
            ..review(Vec::new())
        };
        let lost = SeenReview {
            has_lost_parts: true,
            ..SeenReview::default()
        };
        assert_eq!(seen(vec![broken], &work(&[])), Some(lost));

        let odd = Note {
            version: 2,
            ..decision_note(&FindingId("f1".into()), &Decision::Wants)
        };
        let seen_with = |notes, work: &Work| seen(notes, work).expect("a review");
        assert!(seen_with(vec![two(), odd], &work(&[])).has_lost_parts);
        // The review doesn't have what the writer has rejected.
        let rejected = work(&[(ours("f9"), WHY)]);
        assert!(seen_with(vec![two()], &rejected).has_lost_parts);
        // What a trial of the app has found was never in there.
        let rejected = work(&[(ours("trial/f9"), WHY)]);
        assert!(!seen_with(vec![two()], &rejected).has_lost_parts);
    }

    /// Nobody may think that the review is damaged, or that there was one.
    #[test]
    fn a_damaged_trial_is_no_lost_part_of_the_review() {
        let whole = trial(&tried(finding(TRIED, FindingState::Open)), &[]);
        let broken = Note {
            json: json!({ "commit": "a1" }),
            ..whole.clone()
        };
        let odd = Note {
            version: 2,
            ..decision_note(&FindingId(TRIED.into()), &Decision::Wants)
        };
        // Such a row is no JSON at all.
        let unread = |note: Note| Loaded {
            items: vec![Note {
                version: 0,
                json: serde_json::Value::Null,
                ..note
            }],
            problems: vec!["1 saved note can't be read".into()],
        };

        for notes in [vec![broken], vec![whole.clone(), odd]] {
            assert_eq!(seen(notes.clone(), &work(&[])), None);
            let beside = seen([vec![two()], notes].concat(), &work(&[]));
            assert!(!beside.expect("a review").has_lost_parts);
        }
        for (note, is_lost) in [(whole, false), (two(), true)] {
            let known = Findings::of(&unread(note), &work(&[]));
            assert!(!known.is_complete);
            assert_eq!(known.seen_review(&work(&[])).is_some(), is_lost);
        }
        let claims = fixed(vec![two()], "a1", &["f1", "f2"], &["f1"]).expect("a claim");
        assert!(!Findings::of(&unread(claims), &work(&[])).is_review_whole);
    }

    #[test]
    fn the_reason_against_a_small_finding_asks_nobody() {
        let small = AiFinding {
            weight: Weight::Low,
            ..finding("f2", FindingState::Open)
        };
        let review = review(vec![finding("f1", FindingState::Open), small]);
        let known = |note: Option<&Note>| {
            let notes = [Some(&review), note].into_iter().flatten().cloned();
            Findings::of(&loaded(notes.collect()), &work(&[]))
        };
        let no = |id| answer(ours(id), Settled::Rejected(WHY.into()));
        let asked = [ours("f1"), ours("f2")];
        let answers = [no("f1"), no("f2")];
        let note = known(None).claims_note(&sha(), &asked, &answers);
        let note = note.expect("a reason");
        let both = known(Some(&note));
        assert_eq!(both.standing(&sha()), known(None).standing(&sha()));
        let earlier = |known: &Findings| {
            let earlier = known.earlier(&work(&[]), &Sha("b2".into()), Vec::new());
            earlier.into_iter().map(|one| one.state).collect::<Vec<_>>()
        };
        // The work itself keeps the reason against the other one.
        let expected = [FindingState::Open, rejected(WHY, Reply::NotYet)];
        assert_eq!(earlier(&both), expected);

        // The newest word counts, and what it isn't asked about stays.
        let again = both.claims_note(&sha(), &asked[1..], &[]).expect("a note");
        assert_eq!(earlier(&known(Some(&again))), vec![FindingState::Open; 2]);
        let other = both.claims_note(&sha(), &asked[..1], &[]).expect("a note");
        assert_eq!(earlier(&known(Some(&other))), expected);
        let later = both.claims_note(&Sha("b2".into()), &asked[..1], &[]);
        assert_eq!(
            later.expect("a note").json,
            json!({ "at": "b2", "points": [] })
        );
    }

    /// Nor may anything that a reviewer says about it settle it later.
    #[test]
    fn a_rejected_comment_without_words_stays_a_question_to_the_user() {
        let id = id_of(&comment("r1")).expect("an ID");
        let work = work(&[(comment("r1"), WHY)]);
        let unread = Comment {
            words: None,
            ..words_of("r1")
        };
        let known = Findings::of(&loaded(vec![review(Vec::new())]), &work);
        let asked = known.earlier(&work, &sha(), vec![unread]).remove(0);
        for state in [
            rejected(WHY, Reply::Agrees),
            rejected("Another", Reply::Agrees),
            FindingState::Gone { fixed: None },
        ] {
            let answered = AiFinding {
                state,
                ..asked.clone()
            };
            let notes = vec![review(vec![answered])];
            assert_eq!(standing(notes.clone(), &work), disputed(comment("r1")));
            let with = |decision| [notes.clone(), vec![decision_note(&id, &decision)]].concat();
            let leaves = with(Decision::Rejects(said("Later")));
            assert_eq!(standing(leaves, &work), settled());
            // The user has asked for a fix, and there is none.
            let wants = with(Decision::Wants);
            assert_eq!(standing(wants.clone(), &work), disputed(comment("r1")));
            let earlier = Findings::of(&loaded(wants), &work).earlier(&work, &sha(), Vec::new());
            assert_eq!(earlier[0].state, FindingState::Open);
        }
    }

    #[test]
    fn a_fix_is_settled_only_if_everybody_agrees_and_has_read_the_comment() {
        let id = id_of(&comment("r1")).expect("an ID");
        let fixed = |words: &str| AiFinding {
            id: id.clone(),
            words: said(words),
            ..finding("x", FindingState::Gone { fixed: Some(sha()) })
        };
        let settled = |words, texts: &Texts, work: &Work| {
            let review = ReviewAnswer {
                findings: vec![fixed(words)],
                ..serde_json::from_value(review(Vec::new()).json).expect("a review")
            };
            let review = review_note(&review, "claude", &[], texts, &[]);
            Findings::of(&loaded(vec![review]), work).settled().len()
        };
        let texts = Texts::from([(RemarkId("r1".into()), None)]);
        assert_eq!(settled("Round it", &texts, &work(&[])), 1);
        assert_eq!(settled(NOT_THERE, &texts, &work(&[])), 0);
        // An older version didn't keep which text it was.
        assert_eq!(settled("Round it", &Texts::new(), &work(&[])), 0);
        // The writer has changed its mind since.
        let rejects = work(&[(comment("r1"), WHY)]);
        assert_eq!(settled("Round it", &texts, &rejects), 0);
    }

    /// Its word is new, so it doesn't depend on the older answer.
    #[test]
    fn what_the_writer_has_fixed_once_more_is_not_only_confirmed() {
        let notes = loaded(vec![review(Vec::new())]);
        let known = Findings::of(&notes, &work(&[]));
        let asked = [comment("r1")];
        let fixed = [Answer {
            point: comment("r1"),
            how: Settled::Fixed,
        }];
        let claims = known.claims_note(&sha(), &asked, &fixed).expect("a note");
        let fixes: Texts = ["r1", "r2"].map(|id| (RemarkId(id.into()), None)).into();
        let notes = loaded(vec![review(Vec::new()), claims]);
        let known = Findings::of(&notes, &work(&[])).with_fixes(&fixes, &fixes);
        let next = Sha("b2".into());
        assert_eq!(known.only_fixed_before(&next), [RemarkId("r2".into())]);
    }

    #[test]
    fn claims_that_nobody_can_read_are_none() {
        let odd = note(FIXED, json!("x"));
        assert_eq!(claimed(vec![two(), odd], "b2"), Vec::<String>::new());
    }

    #[test]
    fn important_findings_that_were_left_out_need_another_review() {
        let mut note = review(Vec::new());
        note.json["left_out"]["high"] = json!(1);
        assert!(standing(vec![note], &work(&[])).wants_review);
    }

    /// Works that were saved before it had a time.
    #[test]
    fn an_older_decision_counts_as_before() {
        let id = id_of(&comment("r1")).expect("an ID");
        let work = work(&[(comment("r1"), WHY)]);
        let leaves = Decision::Rejects(said("Later"));
        let old = note(&id.0, json!(leaves));
        let known = Findings::of(&loaded(vec![review(Vec::new()), old]), &work);
        assert!(known.is_complete);
        assert_eq!(known.standing(&sha()), settled());
        let [settled] = known.settled() else {
            panic!("one answer");
        };
        assert_eq!(settled.answer, Some(Answered::Rejected("Later".into())));
        let wants = note(&id.0, json!(Decision::Wants));
        let known = Findings::of(&loaded(vec![wants]), &work);
        assert_eq!(known.wanted(), [RemarkId("r1".into())]);
        assert_eq!(known.settled()[0].answer, None);
    }

    /// The user is asked about a newer text of the comment than the reviewer has read.
    #[test]
    fn what_the_reviewer_has_seen_is_not_mixed_up_with_what_the_user_reads() {
        let id = RemarkId("r1".into());
        let fixed = FindingState::Gone { fixed: Some(sha()) };
        let review = ReviewAnswer {
            commit: sha(),
            criteria: Vec::new(),
            description: None,
            findings: vec![finding("comment/r1", fixed)],
            checked: vec![said("The form")],
            left_out: LeftOut::default(),
        };
        let texts = Texts::from([(id.clone(), None)]);
        let review = review_note(&review, "claude", &[], &texts, &[]);
        let newer = SeenRemark {
            id: id.clone(),
            edited: Some(fixtures::at(5)),
        };
        let question = json!({
            "seen": newer, "words": "Forgets yen", "place": null, "heard": [],
            "answers": { "shown": [], "more": 0, "more_with_say": 0, "unread": 0 },
        });
        let asked = note(ASKED, json!({ "r1": question }));
        let known = Findings::of(&loaded(vec![review, asked]), &work(&[]));
        assert_eq!(known.questions().len(), 1);
        let read = known.settled()[0].seen.as_ref().expect("a text");
        assert_eq!(read.edited, None);
        let name = FindingId("comment/r1".into());
        let left = Decision::Rejects(said("Later"));
        let note = known.decision_note(&comment("r1"), &name, left, fixtures::at(9));
        assert_eq!(note.json["seen"], json!(newer));
    }
}
