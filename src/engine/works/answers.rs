//! Saves at the comments of other AIs how they were settled, and lets such answers count.
//!
//! The writer alone settles nothing: our reviewer has to agree, or the user decides. The
//! answers are the same ones that the user can give and take back in the pull request, so
//! there is only one truth about a comment. What the user has taken back is never saved
//! again by itself.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;

use super::findings::{Findings, Standing, answers_note};
use super::outside::{AnswerChange, Failure};
use super::words::{Words, unread};
use crate::domain::work::{Open, Work};
use crate::domain::{
    Answered, Evidence, OwnAnswer, Pr, PrId, RemarkId, Repeat, SeenRemark, Sha, Talk, settles,
};
use crate::store::{Loaded, Note, NoteKind};

/// When the text of each comment of an AI was changed the last time, as GitHub shows it now.
pub(super) type Texts = HashMap<RemarkId, Option<Timestamp>>;

/// How a comment was settled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Settlement {
    pub remark: RemarkId,
    /// Stays the same as long as nobody says anything new, so that it is saved only once.
    pub token: String,
    /// `None` if the user wants it fixed, so that no answer may be left.
    pub answer: Option<Answered>,
    pub by_agent: bool,
    /// The text that it is about. `None` if nobody could read that, and the user has decided
    /// all the same.
    pub seen: Option<SeenRemark>,
}

/// The answers of one pull request, with what they mean for repeats.
#[derive(Default)]
pub(super) struct Answers {
    own: HashMap<RemarkId, OwnAnswer>,
    repeated: HashMap<RemarkId, OwnAnswer>,
}

impl Answers {
    fn new(own: HashMap<RemarkId, OwnAnswer>, repeats: &[Repeat]) -> Self {
        let repeated = repeats.iter().filter_map(|repeat| {
            let answer = repeat.answer(|id| own.get(id))?;
            Some((repeat.remark.id.clone(), answer))
        });
        Self {
            repeated: repeated.collect(),
            own,
        }
    }

    pub fn to(&self, remark: &RemarkId) -> Option<&OwnAnswer> {
        self.own.get(remark).or_else(|| self.repeated.get(remark))
    }
}

/// What to do for the settlements that aren't saved yet.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    changes: Vec<AnswerChange>,
    /// The tokens of all that is saved then. `None` if nothing is new.
    written: Option<BTreeMap<RemarkId, String>>,
}

/// What GitHub says about the comments of a pull request, and what was said here.
struct Now<'a> {
    own: &'a HashMap<RemarkId, OwnAnswer>,
    texts: &'a Texts,
    repeats: &'a [Repeat],
    head: &'a Sha,
    /// The commits that this work has pushed.
    ours: &'a [Sha],
    at: Timestamp,
}

impl Now<'_> {
    fn change(&self, remark: &RemarkId, now: Option<OwnAnswer>) -> AnswerChange {
        AnswerChange {
            remark: remark.clone(),
            was: self.own.get(remark).cloned(),
            now,
        }
    }

    /// The user can have rejected what this comment repeats, and that would still count.
    fn without_answers(&self, remark: &RemarkId) -> Vec<AnswerChange> {
        let repeats = self.repeats.iter().filter(|it| it.remark.id == *remark);
        let earlier = repeats.flat_map(|repeat| &repeat.of).map(|old| &old.id);
        let all = [remark].into_iter().chain(earlier);
        all.filter(|id| self.own.contains_key(id))
            .map(|id| self.change(id, None))
            .collect()
    }

    /// `None` if it is about another text than the one on GitHub.
    fn changes_for(&self, settlement: &Settlement) -> Option<Vec<AnswerChange>> {
        let remark = &settlement.remark;
        let edited = *self.texts.get(remark)?;
        let Some(answer) = &settlement.answer else {
            return Some(self.without_answers(remark));
        };
        let seen = settlement.seen.as_ref();
        if seen.is_some_and(|seen| seen.edited != edited) {
            return None;
        }
        let known = self.own.get(remark).filter(|own| own.edited == edited);
        let is_there = known.is_some_and(|own| {
            let is_of_user = !own.by_agent && own.answer != Answered::Seen;
            let is_same = own.answer == *answer && own.by_agent == settlement.by_agent;
            is_same || settlement.by_agent && is_of_user
        });
        if is_there {
            return Some(Vec::new());
        }
        let new = OwnAnswer {
            answer: answer.clone(),
            at: self.at,
            edited,
            by_agent: settlement.by_agent,
        };
        Some(vec![self.change(remark, Some(new))])
    }

    /// The commit of an older fix is in the branch, but whoever looks at the pull request
    /// can only know that of the newest one.
    fn moved_fixes(&self) -> Vec<AnswerChange> {
        if !self.ours.contains(self.head) {
            return Vec::new();
        }
        let is_older = |own: &OwnAnswer| match &own.answer {
            Answered::Fixed { commit, .. } => {
                own.by_agent && commit != self.head && self.ours.contains(commit)
            }
            _ => false,
        };
        let older = self.own.iter().filter(|(_, own)| is_older(own));
        let moved = older.map(|(remark, own)| {
            let answer = fixed_in(self.head);
            self.change(
                remark,
                Some(OwnAnswer {
                    answer,
                    ..own.clone()
                }),
            )
        });
        moved.collect()
    }

    /// `written` has the tokens of what was saved before, or is `None` if nobody can read
    /// them. Then only what the user has decided is saved again: they may have taken back
    /// what an agent has said.
    fn plan(&self, settled: &[Settlement], written: Option<&BTreeMap<RemarkId, String>>) -> Plan {
        let mut tokens = written.cloned().unwrap_or_default();
        let mut changes = Vec::new();
        for settlement in settled {
            let is_written = tokens.get(&settlement.remark) == Some(&settlement.token);
            let is_unknown = written.is_none() && settlement.by_agent;
            if is_written {
                continue;
            }
            let Some(new) = self.changes_for(settlement) else {
                continue;
            };
            tokens.insert(settlement.remark.clone(), settlement.token.clone());
            if !is_unknown {
                changes.extend(new);
            }
        }
        let is_new = |change: &AnswerChange| changes.iter().all(|it| it.remark != change.remark);
        let moved: Vec<_> = self.moved_fixes().into_iter().filter(is_new).collect();
        changes.extend(moved);
        Plan {
            changes,
            written: (written != Some(&tokens)).then_some(tokens),
        }
    }
}

