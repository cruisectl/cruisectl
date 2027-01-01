//! Short texts and marks that several screens share.

use crate::ui::notices::{ALL_IN_VIEW, NO_PANE_THERE, NOTHING_TO_OPEN};
use crate::ui::signs;
use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::Span;

use crate::domain::numbers::StopKind;
use crate::domain::stuck::StuckAgent;
use crate::domain::work::{AboutTrial, Hold, Phase, Spent, TestsEnd, WorkView};
use crate::domain::{
    IssueGap, Job, Limit, Link, Pr, PrState, Right, RunState, SessionState, Snapshot, Story,
    StoryKey, StoryService, Verdict, Wants, no_connection,
};
use crate::ui::Cmd;
use crate::ui::text::clean;
use crate::ui::theme::{Theme, Tone};
use crate::ui::unsaved::{edit_mark, is_saving, is_unsaved, key_text, off_the_board};

/// What `Back` is called while there is something to clear.
pub const CLEAR_FILTER: &str = "Clear the filter";
pub const CLEAR_SELECTION: &str = "Clear the selection";
pub const CLEAR_SEARCH: &str = "Clear the search";
/// About a run of an agent, a setup or tests.
pub const NO_MEMORY_LIMIT: &str = "Nothing limited its memory.";
pub const LOADING: &str = "Loading...";
pub const NO_GITHUB_DATA: &str = "No data from GitHub yet.";
pub const LOADING_STORY: &str = "Loading the whole story...";

/// In place of something that can be there or not.
pub const NOT_READ: &str = "Not read yet.";
pub const NOT_ALL_READ: &str = "Not all repos were read.";
pub const NOTHING_MATCHES: &str = "Nothing matches.";
pub const WITHOUT_TEXT: &str = "Without a text.";
/// Where a page has a list of all repos.
pub const NO_REPOS: &str = "Your settings name no repo. Add one there, and it shows up here.";
pub const LARGER_WINDOW: &str = "A larger window shows more.";
pub const EMPTY_FILE: &str = "The file is empty.";
/// In a list of agents or of what they build.
pub const NO_AGENT_WAITS: &str = "No agent waits for you.";
pub const NOTHING_ENDED: &str = "Nothing has ended yet.";
/// Below the name of a run.
pub const JOBS_NOT_READ: &str = "  Jobs not read yet.";
/// Behind a file of a split pull request.
pub const IN_OTHER_PART: &str = ", also in another part";

/// For a list that the user filters.
pub fn nothing_matches(filter: &str) -> String {
    format!("Nothing matches \"{}\".", clean(filter))
}

/// How tests ended or the setup before them, to stand behind their name.
pub fn how_tests_ended(how: TestsEnd, is_setup: bool) -> String {
    match how {
        TestsEnd::Passed => "passed".into(),
        TestsEnd::Code(code) => format!("failed with exit code {code}"),
        TestsEnd::Signal if is_setup => "was ended from outside".into(),
        TestsEnd::Signal => "were ended from outside".into(),
        TestsEnd::TimeUp => "took too long".into(),
        TestsEnd::OutOfMemory(_) => "ran out of memory".into(),
        TestsEnd::NotRun => "didn't start".into(),
    }
}

/// How long ago something was, in the largest unit: `8m`, `2h` or `3d`.
pub fn age(now: Timestamp, since: Timestamp) -> String {
    // The clocks of the services may be ahead.
    let minutes = now.duration_since(since).as_mins().max(0);
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// The same in a sentence: `just now` or `8m ago`.
pub fn ago(now: Timestamp, at: Timestamp) -> String {
    match age(now, at).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

/// How long something took: `31s`, `3m 2s` or `1h 5m`.
pub fn duration(seconds: u32) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        _ => format!("{}h {}m", seconds / 3600, seconds / 60 % 60),
    }
}

/// Without the owner, who is mostly the same for all of them.
pub fn repo_name(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or_default()
}

