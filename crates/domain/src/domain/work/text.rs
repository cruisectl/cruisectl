//! The words for what a work waits for and what it asks.

use std::fmt;

use super::copilot::unclear_review;
use super::whole::by_file;
use super::{
    Change, Hold, LOST_FILES, LeftOver, LeftWithout, LimitKind, MERGES, Need, Open, RED_TESTS,
    RERUNS, REVIEWS, ROUNDS, Standstill, Step, TRIALS, Why,
};
use super::{Phase, agree};
use crate::domain::Gap;
use crate::domain::checks::quoted;
use crate::domain::{Readiness, ReadyAnswer, listed};

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Folder => "making the work folder",
            Self::Prepare => "setting up the work folder",
            Self::Readiness => "checking whether the story is ready",
            Self::Plan => "planning",
            Self::Agree => "judging how the story will be checked",
            Self::Reply => "answering the second agent",
            Self::Build => "building the story",
            Self::Test => "testing",
            Self::Commit => "committing",
            Self::Inspect => "looking for weakened checks",
            Self::Push => "pushing the branch",
            Self::Open => "opening the draft",
            Self::AskCopilot => "asking Copilot for a review",
            Self::Review => "reviewing the change",
            Self::Try => "trying the app",
            Self::Describe => "describing the pull request",
            Self::Retitle => "changing the title of the pull request",
            Self::Rerun { run, .. } => return write!(f, "starting run {run} again"),
            Self::Fix => "fixing what is open",
            Self::MergeMain => "merging the main branch",
            Self::ReadFolder => "looking at the files in the work folder",
        };
        f.write_str(text)
    }
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Queued => "waits to begin",
            Self::Doing(step) => return step.fmt(f),
            Self::Checking => "waiting for GitHub",
            Self::Clean => "ready for the team",
            Self::WithTeam => "with the team",
            Self::Merged => "merged",
            Self::Dropped => "dropped",
        })
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Part { number, of } => {
                return write!(f, "Waits until part {number} of {of} is merged");
            }
            Self::Slot => "Waits for a free agent",
            Self::UsageLimit => "Waits for the end of a usage limit",
            Self::ChecksRunning => "The checks are running",
            Self::ChecksStarting => "Waits for checks that may still start",
            Self::ChecksDown => "The checks don't start",
            Self::AiReview => "Waits for the review of an AI",
            Self::CopilotReview => "Waits for the review by Copilot",
            Self::OwnReview => "Our own review of this commit is missing",
            Self::Answers => "The agent's reasons aren't with their comments yet",
            Self::Unreachable => "GitHub doesn't answer",
            Self::Conflicts => "Waits for GitHub to look for conflicts",
            Self::Jira => "The type of the story isn't known",
            Self::OwnData => "The settings, the work folder or the database can't be read",
            Self::OtherHead => "GitHub shows another commit than the one we pushed",
            Self::StepUnclear => "It's unclear how the last step ended",
        })
    }
}

impl fmt::Display for Hold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paused => f.write_str("Paused. Go on when you like."),
            Self::TakenOver => f.write_str("You have taken over. Hand it back when you are done."),
            Self::AskPush => f.write_str("Ready to push. Look at the commits, then go on."),
            Self::Weakened(ids) => {
                let changes = count(ids.len(), "change", "changes");
                write!(
                    f,
                    "{changes} may weaken the checks. Accept that with a reason, or have it undone."
                )
            }
            Self::Needs(need) => need.fmt(f),
        }
    }
}

impl fmt::Display for Need {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&question(self))
    }
}

fn failed(step: Step, why: &str) -> String {
    if step == Step::Review {
        format!(
            "The review by a second agent failed: {why}. Fix the cause and go on. {OTHER_REVIEWER}"
        )
    } else if step.is_by_reviewer() {
        let step = capital(step);
        format!("{step} failed: {why}. Fix the cause and go on. {OTHER_REVIEWER}")
    } else {
        format!("{} failed: {why}. Fix the cause and go on.", capital(step))
    }
}

