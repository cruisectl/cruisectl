//! What the user most likely does next with what is chosen, in the order of the signs on
//! the board: what waits for the user comes before what they could begin.

use std::cell::LazyCell;
use std::ops::Deref;

use super::possible::Offers;
use super::{App, Engine};
use crate::domain::work::{Hold, Need, Phase, WorkView};
use crate::domain::{
    CheckState, Cleanliness, How, ItemRef, Limit, Pr, PrId, Readiness, Review, RunIndex, RunState,
    Session, SessionState, Snapshot, Story, StoryKey, StoryService, UnsavedStage, Verdict, Wants,
    is_done, is_mergeable, is_unstarted, newest_sessions,
};
use crate::ui::command::ReadyCmd;
use crate::ui::screens::detail::{PageKeys, PageStep, SoleAgent, Tab};
use crate::ui::unsaved::{behind, edit_needs_you};
use crate::ui::{Cmd, ScreenId};

const WHY_STOPPED: &str = "See why the agent stopped";
const WHAT_FAILED: &str = "See what failed";
const REASON: &str = "See the reason";
const GO_ON: &str = "Go on";
const ANSWER: &str = "Answer it";
const SEND: &str = "Send to the team";
const CHANGES: &str = "See the changes";

/// Does the same as the key of its command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Suggestion {
    pub cmd: Cmd,
    pub what: &'static str,
}

/// What an item needs.
struct Matter {
    /// For lists, and for the other tabs if there is a `tab`. `None` if there is nothing to
    /// see that isn't in the list.
    look: Option<&'static str>,
    /// Where the user has to look before they do something about it.
    tab: Option<Tab>,
    /// The first one that is possible counts.
    then: Vec<(Cmd, &'static str)>,
}

impl Matter {
    fn new(look: &'static str, then: &[(Cmd, &'static str)]) -> Self {
        Self {
            look: Some(look),
            tab: None,
            then: then.to_vec(),
        }
    }

    fn at(tab: Tab, look: &'static str, then: &[(Cmd, &'static str)]) -> Self {
        Self {
            tab: Some(tab),
            ..Self::new(look, then)
        }
    }
}

/// An item with what belongs to it.
struct About<'a> {
    snapshot: &'a Snapshot,
    runs: RunIndex<'a>,
    story: Option<&'a Story>,
    /// Only the open ones.
    prs: Vec<&'a Pr>,
    works: Vec<&'a WorkView>,
    session: Option<&'a Session>,
    /// Whether an agent gets on with it without the user.
    has_agent: bool,
}

impl App {
    /// `None` if nothing is to do, or nothing of it is possible now.
    pub(super) fn next_step(&self) -> Option<Suggestion> {
        if self.is_on(ScreenId::Noticed) {
            // It is about the note, and the story under the cursor may be long finished.
            return None;
        }
        let is_free =
            !self.shows_no_item() && !self.panes.awaits_story() && !self.subject().is_several();
        let snapshot = self.snapshot.as_ref().filter(|_| is_free)?;
        // They take long to find, and often nobody asks for them.
        let offers = LazyCell::new(|| self.offers());
        if let Some(id) = self.current_session() {
            return self.first_possible(&for_session(self.agent(id)?, snapshot), &offers);
        }
        let place = self.form_place();
        let item = place.item?;
        if let ItemRef::Story(key) = &item
            && let Some(unsaved) = behind(key, snapshot)
        {
            let goes_on = matches!(
                unsaved.stage,
                UnsavedStage::AiWrites(_) | UnsavedStage::Saving | UnsavedStage::Created(_)
            );
            let open = [(Cmd::Open, "Go on with it")];
            return self.first_possible(if goes_on { &[] } else { &open }, &offers);
        }
        let matter = match &item {
            ItemRef::Run(id) => for_run(*id, snapshot),
            _ => About::new(&item, place.pr.as_ref(), snapshot).matter(),
        }?;
        let has_seen = matter.tab.is_none() || matter.tab == place.tab;
        let direct = has_seen.then(|| self.first_possible(&matter.then, &offers));
        direct.flatten().or_else(|| {
            let cmd = match (matter.tab, &self.detail) {
                (_, None) => Cmd::Open,
                (Some(tab), Some(_)) if !has_seen => Cmd::Tab(u8::try_from(tab.index() + 1).ok()?),
                _ => return None,
            };
            self.first_possible(&[(cmd, matter.look?)], &offers)
        })
    }

