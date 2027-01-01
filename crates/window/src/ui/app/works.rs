//! What the user tells the works of agents that build stories by themselves.

use super::dialogs::Dialog;
use super::questions::{Answer, Question, SecretsIn};
use super::shown::Shown;
use super::start_agent::unclear_work;
use super::{App, Around, Effect, Engine, Note, around};
use crate::domain::pr_text::shows_secret;
use crate::domain::work::{
    CopilotView, HandOver, Hold, Need, Phase, Step, UserWish, WorkId, WorkPage, WorkRequest,
    WorkView,
};
use crate::domain::{Person, PrId, Snapshot, Subject};
use crate::protocol::{ActionOutcome, ToEngine};
use crate::ui::command::{Cmd, ScreenId};
use crate::ui::forms::{answer, leave, settle};
use crate::ui::screens::queue::UNKNOWN;
use crate::ui::screens::start_agent::WayToWork;
use crate::ui::screens::words::POINT;
use crate::ui::text::clean;

const OVER: &str = "This work is over.";
const NO_PR: &str = "The agent hasn't opened a pull request yet.";
const WITH_USER: &str = "You have taken over. {take_over} hands it back to the agent.";
const IS_PAUSED: &str = "It is paused already. {approve} lets it go on.";
const WAITS_FOR_YOU: &str = "It waits for you already.";
const NOTHING_RUNS: &str = "Nothing runs here that could wait.";
const NO_FOLDER_YET: &str =
    "There is no work folder yet that you could take over. Try again in a moment.";
const NOTHING_MORE: &str = "The agent does nothing more here until you hand it back.";
const STEP_IS_CUT: &str = "The step that runs is cut short.";
const PUSH_MAY_GO_OUT: &str = "The push that runs may still go out.";
const STEP_MAY_END: &str = "The step that runs may still come to its end.";
const ONLY_ADD: &str =
    "Add commits there if you like, but don't amend, rebase or remove those that are there.";
const CLOSE_FIRST: &str = "Save and close what you have open in the work folder first: the agent can \
    change the same files from then on.";
const LEFT_OUT: &str = "Files that look like a key or a login are left out.";
const TAKEN_BACK: &str = "cruisectl tests and commits all that is in the work folder now, looks \
    whether a check was weakened, and goes on from there as before, up to the push and the \
    reviews.";
const NO_PLAN: &str = "The agent doesn't go on with its plan. Finish what is missing first, or tell \
    the agent once it has nothing left to do.";
const SET_UP_FIRST: &str = "No agent has worked there yet. cruisectl gets the work folder ready with \
    your setup first. Then an agent plans and builds the story, with all that is in the folder \
    now.";
const MAY_BE_HERE: &str = "Commits that were never pushed may be only here.";
const FINDINGS_STAY: &str =
    "What the reviewer has found in its code stays there too, for about a year.";
const NOBODY_TELLS: &str = "Nothing here tells you of it afterwards.";
const CUT_SHORT: &str = "The step that runs is cut short. What it has changed so far stays in the \
    work folder.";
const NO_COPILOT: &str =
    "Your settings don't ask Copilot to review what agents build in this repo.";
const COPILOT_IS_ON: &str =
    "Copilot is asked by itself after each push, so there is nothing to do.";
const COPILOT_IS_OFF: &str = "Copilot isn't asked any more here. {rerun} has it asked again.";
const SPLIT_WAITS: &str = "This work was split, so it only waits until its parts are merged. \
    Until then, you can pause or drop it.";
const SPLIT_ASKS: &str =
    "This work was split, and it asks you something first. Go on with it or drop it.";
const SPLIT_PAUSED: &str = "This work was split, and it is paused. Go on with it or drop it.";
const WITH_TEAM: &str = "The team has it already.";
const NO_QUESTION: &str = "The agent asks nothing here.";
const CHECK_AGAIN: &str = "Check the story again? If it has changed or nobody could check it, an \
    agent reads it, which costs something.";
const SETTLE_AGAIN: &str = "Have the agent try once more, which costs something?";
const NOTHING_TO_TAKE: &str = "Nothing is here that you could pause or take over.";
const NOTHING_HERE: &str = "Nothing is here that you could answer.";
const AT_WORK: &str = "The agent is at work. You can answer once it asks something.";
const NOT_BEGUN: &str = "The agent hasn't begun yet. You can answer once it asks something.";
const NOT_BUILT: &str = "The agent hasn't built anything yet. Once it has, it can get your notes.";
const PAUSE_FIRST: &str = "The agent is at work. Pause it on the Agent tab, then it can get your \
    notes.";
const WORDS_FIRST: &str = "Decide first about the title and the description.";
const NOTHING_LEFT: &str = "Nothing is here that you could call good enough. You can once the \
    rounds are used up and an agent still finds something important.";