/// The key, with `…` while a change of the story is on its way.
pub fn story_key(key: &StoryKey, s: &Snapshot) -> String {
    let mark = if is_saving(key, s) || s.pending.contains(key) {
        " …"
    } else {
        ""
    };
    clean(key_text(key, s)) + mark
}

/// Which story a pull request belongs to, and how sure that is.
pub fn link_text(pr: &Pr) -> String {
    let story = pr.story.as_ref().map(|key| clean(&key.0));
    match (pr.link, story) {
        (Link::Manual, None) => "None, as you said".into(),
        (Link::Unread, None) => "None found, but GitHub didn't tell what it closes".into(),
        (_, None) => "None that it names".into(),
        (Link::Manual, Some(key)) => format!("{key}, linked by you"),
        (Link::Own, Some(key)) => format!("{key}, handed to an agent"),
        (Link::Closes, Some(key)) => format!("{key}, which it closes"),
        (Link::Branch, Some(key)) => format!("{key}, named in the branch"),
        (Link::Title, Some(key)) => format!("{key}, named in the title"),
        (Link::Number, Some(key)) => {
            format!(
                "{key} {}   only the number in its branch fits",
                signs::UNSURE
            )
        }
        (Link::Guess | Link::Unread | Link::None, Some(key)) => {
            format!("{key} {}   only its text names it", signs::UNSURE)
        }
    }
}

/// Behind the story of a pull request, if that is only a guess.
pub fn link_mark(pr: &Pr) -> String {
    match pr.link {
        Link::Number | Link::Guess => format!(" {}", signs::UNSURE),
        _ => String::new(),
    }
}

/// The title, with a mark if it is only a part of another story.
pub fn story_title(story: &Story) -> String {
    let title = clean(&story.title);
    match story.sub_task_of {
        Some(_) => format!("{} {title}", signs::PART),
        None => title,
    }
}

/// The title of a row, after a word on a change that Jira doesn't have.
pub fn marked_title(story: &Story, s: &Snapshot) -> String {
    let title = story_title(story);
    match edit_mark(story, s) {
        Some(mark) => format!("[{mark}] {title}"),
        None => title,
    }
}

/// `1 story` or `3 stories`.
pub fn count(number: usize, one: &str, many: &str) -> String {
    let word = if number == 1 { one } else { many };
    format!("{number} {word}")
}

pub fn open_threads(number: u32) -> String {
    let word = if number == 1 { "thread" } else { "threads" };
    format!("{number} open {word}")
}

/// A symbol, a word and a color, so that no state depends on color alone.
#[derive(Clone, Copy)]
pub struct Mark {
    pub symbol: &'static str,
    pub word: &'static str,
    pub style: Style,
    /// Of the word and what else belongs to it.
    pub word_style: Style,
}

impl Mark {
    fn new((symbol, word, tone): (&'static str, &'static str, Tone), theme: Theme) -> Self {
        Self {
            symbol,
            word,
            style: theme.sign(tone),
            word_style: theme.word(tone),
        }
    }

    pub fn spans(self) -> [Span<'static>; 2] {
        self.beside(self.word.into())
    }

    /// Both in one, for a place where a second color has no room.
    pub fn span(self) -> Span<'static> {
        Span::styled(format!("{} {}", self.symbol, self.word), self.word_style)
    }

    /// The symbol with this text in place of the word.
    pub fn beside(self, text: String) -> [Span<'static>; 2] {
        [self.sign(), Span::styled(text, self.word_style)]
    }

    /// The symbol and a space.
    pub fn sign(self) -> Span<'static> {
        Span::styled(format!("{} ", self.symbol), self.style)
    }
}