    /// The keys in the text of an open item. Only the one with the focus has a next step.
    pub(super) fn page_keys(&self, has_focus: bool) -> PageKeys {
        let steps = match self.form_place().tab {
            Some(Tab::Overview) if has_focus => self.next_steps(),
            Some(Tab::Agent) if has_focus => self.steps_for_agent(),
            _ => Vec::new(),
        };
        let step = |step: Suggestion| {
            let key = self.keys_or_command(step.cmd)?;
            Some(PageStep {
                key,
                cmd: step.cmd,
                what: step.what,
            })
        };
        PageKeys {
            switch: self.switch_keys(),
            steps: steps.into_iter().filter_map(step).collect(),
        }
    }

    /// The next step, and where to look before what can't be taken back.
    fn next_steps(&self) -> Vec<Suggestion> {
        let next = self.next_step();
        let changes = Suggestion {
            cmd: Cmd::Tab(4),
            what: CHANGES,
        };
        let is_final = next.is_some_and(|next| matches!(next.cmd, Cmd::SendToTeam | Cmd::Merge));
        next.into_iter()
            .chain(is_final.then_some(changes))
            .collect()
    }

    /// The answers to what an agent asks, or what to do with what it has finished.
    fn steps_for_agent(&self) -> Vec<Suggestion> {
        let both = self.detail.as_ref().zip(self.snapshot.as_ref());
        let sole = both.and_then(|(detail, snapshot)| detail.sole_agent(snapshot));
        let work = match sole {
            None => return Vec::new(),
            Some(SoleAgent::Terminal) => return self.next_steps(),
            Some(SoleAgent::Work(work)) => work,
        };
        // Trouble alone asks nothing. It goes on by itself, or says what to do elsewhere.
        let asks = work.hold.is_some() || work.trouble.is_none() && work.needs_user();
        // Without the engine, some of their keys do something else.
        if !asks || self.front.engine != Engine::Connected {
            return Vec::new();
        }
        let offers = self.offers();
        let answers = answers(work).into_iter();
        let answers = answers.filter_map(|answer| self.first_possible(&[answer], &&offers));
        let mut steps: Vec<_> = answers.collect();
        // The same comes first in the last line.
        if let Some(next) = self.next_step() {
            let at = steps.iter().position(|step| step.cmd == next.cmd);
            let next = at.map_or(next, |at| steps.remove(at));
            steps.insert(0, next);
        }
        steps
    }