fn stalled(step: Step) -> String {
    let step = capital(step);
    format!("{step} keeps stalling. Go on to try again, or drop the work.")
}

fn limit_reached(whose: &str, kind: LimitKind) -> String {
    let kind = limit(kind);
    format!("{whose} reached its {kind} limit. Go on for as much again, or drop the work.")
}

/// A plain "token limit" could also be one of the service.
fn tokens_used(used: u64, limit: u64) -> String {
    let [used, limit] = [used, limit].map(millions);
    format!(
        "The agents have used {used} million tokens here without telling a price, so your limit in \
         dollars can't hold them. cruisectl stops at `million_tokens` under `[loop]` in your \
         settings instead. Go on for {limit} million more, or drop the work."
    )
}

fn millions(tokens: u64) -> String {
    match (tokens / 1_000_000, tokens / 100_000 % 10) {
        (all, 0) => all.to_string(),
        (all, tenths) => format!("{all}.{tenths}"),
    }
}

/// The limit for the price can't count what the program doesn't tell, so the user has to.
fn price_unknown(step: Step, why: &str, is_limited: bool) -> String {
    let go_on = if is_limited {
        "Go on when you can use it again"
    } else {
        "Go on to try again"
    };
    let text = format!(
        "{} ended early: {why}. The agent doesn't say how many dollars that cost, so no limit in \
         dollars can count it. {go_on}, or drop the work.",
        capital(step)
    );
    if step.is_by_reviewer() {
        format!("{text} {OTHER_REVIEWER}")
    } else {
        text
    }
}

fn refused_notes(number: usize) -> String {
    let notes = count(number, "note", "notes");
    format!(
        "The agent did nothing about {notes} of yours. Decide each one: have it done all the \
         same, or leave it. You can also tell the agent more."
    )
}

