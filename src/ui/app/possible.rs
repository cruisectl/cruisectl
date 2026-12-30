//! What the user can do right now, and why the rest isn't possible.

use super::hints::Hint;
use super::on_top::goes_past;
use super::why::NoWhy;
use super::{App, Engine, undoing};
use crate::domain::{PrId, Snapshot};
use crate::ui::command::{PaneCmd, ReadyCmd, ReportCmd, SlidesCmd, SprintCmd};
use crate::ui::forms::Wanted;
use crate::ui::forms::review::Wish;
use crate::ui::forms::text::Step;
use crate::ui::hits::Target;
use crate::ui::screens::detail::Tab;
use crate::ui::screens::report::ReportScreen;
use crate::ui::screens::slides::SlidesScreen;
use crate::ui::text::clean;
use crate::ui::{Cmd, ScreenId};

const NO_DATA: &str = "the data isn't here yet";
const NOT_THIS: &str = "not for what is chosen";
const ON_BOARD: &str = "only on the board";
const IN_BACKLOG: &str = "only in the backlog";
const ON_AGENTS: &str = "only on the agents screen";
const ONLY_ONE: &str = "only for one story at a time";
const NO_STORY: &str = "go to a story first";
const NO_PR: &str = "go to a pull request first";
const OPEN_IT: &str = "open it first";
const NO_TERMINAL: &str = "open a terminal first";
const IN_TERMINAL: &str = "close the terminal first";

/// What the screen offers now, the most useful first.
pub(super) struct Offers {
    cmds: Vec<Cmd>,
    /// How the hints and the list of a right click call them there.
    names: Vec<(Cmd, String)>,
    /// What they do with what is chosen, where that isn't what they do elsewhere.
    names_here: Vec<(Cmd, String)>,
}

impl Offers {
    pub fn place(&self, cmd: Cmd) -> Option<usize> {
        self.cmds.iter().position(|offered| *offered == cmd)
    }

    pub fn names(&self, cmd: Cmd) -> impl Iterator<Item = &str> {
        let names = self.names.iter().filter(move |(named, _)| *named == cmd);
        names.map(|(_, name)| name.as_str())
    }

    pub fn name_here(&self, cmd: Cmd) -> Option<&str> {
        let mut names = self.names_here.iter();
        let (_, name) = names.find(|(named, _)| *named == cmd)?;
        Some(name)
    }
}

/// Whether it is about no item, so that it stands below what is.
pub(super) fn is_general(cmd: Cmd) -> bool {
    let is_wide = matches!(
        cmd,
        Cmd::Back
            | Cmd::Close
            | Cmd::AskAi
            | Cmd::Shell
            | Cmd::Mute
            | Cmd::Ready(ReadyCmd::Sprint | ReadyCmd::Stop)
    );
    is_wide || is_for_no_item(cmd)
}

/// Whether it means the same whatever is chosen, and so whatever has changed there.
pub(super) fn is_for_no_item(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Show(_)
            | Cmd::Help
            | Cmd::Connect
            | Cmd::Settings
            | Cmd::Quit
            | Cmd::WayBack
            | Cmd::WayForward
            | Cmd::CommandPrompt
            | Cmd::Filter
            | Cmd::Redraw
            | Cmd::Sync
            | Cmd::NewStory
            | Cmd::Unsent
            | Cmd::Shutdown
            | Cmd::Sprints
            | Cmd::Sprint(_)
            | Cmd::OpenNews
            | Cmd::NextNeed
            | Cmd::Report(_)
            | Cmd::Slides(_)
    )
}

/// Whether it only moves the cursor, for which nobody needs a menu.
pub(super) fn is_move(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::MoveLeft
            | Cmd::MoveDown
            | Cmd::MoveUp
            | Cmd::MoveRight
            | Cmd::Top
            | Cmd::Bottom
            | Cmd::HalfDown
            | Cmd::HalfUp
            | Cmd::Tab(_)
            | Cmd::NextTab
            | Cmd::PreviousTab
    )
}