/// The list has no room for all that an answer is about.
const OPEN_FIRST: &str = "Open it with {open} first. There is all that you answer to.";
/// The same for what a work has left behind.
const OPEN_TO_FORGET: &str =
    "Open it with {open} first. There is what it has left behind, and where.";
const STILL_ENDS: &str = "Its last step is still ending. Try again in a moment.";
const STILL_READS: &str = "Its page isn't there yet. Try again in a moment.";
const GONE: &str = "This work isn't there any more.";
const NOBODY_SAW: &str = "Nobody could look for its work folder.";
const NOBODY_LOOKED: &str = "Nobody could look for its work folder. If there is one, it stays.";
const LOOK_THERE: &str = "Its page says where the work folder is.";
const HAS_NO_FOLDER: &str = "It has no work folder.";
const NO_FOLDER_ANY_MORE: &str =
    "It has no work folder any more. If it was cleaned up after the merge, :saved has it.";
const GOES_SOME_DAY: &str = "A week after its pull request was merged, a work folder goes to the \
    trash by itself, unless anything is only there.";
const SOMEWHERE: &str = "If it has a work folder, that stays. Its page says where.";
const UNKNOWN_RESULT: &str =
    "The engine stopped before it answered about a work. Look at the work again.";
const NOTES_UNKNOWN: &str = "The engine stopped before it answered, so the notes may still be \
    there. Look at :noticed again.";

/// What this window knows about where a work was.
enum Place<'a> {
    /// Only the list is open, which doesn't look for it.
    List,
    Loading,
    /// The page couldn't be read.
    Unread,
    Page(&'a WorkPage),
}

/// A wish that the engine hasn't answered yet.
struct Asked {
    id: u64,
    request: WorkRequest,
    /// Where the story goes once it is handed over.
    way: Option<WayToWork>,
    /// This work goes back to its agent, and people can read it or the team had it.
    leaves_team: Option<WorkId>,
}

/// What the engine hasn't answered about works of agents.
#[derive(Default)]
pub(super) struct WorkWishes {
    asked: Vec<Asked>,
}

impl WorkWishes {
    /// Without an engine nothing is sent, and the user hears why.
    pub fn ask(&mut self, request: WorkRequest, around: &mut Around) -> Vec<Effect> {
        if !around.front.finds_engine() {
            return Vec::new();
        }
        self.number(request, around).into_iter().collect()
    }

    /// Hands a story over. Returns the number of the wish, if it was sent.
    pub fn hand_over(
        &mut self,
        order: HandOver,
        way: Option<WayToWork>,
        around: &mut Around,
    ) -> (Vec<Effect>, Option<u64>) {
        let effects = self.ask(WorkRequest::Start(Box::new(order)), around);
        let asked = self.asked.last_mut().filter(|_| !effects.is_empty());
        let id = asked.map(|asked| {
            asked.way = way;
            asked.id
        });
        (effects, id)
    }

    /// Gives a wish its number. A place counts only for the order that the user saw, so a
    /// second move waits until the first one is done.
    pub fn number(&mut self, request: WorkRequest, around: &mut Around) -> Option<Effect> {
        let is_move = |request: &WorkRequest| matches!(request, WorkRequest::Move { .. });
        let mut asked = self.asked.iter();
        if is_move(&request) && asked.any(|asked| is_move(&asked.request)) {
            return None;
        }
        let leaves_team = around.snapshot.and_then(|s| leaves_team(&request, s));
        let id = around.front.next_id();
        self.asked.push(Asked {
            id,
            request: request.clone(),
            way: None,
            leaves_team,
        });
        let request = Box::new(request);
        Some(Effect::Send(ToEngine::Work { id, request }))
    }

    /// The wish that the engine has answered with this number.
    fn take(&mut self, id: u64) -> Option<Asked> {
        let place = self.asked.iter().position(|asked| asked.id == id)?;
        Some(self.asked.remove(place))
    }
}

/// Whether this takes a work back that people can read or the team had.
fn leaves_team(request: &WorkRequest, s: &Snapshot) -> Option<WorkId> {
    let WorkRequest::Tell {
        work,
        what: UserWish::SendBack(_) | UserWish::SendNotes { .. },
        ..
    } = request
    else {
        return None;
    };
    let its = s.works.iter().flatten().find(|its| its.id == *work)?;
    // People can read it as soon as somebody has marked it as ready on GitHub.
    let mut prs = s.prs.iter();
    let pr = prs.find(|pr| Some(&pr.id) == its.pr.as_ref());
    let is_ready = pr.is_some_and(|pr| pr.is_open() && !pr.draft);
    (is_ready || its.phase == Phase::WithTeam).then_some(its.id)
}

