//! Saves at the comments of other AIs how they were settled, and lets such answers count.
//!
//! The writer alone settles nothing: our reviewer has to agree, or the user decides. The
//! answers are the same ones that the user can give and take back in the pull request, so
//! there is only one truth about a comment. What the user has taken back is never saved
//! again by itself. So it is noted first that an answer is saved, and then it is: if the
//! engine dies in between, the comment counts as open once more, which costs a question or
//! another fix, but never a word of the user.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;

use super::bots::NotKnown;
use super::findings::{Findings, Standing, answers_note, questions_note};
use super::outside::{AnswerChange, Failure};
use super::people::{Below, People};
use super::words::{Words, unread};
use crate::domain::work::{Open, Work};
use crate::domain::{
    AiRemark, Answered, Evidence, OwnAnswer, Pr, PrId, RemarkId, Repeat, Same, SeenRemark, Sha,
    Talk, settles,
};
use crate::ports::GitHub;
use crate::store::{Loaded, Note, NoteKind, SavedWork};

/// When the text of each comment of an AI was changed the last time, as GitHub shows it now.
pub(super) type Texts = HashMap<RemarkId, Option<Timestamp>>;

/// How a comment was settled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Settlement {
    pub remark: RemarkId,
    /// Stays the same as long as nobody says anything new about the same text, so that it is
    /// saved only once.
    pub token: String,
    /// `None` if the user wants it fixed, so that no answer may be left.
    pub answer: Option<Answered>,
    pub by_agent: bool,
    /// Whether our reviewer has only seen that an older fix is still there. If the user has
    /// taken that back meanwhile, there is nothing to confirm.
    pub confirms: bool,
    /// When the user has decided it. `None` if that isn't known, or if it was an agent.
    pub at: Option<Timestamp>,
    /// The text that it is about. `None` if nobody could read that, and the user has decided
    /// all the same.
    pub seen: Option<SeenRemark>,
}

impl Settlement {
    /// The user can have changed their mind since, and what they have said last counts.
    fn is_older_than(&self, own: &OwnAnswer) -> bool {
        self.at.is_none_or(|at| own.at > at)
    }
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
    /// Whether the newest commit is the one that this work has pushed last. Otherwise its
    /// agents have said nothing about it.
    is_ours: bool,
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
    fn without_older(&self, wish: &Settlement) -> Vec<AnswerChange> {
        let remark = &wish.remark;
        let repeats = self.repeats.iter().filter(|it| it.remark.id == *remark);
        let earlier = repeats.flat_map(|repeat| &repeat.of).map(|old| &old.id);
        let all = [remark].into_iter().chain(earlier);
        let is_older = |own: &OwnAnswer| !wish.is_older_than(own);
        all.filter(|id| self.own.get(id).is_some_and(is_older))
            .map(|id| self.change(id, None))
            .collect()
    }