/// How the state of a run or a job looks.
pub fn run_mark(state: RunState, theme: Theme) -> Mark {
    let (symbol, tone) = match state {
        RunState::Queued => (signs::WAITS, Tone::Quiet),
        RunState::Running => (signs::AT_WORK, Tone::Busy),
        RunState::Passed => (signs::DONE, Tone::Good),
        RunState::Failed | RunState::TimedOut | RunState::StartupFailure => {
            (signs::FAILED, Tone::Bad)
        }
        RunState::WaitingForApproval | RunState::ActionRequired => (signs::LOOK, Tone::Ask),
        RunState::Cancelled | RunState::Skipped | RunState::Neutral | RunState::Stale => {
            (signs::OVER, Tone::Quiet)
        }
        RunState::Other => (signs::UNSURE, Tone::Quiet),
    };
    Mark::new((symbol, run_word(state), tone), theme)
}

/// What started a run, such as `push`. Empty if GitHub didn't tell.
pub fn run_event(event: &str) -> String {
    match event {
        "workflow_dispatch" => "by hand".into(),
        "schedule" => "by schedule".into(),
        "merge_group" => "merge queue".into(),
        other => clean(other).replace('_', " "),
    }
}

pub fn run_word(state: RunState) -> &'static str {
    match state {
        RunState::Queued => "queued",
        RunState::Running => "running",
        RunState::Passed => "passed",
        RunState::Failed => "failed",
        RunState::WaitingForApproval => "waiting for approval",
        RunState::Cancelled => "cancelled",
        RunState::Skipped => "skipped",
        RunState::TimedOut => "timed out",
        RunState::ActionRequired => "needs you on GitHub",
        RunState::StartupFailure => "could not start",
        RunState::Neutral => "neutral",
        RunState::Stale => "never ended",
        RunState::Other => "unknown",
    }
}

/// What a running job does right now, if that is known.
pub fn step_text(job: &Job) -> Option<String> {
    let step = job.current_step()?;
    Some(format!("{}: {}", run_word(step.state), clean(&step.name)))
}

/// Whether it goes on only with the user.
pub fn needs_user(state: &SessionState) -> bool {
    match state {
        SessionState::Waiting(_) | SessionState::Stalled => true,
        SessionState::Limited(limit) => !limit.goes_on,
        _ => false,
    }
}

/// What is known about a usage limit, and how it goes on.
pub fn about_limit(limit: &Limit) -> String {
    let next = if limit.goes_on {
        "The agent goes on by itself after that."
    } else {
        "Once the limit is over, tell the agent in its terminal to go on. It may show a menu \
         there first."
    };
    match clean(&limit.text).trim() {
        "" => next.into(),
        text if text.ends_with(['.', '!', '?']) => format!("{text} {next}"),
        text => format!("{text}. {next}"),
    }
}

pub fn session_mark(state: &SessionState, theme: Theme) -> Mark {
    let mark = match state {
        SessionState::Working => (signs::AT_WORK, "working", Tone::Busy),
        SessionState::Running { quiet_since: None } => (signs::AT_WORK, "running", Tone::Busy),
        // Without a word from it, nobody knows whether it still works.
        SessionState::Running { .. } => (signs::UNSURE, "quiet", Tone::Quiet),
        SessionState::Waiting(why) if why.wants == Wants::Turn => {
            (signs::ASKS, "your turn", Tone::Ask)
        }
        SessionState::Waiting(why) if why.wants == Wants::GoOn => {
            (signs::LOOK, "limit is over", Tone::Ask)
        }
        SessionState::Waiting(_) => (signs::ASKS, "asks you", Tone::Ask),
        SessionState::Limited(limit) if limit.goes_on => (signs::WAITS, "usage limit", Tone::Quiet),
        SessionState::Limited(_) => (signs::LOOK, "usage limit", Tone::Ask),
        SessionState::Finished => (signs::DONE, "finished", Tone::Good),
        SessionState::Failed(_) => (signs::FAILED, "failed", Tone::Bad),
        SessionState::Stalled => (signs::LOOK, "stalled", Tone::Ask),
        SessionState::Ended(_) => (signs::OVER, "ended", Tone::Quiet),
    };
    Mark::new(mark, theme)
}