/// Every question has its own arm here, so that none can lack its words.
fn question(need: &Need) -> String {
    match need {
        Need::NotReady(answer) => not_ready(answer),
        Need::NotChecked(why) => not_checked(why),
        Need::ChecksOpen(list) => agree::question(list),
        Need::ChecksNotSettled { step, why } => agree::not_settled(*step, why),
        Need::ChecksUnread => agree::UNREAD.into(),
        Need::StepFailed { step, why } => failed(*step, &quoted(why)),
        Need::PriceUnknown {
            step,
            why,
            is_limited,
        } => price_unknown(*step, &quoted(why), *is_limited),
        Need::Stalled(step) => stalled(*step),
        Need::StepLimit { step, kind } => limit_reached(&capital(*step), *kind),
        Need::WorkLimit(kind) => limit_reached("The work", *kind),
        Need::TokensUsed { used, limit } => tokens_used(*used, *limit),
        Need::StepUnclear(Step::AskCopilot) => ASKED_COPILOT.into(),
        Need::StepUnclear(step) => {
            format!("It's unclear whether {step} worked. Go on to look again.")
        }
        Need::Login(command) => {
            format!(
                "The agent needs a login. Run {} and go on.",
                quoted(command)
            )
        }
        Need::ReviewerLogin(command) => {
            let command = quoted(command);
            format!(
                "The second agent, which reviews the change, needs a login. Run {command} and \
                 go on. {OTHER_REVIEWER}"
            )
        }
        Need::GaveUp(words) => gave_up(words),
        Need::NoTidyUp(why) => no_tidy_up(why),
        Need::RoundsUsed(open) => rounds_used(open),
        Need::NoProgress { sign, open } => standstill(*sign, open),
        Need::RerunsUsed { run } => format!(
            "Run {run} was cancelled again after {RERUNS} new starts. Find out why, then go on."
        ),
        Need::MergesUsed => format!(
            "The main branch was merged {MERGES} times and conflicts again. \
             Go on to merge it once more, or take over."
        ),
        Need::ReviewsUsed => format!(
            "The change was reviewed {REVIEWS} times without an end. \
             Go on for more reviews, tell the agent what to try, or take over."
        ),
        Need::TrialsUsed => format!(
            "The app was tried {TRIALS} times without an end. \
             Go on for more trials, tell the agent what to change, or take over."
        ),
        Need::Disputed(open) => disputed(open.len()),
        Need::NotesRefused(open) => refused_notes(open.len()),
        Need::NotFinished { left, points } => {
            let rest = rest(left, points);
            format!(
                "People can read the pull request now, but {rest}. \
                 Go on to finish and push it, or leave the pull request as it is."
            )
        }
        Need::TestsRed => format!(
            "The tests failed {RED_TESTS} times in a row. Go on to run them again, and for more \
             tries if they still fail, tell the agent what to try, or take over."
        ),
        Need::PrClosed(pr) => {
            let pr = quoted(&pr.to_string());
            format!("{pr} is closed or merged. Open it again and go on, or drop the work.")
        }
        Need::CheckNeedsYou(name) => {
            let name = quoted(name);
            format!("The check {name} needs you. Look at it on GitHub, then go on.")
        }
        Need::CheckElsewhere { name, page, more } => failed_elsewhere(name, page.as_deref(), more),
        Need::Unproven(gaps) => unproven(gaps),
        Need::NotCleanWithTeam(open) => with_team(open),
        Need::WaitedTooLong(why @ Why::Jira) => format!(
            "{why}, for too long now. Check your connection and your login to Jira or GitHub, \
             then go on."
        ),
        Need::WaitedTooLong(why) => format!("{why}, for too long now. Look into it, then go on."),
        Need::PartDropped { number, of } => part_dropped(*number, *of),
        Need::PartGone { number, of } => part_gone(*number, *of),
        Need::NotReadable(parts) => not_readable(parts),
        Need::UsageLimit => USAGE_LIMIT.into(),
        Need::NoChange => NO_CHANGE.into(),
        Need::ConflictUnclear => CONFLICT_UNCLEAR.into(),
        Need::LinesLost { files, .. } => lines_lost(files),
        Need::ForeignCommit => FOREIGN_COMMIT.into(),
    }
}

fn gave_up(words: &str) -> String {
    let words = quoted(words);
    format!(
        "The agent gave up and says: {words}. Answer it, or go on once it is settled. You can \
         also take over or drop the work."
    )
}

fn rounds_used(open: &[Open]) -> String {
    let last = if open.iter().any(is_finding) {
        "take over, or call the findings good enough"
    } else {
        "or take over"
    };
    let open = points(open);
    format!(
        "{ROUNDS} rounds are used up and {open}. Go on for {ROUNDS} more, tell the agent what to try, {last}."
    )
}

fn disputed(points: usize) -> String {
    let points = count(points, "point", "points");
    format!(
        "Only you can settle {points}. Decide each one: have it fixed, or leave it for a reason. \
         You can also drop the work."
    )
}

fn part_dropped(number: u8, of: u8) -> String {
    format!(
        "Part {number} of {of} is over without a merge. Go on to keep its files in this pull \
         request, or drop the work."
    )
}

fn part_gone(number: u8, of: u8) -> String {
    format!(
        "cruisectl no longer has part {number} of {of}, so it doesn't know whether that was \
         merged. Go on to keep its files in this pull request, or drop the work."
    )
}

fn no_tidy_up(why: &str) -> String {
    let why = quoted(why);
    format!(
        "This is more than tidying up: {why}. Go on to keep it all the same, tell the agent what \
         to change, or drop the work."
    )
}