fn needs_engine(cmd: Cmd) -> bool {
    let only_looks = cmd.only_looks()
        && !matches!(
            cmd,
            Cmd::NewStory | Cmd::Edit | Cmd::Sync | Cmd::Reload | Cmd::Sprints | Cmd::Sprint(_)
        );
    !only_looks
}

fn no_sprint(cmd: SprintCmd) -> &'static str {
    match cmd {
        SprintCmd::Close => "no sprint is active",
        SprintCmd::Create | SprintCmd::Start => "there is no sprint to start",
    }
}

pub(super) fn cmd_of(target: &Target) -> Option<Cmd> {
    match target {
        Target::Cmd(cmd) | Target::Change(cmd, _) => Some(*cmd),
        Target::Undo(_) => Some(Cmd::Undo),
        Target::BackTo(_) => Some(Cmd::Back),
        _ => None,
    }
}

impl App {
    pub(super) fn offers(&self) -> Offers {
        let mut cmds = self.available_here();
        let mut names = Vec::new();
        if let Some(top) = &self.on_top {
            let of = |cmd: &Cmd| Some((*cmd, top.name_of(*cmd)?.to_string()));
            let known = cmds.iter().copied().chain(top.own_cmds());
            let known = known.chain([Cmd::Reload]);
            let names: Vec<_> = known.filter_map(|cmd| of(&cmd)).collect();
            return Offers {
                cmds,
                names_here: names.clone(),
                names,
            };
        }
        let mut names_here = self.names_of_place();
        let hints: Vec<Hint> = match self.panes.open() {
            Some(pane) => self.pane_hints(pane),
            None => self.key_hints(&cmds),
        };
        for hint in hints {
            if let Some(cmd) = hint.target.as_ref().and_then(cmd_of) {
                names.push((cmd, hint.what.to_string()));
            }
        }
        let entries = self.column_entry().into_iter().chain(self.link_entry());
        let entries = entries
            .chain(self.run_entries())
            .chain(self.pr_entries())
            .chain(self.improve_entry())
            .chain(self.advice_entries())
            .chain(self.parts_entry())
            .chain(self.answers_entry())
            .chain(self.ready_entries());
        for (label, target) in entries {
            let Some(cmd) = cmd_of(&target) else { continue };
            // Behind it stands its key.
            let name = label.rsplit_once(" (").map_or(&*label, |(name, _)| name);
            names.push((cmd, name.to_string()));
            names_here.push((cmd, name.to_string()));
            cmds.push(cmd);
        }
        let of = |cmd: &Cmd| Some((*cmd, self.name_here(*cmd)?.to_string()));
        names_here.extend(cmds.iter().filter_map(of));
        if self.panes.is_shown {
            cmds.extend(
                self.panes
                    .pane_commands()
                    .into_iter()
                    .flat_map(|(cmds, _)| cmds),
            );
        }
        cmds.extend(self.name_of_undo().map(|_| Cmd::Undo));
        cmds.extend(self.leads_to_screen().then_some(Cmd::Back));
        Offers {
            cmds,
            names,
            names_here,
        }
    }

    /// For what the hints call too shortly, or not at all.
    fn names_of_place(&self) -> Vec<(Cmd, String)> {
        let restart = match self.engine {
            Engine::Late => Some("Try again to start the engine"),
            _ if self.can_restart() => Some("Restart the engine"),
            _ => None,
        };
        let session = self.current_session();
        let stop = session.map(|id| match self.agent(id) {
            Some(_) => "Stop the agent",
            None => "Stop the shell",
        });
        let in_terminal: &[_] = match self.panes.open() {
            Some(_) => &[
                (Cmd::Open, "Type in the terminal"),
                (Cmd::Rerun, "Go on"),
                (Cmd::Select, "Select text"),
                (Cmd::Browser, "Open the link"),
                (Cmd::Reload, "Reset the terminal"),
            ],
            None => &[],
        };
        let own = restart.map(|name| (Cmd::Rerun, name)).into_iter();
        let own = own.chain(stop.map(|name| (Cmd::Stop, name)));
        let is_agent = session.is_some_and(|id| self.agent(id).is_some());
        let own = own.chain(is_agent.then_some((Cmd::SendToTeam, "Push the branch")));
        let own = own.chain(in_terminal.iter().copied());
        let step = self.step_at_cursor().filter(|_| in_terminal.is_empty());
        let own = own.chain(step.map(|(_, name)| (Cmd::Open, name)));
        let look = self.look_at_work();
        let own = own.chain(look.map(|_| (Cmd::AskAi, "Stop looking for stories")));
        let is_muted = self.snapshot.as_ref().is_some_and(Snapshot::is_muted);
        let own = own.chain(is_muted.then_some((Cmd::Mute, "Unmute notifications")));
        let is_there = self.is_for_work(Cmd::Shell);
        let own = own.chain(is_there.then_some((Cmd::Shell, "Open a shell in the work folder")));
        let own = own.map(|(cmd, name)| (cmd, name.to_string()));
        let undo = self.name_of_undo().map(|name| (Cmd::Undo, name));
        let comment = self.name_of_comment().map(|name| (Cmd::Comment, name));
        own.chain(undo).chain(comment).collect()
    }