/// Where a secret seems to be in what the user has written for the agent. `None` if it is nowhere.
fn secrets_in(request: &WorkRequest) -> Option<SecretsIn> {
    let WorkRequest::Tell { what, .. } = request else {
        return None;
    };
    let (text, notes) = match what {
        UserWish::SendBack(text) => (text, &[][..]),
        UserWish::SendNotes { text, notes } => (text, &notes[..]),
        _ => return None,
    };
    let in_notes = notes.iter().any(|one| shows_secret(&one.note.body));
    match (shows_secret(text), in_notes) {
        (true, true) => Some(SecretsIn::Both),
        (true, false) => Some(SecretsIn::Text),
        (false, true) => Some(SecretsIn::Notes),
        (false, false) => None,
    }
}

impl App {
    /// The work under the cursor, wherever the user is.
    pub(super) fn work_at_cursor(&self) -> Option<(&WorkView, &Snapshot)> {
        let snapshot = self.snapshot.as_ref().filter(|_| !self.shows_no_item())?;
        let work = match &self.detail {
            Some(detail) => detail.work(snapshot),
            None => {
                let page = self.pages.get(self.open)?;
                let id = page.screen.work(snapshot)?;
                let mut works = snapshot.works.iter().flatten();
                works.find(|work| work.id == id)
            }
        };
        work.map(|work| (work, snapshot))
    }

    /// The same for this command. Beside the changes of its work folder, the agent can get the
    /// user's notes on them too.
    pub(super) fn work_for(&self, cmd: Cmd) -> Option<(&WorkView, &Snapshot)> {
        let of_folder = || {
            let snapshot = self.snapshot.as_ref().filter(|_| !self.shows_no_item())?;
            let work = self.detail.as_ref()?.work_of_folder(snapshot)?;
            Some((work, snapshot))
        };
        let folder = (cmd == Cmd::Answer).then(of_folder).flatten();
        folder.or_else(|| self.work_at_cursor())
    }

    /// The pull request of the work under the cursor.
    pub(super) fn pr_of_work(&self) -> Option<&PrId> {
        self.work_at_cursor()?.0.pr.as_ref()
    }

    /// Whether the hints say that the work under the cursor can go to the team.
    pub(super) fn offers_team(&self) -> bool {
        self.work_at_cursor()
            .is_some_and(|(work, _)| work.is_done())
    }

    /// Whether the key is for the work under the cursor and for nothing else there.
    pub(super) fn is_for_work(&self, cmd: Cmd) -> bool {
        let Some((work, _)) = self.work_for(cmd) else {
            return false;
        };
        match cmd {
            Cmd::Approve
            | Cmd::Answer
            | Cmd::Stop
            | Cmd::Rerun
            | Cmd::WithoutCopilot
            | Cmd::LeaveRest
            | Cmd::Pause
            | Cmd::TakeOver => true,
            // The list doesn't know where the folder is.
            Cmd::Shell => self.detail.is_some() && work.can_be_handed_back(),
            _ => false,
        }
    }