/// How a work of an agent stands. What needs the user counts before anything else.
pub fn work_mark(work: &WorkView, theme: Theme) -> Mark {
    let held = |hold: &Hold| match hold {
        Hold::Paused => (signs::PAUSED, "paused", Tone::Quiet),
        Hold::TakenOver => (signs::LOOK, "with you", Tone::Ask),
        Hold::AskPush | Hold::Weakened(_) | Hold::Needs(_) => (signs::ASKS, "asks you", Tone::Ask),
    };
    let mark = match (work.phase, &work.hold) {
        (Phase::Merged, _) => (signs::DONE, "merged", Tone::Good),
        (Phase::Dropped, _) => (signs::OVER, "dropped", Tone::Quiet),
        (_, Some(hold)) => held(hold),
        _ if work.trouble.is_some() => (signs::LOOK, "stuck", Tone::Ask),
        (Phase::Queued, _) => (signs::WAITS, "waits to begin", Tone::Quiet),
        (Phase::Clean, _) => (signs::DONE, "ready for the team", Tone::Good),
        (Phase::WithTeam, _) => (signs::WAITS, "with the team", Tone::Quiet),
        (Phase::Doing(_) | Phase::Checking, _) if work.wait.is_some() => {
            (signs::WAITS, "waits", Tone::Quiet)
        }
        (Phase::Doing(_), _) => (signs::AT_WORK, "working", Tone::Busy),
        (Phase::Checking, _) => (signs::WAITS, "waits for GitHub", Tone::Quiet),
    };
    Mark::new(mark, theme)
}

/// The same for an agent that holds something up.
pub fn stuck_agent_mark(stands: &StuckAgent, theme: Theme) -> Mark {
    let mark = match stands {
        StuckAgent::Asks(Wants::GoOn) => (signs::LOOK, "limit is over", Tone::Ask),
        StuckAgent::UsageLimit { goes_on: true } => (signs::WAITS, "usage limit", Tone::Quiet),
        StuckAgent::UsageLimit { goes_on: false } => (signs::LOOK, "usage limit", Tone::Ask),
        StuckAgent::Failed => (signs::FAILED, "failed", Tone::Bad),
        StuckAgent::Stalled => (signs::LOOK, "stalled", Tone::Ask),
        StuckAgent::Finished => (signs::DONE, "finished", Tone::Good),
        StuckAgent::Ended(_) => (signs::OVER, "ended", Tone::Quiet),
        StuckAgent::Stopped(StopKind::Paused) => (signs::PAUSED, "paused", Tone::Quiet),
        StuckAgent::Stopped(StopKind::TakenOver) => (signs::LOOK, "with you", Tone::Ask),
        StuckAgent::Asks(_) | StuckAgent::Stopped(_) => (signs::ASKS, "asks you", Tone::Ask),
        StuckAgent::Trouble(_) => (signs::LOOK, "stuck", Tone::Ask),
        StuckAgent::IsClean => (signs::DONE, "ready for the team", Tone::Good),
        StuckAgent::WaitsToBegin(_) => (signs::WAITS, "waits to begin", Tone::Quiet),
        StuckAgent::WaitsForGitHub => (signs::WAITS, "waits for GitHub", Tone::Quiet),
        StuckAgent::Waits(_) => (signs::WAITS, "waits", Tone::Quiet),
    };
    Mark::new(mark, theme)
}

/// What an agent has cost, as far as somebody knows. `None` if there is nothing to say.
pub fn price(spent: &Spent) -> Option<String> {
    let price = spent.micro_dollars.map(|price| price / 10_000);
    let is_nothing = spent.micro_dollars == Some(0);
    match (price, spent.is_price_complete) {
        (None, true) => None,
        (None | Some(0), false) => Some("price unknown".into()),
        (Some(0), true) if !is_nothing => Some("less than $0.01".into()),
        (Some(cents), true) => Some(dollars(cents)),
        (Some(cents), false) => Some(format!("at least {}", dollars(cents))),
    }
}