/// Git only compares lines, so nobody says here that something is lost for sure.
fn lines_lost(left: &[LeftWithout]) -> String {
    let files = by_file(left);
    let named: Vec<String> = files.iter().map(|(name, _)| quoted(name)).collect();
    let more = files.len().saturating_sub(3);
    let named = match more {
        0 => listed(&named),
        // There can be even more, see `LOST_FILES`.
        _ if left.len() >= LOST_FILES => format!("{} and many more files", named[..3].join(", ")),
        1 => format!("{} and 1 more file", named[..3].join(", ")),
        _ => format!("{} and {more} more files", named[..3].join(", ")),
    };
    let has_all = |name: &str| {
        let mut its = left.iter().filter(|one| one.file.name == name);
        its.all(|one| one.reason.is_some())
    };
    let explained = files.iter().filter(|(name, _)| has_all(name)).count();
    let has_some = left.iter().any(|one| one.reason.is_some());
    let says = match (&files[..], explained) {
        // Nobody may have asked it, for example after the user has changed the merge.
        _ if !has_some => "No reason is known.".into(),
        ([(_, reasons)], 1) if reasons.len() == 1 => {
            format!("The agent left it so and says: {}.", quoted(reasons[0]))
        }
        ([_], 1) => "The agent left it so for more than one reason.".into(),
        ([_], _) => "The agent gave a reason for a part of it.".into(),
        (all, many) if all.len() == many => "The agent left all of them so for a reason.".into(),
        (_, 0) => "The agent gave a reason for a part of them.".into(),
        (_, many) => format!("The agent gave a reason for {many} of them."),
    };
    let look = if files.len() == 1 {
        "that file"
    } else {
        "these files"
    };
    format!(
        "The merge of the main branch may lack what main has changed in {named}. {says} Look at \
         {look} here and decide whether the merge is right, or have it put back. You can also \
         put it back in the work folder yourself."
    )
}

fn failed_elsewhere(name: &str, page: Option<&str>, more: &[String]) -> String {
    let name = quoted(name);
    let (failed, its) = match more.len() {
        0 => (
            format!(
                "The check {name} failed. It isn't a run of GitHub Actions, so there is no log of \
                 it. Go on once it has passed"
            ),
            "Its page",
        ),
        others => (
            format!(
                "The check {name} and {} failed. They aren't runs of GitHub Actions, so there are \
                 no logs of them. Go on once all have passed",
                count(others, "other check", "other checks")
            ),
            "The page of the first",
        ),
    };
    let page = page.map(|page| format!(" {its}: {page}"));
    let page = page.unwrap_or_default();
    format!("{failed}, or tell the agent what to fix.{page}")
}

fn unproven(gaps: &[Gap]) -> String {
    if let Some(says) = unclear_review(gaps) {
        let says = quoted(says);
        return format!(
            "Copilot's review doesn't show that it has read the change. It says: {says}. Read it \
             on GitHub. You can go on without Copilot, or have it asked once more."
        );
    }
    let first = gaps.first().map(ToString::to_string).unwrap_or_default();
    format!("It isn't proven to be clean. {first}")
}

fn not_checked(why: &str) -> String {
    let why = quoted(why.trim_end_matches('.'));
    format!(
        "Nobody could check whether the story is ready: {why}. \
         Check again, which costs something, go on without the check, or drop the work."
    )
}

/// The whole reason and the questions stand beside it.
fn not_ready(answer: &ReadyAnswer) -> String {
    let (what, why) = match &answer.readiness {
        Readiness::TooBig(why) => ("is too big for one pull request", why.as_str()),
        Readiness::Unclear(why) => ("isn't clear enough", why.as_str()),
        Readiness::Ready | Readiness::Unknown => ("may not be ready", ""),
    };
    let why = if why.is_empty() {
        String::new()
    } else {
        format!(": {}", quoted(why.trim_end_matches('.')))
    };
    let (asks, advice) = match answer.questions.len() {
        0 => (String::new(), "Tell the agent what to do"),
        many => {
            let questions = count(many, "question is", "questions are");
            (format!(" {questions} open."), "Answer the agent")
        }
    };
    format!(
        "The story {what}{why}.{asks} {advice}, change the story and check again, \
         or go on anyway."
    )
}

pub(super) const OTHER_REVIEWER: &str =
    "You can also name another \"reviewer\" for this repo in your settings.";