    /// What the key does with the work under the cursor, for a hint.
    pub(super) fn name_on_work(&self, cmd: Cmd) -> Option<&'static str> {
        let (work, _) = self.work_for(cmd)?;
        match cmd {
            Cmd::SendToTeam => Some("Send to the team"),
            Cmd::Approve if work.asks_to_settle() => Some("Decide"),
            Cmd::Approve => Some("Go on"),
            Cmd::Answer if self.work_at_cursor().is_none() => Some("Give notes"),
            Cmd::Answer if work.hold.is_some() => Some("Answer"),
            Cmd::Answer => Some("Send back"),
            Cmd::Rerun if work.can_check_again() => Some("Check again"),
            Cmd::Stop if work.phase.is_over() => Some("Forget"),
            Cmd::Stop => Some("Drop"),
            Cmd::Rerun => Some("Ask Copilot"),
            Cmd::WithoutCopilot => Some("Skip Copilot"),
            Cmd::LeaveRest => Some("Good enough"),
            Cmd::Pause => Some("Pause"),
            Cmd::TakeOver if work.can_be_handed_back() => Some("Hand back"),
            Cmd::TakeOver => Some("Take over"),
            Cmd::Shell if self.is_for_work(cmd) => Some("Shell there"),
            _ => None,
        }
    }

    /// `None` if the command has nothing to do with a work here.
    pub(super) fn run_on_works(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        if let Some(why) = self.why_no_work(cmd).or_else(|| self.why_no_pr(cmd)) {
            self.front.messages.inform(why);
            return Some(Vec::new());
        }
        if !self.is_for_work(cmd) {
            return None;
        }
        let is_list = self.detail.is_none();
        let (work, snapshot) = self.work_for(cmd)?;
        let is_of_folder = cmd == Cmd::Answer && self.work_at_cursor().is_none();
        let refused = if is_of_folder {
            why_no_notes(work)
        } else {
            why_not_now(cmd, work, is_list)
        };
        if let Some(why) = refused {
            let offer = self.offer_in(&why);
            let why = self.with_keys(why);
            self.front.messages.inform_with(&why, offer);
            return Some(Vec::new());
        }
        let form = match cmd {
            Cmd::Approve => settle::open(work, &clean(&snapshot.story_of_work(work))),
            Cmd::LeaveRest => Some(leave::open(work, &clean(&snapshot.story_of_work(work)))),
            _ => None,
        };
        if let Some(form) = form {
            // All that it shows comes from the engine.
            if !self.front.finds_engine() {
                return Some(Vec::new());
            }
            return Some(self.show_form(form, None));
        }
        let tell = |what| WorkRequest::Tell {
            work: work.id,
            seen: work.since,
            what,
        };
        let question = match cmd {
            Cmd::Answer => {
                let form = answer::open(work, snapshot);
                return Some(self.show_form(form, None));
            }
            Cmd::Approve if work.hold == Some(Hold::Paused) => {
                let request = tell(UserWish::Go);
                return Some(self.work_wishes.ask(request, &mut around!(self)));
            }
            Cmd::Pause => {
                let request = tell(UserWish::Pause);
                return Some(self.work_wishes.ask(request, &mut around!(self)));
            }
            Cmd::TakeOver => {
                let story = clean(&snapshot.story_of_work(work));
                let (lines, wish) = if work.can_be_handed_back() {
                    (ask_to_hand_back(work, &story), UserWish::HandBack)
                } else {
                    let place = self.place_of(work);
                    (ask_to_take_over(work, &story, &place), UserWish::TakeOver)
                };
                Question::new(lines, Answer::Tell(Box::new(tell(wish))))
            }
            Cmd::Approve => {
                let (lines, wish) = ask_to_go_on(work, snapshot.github_me.as_ref());
                Question::new(lines, Answer::Tell(Box::new(tell(wish))))
            }
            Cmd::Rerun if work.can_check_again() => {
                let wish = tell(UserWish::CheckAgain);
                Question::new(ask_to_check_again(work), Answer::Tell(Box::new(wish)))
            }
            Cmd::Rerun => {
                let request = tell(UserWish::AskCopilot);
                Question::new(ask_for_copilot(work), Answer::Tell(Box::new(request)))
            }
            Cmd::WithoutCopilot => {
                let request = tell(UserWish::WithoutCopilot);
                Question::new(ask_to_skip(work), Answer::Tell(Box::new(request)))
            }
            _ if work.phase.is_over() => match self.ask_to_forget(work, snapshot) {
                Ok(question) => question,
                Err(why) => {
                    let why = self.with_keys(why.into());
                    self.front.ask_to_wait(&why);
                    return Some(Vec::new());
                }
            },
            _ => {
                let story = clean(&snapshot.story_of_work(work));
                let question = format!("Drop {story} in {}?", clean(&work.repo));
                let lines = [question].into_iter();
                let lines = lines.chain(what_stays(work, &self.place_of(work)));
                let wish = tell(UserWish::Drop);
                Question::new(lines.collect(), Answer::Tell(Box::new(wish)))
            }
        };
        self.front.dialogs.push_front(Dialog::Question(question));
        Some(Vec::new())
    }

    /// Opens a shell in the folder that the user has taken over, once it is free.
    pub(super) fn open_shell_for_work(&mut self) -> Vec<Effect> {
        let Some((work, _)) = self.work_at_cursor() else {
            return Vec::new();
        };
        let folder = match self.place_of(work) {
            _ if work.step.is_some() => Err(STILL_ENDS),
            Place::Page(page) => match &page.folder {
                Some(folder) => Ok(folder.into()),
                None if page.is_folder_unread => Err(NOBODY_SAW),
                None => Err(no_folder(work)),
            },
            Place::Unread => Err(NOBODY_SAW),
            Place::List | Place::Loading => Err(STILL_READS),
        };
        match folder {
            Ok(_) if self.front.engine != Engine::Connected => {
                self.front.note = Some(Note::NoEngine);
                Vec::new()
            }
            Ok(folder) => self.start_shell(folder),
            Err(why) => {
                self.front.messages.inform(why);
                Vec::new()
            }
        }
    }

    /// The question whether to forget a work that is over, with all that nobody tells the
    /// user afterwards. The error is why it has to wait.
    fn ask_to_forget(&self, work: &WorkView, s: &Snapshot) -> Result<Question, &'static str> {
        if work.step.is_some() {
            return Err(STILL_ENDS);
        }
        let place = self.place_of(work);
        match place {
            Place::Loading => return Err(STILL_READS),
            Place::List if work.left.is_some() => return Err(OPEN_TO_FORGET),
            _ => {}
        }
        let lines = what_is_forgotten(work, &clean(&s.story_of_work(work)), &place);
        let request = WorkRequest::Tell {
            work: work.id,
            seen: work.since,
            what: UserWish::Forget {
                left: work.left.clone(),
            },
        };
        Ok(Question::new(lines, Answer::Tell(Box::new(request))))
    }

    fn place_of(&self, work: &WorkView) -> Place<'_> {
        let Some(detail) = &self.detail else {
            return Place::List;
        };
        let looks = detail.looks();
        match looks.work(work.id) {
            Some(page) => Place::Page(page),
            None if looks.has_failed(&[Subject::Work(work.id)]) => Place::Unread,
            None => Place::Loading,
        }
    }

    /// What to say to a key for a work in the list of works, if there is none.
    fn why_no_work(&self, cmd: Cmd) -> Option<&'static str> {
        let is_for_one = matches!(
            cmd,
            Cmd::Approve | Cmd::Answer | Cmd::Stop | Cmd::LeaveRest | Cmd::Pause | Cmd::TakeOver
        );
        let page = self.pages.get(self.open)?;
        let is_list = self.detail.is_none() && page.id == ScreenId::Queue;
        if !is_for_one || !is_list || self.shows_no_item() || self.work_at_cursor().is_some() {
            return None;
        }
        let works = self.snapshot.as_ref()?.works.as_ref();
        let nothing = match cmd {
            Cmd::Pause | Cmd::TakeOver => NOTHING_TO_TAKE,
            _ => NOTHING_HERE,
        };
        Some(works.map_or(UNKNOWN, |_| nothing))
    }

    /// Why the work under the cursor can't go to the team, if it is about that.
    fn why_no_pr(&self, cmd: Cmd) -> Option<&'static str> {
        if cmd != Cmd::SendToTeam || self.form_place().pr.is_some() {
            return None;
        }
        let (work, _) = self.work_at_cursor()?;
        let why = if work.phase.is_over() { OVER } else { NO_PR };
        work.pr.is_none().then_some(why)
    }

    /// The form waits until the engine has its text. `is_agreed` says that the user has said yes
    /// to a secret that it seems to show.
    pub(super) fn tell_from_form(&mut self, request: WorkRequest, is_agreed: bool) -> Vec<Effect> {
        if let Some(place) = secrets_in(&request).filter(|_| !is_agreed) {
            let yes = Answer::TellAsItIs(Box::new(request));
            let question = Dialog::Question(Question::with_secrets(place, yes));
            self.front.dialogs.push_front(question);
            return Vec::new();
        }
        let effects = self.work_wishes.ask(request, &mut around!(self));
        let id = (!effects.is_empty()).then_some(self.front.last_id);
        if let Some(form) = self.front.form() {
            form.waits_for = id;
        }
        effects
    }

    pub(super) fn on_work_outcome(&mut self, id: u64, outcome: ActionOutcome) {
        let Some(asked) = self.work_wishes.take(id) else {
            let is_of_repo = self
                .repos
                .on_outcome(id, &outcome, &mut self.front, &mut self.looks);
            if !is_of_repo {
                self.on_deed_outcome(id, outcome);
            }
            return;
        };
        let Asked {
            request,
            way,
            leaves_team,
            ..
        } = asked;
        if matches!(request, WorkRequest::PutAway(_)) {
            self.read_noticed_again();
        }
        if let WorkRequest::Tell { work, what, .. } = &request
            && let UserWish::SetCheck { .. } = what
            && let Some(detail) = &mut self.detail
        {
            detail.read_proofs_again(*work);
        }
        if let WorkRequest::Start(order) = request {
            return self.agent_part().on_handed_over(id, &order, way, outcome);
        }
        match outcome {
            ActionOutcome::Done(text) => {
                self.finish_told(id);
                if let Some(work) = leaves_team {
                    self.deed_part().offer_way_back(work);
                }
                if !text.is_empty() {
                    self.front.messages.inform(&text);
                }
            }
            ActionOutcome::Failed(text) | ActionOutcome::Busy(text) => {
                self.refuse_form(id);
                self.front.messages.fail(&text);
            }
            // The engine asks nothing about a work.
            _ => {
                self.deed_part().reopen(id);
                self.front.messages.fail(UNKNOWN_RESULT);
            }
        }
    }

    /// The engine has it. A form that still has something to ask stays.
    fn finish_told(&mut self, id: u64) {
        let its = self.front.form().filter(|form| form.waits_for == Some(id));
        if let Some(form) = its
            && form.form.on_told()
        {
            form.waits_for = None;
            return self.follow_works();
        }
        self.deed_part().drop_form(id);
    }

    /// Its text was not taken. If that is because the work asks something else by now, the
    /// form has to show that, or the text could never be sent.
    fn refuse_form(&mut self, id: u64) {
        for form in self
            .deeds
            .forms(&mut self.front)
            .filter(|form| form.waits_for == Some(id))
        {
            form.form.on_refusal();
        }
        self.deed_part().reopen(id);
        self.follow_works();
    }

    /// Tells the open forms how the works are now.
    pub(super) fn follow_works(&mut self) {
        let works = self.snapshot.as_ref().and_then(|s| s.works.clone());
        let Some(works) = works else {
            return;
        };
        for form in self.deeds.forms(&mut self.front) {
            if form.form.on_works(&works) {
                form.shown = Shown::default();
                // What it has read was about something else.
                for at in &form.wanted {
                    form.looks.read_again(at);
                }
            }
        }
        self.follow_forgetting(&works);
    }

    /// The last step of a work can end behind the question whether to forget it, and leave
    /// something that the question doesn't name. Then it is asked anew.
    fn follow_forgetting(&mut self, works: &[WorkView]) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let mut changed = Vec::new();
        for (index, dialog) in self.front.dialogs.iter().enumerate() {
            let Dialog::Question(question) = dialog else {
                continue;
            };
            let Some(id) = question.forgets() else {
                continue;
            };
            let work = works.iter().find(|work| work.id == id);
            let now = work.ok_or(GONE);
            let now = now.and_then(|work| self.ask_to_forget(work, snapshot));
            if !now.as_ref().is_ok_and(|now| now.is_same(question)) {
                changed.push((index, now));
            }
        }
        // From the end, so that the other places still count.
        for (index, now) in changed.into_iter().rev() {
            match now {
                Ok(question) => self.front.dialogs[index] = Dialog::Question(question),
                Err(why) => {
                    self.front.dialogs.remove(index);
                    self.inform_with_keys(why);
                }
            }
        }
    }

    pub(super) fn lose_works(&mut self) {
        for asked in std::mem::take(&mut self.work_wishes.asked) {
            match asked.request {
                WorkRequest::Start(order) => self.front.messages.fail(&unclear_work(&order.story)),
                WorkRequest::PutAway(_) => {
                    self.read_noticed_again();
                    self.front.messages.fail(NOTES_UNKNOWN);
                }
                _ => self.front.messages.fail(UNKNOWN_RESULT),
            }
        }
    }
}