fn dollars(cents: u64) -> String {
    format!("${}.{:02}", cents / 100, cents % 100)
}

pub fn verdict_mark(verdict: Verdict, theme: Theme) -> Mark {
    let mark = match verdict {
        Verdict::Waiting => (signs::WAITS, "waiting", Tone::Quiet),
        Verdict::Approved => (signs::DONE, "approved", Tone::Good),
        Verdict::ChangesRequested => (signs::FAILED, "wants changes", Tone::Bad),
        Verdict::Commented => (signs::OVER, "commented", Tone::Quiet),
        Verdict::Dismissed => (signs::OVER, "dismissed", Tone::Quiet),
    };
    Mark::new(mark, theme)
}

pub fn pr_state(pr: &Pr) -> &'static str {
    match (pr.state, pr.draft) {
        (PrState::Merged(_), _) => "merged",
        (PrState::Closed(_), _) => "closed",
        (PrState::Open, true) => "draft",
        (PrState::Open, false) => "open",
    }
}

/// What to say instead of claiming that there is nothing, as long as the service with the
/// stories has never answered.
pub fn before_jira(s: &Snapshot) -> Option<&'static str> {
    if s.synced_at.is_some() {
        return None;
    }
    // Something went wrong, so the wait may be long.
    Some(match s.service {
        _ if !s.has_trouble() => LOADING,
        StoryService::Jira => "No data from Jira yet.",
        StoryService::GitHub => "No data from GitHub yet.",
    })
}

/// The same for the message line. `what` is such as `The stories aren't`.
pub fn not_loaded(what: &str, s: &Snapshot) -> Option<String> {
    before_jira(s)?;
    no_stories(s).or_else(|| {
        let next = if s.has_trouble() {
            s.service.says("There is no data from Jira so far.")
        } else {
            "Try again in a moment.".into()
        };
        Some(format!("{what} loaded yet. {next}"))
    })
}

pub const NO_SPRINTS: &str = "This board has no sprints.";

/// Why there is no active sprint to show.
pub fn no_active_sprint(service: StoryService) -> &'static str {
    match service {
        StoryService::Jira => "No active sprint. Start one with :sprint start, or open :backlog.",
        StoryService::GitHub => "No sprint of the Project runs today. Its issues are in :backlog.",
    }
}

/// If the column of an issue doesn't say it.
pub const CLOSED_ISSUE: &str = "closed on GitHub";

/// Where `h` and `l` do nothing, but another key goes to the side. The app puts
/// in the key.
pub const TO_THE_LEFT: &str = "Use {pane_left} for the pane to the left.";
/// Before each of several points.
pub const POINT: &str = "- ";
pub const TO_THE_RIGHT: &str = "Use {pane_right} for the pane to the right.";

/// The answer to a key that did nothing on the open screen, but has a use
/// elsewhere, later, or in another state. A key without any reaction looks
/// broken. Screens ask only for keys that they have no use for themselves.
pub fn notice(cmd: Cmd, is_filtered: bool) -> Option<String> {
    let text = match cmd {
        Cmd::MoveLeft | Cmd::MoveRight | Cmd::CardLeft | Cmd::CardRight => "Use this in :board.",
        Cmd::Status => "Use this on a story, such as in :board.",
        Cmd::RankDown | Cmd::RankUp | Cmd::ToggleSprint | Cmd::ToSprint | Cmd::Select => {
            "Use this in :backlog."
        }
        Cmd::Tab(_) | Cmd::NextChange | Cmd::PreviousChange | Cmd::OnlyNew => {
            "Use this in the details of an item."
        }
        Cmd::Type | Cmd::Copy | Cmd::SelectLines => "Use this in an open terminal.",
        Cmd::Stop => "Use this on an agent, a run or a pull request.",
        Cmd::Story => "Use this in :agents.",
        Cmd::Rerun => "Use this on a run or on an agent that has ended.",
        Cmd::WithoutCopilot | Cmd::LeaveRest | Cmd::Pause | Cmd::TakeOver => {
            "Use this on the work of an agent, in :queue."
        }
        Cmd::Approve => "Use this on a pull request or a run that waits for an approval.",
        Cmd::Browser | Cmd::Reload => "Use this in the details of a story.",
        // With a filter, they have no use only if there is no match.
        Cmd::NextMatch | Cmd::PreviousMatch if is_filtered => NOTHING_MATCHES,
        Cmd::NextMatch | Cmd::PreviousMatch => "No filter is on.",
        Cmd::PaneLeft | Cmd::PaneDown | Cmd::PaneUp | Cmd::PaneRight => NO_PANE_THERE,
        Cmd::Open => NOTHING_TO_OPEN,
        Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center => ALL_IN_VIEW,
        Cmd::SendToTeam => "Use this on a pull request or on an agent that has ended.",
        Cmd::Link | Cmd::Merge => "Use this on a pull request.",
        _ => return None,
    };
    Some(text.into())
}