const ASKED_COPILOT: &str = "It's unclear whether Copilot was asked for a review. Look at the \
    pull request. You can go on to look again, have it asked once more, or go on without it.";
const USAGE_LIMIT: &str =
    "The usage limit of the agent is reached. Go on when you can use it again.";
const NO_CHANGE: &str = "The agent changed nothing. Tell it what is missing, or drop the work.";
const CONFLICT_UNCLEAR: &str = "GitHub sees a conflict, but there is nothing to merge. \
    Look at the pull request, then go on.";
const FOREIGN_COMMIT: &str = "The branch on GitHub has a commit that isn't from here. \
    Take it out there and go on, or take over, merge it into the work folder and \
    hand it back.";

/// What was left behind when the work ended.
impl fmt::Display for LeftOver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Left behind: {}.", rest(self, &[]))
    }
}

/// What is left to do, by name.
fn rest(left: &LeftOver, points: &[Open]) -> String {
    let todo: Vec<String> = left.orders.iter().chain(points).map(name).collect();
    let commit = left.commit.as_ref();
    let commit = commit.map(|commit| format!("the commit {}", quoted(&commit.0)));
    let has_change = left.change == Change::Yes;
    let change = has_change.then(|| "uncommitted changes".to_owned());
    let done = left.done.iter().map(name);
    let local: Vec<String> = done.chain(commit).chain(change).collect();
    let verb = |is_one| if is_one { "isn't" } else { "aren't" };

    let todo = (!todo.is_empty()).then(|| {
        let verb = verb(todo.len() == 1);
        format!("{} {verb} done", names(&todo))
    });
    let local = (!local.is_empty()).then(|| {
        let verb = verb(local.len() == 1 && !has_change);
        format!("{} {verb} pushed", names(&local))
    });
    let unseen = match left.change {
        Change::Unread => Some("nobody has looked at the folder since a step was cut short"),
        Change::Theirs => Some("you still had the folder"),
        Change::Yes | Change::No => None,
    };
    let unseen = unseen.map(str::to_owned);
    let more = "perhaps more than cruisectl knows, since a part of what it saved can't be read";
    let more = left.is_incomplete.then(|| more.to_owned());
    let all: Vec<String> = [todo, local, unseen, more].into_iter().flatten().collect();
    if all.is_empty() {
        "a change isn't pushed".into()
    } else {
        all.join(", and ")
    }
}

pub(super) fn name(point: &Open) -> String {
    match point {
        Open::Wish { text, .. } => quoted(text),
        Open::Check { name, .. } => format!("the check {}", quoted(name)),
        Open::Undo { .. } => "undoing a weakened check".into(),
        Open::Weakened(_) => "a weakened check".into(),
        Open::Remark(_) => "a comment of an AI".into(),
        Open::Finding(id) if id.is_of_trial() => "a finding from trying the app".into(),
        Open::Finding(_) => "a finding of our review".into(),
        Open::Conflict(_) => "a conflict".into(),
        Open::Lost(file) => format!("what the merge lacks in {}", quoted(&file.name)),
        Open::Picked { .. } => "a comment that you picked".into(),
        Open::Noted { .. } => "a note of yours on a line".into(),
    }
}

/// The first three, and how many more there are.
fn names(all: &[String]) -> String {
    let more = all.len().saturating_sub(3);
    let more = (more > 0).then(|| format!("{more} more"));
    let shown: Vec<String> = all.iter().take(3).cloned().chain(more).collect();
    listed(&shown)
}

pub(super) fn limit(kind: LimitKind) -> &'static str {
    match kind {
        LimitKind::Time => "time",
        LimitKind::Turns => "turn",
        LimitKind::Price => "price",
    }
}

fn with_team(open: &[Open]) -> String {
    let points = count(open.len(), "new point is", "new points are");
    format!(
        "The team has it, and {points} open. \
         Send it back to the agent, or go on to leave it so."
    )
}