pub(super) fn fixed_in(commit: &Sha) -> Answered {
    Answered::Fixed {
        commit: commit.clone(),
        in_branch: None,
    }
}

impl Words {
    /// What was said here about the comments in this talk.
    pub(super) async fn answers_in(&self, pr: &PrId, talk: &Talk) -> Result<Answers, Failure> {
        Ok(Answers::new(self.answers.of(pr).await?, &talk.repeats()))
    }

    /// What stands in the way of the newest commit, and the evidence with all that was said
    /// here about the comments of AIs. Saves first what was settled since. `ours` are the
    /// commits that this work has pushed.
    pub(super) async fn with_answers(
        &self,
        work: &Work,
        notes: &Loaded<Note>,
        pr: &Pr,
        evidence: Evidence,
        ours: &[Sha],
    ) -> Result<(Evidence, Standing), Failure> {
        let head = evidence.head.clone();
        if evidence.ai_remarks.is_empty() {
            return Ok((evidence, Findings::of(notes, work).standing(&head)));
        }
        let remarks = pr.remarks.as_deref().unwrap_or_default();
        let of_ai = remarks.iter().filter(|remark| remark.from_ai);
        let texts: Texts = of_ai.map(|one| (one.id.clone(), one.edited)).collect();
        let findings = Findings::with_texts(notes, work, &texts);
        let own = self.answers.of(&pr.id).await?;
        let now = Now {
            own: &own,
            texts: &texts,
            repeats: &pr.repeats,
            head: &head,
            ours,
            at: self.clock.now(),
        };
        let plan = now.plan(findings.settled(), findings.written());
        let own = if plan.changes.is_empty() {
            own
        } else {
            self.answers.change(&pr.id, plan.changes).await?;
            // The user can have said something at the same moment.
            self.answers.of(&pr.id).await?
        };
        if let Some(written) = &plan.written {
            let note = answers_note(written);
            let kept = self.book.keep(work.id, NoteKind::Finding, note).await;
            kept.map_err(|error| unread(&error))?;
        }
        let answers = Answers::new(own, &pr.repeats);
        let evidence = evidence.with_answers(remarks, ours, |remark| answers.to(remark));
        let (settled, open): (Vec<_>, Vec<_>) = evidence.ai_remarks.iter().partition(|remark| {
            let answer = remark.answer.as_ref();
            answer.is_some_and(|answer| settles(remark.kind, answer))
        });
        let settled: HashSet<&RemarkId> = settled.into_iter().map(|remark| &remark.id).collect();
        let mut standing = findings.without(&settled).standing(&head);
        // Nobody else would ever ask about these: the agent isn't told of them again, and the
        // reviewer has said all that it can.
        let open = open
            .into_iter()
            .map(|remark| Open::Remark(remark.id.clone()));
        let rejected = open.filter(|point| work.rejected.iter().any(|old| old.point == *point));
        for point in rejected {
            if !standing.unjudged.contains(&point) && !standing.disputes.contains(&point) {
                standing.disputes.push(point);
            }
        }
        Ok((evidence, standing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::at;

    const WHY: &str = "Nobody pays in yen";

    fn id(name: &str) -> RemarkId {
        RemarkId(name.into())
    }

    fn sha(name: &str) -> Sha {
        Sha(name.into())
    }

    fn own(answer: Answered, by_agent: bool) -> OwnAnswer {
        OwnAnswer {
            answer,
            at: at(1),
            edited: None,
            by_agent,
        }
    }

    fn no(why: &str) -> Answered {
        Answered::Rejected(why.into())
    }

    fn settled(answer: Option<Answered>, by_agent: bool) -> Settlement {
        Settlement {
            remark: id("r1"),
            token: "new".into(),
            answer,
            by_agent,
            seen: Some(SeenRemark {
                id: id("r1"),
                edited: None,
            }),
        }
    }

    /// The answers after this settlement, if the comment has the text of this time.
    fn after(
        own: &[(&str, OwnAnswer)],
        settlement: &Settlement,
        edited: Option<Timestamp>,
        written: Option<&BTreeMap<RemarkId, String>>,
    ) -> (HashMap<RemarkId, OwnAnswer>, bool) {
        let own = own.iter().map(|(name, own)| (id(name), own.clone()));
        let mut own: HashMap<_, _> = own.collect();
        let seen = |name| SeenRemark {
            id: id(name),
            edited: None,
        };
        let repeat = Repeat {
            remark: seen("r1"),
            of: vec![seen("r0")],
        };
        let now = Now {
            own: &own,
            texts: &Texts::from([(id("r1"), edited)]),
            repeats: &[repeat],
            head: &sha("b2"),
            ours: &[sha("a1"), sha("b2")],
            at: at(9),
        };
        let plan = now.plan(std::slice::from_ref(settlement), written);
        for AnswerChange { remark, now, .. } in plan.changes {
            match now {
                Some(now) => own.insert(remark, now),
                None => own.remove(&remark),
            };
        }
        (own, plan.written.is_some())
    }

    fn nothing_written() -> BTreeMap<RemarkId, String> {
        BTreeMap::new()
    }

    /// The older answer would settle the repeat too.
    #[test]
    fn what_the_user_wants_fixed_keeps_no_answer() {
        let known = [("r0", own(no("Old"), false)), ("r1", own(no(WHY), true))];
        let wants = settled(None, false);
        let (left, is_new) = after(&known, &wants, None, Some(&nothing_written()));
        assert_eq!((left, is_new), (HashMap::new(), true));
    }

    #[test]
    fn an_answer_is_saved_only_over_what_says_less() {
        let of_agent = settled(Some(no(WHY)), true);
        let of_user = settled(Some(no("Later")), false);
        let new = |answer, by_agent| OwnAnswer {
            at: at(9),
            ..own(answer, by_agent)
        };
        let (agents, users) = (new(no(WHY), true), new(no("Later"), false));
        let theirs = own(no("On purpose"), false);
        let old_text = OwnAnswer {
            edited: Some(at(2)),
            ..theirs.clone()
        };
        for (known, settlement, expected) in [
            (own(Answered::Seen, false), &of_agent, &agents),
            (own(no("Older"), true), &of_agent, &agents),
            (old_text, &of_agent, &agents),
            (theirs.clone(), &of_agent, &theirs),
            (theirs.clone(), &of_user, &users),
            (own(no("Later"), true), &of_user, &users),
        ] {
            let known = [("r1", known)];
            let (now, _) = after(&known, settlement, None, Some(&nothing_written()));
            assert_eq!(now.get(&id("r1")), Some(expected), "{known:?}");
        }
    }

    #[test]
    fn an_answer_to_an_older_text_is_not_saved() {
        let known = settled(Some(no(WHY)), true);
        let nothing = (HashMap::new(), false);
        let now = Some(at(3));
        assert_eq!(after(&[], &known, now, Some(&nothing_written())), nothing);
        // Nobody could read it, and the user knew that.
        let blind = Settlement {
            seen: None,
            ..settled(Some(no("Later")), false)
        };
        let (left, _) = after(&[], &blind, now, Some(&nothing_written()));
        assert_eq!(left[&id("r1")].edited, now);
    }

    /// The user may have taken it back.
    #[test]
    fn if_nobody_knows_what_was_saved_only_the_word_of_the_user_is_saved_again() {
        let of_agent = settled(Some(no(WHY)), true);
        assert_eq!(after(&[], &of_agent, None, None), (HashMap::new(), true));
        let of_user = settled(Some(no("Later")), false);
        assert_eq!(after(&[], &of_user, None, None).0.len(), 1);
        let written = BTreeMap::from([(id("r1"), "new".to_owned())]);
        for settlement in [of_agent, of_user] {
            let again = after(&[], &settlement, None, Some(&written));
            assert_eq!(again, (HashMap::new(), false));
        }
    }

    #[test]
    fn only_a_fix_of_the_agent_that_this_work_has_pushed_moves_along() {
        let written = BTreeMap::from([(id("r1"), "new".to_owned())]);
        let known = settled(None, false);
        for (commit, by_agent, expected) in [
            ("a1", true, "b2"),
            ("a1", false, "a1"),
            ("theirs", true, "theirs"),
        ] {
            let own = [("r1", own(fixed_in(&sha(commit)), by_agent))];
            let (now, _) = after(&own, &known, None, Some(&written));
            assert_eq!(now[&id("r1")].answer, fixed_in(&sha(expected)), "{commit}");
        }
        // Whether the commit of somebody else still has the fix, nobody knows.
        let own = HashMap::from([(id("r1"), own(fixed_in(&sha("a1")), true))]);
        let now = Now {
            own: &own,
            texts: &Texts::new(),
            repeats: &[],
            head: &sha("theirs"),
            ours: &[sha("a1"), sha("b2")],
            at: at(9),
        };
        assert_eq!(now.plan(&[], Some(&written)), Plan::default());
    }
}