/// Whether a problem of the engine is a service that is not set up.
pub fn is_about_connection(problem: &str) -> bool {
    let services = ["Jira", GITHUB];
    services.iter().any(|service| misses(problem, service))
}

pub const GITHUB: &str = "GitHub";

/// Whether the problem is that this service is not set up.
pub fn misses(problem: &str, service: &str) -> bool {
    problem.contains(&no_connection(service))
}

/// Why Jira would refuse a change of these stories, if that's for sure.
pub fn denied(s: &Snapshot, right: Right, stories: &[StoryKey]) -> Option<String> {
    if right != Right::Move && !s.can_plan() {
        return Some(IssueGap::Plan.why().into());
    }
    if stories.iter().any(|key| off_the_board(key).is_some()) {
        return Some("This story isn't on the board any more. You can only edit it.".into());
    }
    if stories.iter().any(is_unsaved) {
        return Some("This story isn't in Jira yet. Open it to go on.".into());
    }
    let project = stories.iter().find_map(|story| s.denies(right, story))?;
    Some(may_not(right, project))
}

/// What Jira doesn't let the user do in a project.
pub fn may_not(right: Right, project: &str) -> String {
    let what = match right {
        Right::Move => "move stories",
        Right::Rank => "rank stories",
        Right::Plan => "plan stories",
        Right::Sprints => "change sprints",
    };
    format!(
        "Your Jira account may not {what} of {}. Ask a Jira administrator.",
        clean(project)
    )
}

/// The same for the service that has the stories.
pub fn no_stories(s: &Snapshot) -> Option<String> {
    not_connected(s, s.service.name())
}

/// What an empty screen says if its service, such as `Jira`, is not set up.
pub fn not_connected(s: &Snapshot, service: &'static str) -> Option<String> {
    let text = no_connection(service);
    let problem = s.problems.iter().find(|problem| problem.contains(&text))?;
    let has_advice = !problem.ends_with(&text);
    Some(if has_advice {
        clean(problem)
    } else {
        format!("{text} Try: cruisectl --demo")
    })
}