fn not_readable(parts: &[String]) -> String {
    let parts = quoted(&parts.join(", "));
    format!(
        "This version can't read a part of the saved work: {parts}. \
         Update cruisectl, or go on from a safe step."
    )
}

/// For a question after which no agent has to look at the folder again. The changes there can be
/// from the user, and what is pushed can't be taken back.
const IS_PUSHED: &str =
    "What has changed in the folder goes into the pull request, unless you undo it first.";

fn is_finding(open: &Open) -> bool {
    matches!(open, Open::Finding(_))
}

fn standstill(sign: Standstill, open: &[Open]) -> String {
    // The files show that this was done.
    let is_undone = |open: &Open| sign == Standstill::Undone && matches!(open, Open::Undo { .. });
    let open: Vec<Open> = open
        .iter()
        .filter(|open| !is_undone(open))
        .cloned()
        .collect();
    let is_order = |open: &&Open| open.order().is_some();
    let orders: Vec<Open> = open.iter().filter(is_order).cloned().collect();
    if !orders.is_empty() && sign != Standstill::SameFailure {
        return without_orders(sign, &open, &orders);
    }
    let what = what_happened(sign);
    let is_about_files = !matches!(sign, Standstill::NothingChanged | Standstill::SameFailure);
    let and = if is_about_files && open.is_empty() {
        String::new()
    } else {
        format!(", and {}", points(&open))
    };
    let then = match sign {
        // Going on settles all of it, so this answer is only there if all are findings.
        Standstill::NothingChanged if !open.is_empty() && open.iter().all(is_finding) => format!(
            "Go on to check again, tell the agent what to try, or call the findings good enough. \
             {IS_PUSHED}"
        ),
        Standstill::NothingChanged => {
            format!("Go on to check again, or tell the agent what to try. {IS_PUSHED}")
        }
        Standstill::Undone => {
            format!("Go on to check them again, or tell the agent what to try. {IS_PUSHED}")
        }
        Standstill::OldTree | Standstill::MaybeOldTree => {
            format!("Go on to use them anyway, or drop the work. {IS_PUSHED}")
        }
        Standstill::SameFailure => {
            format!("Go on for {ROUNDS} more rounds, or tell the agent what to try.")
        }
    };
    format!("{what}{and}. {then}")
}

/// Whoever goes on gives up these orders or says that they are done, so all of
/// them are named.
fn without_orders(sign: Standstill, open: &[Open], orders: &[Open]) -> String {
    let what = what_happened(sign);
    let named: Vec<String> = orders.iter().map(name).collect();
    let (named, is_one) = (listed(&named), orders.len() == 1);
    let counts = if is_one {
        "still counts"
    } else {
        "still count"
    };
    let others = open.len() - orders.len();
    let others = match others {
        0 => String::new(),
        others => format!(" {} open, and", count(others, "point is", "points are")),
    };
    let (it, they_are) = if is_one {
        ("it", "that is")
    } else {
        ("them", "they are")
    };
    format!(
        "{what}:{others} {named} {counts} as open. \
         Go on without {it} if {they_are} done or not needed, or tell the agent what to try. {IS_PUSHED}"
    )
}

fn what_happened(sign: Standstill) -> &'static str {
    match sign {
        Standstill::NothingChanged => "The last fix changed no file",
        Standstill::Undone => "The weakening is undone, so the files are as they were before",
        Standstill::OldTree => "The folder has older files again",
        Standstill::MaybeOldTree => {
            "These may be older files, as nobody has seen all that were there"
        }
        Standstill::SameFailure => "A check fails as before",
    }
}

fn points(open: &[Open]) -> String {
    // Only our own tests can use up a round without a point.
    if open.is_empty() {
        return "the tests fail".into();
    }
    count(open.len(), "point is", "points are") + " open"
}

fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

fn capital(step: Step) -> String {
    let text = step.to_string();
    let (first, rest) = text.split_at(1);
    first.to_uppercase() + rest
}