/// What the user reads before the work goes on, and what their yes means. A work acts for
/// one login on GitHub, so it needs a yes to another one.
fn ask_to_go_on(work: &WorkView, me: Option<&Person>) -> (Vec<String>, UserWish) {
    let mut lines = answer::question(work);
    lines.push(String::new());
    let is_other = |me: &&Person| work.takes_other_login() && work.me.as_ref() != Some(&me.id);
    let Some(me) = me.filter(is_other) else {
        lines.push("Go on?".into());
        return (lines, UserWish::Go);
    };
    let name = clean(&me.name);
    let before = match work.me {
        Some(_) => "So far, it has acted for another login on GitHub.",
        None => "It isn't known for which login it has acted on GitHub.",
    };
    lines.push(format!("{before} From now on, it acts as {name}."));
    lines.push(format!("Go on as {name}?"));
    (lines, UserWish::GoAs(me.id.clone()))
}

/// Its question, if that is about Copilot. Any other one stays as it is.
fn about_copilot(work: &WorkView) -> Vec<String> {
    let mut lines = match &work.copilot {
        Some(copilot) if copilot.is_question => answer::question(work),
        _ => Vec::new(),
    };
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn ask_to_check_again(work: &WorkView) -> Vec<String> {
    let asks = match work.hold {
        Some(Hold::Needs(Need::ChecksNotSettled { .. })) => SETTLE_AGAIN,
        _ => CHECK_AGAIN,
    };
    let mut lines = answer::question(work);
    lines.extend([String::new(), asks.into()]);
    lines
}

fn ask_for_copilot(work: &WorkView) -> Vec<String> {
    let mut lines = about_copilot(work);
    lines.extend([
        "Ask Copilot for a review again?".into(),
        "If it is still at it or has reviewed the newest commit, nothing is sent. Otherwise, \
         also if its review is unclear, it is asked again, and that can cost money."
            .into(),
    ]);
    lines
}

fn ask_to_skip(work: &WorkView) -> Vec<String> {
    let mut lines = about_copilot(work);
    lines.extend([
        "Go on without Copilot?".into(),
        "It isn't asked any more in this work, and only our own review counts. What was \
         asked before can still cost money, and its comments still count."
            .into(),
    ]);
    lines
}

fn ask_to_take_over(work: &WorkView, story: &str, place: &Place<'_>) -> Vec<String> {
    let mut lines = vec![format!("Take over {story} in {}?", clean(&work.repo))];
    lines.extend(work.step.map(|step| what_becomes_of(step).into()));
    lines.push(NOTHING_MORE.into());
    lines.push(match place {
        Place::Page(page) => match &page.folder {
            Some(folder) => format!("The work folder is {}", clean(folder)),
            None if page.is_folder_unread => NOBODY_SAW.into(),
            None => HAS_NO_FOLDER.into(),
        },
        Place::Unread => NOBODY_SAW.into(),
        Place::List | Place::Loading => LOOK_THERE.into(),
    });
    lines.push(ONLY_ADD.into());
    lines
}

/// Only a program can be stopped. All else that has begun comes to its end.
fn what_becomes_of(step: Step) -> &'static str {
    match step {
        Step::Build | Step::Fix | Step::Test => CUT_SHORT,
        _ if step.needs_agent() => STEP_IS_CUT,
        Step::Push => PUSH_MAY_GO_OUT,
        _ => STEP_MAY_END,
    }
}