    /// `None` if it is about another text than the one on GitHub.
    fn changes_for(&self, settlement: &Settlement) -> Option<Vec<AnswerChange>> {
        let remark = &settlement.remark;
        let edited = *self.texts.get(remark)?;
        let Some(answer) = &settlement.answer else {
            return Some(self.without_older(settlement));
        };
        let seen = settlement.seen.as_ref();
        if seen.is_some_and(|seen| seen.edited != edited) {
            return None;
        }
        let known = self.own.get(remark).filter(|own| own.edited == edited);
        if settlement.confirms && known.and_then(agents_fix).is_none() {
            return Some(Vec::new());
        }
        let is_there = known.is_some_and(|own| {
            let is_of_user = !own.by_agent && own.answer != Answered::Seen;
            let is_same = own.answer == *answer && own.by_agent == settlement.by_agent;
            is_same || is_of_user && (settlement.by_agent || settlement.is_older_than(own))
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

    /// `written` has the tokens of what was saved before, or is `None` if nobody can read
    /// them. Then only what the user has decided is saved again: they may have taken back
    /// what an agent has said.
    fn plan(&self, settled: &[Settlement], written: Option<&BTreeMap<RemarkId, String>>) -> Plan {
        let mut tokens = written.cloned().unwrap_or_default();
        let mut changes = Vec::new();
        for settlement in settled {
            let is_written = tokens.get(&settlement.remark) == Some(&settlement.token);
            // These only change what is there: a wish takes away what is older, and a fix that
            // is confirmed needs the answer of before. So they can be carried out twice.
            let is_repeatable = settlement.answer.is_none() || settlement.confirms;
            let is_unknown = written.is_none() && settlement.by_agent && !is_repeatable;
            if is_written && !is_repeatable || settlement.by_agent && !self.is_ours {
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
        Plan {
            changes,
            written: (written != Some(&tokens)).then_some(tokens),
        }
    }
}

/// The commit in which an agent has fixed it, if one has.
fn agents_fix(own: &OwnAnswer) -> Option<&Sha> {
    match &own.answer {
        Answered::Fixed { commit, .. } if own.by_agent => Some(commit),
        _ => None,
    }
}

/// The comments that were fixed in an older commit than `head`, each with the text that it
/// had. The files can have lost that since.
pub(super) fn older_fixes(own: &HashMap<RemarkId, OwnAnswer>, head: &Sha) -> Texts {
    let is_older = |own: &OwnAnswer| agents_fix(own).is_some_and(|commit| commit != head);
    let older = own.iter().filter(|(_, own)| is_older(own));
    older.map(|(id, own)| (id.clone(), own.edited)).collect()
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
    /// commits that this work has pushed, and `pushed` is the last of them. Others can have
    /// pushed since.
    pub(super) async fn with_answers(
        &self,
        github: &dyn GitHub,
        saved: &SavedWork,
        notes: &Loaded<Note>,
        shown: (&Pr, Evidence),
        ours: &[Sha],
        pushed: &Sha,
    ) -> Result<(Evidence, Standing), Failure> {
        let (work, (pr, evidence)) = (&saved.work, shown);
        if evidence.ai_remarks.is_empty() {
            return Ok((evidence, Findings::of(notes, work).standing(pushed)));
        }
        let remarks = pr.remarks.as_deref().unwrap_or_default();
        let of_ai = remarks.iter().filter(|remark| remark.from_ai);
        let texts: Texts = of_ai.map(|one| (one.id.clone(), one.edited)).collect();
        let findings = Findings::with_texts(notes, work, &texts);
        // The review of the last commit has looked for the older fixes. If it had seen one, the
        // answer would name that commit.
        let is_there = |own: &&OwnAnswer| agents_fix(own).is_none_or(|commit| commit == pushed);
        let with = |own: &HashMap<RemarkId, OwnAnswer>| {
            let answers = Answers::new(own.clone(), &pr.repeats);
            let evidence = evidence.clone();
            evidence.with_answers(remarks, ours, |remark| answers.to(remark).filter(is_there))
        };
        let own = self.answers.of(&pr.id).await?;

        let below = Below {
            heads: remarks,
            same: &Same::of(&pr.repeats),
            me: saved.beside.me.as_deref(),
        };
        let open = open_in(&with(&own));
        let people = self.people(github, &work.repo, &below, &open, People::default());
        let people = people.await.map_err(NotKnown::into_failure)?;
        let heard = findings.heard();
        let asked = below.asked(&open, &heard, &people);
        let echoes = below.unread_echoes(&open, &heard, &people);

        let now = Now {
            own: &own,
            texts: &texts,
            repeats: &pr.repeats,
            is_ours: evidence.head == *pushed,
            at: self.clock.now(),
        };
        // Nobody has read the answer of the colleague when the agents have agreed on that.
        let is_too_early = |one: &&Settlement| {
            let is_rejected = matches!(one.answer, Some(Answered::Rejected(_)));
            one.by_agent && is_rejected && asked.contains(&one.remark)
        };
        let settled = findings.settled().iter().filter(|one| !is_too_early(one));
        let settled: Vec<Settlement> = settled.cloned().collect();
        let plan = now.plan(&settled, findings.written());
        if let Some(written) = &plan.written {
            self.keep_finding(work, answers_note(written)).await?;
        }
        let own = if plan.changes.is_empty() {
            own
        } else {
            self.answers.change(&pr.id, plan.changes).await?;
            // The user can have said something at the same moment.
            self.answers.of(&pr.id).await?
        };
        let evidence = with(&own);
        let open = open_in(&evidence);
        let questions = self.questions(github, saved, &findings, &asked, (&below, &people));
        let questions = questions.await?;
        if questions != *findings.questions() {
            self.keep_finding(work, questions_note(&questions)).await?;
        }
        let standing = standing(findings, work, &evidence, &open, (&asked, &echoes), pushed);
        Ok((evidence, standing))
    }

    async fn keep_finding(&self, work: &Work, note: Note) -> Result<(), Failure> {
        let kept = self.book.keep(work.id, NoteKind::Finding, note).await;
        kept.map_err(|error| unread(&error))
    }
}

/// The comments of AIs that nothing has settled.
fn open_in(evidence: &Evidence) -> Vec<RemarkId> {
    let is_settled = |remark: &&AiRemark| {
        let answer = remark.answer.as_ref();
        answer.is_some_and(|answer| settles(remark.kind, answer))
    };
    let open = evidence.ai_remarks.iter().filter(|one| !is_settled(one));
    open.map(|remark| remark.id.clone()).collect()
}

/// With the comments that only the user can settle: those in `asked`, and those that nobody
/// else would ever ask about. No reviewer may judge those in `echoes` before that.
fn standing(
    findings: Findings,
    work: &Work,
    evidence: &Evidence,
    open: &[RemarkId],
    (asked, echoes): (&[RemarkId], &[RemarkId]),
    pushed: &Sha,
) -> Standing {
    let all = evidence.ai_remarks.iter().map(|remark| &remark.id);
    let settled: HashSet<&RemarkId> = all.filter(|id| !open.contains(id)).collect();
    let unjudged = settled.into_iter().chain(echoes).collect();
    let mut standing = findings.without(&unjudged).standing(pushed);
    for id in open {
        let point = Open::Remark(id.clone());
        // The agent isn't told of it again, and the reviewer has said all that it can.
        let is_rejected = work.rejected.iter().any(|old| old.point == point);
        let is_known = standing.unjudged.contains(&point) || standing.disputes.contains(&point);
        if (is_rejected || asked.contains(id)) && !is_known {
            standing.disputes.push(point);
        }
    }
    standing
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
            confirms: false,
            at: (!by_agent).then(|| at(5)),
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
            is_ours: true,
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
        // The engine died before the answers were gone.
        let written = BTreeMap::from([(id("r1"), "new".to_owned())]);
        let again = after(&known, &wants, None, Some(&written));
        assert_eq!(again, (HashMap::new(), false));
    }

    /// It only confirms the older answer, so it can do that at any time.
    #[test]
    fn a_confirmed_fix_needs_the_answer_of_an_agent() {
        let confirms = Settlement {
            confirms: true,
            ..settled(Some(fixed_in(&sha("b2"))), true)
        };
        let old = fixed_in(&sha("a1"));
        let new = own(fixed_in(&sha("b2")), true);
        let new = OwnAnswer { at: at(9), ..new };
        let written = BTreeMap::from([(id("r1"), "new".to_owned())]);
        for written in [Some(&written), Some(&nothing_written()), None] {
            let known = [("r1", own(old.clone(), true))];
            let (now, _) = after(&known, &confirms, None, written);
            assert_eq!(now[&id("r1")], new, "{written:?}");
            for other in [own(old.clone(), false), own(no(WHY), true)] {
                let (now, _) = after(&[("r1", other.clone())], &confirms, None, written);
                assert_eq!(now[&id("r1")], other, "{written:?}");
            }
            assert_eq!(after(&[], &confirms, None, written).0, HashMap::new());
        }
    }

    #[test]
    fn a_decision_never_changes_what_the_user_has_said_later() {
        let later = |hour| OwnAnswer {
            at: at(hour),
            ..own(no("Newest"), false)
        };
        let unknown = |settlement| Settlement {
            at: None,
            ..settlement
        };
        let leaves = settled(Some(no("Later")), false);
        let (wants, same_time) = (settled(None, false), later(5));
        for (settlement, own, stays) in [
            (wants.clone(), later(6), true),
            (leaves.clone(), later(6), true),
            (wants.clone(), same_time.clone(), false),
            (leaves.clone(), same_time, false),
            (unknown(wants), later(1), true),
            (unknown(leaves), later(1), true),
        ] {
            let known = [("r1", own.clone())];
            let (now, _) = after(&known, &settlement, None, Some(&nothing_written()));
            assert_eq!(now.get(&id("r1")) == Some(&own), stays, "{settlement:?}");
        }
        let earlier = [("r0", later(6)), ("r1", own(no(WHY), true))];
        let wants = settled(None, false);
        let (left, _) = after(&earlier, &wants, None, Some(&nothing_written()));
        assert_eq!(left, HashMap::from([(id("r0"), later(6))]));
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

    /// Its agents have never seen the commit of somebody else.
    #[test]
    fn only_the_word_of_the_user_is_saved_for_a_commit_of_somebody_else() {
        let (own, texts) = (HashMap::new(), Texts::from([(id("r1"), None)]));
        let now = Now {
            own: &own,
            texts: &texts,
            repeats: &[],
            is_ours: false,
            at: at(9),
        };
        let nothing = nothing_written();
        let of_agent = settled(Some(fixed_in(&sha("a1"))), true);
        assert_eq!(now.plan(&[of_agent], Some(&nothing)), Plan::default());
        let of_user = settled(Some(no("Later")), false);
        assert_eq!(now.plan(&[of_user], Some(&nothing)).changes.len(), 1);
    }

    #[test]
    fn only_what_an_agent_has_fixed_in_another_commit_is_looked_at_again() {
        let known = HashMap::from([
            (id("old"), own(fixed_in(&sha("a1")), true)),
            (id("new"), own(fixed_in(&sha("b2")), true)),
            (id("of_user"), own(fixed_in(&sha("a1")), false)),
            (id("rejected"), own(no(WHY), true)),
        ]);
        let expected = Texts::from([(id("old"), None)]);
        assert_eq!(older_fixes(&known, &sha("b2")), expected);
    }
}