    fn first_possible(
        &self,
        steps: &[(Cmd, &'static str)],
        offers: &impl Deref<Target = Offers>,
    ) -> Option<Suggestion> {
        let is_possible = |cmd| match cmd {
            // The cursor may be on something else that opens.
            Cmd::Open if self.detail.is_some() => {
                let both = self.detail.as_ref().zip(self.snapshot.as_ref());
                both.is_some_and(|(detail, s)| detail.name_of_open(s) == Some("Reason"))
            }
            _ => self.why_not(cmd, offers).is_none(),
        };
        let (cmd, what) = *steps.iter().find(|(cmd, _)| is_possible(*cmd))?;
        Some(Suggestion { cmd, what })
    }
}

/// In the list of the agents.
fn for_session(session: &Session, s: &Snapshot) -> Vec<(Cmd, &'static str)> {
    match &session.state {
        SessionState::Waiting(_) => vec![(Cmd::Type, ANSWER)],
        SessionState::Failed(_)
        | SessionState::Stalled
        | SessionState::Limited(Limit { goes_on: false, .. })
        | SessionState::Ended(How::EngineStopped | How::EngineLost) => {
            vec![(Cmd::Rerun, GO_ON), (Cmd::Open, WHY_STOPPED)]
        }
        SessionState::Finished => {
            let story = ItemRef::Story(session.story.clone());
            let has_step = About::new(&story, None, s).matter().is_some();
            let go = has_step.then_some((Cmd::Story, "Go to its story"));
            go.into_iter().collect()
        }
        SessionState::Running { .. }
        | SessionState::Working
        | SessionState::Limited(_)
        | SessionState::Ended(How::Stopped) => Vec::new(),
    }
}

fn for_run(id: u64, s: &Snapshot) -> Option<Matter> {
    let run = s.runs.iter().find(|run| run.id == id)?;
    match run.state {
        RunState::WaitingForApproval => Some(deployment()),
        state if state.has_failed() => Some(failure()),
        _ => None,
    }
}

fn deployment() -> Matter {
    let approve = (Cmd::Approve, "Approve the deployment");
    Matter::at(Tab::Checks, "See what waits for you", &[approve])
}

fn failure() -> Matter {
    Matter::at(Tab::Checks, WHAT_FAILED, &[(Cmd::Open, REASON)])
}

fn send() -> Matter {
    let send = (Cmd::SendToTeam, SEND);
    Matter::new("See what is finished", &[send])
}

impl<'a> About<'a> {
    /// With `shown`, it is about this pull request and not about the others of the story.
    fn new(item: &ItemRef, shown: Option<&PrId>, s: &'a Snapshot) -> Self {
        let key = match item {
            ItemRef::Story(key) => Some(key.clone()),
            _ => None,
        };
        let is_its_work = |work: &&WorkView| match item {
            ItemRef::Story(key) => work.story == *key,
            ItemRef::Pr(id) => work.pr.as_ref() == Some(id),
            ItemRef::Work(id) => work.id == *id,
            ItemRef::Run(_) => false,
        };
        let is_its_pr = |pr: &&Pr| match shown {
            Some(id) => pr.id == *id,
            None => key.is_some() && pr.story == key,
        };
        let prs: Vec<_> = s
            .prs
            .iter()
            .filter(|pr| pr.is_open() && is_its_pr(pr))
            .collect();
        // An agent has the pull request too, if it has the story.
        let keys: Vec<&StoryKey> = key
            .iter()
            .chain(prs.iter().filter_map(|pr| pr.story.as_ref()))
            .collect();
        let sessions: Vec<_> = newest_sessions(s)
            .filter(|x| keys.contains(&&x.story))
            .collect();
        let has_agent = sessions.iter().any(|x| x.state.is_under_way())
            || s.open_works()
                .any(|work| keys.contains(&&work.story) && work.is_under_way());
        Self {
            snapshot: s,
            runs: RunIndex::new(s),
            story: s
                .stories
                .iter()
                .find(|story| Some(&story.key) == key.as_ref()),
            prs,
            works: s.open_works().filter(is_its_work).collect(),
            session: sessions
                .into_iter()
                .find(|x| Some(&x.story) == key.as_ref()),
            has_agent,
        }
    }

    fn matter(&self) -> Option<Matter> {
        let s = self.snapshot;
        if let Some(matter) = self.works.iter().find_map(|work| for_work(work)) {
            return Some(matter);
        }
        let is_mine = |story: &Story| story.assignee.as_ref().is_some_and(|x| s.is_me(x));
        if self.is_done() && self.story.is_some_and(is_mine) && self.works.is_empty() {
            return self.edit().or_else(|| self.broken());
        }
        self.agent_stopped()
            .or_else(|| self.pr_needs_user())
            .or_else(|| self.finished())
            .or_else(|| self.unclear())
            .or_else(|| self.edit())
            .or_else(|| self.broken())
            .or_else(|| self.could_begin())
    }

    fn agent_stopped(&self) -> Option<Matter> {
        let again = (Cmd::StartAgent, "Start an agent again");
        let stopped = Matter::at(Tab::Agent, WHY_STOPPED, &[again]);
        let terminals = (Cmd::Show(ScreenId::Agents), "Go to the terminals");
        match &self.session?.state {
            SessionState::Waiting(why) if why.wants == Wants::Turn => None,
            SessionState::Waiting(why) if why.wants == Wants::GoOn => {
                Some(Matter::at(Tab::Agent, WHY_STOPPED, &[terminals]))
            }
            SessionState::Waiting(_) => Some(Matter::at(
                Tab::Agent,
                "See what the agent asks",
                &[terminals],
            )),
            SessionState::Failed(_) | SessionState::Ended(How::EngineStopped | How::EngineLost) => {
                Some(stopped)
            }
            SessionState::Stalled | SessionState::Limited(Limit { goes_on: false, .. }) => {
                Some(Matter::at(Tab::Agent, WHY_STOPPED, &[terminals]))
            }
            _ => None,
        }
    }

    fn pr_needs_user(&self) -> Option<Matter> {
        let s = self.snapshot;
        let has = |applies: &dyn Fn(&Pr) -> bool| self.prs.iter().any(|pr| applies(pr));
        let is_mine = |pr: &Pr| s.is_me(&pr.author);
        let is_my_turn = |pr: &Pr| is_mine(pr) && !self.has_agent;
        if self.is_mine() && !self.has_agent && has(&|pr| self.runs.has_failed_checks(pr)) {
            return Some(failure());
        }
        if has(&|pr| self.has_deployment(pr)) {
            return Some(deployment());
        }
        if has(&|pr| pr.reviewers.iter().any(|x| s.waits_for_my_review(x))) {
            let verdict = (Cmd::Approve, "Give your review");
            return Some(Matter::at(Tab::Changes, CHANGES, &[verdict]));
        }
        let is_discussed = |pr: &Pr| {
            let mut remarks = pr.remarks.iter().flatten();
            let is_open = remarks.any(|x| !x.from_ai && x.open && !s.is_me(&x.author));
            is_mine(pr) && (is_open || pr.unread_threads().is_some())
        };
        let is_refused = |pr: &Pr| {
            let mut reviewers = pr.reviewers.iter();
            let wants = |x: &Review| x.verdict == Verdict::ChangesRequested;
            is_my_turn(pr) && reviewers.any(|x| wants(x) && !s.is_me(&x.person))
        };
        if has(&is_discussed) || has(&is_refused) {
            return Some(Matter::at(Tab::Review, "Read the comments", &[]));
        }
        let has_conflict = |pr: &Pr| is_my_turn(pr) && pr.has_conflict();
        has(&has_conflict).then(|| Matter::at(Tab::Overview, "See the conflicts", &[]))
    }

    /// What an agent is done with, or what only has to be merged.
    fn finished(&self) -> Option<Matter> {
        let s = self.snapshot;
        let is_mergeable = |pr: &&Pr| s.is_me(&pr.author) && is_mergeable(pr);
        if !self.has_agent && self.prs.iter().any(is_mergeable) {
            let merge = (Cmd::Merge, "Merge it");
            return Some(Matter::new("See what can be merged", &[merge]));
        }
        let has_ended = self.session.is_some_and(|session| match &session.state {
            SessionState::Finished => true,
            SessionState::Waiting(why) => why.wants == Wants::Turn,
            _ => false,
        });
        if !has_ended && !self.works.iter().any(|work| work.phase == Phase::Clean) {
            return None;
        }
        if self.can_be_sent() {
            return Some(send());
        }
        Some(if self.prs.is_empty() {
            Matter::at(Tab::Agent, "See what the agent did", &[])
        } else {
            Matter::at(Tab::Changes, CHANGES, &[])
        })
    }

    /// A change of the user that Jira doesn't have.
    fn edit(&self) -> Option<Matter> {
        let needs_you = |story: &&Story| edit_needs_you(story, self.snapshot);
        self.story.filter(needs_you)?;
        let edit = (Cmd::Edit, "Go on with your change");
        Some(Matter::new("See your change", &[edit]))
    }

    fn unclear(&self) -> Option<Matter> {
        let story = self.story?;
        let is_unclear = matches!(story.readiness, Readiness::Unclear(_));
        if !is_unclear || !self.is_free() || self.has_agent {
            return None;
        }
        let name = match self.snapshot.service {
            StoryService::Jira => "Ask in Jira",
            StoryService::GitHub => "Ask on GitHub",
        };
        let ask = [(Cmd::Ready(ReadyCmd::Ask), name)];
        let is_asked = story.mark.as_ref().is_some_and(|mark| mark.is_asked);
        let then: &[_] = if is_asked { &[] } else { &ask };
        Some(Matter::at(Tab::Story, "See what is unclear", then))
    }

    fn is_done(&self) -> bool {
        let is_done = |story| is_done(self.snapshot, story);
        self.story.is_some_and(is_done)
    }

    /// What nobody waits for.
    fn could_begin(&self) -> Option<Matter> {
        if self.has_agent || self.is_done() {
            return None;
        }
        if self.can_be_sent() {
            return Some(send());
        }
        let is_ready = self.story?.readiness == Readiness::Ready;
        let start = (Cmd::StartAgent, "Start an agent");
        (is_ready && self.is_free()).then(|| Matter {
            look: None,
            tab: None,
            then: vec![start],
        })
    }

    /// What fails, unless an agent is seen at work on it.
    fn broken(&self) -> Option<Matter> {
        let is_at_work = |session: &Session| {
            matches!(
                session.state,
                SessionState::Working | SessionState::Running { quiet_since: None }
            )
        };
        let is_doing = |work: &&WorkView| {
            matches!(work.phase, Phase::Doing(_)) && work.is_under_way() && work.wait.is_none()
        };
        if self.session.is_some_and(is_at_work) || self.works.iter().any(is_doing) {
            return None;
        }
        if self.prs.iter().any(|pr| self.runs.has_failed_checks(pr)) {
            return Some(failure());
        }
        let is_wrong = |pr: &&Pr| matches!(pr.clean, Cleanliness::NotClean { .. });
        let is_wrong = self.prs.iter().any(is_wrong);
        is_wrong.then(|| Matter::at(Tab::Overview, "See what is wrong", &[]))
    }

    /// Whether the story or a pull request is the user's.
    fn is_mine(&self) -> bool {
        let s = self.snapshot;
        let assignee = self.story.and_then(|story| story.assignee.as_ref());
        assignee.is_some_and(|x| s.is_me(x)) || self.prs.iter().any(|pr| s.is_me(&pr.author))
    }

    /// Whether nobody has begun with the story, and no colleague is meant to.
    fn is_free(&self) -> bool {
        let s = self.snapshot;
        let is_free = |story: &Story| {
            let is_ours = story.assignee.as_ref().is_none_or(|x| s.is_me(x));
            is_ours && is_unstarted(s, story)
        };
        let has_none = self.prs.is_empty() && self.works.is_empty() && self.session.is_none();
        has_none && self.story.is_some_and(is_free)
    }

    /// Whether everything that is open is clean and mine, and nobody has been asked for a
    /// review.
    fn can_be_sent(&self) -> bool {
        let is_new = |pr: &&Pr| {
            let is_clean = matches!(&pr.clean, Cleanliness::Clean(head) if *head == pr.head);
            let has_people = pr.reviewers.iter().any(|review| review.ai.is_none());
            is_clean && !has_people && self.snapshot.is_me(&pr.author)
        };
        !self.prs.is_empty() && self.prs.iter().all(is_new)
    }

    fn has_deployment(&self, pr: &Pr) -> bool {
        let mut runs = self.runs.runs_of(pr);
        let mut checks = pr.checks.iter();
        runs.any(|run| run.state == RunState::WaitingForApproval && !self.runs.is_superseded(run))
            || checks.any(|check| check.state == CheckState::AwaitingApproval)
    }
}

/// All that the user can say to a work that stands still.
fn answers(work: &WorkView) -> Vec<(Cmd, &'static str)> {
    if work.is_done() {
        return vec![
            (Cmd::SendToTeam, SEND),
            (Cmd::Tab(4), CHANGES),
            (Cmd::Answer, "Send it back with an order"),
        ];
    }
    let go_on = if work.asks_to_settle() {
        "Decide"
    } else {
        GO_ON
    };
    let again = if work.can_check_again() {
        "Check again"
    } else {
        "Ask Copilot"
    };
    let take = if work.can_be_handed_back() {
        "Hand it back"
    } else {
        "Take over by hand"
    };
    let mut all = vec![
        (Cmd::Approve, go_on),
        (Cmd::LeaveRest, "Call it good enough"),
        (Cmd::Rerun, again),
        (Cmd::WithoutCopilot, "Go on without Copilot"),
        (Cmd::Answer, ANSWER),
        (Cmd::TakeOver, take),
    ];
    // The folder is free only then.
    if work.can_be_handed_back() && work.step.is_none() {
        all.push((Cmd::Shell, "Open a shell there"));
    }
    all.push((Cmd::Stop, "Drop it"));
    all
}

/// `None` if it doesn't stand still.
fn for_work(work: &WorkView) -> Option<Matter> {
    let go_on = (Cmd::Approve, GO_ON);
    if work.hold.is_none() && work.trouble.is_some() {
        return Some(Matter::at(Tab::Agent, WHY_STOPPED, &[]));
    }
    let copilot = work.copilot.as_ref().filter(|it| it.is_question);
    Some(match work.hold.as_ref()? {
        Hold::Paused => Matter::at(Tab::Agent, "See how it stands", &[go_on]),
        Hold::TakenOver => Matter::at(Tab::Agent, "See how it stands", &[]),
        _ if copilot.is_some() => {
            let ask = (Cmd::Rerun, "Ask Copilot");
            let skip = (Cmd::WithoutCopilot, "Go on without Copilot");
            Matter::at(Tab::Agent, "See what the agent asks", &[ask, skip])
        }
        Hold::Needs(
            Need::StepFailed { .. }
            | Need::Stalled(_)
            | Need::PriceUnknown { .. }
            | Need::UsageLimit
            | Need::TestsRed,
        ) => Matter::at(Tab::Agent, WHY_STOPPED, &[go_on]),
        _ => {
            let answer = (Cmd::Answer, ANSWER);
            let wants_words = matches!(
                work.hold,
                Some(Hold::Needs(
                    Need::GaveUp(_)
                        | Need::NotReady(_)
                        | Need::NoChange
                        | Need::NotCleanWithTeam(_)
                ))
            );
            let then = if work.asks_to_settle() {
                [(Cmd::Approve, "Decide"), answer]
            } else if wants_words {
                [answer, go_on]
            } else {
                [go_on, answer]
            };
            Matter::at(Tab::Agent, "See what the agent asks", &then)
        }
    })
}

#[cfg(test)]
mod tests;