fn ask_to_hand_back(work: &WorkView, story: &str) -> Vec<String> {
    let question = format!("Hand {story} in {} back?", clean(&work.repo));
    let lines: &[&str] = match work.phase {
        // Here it doesn't go on as if the story was built.
        Phase::Doing(Step::Folder | Step::Prepare) => &[CLOSE_FIRST, SET_UP_FIRST],
        _ => &[CLOSE_FIRST, TAKEN_BACK, LEFT_OUT, NO_PLAN],
    };
    let lines = lines.iter().map(ToString::to_string);
    std::iter::once(question).chain(lines).collect()
}

/// What happens to all that there is of a work if it is dropped.
fn what_stays(work: &WorkView, place: &Place<'_>) -> Vec<String> {
    if work.phase == Phase::Queued {
        return vec!["It hasn't begun yet.".into()];
    }
    let mut lines =
        vec!["The agent stops for good. Its branch stays, and so does what is on GitHub.".into()];
    let step = work
        .step
        .filter(|step| step.changes_files() || *step == Step::Push);
    lines.extend(step.map(|step| what_becomes_of(step).into()));
    lines.extend(what_is_left(work));
    lines.extend(where_it_was(work, place));
    lines
}

/// The question whether to forget a work. Without it, nobody tells the user what it has
/// left behind.
fn what_is_forgotten(work: &WorkView, story: &str, place: &Place<'_>) -> Vec<String> {
    let mut lines = vec![format!(
        "Forget the work on {story} in {}?",
        clean(&work.repo)
    )];
    if work.has_begun {
        lines.push(
            "cruisectl takes it off its lists and forgets how far it was. Its steps, with the \
             plan and the words of the agent, stay in the database on this computer. So do the \
             name of the agent, the price and why it stopped."
                .into(),
        );
        if work.pr.is_some() {
            lines.push(FINDINGS_STAY.into());
        }
        lines.extend([
            "Its branch and what is on GitHub stay.".into(),
            format!("The branch is {}.", clean(&work.branch)),
        ]);
        lines.extend(where_it_was(work, place));
    } else {
        lines.extend([
            "cruisectl takes it off its lists.".into(),
            "It never began, so it has made no branch and no work folder.".into(),
        ]);
    }
    if let Some(left) = &work.left {
        lines.extend(what_is_left(work));
        if left.is_incomplete {
            lines.push(MAY_BE_HERE.into());
        }
        lines.push(NOBODY_TELLS.into());
    }
    lines
}