    /// For the pull request, where the hint has only room for "Comment", as for a story.
    fn name_of_comment(&self) -> Option<String> {
        let name = self.name_in_talk(Cmd::Comment)?;
        if name != Step::Comment.name() {
            return None;
        }
        let (_, _, pr) = self.detail.as_ref()?.place();
        Some(format!("Comment on #{}", pr?.number))
    }

    /// What the key would take back.
    fn name_of_undo(&self) -> Option<String> {
        if self.panes.open().is_some() {
            return None;
        }
        let made = self.last_made();
        let made = made.map(|key| format!("Take back {}", clean(&key.0)));
        made.or_else(|| self.undo_behind().map(undoing::name_of))
    }

    /// Why nothing can be sent.
    fn no_engine(&self) -> Option<&'static str> {
        match self.engine {
            Engine::Connected => None,
            Engine::Stopped | Engine::BrokeOff => Some("the engine isn't running"),
            Engine::Starting => Some("the engine is starting"),
            Engine::Late => Some("the engine isn't ready yet"),
            Engine::OtherVersion => Some("restart the engine first"),
        }
    }

    /// `None` if it is possible, or else what is missing. It is only a word for the user:
    /// whether something may be done is decided once they do it.
    pub(super) fn why_not(&self, cmd: Cmd, offers: &Offers) -> Option<&'static str> {
        if let Some(gap) = self.gap(cmd) {
            return Some(gap.in_short());
        }
        let on_page = self.on_top.as_ref().filter(|_| !goes_past(cmd));
        let why = on_page.and_then(|top| top.why_not(cmd));
        match cmd {
            Cmd::Shutdown if self.engine == Engine::OtherVersion => return None,
            Cmd::Shutdown => return self.no_engine(),
            Cmd::Rerun if self.can_restart() => return None,
            _ if why.is_some() => return why,
            // A slide is only here until it is in a file.
            Cmd::Select | Cmd::RankDown | Cmd::RankUp | Cmd::Edit
                if self.is_on(ScreenId::Slides) => {}
            _ if needs_engine(cmd) && self.engine != Engine::Connected => {
                return self.no_engine();
            }
            Cmd::Link
            | Cmd::Merge
            | Cmd::OpenPr
            | Cmd::StartRun
            | Cmd::Improve
            | Cmd::Ready(_)
            | Cmd::Hints
            | Cmd::ProposeSplit
            | Cmd::ChangeSplit
            | Cmd::PrepareAnswers
                if self.panes.open().is_some() =>
            {
                return Some(IN_TERMINAL);
            }
            Cmd::SendToTeam if self.current_session().is_some() => {
                let session = self.current_session();
                let problem = session.and_then(|id| self.why_not_push(id));
                return problem.map(|(_, why)| why);
            }
            Cmd::Rerun if self.current_session().is_some() => {
                let session = self.current_session();
                let problem = session.and_then(|id| self.why_not_go_on(id));
                return problem.map(|(_, why)| why);
            }
            Cmd::NextTab | Cmd::PreviousTab if self.detail.is_none() => return None,
            Cmd::WayBack if self.leads_back() => return None,
            Cmd::WayBack => return Some("nothing to go back to"),
            Cmd::WayForward if self.leads_forward() => return None,
            Cmd::WayForward => return Some("only after a step back"),
            Cmd::Show(_)
            | Cmd::Help
            | Cmd::Connect
            | Cmd::Settings
            | Cmd::Close
            | Cmd::Quit
            | Cmd::CommandPrompt
            | Cmd::Filter
            | Cmd::Redraw
            | Cmd::Sync
            | Cmd::NewStory
            | Cmd::AskAi
            | Cmd::Shell
            | Cmd::Report(ReportCmd::Open)
            | Cmd::Slides(SlidesCmd::Open) => return None,
            _ => {}
        }
        if self.snapshot.is_none() {
            return Some(NO_DATA);
        }
        let is_offered = offers.place(cmd).is_some();
        if on_page.is_some() {
            return None;
        }
        if self.panes.awaits_story() && !is_offered && !is_general(cmd) {
            return Some("the story isn't here yet");
        }
        if is_offered || self.has_use(cmd, offers) {
            return None;
        }
        Some(self.what_is_missing(cmd))
    }

    /// For what works without being offered.
    fn has_use(&self, cmd: Cmd, offers: &Offers) -> bool {
        let is_offered = |cmd| offers.place(cmd).is_some();
        let snapshot = self.snapshot.as_ref();
        let in_detail = |cmd| {
            let both = self.detail.as_ref().zip(snapshot);
            both.is_some_and(|(detail, s)| detail.has_use(cmd, s))
        };
        let is_in_pane = self.panes.open().is_some();
        match cmd {
            Cmd::Report(ReportCmd::Save | ReportCmd::Text) => self.has_report(),
            Cmd::Report(_) => self.is_on(ScreenId::Report),
            Cmd::Slides(_) => self.open_slides().is_some_and(SlidesScreen::has_slides),
            Cmd::Edit if self.is_on(ScreenId::Slides) => false,
            Cmd::MoveRight if self.is_on(ScreenId::Report) => {
                self.open_report().is_some_and(ReportScreen::has_later)
            }
            Cmd::OnlyNew if self.has_months() => true,
            Cmd::Unsent
            | Cmd::NextNeed
            | Cmd::Mute
            | Cmd::Ready(ReadyCmd::Stop)
            | Cmd::MoveDown
            | Cmd::MoveUp
            | Cmd::Top
            | Cmd::Bottom
            | Cmd::HalfDown
            | Cmd::HalfUp => true,
            Cmd::OpenNews => self.has_news_to_open(),
            Cmd::MoveLeft | Cmd::MoveRight if self.detail.is_none() => {
                is_in_pane || self.is_on(ScreenId::Board)
            }
            Cmd::NextMatch | Cmd::PreviousMatch if is_in_pane => self
                .panes
                .open()
                .is_some_and(crate::ui::pane::Pane::is_searched),
            Cmd::NextMatch | Cmd::PreviousMatch if self.detail.is_none() => self.has_match(),
            Cmd::PreviousChange => is_offered(Cmd::NextChange),
            Cmd::MoveLeft
            | Cmd::MoveRight
            | Cmd::Tab(_)
            | Cmd::NextTab
            | Cmd::PreviousTab
            | Cmd::NextMatch
            | Cmd::PreviousMatch => in_detail(cmd),
            Cmd::Open if is_in_pane => is_offered(Cmd::Type),
            Cmd::Open => self.unsent_at_cursor().is_some(),
            Cmd::Type => !is_in_pane && self.current_session().is_some(),
            Cmd::Pane(PaneCmd::PreviousTab) => is_offered(Cmd::Pane(PaneCmd::NextTab)),
            // The last one shows the list again.
            Cmd::Pane(PaneCmd::Close) => self.panes.is_shown && !self.is_list(self.panes.focused()),
            Cmd::Edit => self.code_at_cursor().is_none() && self.has_story_here(),
            Cmd::Reload => self.detail.as_ref().is_some_and(|x| x.reading().is_some()),
            Cmd::Why => self.why_item().is_ok(),
            Cmd::Sprints | Cmd::Sprint(SprintCmd::Create) => self.can_change_sprints(),
            Cmd::Sprint(SprintCmd::Start) => self.has_sprint(false),
            Cmd::Sprint(SprintCmd::Close) => self.has_sprint(true),
            Cmd::Ready(ReadyCmd::Sprint) => self.sprint_here().is_some(),
            Cmd::Ready(ReadyCmd::Check) => self.has_story_here(),
            Cmd::Ready(ReadyCmd::Yes) => self.has_story_here() && !self.is_for_several(),
            // Without a key, the hints leave it out.
            Cmd::OpenPr | Cmd::StartRun | Cmd::Link | Cmd::Merge | Cmd::SendToTeam => {
                self.wants_on_pr(cmd).is_some()
            }
            _ => false,
        }
    }

    fn what_is_missing(&self, cmd: Cmd) -> &'static str {
        let is_open = self.detail.is_some();
        let has_item = is_open || self.form_place().item.is_some();
        let is_in_pane = self.panes.open().is_some();
        let why = self.not_in_report(cmd);
        if let Some(why) = why
            .or_else(|| self.not_in_noticed(cmd))
            .or_else(|| self.not_in_put_aside(cmd))
            .or_else(|| self.not_in_numbers(cmd))
        {
            return why;
        }
        let why = self.not_in_slides(cmd);
        if let Some(why) = why.or_else(|| self.not_in_repos(cmd)) {
            return why;
        }
        match cmd {
            Cmd::Stop if self.is_for_own_pr(cmd) => "it's your own pull request",
            Cmd::Status => self.no_other_column(),
            Cmd::MoveLeft | Cmd::MoveRight | Cmd::CardLeft | Cmd::CardRight
                if !self.is_on(ScreenId::Board) =>
            {
                ON_BOARD
            }
            Cmd::RankDown | Cmd::RankUp if self.is_on(ScreenId::Queue) => NOT_THIS,
            Cmd::RankDown | Cmd::RankUp | Cmd::ToggleSprint | Cmd::ToSprint | Cmd::Select
                if !self.is_on(ScreenId::Backlog) =>
            {
                IN_BACKLOG
            }
            Cmd::Tab(_) | Cmd::NextTab | Cmd::PreviousTab if is_open => "there is no such tab",
            Cmd::NextMatch | Cmd::PreviousMatch => "search for something first",
            Cmd::NextChange | Cmd::PreviousChange | Cmd::OnlyNew if !is_open => {
                "open a pull request first"
            }
            Cmd::NextChange | Cmd::PreviousChange | Cmd::OnlyNew if !self.is_in_changes() => {
                "only in the Changes tab"
            }
            Cmd::Open | Cmd::Type if is_in_pane => "this program has ended",
            Cmd::Open => "there is nothing to open",
            Cmd::Back => "there is nothing to close",
            Cmd::OpenNews => "there is no news",
            Cmd::Why => match self.why_item() {
                Err(NoWhy::Several) => ONLY_ONE,
                Err(NoWhy::OtherSite) => "its story is at another site",
                Err(NoWhy::NoItem | NoWhy::NoData) | Ok(_) => NO_STORY,
            },
            Cmd::Comment
            | Cmd::LogTime
            | Cmd::StartAgent
            | Cmd::Edit
            | Cmd::Improve
            | Cmd::Ready(ReadyCmd::Check | ReadyCmd::Yes | ReadyCmd::No | ReadyCmd::Ask)
                if !self.has_story_here() =>
            {
                NO_STORY
            }
            Cmd::Improve | Cmd::Ready(ReadyCmd::Yes | ReadyCmd::No | ReadyCmd::Ask)
                if self.is_for_several() =>
            {
                ONLY_ONE
            }
            Cmd::Hints | Cmd::ProposeSplit => self.no_advice().unwrap_or(NOT_THIS),
            Cmd::ChangeSplit => self.no_parts().unwrap_or(NOT_THIS),
            Cmd::PrepareAnswers => self.no_answers().unwrap_or(NOT_THIS),
            Cmd::Ready(ReadyCmd::Ask) => "no open question is known",
            Cmd::Ready(ReadyCmd::No) => "you didn't call it ready",
            Cmd::Ready(ReadyCmd::Sprint) => "go to a story of a sprint",
            Cmd::Sprint(cmd) if self.can_change_sprints() => no_sprint(cmd),
            Cmd::Sprints | Cmd::Sprint(_) => "Jira doesn't allow it here",
            Cmd::Answer | Cmd::EditComment => self.no_comment_for(cmd),
            Cmd::Browser | Cmd::Reload if has_item && !is_open => OPEN_IT,
            Cmd::Reload if is_open => "only for stories",
            Cmd::Tab(_) | Cmd::Browser | Cmd::Reload => "open a story first",
            Cmd::Approve | Cmd::Link | Cmd::Merge | Cmd::SendToTeam if !self.has_pr_here() => NO_PR,
            Cmd::Stop | Cmd::Rerun if !self.has_pr_here() && !is_in_pane => {
                "go to an agent or run first"
            }
            Cmd::WithoutCopilot | Cmd::Pause | Cmd::TakeOver => self.no_work_for(cmd),
            Cmd::Copy | Cmd::SelectLines if !is_open => NO_TERMINAL,
            Cmd::Story if self.is_on(ScreenId::Agents) => "it belongs to no story",
            Cmd::Story => ON_AGENTS,
            Cmd::Undo if is_in_pane => IN_TERMINAL,
            Cmd::Undo => "there is nothing to undo",
            Cmd::Type => NO_TERMINAL,
            Cmd::PaneLeft | Cmd::PaneDown | Cmd::PaneUp | Cmd::PaneRight | Cmd::Pane(_) => {
                self.no_pane(cmd)
            }
            _ => NOT_THIS,
        }
    }

    fn no_comment_for(&self, cmd: Cmd) -> &'static str {
        match cmd {
            Cmd::EditComment if self.may_set_check() == Some(false) => "its work has ended",
            Cmd::EditComment if self.comment_at_cursor().is_some() => "it isn't your own comment",
            Cmd::EditComment if self.has_checks_to_set() => "go to a criterion first",
            Cmd::Answer if self.is_at_session() => "it can't get your notes now",
            _ if self.is_on_work() => NOT_THIS,
            _ => "go to a comment first",
        }
    }

    /// Why something isn't possible in a report, or without one.
    fn not_in_report(&self, cmd: Cmd) -> Option<&'static str> {
        let is_here = self.is_on(ScreenId::Report);
        Some(match cmd {
            Cmd::Report(_) if !is_here => "open the report first",
            _ if !is_here => return None,
            Cmd::Report(_) | Cmd::Copy => "the report isn't here yet",
            Cmd::MoveLeft | Cmd::MoveRight | Cmd::OnlyNew if !self.has_report() => {
                "the report isn't here yet"
            }
            Cmd::MoveLeft => "this is the first day",
            Cmd::MoveRight => "there is nothing later",
            Cmd::OnlyNew => "this is the only day",
            Cmd::Browser => "this row has no page",
            _ => return None,
        })
    }

    /// The same for the check of the repos.
    fn not_in_repos(&self, cmd: Cmd) -> Option<&'static str> {
        self.open_repos()?;
        Some(match cmd {
            Cmd::Rerun => "its tests can't run now",
            Cmd::Stop => "none of its tests run",
            Cmd::Copy => "nothing here is to copy",
            Cmd::Browser | Cmd::Reload => "go to a repo first",
            _ => return None,
        })
    }

    /// The same for the slides of a demo.
    fn not_in_slides(&self, cmd: Cmd) -> Option<&'static str> {
        let screen = self.open_slides();
        let Some(screen) = screen else {
            return matches!(cmd, Cmd::Slides(_)).then_some("open the slides first");
        };
        Some(match cmd {
            Cmd::Slides(_) | Cmd::Copy | Cmd::Select | Cmd::RankDown | Cmd::RankUp | Cmd::Edit
                if !screen.is_here() =>
            {
                "the slides aren't here yet"
            }
            Cmd::Slides(_) | Cmd::Copy => "no story has a slide",
            Cmd::Select => "only for a finished story",
            Cmd::RankDown | Cmd::RankUp | Cmd::Edit => "go to a slide first",
            Cmd::Browser => "this row has no page",
            _ => return None,
        })
    }

    /// Why a command for the work of an agent isn't possible.
    fn no_work_for(&self, cmd: Cmd) -> &'static str {
        let Some((work, _)) = self.work_at_cursor() else {
            return "only for the work of agents";
        };
        match cmd {
            Cmd::Pause | Cmd::TakeOver if work.phase.is_over() => "this work is over",
            Cmd::Pause if work.hold.is_some() => "it waits already",
            Cmd::Pause => "nothing runs that could wait",
            Cmd::TakeOver => "no work folder is there yet",
            _ => NOT_THIS,
        }
    }

    /// Why a command for panes isn't possible.
    fn no_pane(&self, cmd: Cmd) -> &'static str {
        match cmd {
            Cmd::PaneLeft | Cmd::PaneRight if self.is_on(ScreenId::Pipelines) => {
                "there is no pane there"
            }
            _ if !self.panes.is_shown => ON_AGENTS,
            Cmd::Pane(PaneCmd::Choose) => NO_TERMINAL,
            Cmd::Pane(PaneCmd::NextTab | PaneCmd::PreviousTab) => "there is no other tab",
            Cmd::Pane(PaneCmd::Close) => "it is the last pane",
            Cmd::Pane(PaneCmd::TypeTogether) => "choose two panes first",
            Cmd::Pane(_) if self.panes.is_one_at_a_time() => "the window is too small",
            _ => "there is no other pane",
        }
    }

    pub(super) fn is_on(&self, id: ScreenId) -> bool {
        let page = self.pages.get(self.open).filter(|_| self.detail.is_none());
        page.is_some_and(|page| page.id == id)
    }

    fn is_in_changes(&self) -> bool {
        let detail = self.detail.as_ref();
        detail.is_some_and(|detail| detail.place().1 == Tab::Changes)
    }

    fn has_match(&self) -> bool {
        let both = self.pages.get(self.open).zip(self.snapshot.as_ref());
        both.is_some_and(|(page, s)| page.screen.has_match(s))
    }

    fn no_other_column(&self) -> &'static str {
        if self.is_for_several() {
            ONLY_ONE
        } else if self.is_on(ScreenId::Board) || self.story_to_move(Cmd::Status).is_some() {
            NOT_THIS
        } else if self.has_stories() {
            NO_STORY
        } else {
            "open a story first"
        }
    }

    fn has_story_here(&self) -> bool {
        self.story_to_comment().is_some()
    }

    pub(super) fn is_for_several(&self) -> bool {
        self.detail.is_none() && self.subject().is_several()
    }

    fn has_pr_here(&self) -> bool {
        let place = self.form_place();
        !self.shows_no_item() && (place.pr.is_some() || place.run.is_some()) || self.is_on_work()
    }

    fn is_on_work(&self) -> bool {
        self.is_for_work(Cmd::Stop)
    }

    fn can_change_sprints(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(Snapshot::can_change_sprints)
    }

    fn has_sprint(&self, is_active: bool) -> bool {
        let mut snapshot = self.snapshot.iter().filter(|s| s.can_change_sprints());
        snapshot.any(|s| s.sprints.iter().any(|sprint| sprint.active == is_active))
    }

    /// Nobody can ask themselves for changes. The key only opens the form for a comment.
    fn is_for_own_pr(&self, cmd: Cmd) -> bool {
        match self.wants_on_pr(cmd) {
            Some(Wanted::Review(id, Wish::RequestChanges, _)) => self.is_own_pr(&id),
            _ => false,
        }
    }

    pub(super) fn is_own_pr(&self, id: &PrId) -> bool {
        let snapshot = self.snapshot.as_ref();
        let me = snapshot.and_then(|s| s.github_me.as_ref());
        let mut prs = snapshot.into_iter().flat_map(|s| &s.prs);
        prs.any(|pr| pr.id == *id && me.is_some_and(|me| me.id == pr.author.id))
    }
}