/// As the beginning of a sentence.
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// What makes a trial of the app weaker than it seems. `None` if nobody knows how it went.
pub fn limits_of_trial(about: Option<&AboutTrial>) -> Vec<String> {
    let Some(about) = about else {
        return vec!["It isn't known any more how the app was tried.".into()];
    };
    if !about.has_started {
        let text = "The app didn't start or wasn't ready, so no agent has tried anything.";
        return vec![text.into()];
    }
    let mut limits = Vec::new();
    if !about.has_browser {
        limits.push("The agent had no browser, so it has seen no page.".into());
    }
    match &about.changed {
        None => {
            let text = "Nobody knows whether files of the commit were changed meanwhile.";
            limits.push(text.into());
        }
        Some(files) if !files.is_empty() => {
            let files: Vec<String> = files.iter().map(|file| clean(file)).collect();
            let more = match about.more_changed {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            limits.push(format!(
                "These files of the commit were changed meanwhile, so the agent may have tried \
                 something else: {}{more}",
                files.join(", ")
            ));
        }
        Some(_) => {}
    }
    if about.lost_pictures > 0 {
        let pictures = count(about.lost_pictures, "picture", "pictures");
        limits.push(format!(
            "{pictures} that the agent names could not be kept."
        ));
    }
    limits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::{session, snapshot};
    use crate::domain::samples::work_views;
    use crate::domain::stuck::{StuckBy, WhyStuck};
    use crate::domain::work::Step;
    use crate::domain::{How, Why};

    /// The sign and the tone of a mark, whose word then has to look as this tone says.
    fn sign_and_tone(mark: Mark, theme: Theme) -> (String, Tone) {
        let [sign, word] = mark.spans();
        let tones = [Tone::Quiet, Tone::Good, Tone::Busy, Tone::Ask, Tone::Bad];
        let mut tones = tones.into_iter();
        let tone = tones.find(|tone| theme.sign(*tone) == sign.style);
        let tone = tone.expect("the style of a tone");
        assert_eq!(word.style, theme.word(tone), "{}", mark.word);
        (sign.content.trim().into(), tone)
    }

    /// An agent that holds a story up has the same sign in the list of reasons.
    fn assert_stuck_alike(s: &Snapshot, key: &str, expected: &(String, Tone)) {
        let theme = Theme::new(true);
        let why = WhyStuck::of_story(&StoryKey(key.into()), s);
        for reason in why.reasons {
            let StuckBy::Agent { stands, .. } = &reason.why else {
                panic!("{reason:?}");
            };
            let mark = stuck_agent_mark(stands, theme);
            assert_eq!(&sign_and_tone(mark, theme), expected, "{stands:?}");
        }
    }

    #[test]
    fn a_filter_can_not_change_the_terminal() {
        assert_eq!(nothing_matches("a\u{1b}b"), "Nothing matches \"ab\".");
    }

    #[test]
    fn each_state_of_a_run_has_its_sign() {
        let theme = Theme::new(true);
        for (state, sign, tone) in [
            (RunState::Queued, "○", Tone::Quiet),
            (RunState::Running, "●", Tone::Busy),
            (RunState::Passed, "✓", Tone::Good),
            (RunState::Failed, "✗", Tone::Bad),
            (RunState::TimedOut, "✗", Tone::Bad),
            (RunState::StartupFailure, "✗", Tone::Bad),
            (RunState::WaitingForApproval, "!", Tone::Ask),
            (RunState::ActionRequired, "!", Tone::Ask),
            (RunState::Cancelled, "–", Tone::Quiet),
            (RunState::Skipped, "–", Tone::Quiet),
            (RunState::Neutral, "–", Tone::Quiet),
            (RunState::Stale, "–", Tone::Quiet),
            (RunState::Other, "~", Tone::Quiet),
        ] {
            let mark = run_mark(state, theme);
            assert_eq!(sign_and_tone(mark, theme), (sign.into(), tone), "{state:?}");
        }
    }

    #[test]
    fn each_state_of_an_agent_has_its_sign() {
        let theme = Theme::new(true);
        let waiting = |wants| {
            SessionState::Waiting(Why {
                wants,
                text: String::new(),
            })
        };
        let limited = |goes_on| {
            SessionState::Limited(Limit {
                text: String::new(),
                goes_on,
            })
        };
        let quiet_since = Some(Timestamp::UNIX_EPOCH);
        for (state, sign, tone) in [
            (SessionState::Working, "●", Tone::Busy),
            (SessionState::Running { quiet_since: None }, "●", Tone::Busy),
            (SessionState::Running { quiet_since }, "~", Tone::Quiet),
            (waiting(Wants::Turn), "?", Tone::Ask),
            (waiting(Wants::Answer), "?", Tone::Ask),
            (waiting(Wants::GoOn), "!", Tone::Ask),
            (limited(true), "○", Tone::Quiet),
            (limited(false), "!", Tone::Ask),
            (SessionState::Finished, "✓", Tone::Good),
            (SessionState::Failed(String::new()), "✗", Tone::Bad),
            (SessionState::Stalled, "!", Tone::Ask),
            (SessionState::Ended(How::Stopped), "–", Tone::Quiet),
        ] {
            let mark = session_mark(&state, theme);
            let expected = (sign.into(), tone);
            assert_eq!(sign_and_tone(mark, theme), expected, "{state:?}");
            let stuck = Snapshot {
                sessions: vec![session("PAY-1", state.clone(), 1)],
                ..snapshot()
            };
            assert_stuck_alike(&stuck, "PAY-1", &expected);
        }
    }

    #[test]
    fn each_state_of_a_work_has_its_sign() {
        let theme = Theme::new(true);
        let doing = Phase::Doing(Step::Build);
        let waits = || work_views()[0].wait;
        let trouble = || Some("The disk is full.".to_string());
        for (phase, hold, wait, trouble, sign, tone) in [
            (Phase::Queued, None, None, None, "○", Tone::Quiet),
            (doing, None, None, None, "●", Tone::Busy),
            (doing, None, waits(), None, "○", Tone::Quiet),
            (doing, None, None, trouble(), "!", Tone::Ask),
            (doing, Some(Hold::Paused), None, None, "=", Tone::Quiet),
            (doing, Some(Hold::TakenOver), None, None, "!", Tone::Ask),
            (doing, Some(Hold::AskPush), None, None, "?", Tone::Ask),
            (Phase::Checking, None, None, None, "○", Tone::Quiet),
            (Phase::Clean, None, None, None, "✓", Tone::Good),
            (Phase::WithTeam, None, None, None, "○", Tone::Quiet),
            (Phase::Merged, None, None, None, "✓", Tone::Good),
            (Phase::Dropped, None, None, None, "–", Tone::Quiet),
        ] {
            let work = WorkView {
                phase,
                hold,
                wait,
                trouble,
                ..work_views().remove(0)
            };
            let mark = work_mark(&work, theme);
            let expected = (sign.into(), tone);
            assert_eq!(sign_and_tone(mark, theme), expected, "{}", mark.word);
            let key = work.story.0.clone();
            let stuck = Snapshot {
                account: work.account.clone(),
                works: Some(vec![work]),
                ..snapshot()
            };
            assert_stuck_alike(&stuck, &key, &expected);
        }
    }

    #[test]
    fn each_verdict_has_its_sign() {
        let theme = Theme::new(true);
        for (verdict, sign, tone) in [
            (Verdict::Waiting, "○", Tone::Quiet),
            (Verdict::Approved, "✓", Tone::Good),
            (Verdict::ChangesRequested, "✗", Tone::Bad),
            (Verdict::Commented, "–", Tone::Quiet),
            (Verdict::Dismissed, "–", Tone::Quiet),
        ] {
            let mark = verdict_mark(verdict, theme);
            assert_eq!(
                sign_and_tone(mark, theme),
                (sign.into(), tone),
                "{verdict:?}"
            );
        }
    }

    #[test]
    fn ages_use_the_largest_unit() {
        let now = Timestamp::from_second(1_000_000).expect("valid timestamp");
        let cases = [
            (-90, "now"),
            (59, "now"),
            (60, "1m"),
            (3599, "59m"),
            (3600, "1h"),
            (86_399, "23h"),
            (86_400, "1d"),
        ];
        for (seconds, text) in cases {
            let since = Timestamp::from_second(1_000_000 - seconds).expect("valid timestamp");
            assert_eq!(age(now, since), text, "{seconds}");
        }
    }

    #[test]
    fn durations_use_two_units_at_most() {
        for (seconds, text) in [(0, "0s"), (59, "59s"), (182, "3m 2s"), (3900, "1h 5m")] {
            assert_eq!(duration(seconds), text);
        }
    }
}