/// What GitHub doesn't have.
fn what_is_left(work: &WorkView) -> Vec<String> {
    let Some(left) = &work.left else {
        return Vec::new();
    };
    let details = left.details().into_iter();
    let details = details.map(|text| format!("{POINT}{}", clean(&text)));
    [clean(&left.to_string())]
        .into_iter()
        .chain(details)
        .chain(answer::marked(&left.unsaid()))
        .collect()
}

fn where_it_was(work: &WorkView, place: &Place<'_>) -> Vec<String> {
    let where_now = match place {
        Place::Page(page) => match &page.folder {
            Some(folder) => format!("The work folder stays: {}", clean(folder)),
            None if page.is_folder_unread => NOBODY_LOOKED.into(),
            None => return vec![no_folder(work).into()],
        },
        Place::Unread => NOBODY_LOOKED.into(),
        Place::List | Place::Loading => SOMEWHERE.into(),
    };
    let some_day = work.pr.is_some().then(|| GOES_SOME_DAY.into());
    std::iter::once(where_now).chain(some_day).collect()
}

fn no_folder(work: &WorkView) -> &'static str {
    if work.phase == Phase::Merged {
        NO_FOLDER_ANY_MORE
    } else {
        HAS_NO_FOLDER
    }
}

/// Why it does nothing, if that is the reason for a refusal.
fn or_trouble(work: &WorkView, why: &str) -> String {
    let trouble = work.trouble.as_deref().filter(|_| !work.phase.is_over());
    trouble.map_or(why.into(), clean)
}

fn why_not_go(work: &WorkView) -> Option<String> {
    if work.can_go_on() {
        return None;
    }
    let why = match &work.hold {
        _ if work.phase.is_over() => OVER,
        Some(Hold::TakenOver) => WITH_USER,
        _ => NO_QUESTION,
    };
    Some(or_trouble(work, why))
}

/// Why the work under the cursor can't get this order. `is_list` is whether only a list shows it.
fn why_not_now(cmd: Cmd, work: &WorkView, is_list: bool) -> Option<String> {
    match cmd {
        Cmd::Approve if work.hold == Some(Hold::Paused) => why_not_go(work),
        Cmd::Approve if work.asks_to_settle() => is_list.then(|| OPEN_FIRST.into()),
        Cmd::Approve => why_not_go(work).or(is_list.then(|| OPEN_FIRST.into())),
        Cmd::Answer => why_not_told(work).or(is_list.then(|| OPEN_FIRST.into())),
        Cmd::Rerun if work.can_check_again() => is_list.then(|| OPEN_FIRST.into()),
        Cmd::Rerun => why_not_copilot(work, |it| it.can_ask, COPILOT_IS_ON),
        Cmd::WithoutCopilot => why_not_copilot(work, |it| it.can_skip, COPILOT_IS_OFF),
        Cmd::LeaveRest => why_not_left(work).or(is_list.then(|| OPEN_FIRST.into())),
        Cmd::Pause => why_not_paused(work),
        Cmd::TakeOver => why_not_taken(work),
        _ => None,
    }
}

fn why_not_left(work: &WorkView) -> Option<String> {
    if work.can_leave_rest() {
        return None;
    }
    let why = match &work.hold {
        _ if work.phase.is_over() => OVER,
        Some(Hold::TakenOver) => WITH_USER,
        Some(hold) if !hold.findings_to_leave().is_empty() => WORDS_FIRST,
        _ => NOTHING_LEFT,
    };
    Some(or_trouble(work, why))
}

fn why_not_paused(work: &WorkView) -> Option<String> {
    if work.can_pause() {
        return None;
    }
    let why = match &work.hold {
        _ if work.phase.is_over() => OVER,
        Some(Hold::Paused) => IS_PAUSED,
        Some(Hold::TakenOver) => WITH_USER,
        Some(_) => WAITS_FOR_YOU,
        None => NOTHING_RUNS,
    };
    Some(why.into())
}

fn why_not_taken(work: &WorkView) -> Option<String> {
    if work.can_be_taken_over() || work.can_be_handed_back() {
        return None;
    }
    let why = match why_split(work) {
        _ if work.phase.is_over() => OVER,
        Some(why) => why,
        None => NO_FOLDER_YET,
    };
    Some(why.into())
}

/// A work that was split takes nothing of the user but an answer about its parts.
fn why_split(work: &WorkView) -> Option<&'static str> {
    let why = match work.hold {
        None => SPLIT_WAITS,
        Some(Hold::Needs(_)) => SPLIT_ASKS,
        Some(_) => SPLIT_PAUSED,
    };
    work.is_split().then_some(why)
}

fn why_not_copilot(
    work: &WorkView,
    can: fn(&CopilotView) -> bool,
    otherwise: &str,
) -> Option<String> {
    let why = match &work.copilot {
        _ if work.phase.is_over() => OVER,
        None => NO_COPILOT,
        Some(copilot) if can(copilot) => return None,
        _ if work.hold == Some(Hold::TakenOver) => WITH_USER,
        _ if work.phase == Phase::WithTeam => WITH_TEAM,
        _ => why_split(work).unwrap_or(otherwise),
    };
    Some(why.into())
}

/// The same beside the changes of its work folder, where the user has notes on them.
fn why_no_notes(work: &WorkView) -> Option<String> {
    let why = if work.phase.is_before_build() && work.hold != Some(Hold::TakenOver) {
        NOT_BUILT
    } else if !work.can_be_told() && work.can_pause() && !work.is_split() {
        PAUSE_FIRST
    } else {
        return why_not_told(work);
    };
    Some(or_trouble(work, why))
}

fn why_not_told(work: &WorkView) -> Option<String> {
    if work.can_be_told() {
        return None;
    }
    let why = match &work.hold {
        _ if work.phase.is_over() => OVER,
        Some(Hold::TakenOver) => WITH_USER,
        _ if work.waits_to_begin() => NOT_BEGUN,
        _ => why_split(work).unwrap_or(AT_WORK),
    };
    Some(or_trouble(work, why))
}
