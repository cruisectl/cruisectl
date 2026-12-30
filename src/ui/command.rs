//! Commands: what a key or a `:` command asks the UI to do.

use jiff::civil::Date;

use super::layout::{Arrangement, Direction, Flow};
use super::suggest::meant_by;

pub mod vim;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenId {
    Work,
    Board,
    Backlog,
    Pipelines,
    Agents,
    /// The works of agents that build stories by themselves.
    Queue,
    Log,
    /// What was done on each day.
    Report,
    /// The slides for the demo of a sprint.
    Slides,
    /// What agents noticed outside of their stories.
    Noticed,
    /// How well agents get on by themselves.
    Numbers,
    /// Work folders and commits of agents that were put aside.
    PutAside,
    /// What each repo lacks before agents work in it.
    Repos,
    /// The rules that an AI suggests for each repo.
    Rules,
}

/// What can be done with panes and with the tabs that hold them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneCmd {
    /// Opens what is chosen in a new pane that lies in this direction beside the old one.
    Split(Flow),
    /// Asks what opens in a new pane.
    New,
    /// Goes to the next pane in reading order.
    Next,
    Previous,
    /// Goes back to the pane from before.
    Last,
    Move(Direction),
    Swap,
    Grow(Flow),
    Shrink(Flow),
    Equal,
    Arrange(Arrangement),
    /// Lets the pane cover the others, and shows them again.
    Zoom,
    Close,
    /// Closes the others.
    Only,
    NewTab,
    ToNewTab,
    NextTab,
    PreviousTab,
    /// Chooses the session for typing into several at once.
    Choose,
    TypeTogether,
}

/// What a typed command does with a sprint of the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SprintCmd {
    Create,
    Start,
    Close,
}

/// What a typed command does about whether a story can be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyCmd {
    Check,
    /// Puts the open questions into a comment.
    Ask,
    /// The user's own word that it can.
    Yes,
    /// Takes that back.
    No,
    /// Checks every story of a sprint that nobody has started.
    Sprint,
    /// Ends all checks.
    Stop,
}

/// What a typed command does with the report of what was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportCmd {
    /// Reads the one about the active sprint.
    Open,
    /// Lets the user choose the kind of file.
    Save,
    /// Leaves out what a client needn't see.
    Client,
    /// Shows everything again.
    Full,
    /// Lets an AI write the page as sentences, or shows what it wrote.
    Text,
}

/// What a typed command does with the slides for a demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlidesCmd {
    /// Reads what the active sprint has to show.
    Open,
    /// Offers a name for the file.
    Save,
    /// Lets an AI write what is on them, or stops it.
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    MoveLeft,
    MoveDown,
    MoveUp,
    MoveRight,
    Top,
    Bottom,
    HalfDown,
    HalfUp,
    PageDown,
    PageUp,
    /// Moves the view by a line. The cursor comes along only if it would leave it.
    ScrollDown,
    ScrollUp,
    /// Goes to the next group of a list, file of a change or end of a paragraph.
    NextBlock,
    PreviousBlock,
    /// Moves the view so that the cursor is in its middle.
    Center,
    Open,
    /// One step out, which can be the end of a filter, a selection or a search.
    Back,
    /// To where the user was before.
    WayBack,
    /// And there again.
    WayForward,
    /// Lists everything that the user can do, to search in.
    Menu,
    CommandPrompt,
    Filter,
    NextMatch,
    PreviousMatch,
    /// Detail tab, from 1 to 6.
    Tab(u8),
    NextTab,
    PreviousTab,
    Select,
    SelectLines,
    CardLeft,
    CardRight,
    RankDown,
    RankUp,
    PaneLeft,
    PaneDown,
    PaneUp,
    PaneRight,
    Pane(PaneCmd),
    NextChange,
    PreviousChange,
    /// Shows only what is new since the last look, or everything again.
    OnlyNew,
    Help,
    ToggleSprint,
    /// Lists the sprints and the backlog to move the story to one of them.
    ToSprint,
    StartAgent,
    Approve,
    Stop,
    /// Write a comment on a story.
    Comment,
    /// Answer the comment under the cursor.
    Answer,
    /// Edit the user's own comment under the cursor.
    EditComment,
    LogTime,
    /// The comments and the time that Jira doesn't have yet.
    Unsent,
    /// Lists what holds up the story or the pull request.
    Why,
    Edit,
    Status,
    Rerun,
    /// What other agents have found in an agent's work stays as it is.
    LeaveRest,
    /// The work of an agent goes on without a review by Copilot.
    WithoutCopilot,
    /// The work of an agent waits until the user lets it go on.
    Pause,
    Reload,
    TakeOver,
    SendToTeam,
    Browser,
    Undo,
    NewStory,
    /// Let an AI write a story. The note comes with [`ai`].
    AskAi,
    /// Let an AI rewrite a story. The note comes with [`improve`].
    Improve,
    /// Let an AI say what to look at in the changes of a pull request.
    Hints,
    /// Let an AI say how the changes of a pull request could become several ones.
    ProposeSplit,
    ChangeSplit,
    /// Let an AI prepare answers to the comments in the user's own pull request.
    PrepareAnswers,
    Redraw,
    Show(ScreenId),
    Sync,
    /// No notifications, or notifications again.
    Mute,
    /// Opens what the last message of the engine is about.
    OpenNews,
    /// Leads to the setup, also from the demo.
    Connect,
    /// The next entry of what needs the user.
    NextNeed,
    /// Closes what is on top: the help, a pane or a story.
    Close,
    /// Ends the UI, whatever is open.
    Quit,
    /// Opens the settings file in the user's editor.
    Settings,
    Shutdown,
    /// Opens a shell of the user.
    Shell,
    /// From now on, keys go to the program in the open terminal.
    Type,
    /// And from now on, they are for us again. It has no key here: while typing,
    /// the terminal itself looks out for the way out.
    LeaveTyping,
    Copy,
    /// Opens the story of an agent.
    Story,
    /// Lists what can be done with the sprints.
    Sprints,
    Sprint(SprintCmd),
    Ready(ReadyCmd),
    Report(ReportCmd),
    Slides(SlidesCmd),
    /// Says which story a pull request belongs to.
    Link,
    Merge,
    /// Opens a pull request on GitHub.
    OpenPr,
    /// Starts a workflow.
    StartRun,
}

impl Cmd {
    /// Whether it goes up or down in a list or a text. Every page has all of these.
    pub fn goes_through_rows(self) -> bool {
        matches!(
            self,
            Cmd::MoveDown
                | Cmd::MoveUp
                | Cmd::Top
                | Cmd::Bottom
                | Cmd::HalfDown
                | Cmd::HalfUp
                | Cmd::PageDown
                | Cmd::PageUp
                | Cmd::ScrollDown
                | Cmd::ScrollUp
                | Cmd::NextBlock
                | Cmd::PreviousBlock
                | Cmd::Center
        )
    }

    /// Whether it changes nothing but what the user sees. Everything else must
    /// not be run for data that the user hasn't seen, so new commands are not in
    /// this list by themselves.
    pub fn only_looks(self) -> bool {
        if let Cmd::Pane(cmd) = self {
            return !matches!(cmd, PaneCmd::Choose | PaneCmd::TypeTogether);
        }
        self.goes_through_rows()
            || matches!(
                self,
                Cmd::MoveLeft
                    | Cmd::MoveRight
                    | Cmd::Open
                    | Cmd::Back
                    | Cmd::WayBack
                    | Cmd::WayForward
                    | Cmd::Menu
                    | Cmd::CommandPrompt
                    | Cmd::Filter
                    | Cmd::NextMatch
                    | Cmd::PreviousMatch
                    | Cmd::Tab(_)
                    | Cmd::NextTab
                    | Cmd::PreviousTab
                    | Cmd::Select
                    | Cmd::SelectLines
                    | Cmd::Type
                    | Cmd::LeaveTyping
                    | Cmd::Copy
                    | Cmd::Story
                    | Cmd::PaneLeft
                    | Cmd::PaneDown
                    | Cmd::PaneUp
                    | Cmd::PaneRight
                    | Cmd::NextChange
                    | Cmd::PreviousChange
                    | Cmd::OnlyNew
                    | Cmd::Help
                    | Cmd::Reload
                    | Cmd::Browser
                    | Cmd::NewStory
                    | Cmd::Edit
                    | Cmd::Unsent
                    | Cmd::Why
                    | Cmd::Redraw
                    | Cmd::Show(_)
                    | Cmd::Sprints
                    | Cmd::Sprint(_)
                    | Cmd::Sync
                    | Cmd::OpenNews
                    | Cmd::NextNeed
                    | Cmd::Report(_)
                    | Cmd::Slides(_)
                    | Cmd::Connect
                    | Cmd::Close
                    | Cmd::Quit
                    | Cmd::Settings
            )
    }
}

/// A command that can be typed.
#[derive(Debug)]
pub struct Command {
    pub cmd: Cmd,
    /// All of them do the same.
    pub names: &'static [&'static str],
    pub description: &'static str,
}

const fn command(cmd: Cmd, names: &'static [&'static str], description: &'static str) -> Command {
    Command {
        cmd,
        names,
        description,
    }
}

/// Every usable command, in the order of the help. `:ai!` isn't here, because it
/// is only another way to run `:ai`, which [`ai`] reads with its note.
#[rustfmt::skip]
pub(super) const COMMANDS: &[Command] = &[
    command(Cmd::Help, &["help"], "Show all keys"),
    command(Cmd::Menu, &["menu"], "Menu to search in"),
    command(Cmd::Close, &["q"], "Close what is on top"),
    command(Cmd::Quit, &["qa"], "Quit, engine keeps running"),
    command(Cmd::Show(ScreenId::Work), &["work"], "Open My work"),
    command(Cmd::Show(ScreenId::Board), &["board"], "Open the board"),
    command(Cmd::Show(ScreenId::Backlog), &["backlog"], "Open the backlog"),
    command(Cmd::Show(ScreenId::Pipelines), &["pipelines"], "Open the pipelines"),
    command(Cmd::Show(ScreenId::Agents), &["agents"], "Open the agents and shells"),
    command(Cmd::Show(ScreenId::Queue), &["queue"], "Open the works of agents"),
    command(Cmd::Show(ScreenId::Noticed), &["noticed"], "Open what agents noticed"),
    command(Cmd::Show(ScreenId::Numbers), &["numbers"], "See how well agents get on"),
    command(Cmd::Show(ScreenId::PutAside), &["saved"], "Open the saved work"),
    command(Cmd::Why, &["why"], "See what holds a story up"),
    command(Cmd::Show(ScreenId::Repos), &["repos"], "What repos lack for agents"),
    command(Cmd::Show(ScreenId::Rules), &["rules"], "Rules from review comments"),
    command(Cmd::Shell, &["shell"], "Open a shell"),
    command(Cmd::Pane(PaneCmd::Split(Flow::Row)), &["vs", "vsplit"], "Split side by side"),
    command(Cmd::Pane(PaneCmd::Split(Flow::Column)), &["sp"], "Split above and below"),
    command(Cmd::Link, &["link"], "Link a PR to a story"),
    command(Cmd::OpenPr, &["pr"], "Open a pull request"),
    command(Cmd::Merge, &["merge"], "Merge a pull request"),
    command(Cmd::StartRun, &["run"], "Start a workflow"),
    command(Cmd::Show(ScreenId::Log), &["log"], "Open the log"),
    command(Cmd::Report(ReportCmd::Open), &["report"], "Show what was done"),
    command(Cmd::Report(ReportCmd::Save), &["report save"], "Save the report in a file"),
    command(Cmd::Report(ReportCmd::Client), &["report client"], "Report for a client"),
    command(Cmd::Report(ReportCmd::Full), &["report full"], "Report for yourself"),
    command(Cmd::Report(ReportCmd::Text), &["report text"], "Report as sentences"),
    command(Cmd::Slides(SlidesCmd::Open), &["demo"], "Slides for a demo"),
    command(Cmd::Slides(SlidesCmd::Save), &["demo save"], "Save the slides in a file"),
    command(Cmd::Slides(SlidesCmd::Text), &["demo text"], "Let an AI write the slides"),
    command(Cmd::NewStory, &["new"], "Write a new story"),
    command(Cmd::LogTime, &["log-time"], "Log time on the story"),
    command(Cmd::Unsent, &["unsent"], "Show what isn't in Jira yet"),
    command(Cmd::AskAi, &["ai"], "Let an AI write new stories"),
    command(Cmd::Improve, &["improve"], "Let an AI rewrite the story"),
    command(Cmd::Hints, &["hints"], "AI hints for a pull request"),
    command(Cmd::ProposeSplit, &["split"], "How to split a pull request"),
    command(Cmd::ChangeSplit, &["split change"], "Change the parts of a split"),
    command(Cmd::PrepareAnswers, &["answers"], "Let an AI draft answers"),
    command(Cmd::Ready(ReadyCmd::Check), &["ready"], "Check if a story is ready"),
    command(Cmd::Ready(ReadyCmd::Ask), &["ready ask"], "Ask a story's open questions"),
    command(Cmd::Ready(ReadyCmd::Yes), &["ready yes"], "Call a story ready"),
    command(Cmd::Ready(ReadyCmd::No), &["ready no"], "Don't call a story ready"),
    command(Cmd::Ready(ReadyCmd::Sprint), &["ready sprint"], "Check a sprint's stories"),
    command(Cmd::Ready(ReadyCmd::Stop), &["ready stop"], "Stop all checks of stories"),
    command(Cmd::Sprints, &["sprint"], "What you can do with sprints"),
    command(Cmd::Sprint(SprintCmd::Create), &["sprint create"], "Create a sprint"),
    command(Cmd::Sprint(SprintCmd::Start), &["sprint start"], "Start a sprint"),
    command(Cmd::Sprint(SprintCmd::Close), &["sprint close"], "Complete a sprint"),
    command(Cmd::Connect, &["connect"], "Connect your accounts"),
    command(Cmd::Settings, &["settings"], "Change your settings"),
    command(Cmd::Sync, &["sync"], "Get the newest data now"),
    command(Cmd::Mute, &["mute"], "Mute notifications"),
    command(Cmd::Shutdown, &["shutdown"], "Stop the engine"),
];

/// The command name in what was typed, without the colon and extra spaces.
fn name_in(input: &str) -> String {
    let input = input.trim();
    let input = input.strip_prefix(':').unwrap_or(input);
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `:ai` with what a story should be about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiCommand {
    /// As typed. Empty without one.
    pub note: String,
    /// `:ai!` does the other one of "create" and "draft".
    pub is_other_way: bool,
}

/// Reads `:ai`. `None` if this is another command.
pub fn ai(input: &str) -> Option<AiCommand> {
    let rest = after("ai", input)?;
    let (rest, is_other_way) = match rest.strip_prefix('!') {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    Some(AiCommand {
        note: note_in(rest)?,
        is_other_way,
    })
}

/// Reads `:improve` with what should be different, which is empty without a note. `None`
/// if this is another command.
pub fn improve(input: &str) -> Option<String> {
    note_in(after("improve", input)?)
}

/// `:report` or `:demo` with something behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaysCommand {
    /// The first and the last day.
    Days(Date, Date),
    /// Into the file with this name, as typed.
    Save(String),
}

/// Reads `:report` with its days or a file. `None` if this is another command, or one
/// without them. The error is the message to show.
pub fn report(input: &str) -> Option<Result<DaysCommand, String>> {
    with_days("report", input)
}

/// The same for `:demo`.
pub fn slides(input: &str) -> Option<Result<DaysCommand, String>> {
    with_days("demo", input)
}

fn with_days(name: &str, input: &str) -> Option<Result<DaysCommand, String>> {
    let rest = note_in(after(name, input)?)?;
    if rest.is_empty() || parse(input).is_ok() {
        return None;
    }
    if let Some(file) = rest.strip_prefix("save").and_then(note_in) {
        return Some(Ok(DaysCommand::Save(file)));
    }
    let days: Result<Vec<Date>, _> = rest.split_whitespace().map(str::parse).collect();
    Some(match days.as_deref() {
        Ok(&[day]) => Ok(DaysCommand::Days(day, day)),
        Ok(&[first, last]) => Ok(DaysCommand::Days(first, last)),
        _ => Err(format!(
            "Write a day like 2026-12-01, and the last one behind it: \":{name} 2026-12-01 \
             2026-12-14\"."
        )),
    })
}

fn after<'a>(name: &str, input: &'a str) -> Option<&'a str> {
    let input = input.trim();
    let input = input.strip_prefix(':').unwrap_or(input).trim_start();
    input.strip_prefix(name)
}

/// As typed. `None` if the command goes on, so it is another one.
fn note_in(rest: &str) -> Option<String> {
    let is_note = rest.is_empty() || rest.starts_with(char::is_whitespace);
    is_note.then(|| rest.trim().into())
}

/// Reads a typed command. The error is the message to show.
pub fn parse(input: &str) -> Result<Cmd, String> {
    let name = name_in(input);
    COMMANDS
        .iter()
        .find(|command| command.names.contains(&name.as_str()))
        .map(|command| command.cmd)
        .or_else(|| vim::command(&name))
        .ok_or_else(|| unknown(&name))
}

/// The command that a mistyped one is close to.
pub fn meant(input: &str) -> Option<&'static str> {
    let names = COMMANDS.iter().flat_map(|command| command.names).copied();
    // It works like ":q", but in the menu this word finds what really quits.
    let names = names.chain(["quit"]);
    meant_by(&name_in(input), names)
}

fn unknown(name: &str) -> String {
    let help = match meant(name) {
        Some(meant) => format!("Did you mean \":{meant}\"?"),
        None => ":help lists all.".to_string(),
    };
    format!("Unknown command \"{name}\". {help}")
}

/// The usable commands that start with what was typed, sorted by name. Those of
/// two words come after the first one is there.
pub fn complete(input: &str) -> Vec<&'static str> {
    let start = name_in(input);
    let names = COMMANDS.iter().flat_map(|command| command.names).copied();
    let mut names: Vec<_> = names
        .filter(|name| name.starts_with(&start))
        .filter(|name| {
            let first = name.split(' ').next().unwrap_or(name);
            !name.contains(' ') || start.starts_with(first)
        })
        .collect();
    names.sort_unstable();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_parses() {
        for (typed, cmd) in [
            (":work", Cmd::Show(ScreenId::Work)),
            (":board", Cmd::Show(ScreenId::Board)),
            (":backlog", Cmd::Show(ScreenId::Backlog)),
            (":pipelines", Cmd::Show(ScreenId::Pipelines)),
            (":agents", Cmd::Show(ScreenId::Agents)),
            (":queue", Cmd::Show(ScreenId::Queue)),
            (":noticed", Cmd::Show(ScreenId::Noticed)),
            (":numbers", Cmd::Show(ScreenId::Numbers)),
            (":saved", Cmd::Show(ScreenId::PutAside)),
            (":log", Cmd::Show(ScreenId::Log)),
            (":repos", Cmd::Show(ScreenId::Repos)),
            (":rules", Cmd::Show(ScreenId::Rules)),
            (":link", Cmd::Link),
            (":run", Cmd::StartRun),
            (":help", Cmd::Help),
            (":menu", Cmd::Menu),
            (":sync", Cmd::Sync),
            (":new", Cmd::NewStory),
            (":log-time", Cmd::LogTime),
            (":unsent", Cmd::Unsent),
            (":why", Cmd::Why),
            (":sprint", Cmd::Sprints),
            (":sprint create", Cmd::Sprint(SprintCmd::Create)),
            (":sprint start", Cmd::Sprint(SprintCmd::Start)),
            (":sprint close", Cmd::Sprint(SprintCmd::Close)),
            (":ai", Cmd::AskAi),
            (":improve", Cmd::Improve),
            (":ready", Cmd::Ready(ReadyCmd::Check)),
            (":ready ask", Cmd::Ready(ReadyCmd::Ask)),
            (":ready no", Cmd::Ready(ReadyCmd::No)),
            (":ready sprint", Cmd::Ready(ReadyCmd::Sprint)),
            (":ready stop", Cmd::Ready(ReadyCmd::Stop)),
            (":ready yes", Cmd::Ready(ReadyCmd::Yes)),
            (":report", Cmd::Report(ReportCmd::Open)),
            (":report save", Cmd::Report(ReportCmd::Save)),
            (":report client", Cmd::Report(ReportCmd::Client)),
            (":report full", Cmd::Report(ReportCmd::Full)),
            (":report text", Cmd::Report(ReportCmd::Text)),
            (":demo", Cmd::Slides(SlidesCmd::Open)),
            (":demo save", Cmd::Slides(SlidesCmd::Save)),
            (":demo text", Cmd::Slides(SlidesCmd::Text)),
            (":q", Cmd::Close),
            (":quit", Cmd::Close),
            (":qa", Cmd::Quit),
            (":settings", Cmd::Settings),
            (":shell", Cmd::Shell),
            (":shutdown", Cmd::Shutdown),
        ] {
            assert_eq!(parse(typed), Ok(cmd), "{typed}");
        }
    }

    #[test]
    fn every_name_runs_its_own_command() {
        for command in COMMANDS {
            for name in command.names {
                assert_eq!(parse(name), Ok(command.cmd), "{name}");
            }
        }
    }

    #[test]
    fn the_colon_and_extra_spaces_do_not_matter() {
        assert_eq!(parse("board"), Ok(Cmd::Show(ScreenId::Board)));
        assert_eq!(parse("  :board  "), Ok(Cmd::Show(ScreenId::Board)));
        assert_eq!(
            parse(": sprint   start "),
            Ok(Cmd::Sprint(SprintCmd::Start))
        );
    }

    #[test]
    fn a_note_belongs_to_ai() {
        let command = |note: &str, is_other_way| {
            Some(AiCommand {
                note: note.into(),
                is_other_way,
            })
        };
        assert_eq!(ai(":ai pay  by card "), command("pay  by card", false));
        assert_eq!(ai("ai! pay"), command("pay", true));
        assert_eq!(ai(" : ai"), command("", false));
        assert_eq!(ai(":ai!"), command("", true));
        for other in [":aid", ":a", ":air pay", ":new ai", ":"] {
            assert_eq!(ai(other), None, "{other}");
        }
    }

    #[test]
    fn a_note_belongs_to_improve() {
        let note = |text: &str| Some(text.to_string());
        assert_eq!(improve(":improve"), note(""));
        assert_eq!(improve(" : improve  add  refunds "), note("add  refunds"));
        for other in [":improved", ":improve! x", ":imp", ":ai improve"] {
            assert_eq!(improve(other), None, "{other}");
        }
    }

    #[test]
    fn an_unknown_command_is_named() {
        assert_eq!(
            parse(":foo"),
            Err(r#"Unknown command "foo". :help lists all."#.to_string())
        );
        assert!(parse(":board now").is_err());
        assert!(parse(":Board").is_err());
    }

    #[test]
    fn a_mistyped_command_gets_the_closest_one_suggested() {
        for (typed, meant) in [
            (":pipelne", "pipelines"),
            (":Board", "board"),
            (":boadr", "board"),
            (":qiut", "quit"),
            (":Q", "q"),
            (":logtime", "log-time"),
            (": sprint   satrt", "sprint start"),
            (":sprintstart", "sprint start"),
            (":log time", "log-time"),
            (":emrge", "merge"),
            (":improev", "improve"),
            // Two swapped letters are one slip, also at the beginning.
            (":shlel", "shell"),
            (":ready eys", "ready yes"),
            (":dmeo", "demo"),
        ] {
            let name = name_in(typed);
            assert_eq!(
                parse(typed),
                Err(format!(
                    "Unknown command \"{name}\". Did you mean \":{meant}\"?"
                ))
            );
        }
    }

    #[test]
    fn what_is_like_no_command_gets_no_suggestion() {
        for typed in [":foo", ":z", ":", ":board now"] {
            let message = parse(typed).expect_err(typed);
            assert!(message.ends_with(":help lists all."), "{message}");
        }
    }

    #[test]
    fn another_word_gets_no_suggestion() {
        for typed in [
            ":edit",
            ":approve",
            ":send",
            ":sent",
            ":sort",
            ":look",
            ":lock",
            ":card",
            ":purge",
            ":vi",
            ":hi",
            ":at",
            ":reply",
            ":retry",
            ":spent",
            ":sprint state",
            ":shelve",
            ":reader",
        ] {
            assert_eq!(meant(typed), None, "{typed}");
        }
    }

    /// `:ready no` counts at once, and it's the opposite of what somebody may have meant.
    #[test]
    fn no_is_never_suggested_for_another_word() {
        for typed in [
            ":ready now",
            ":ready to",
            ":ready on",
            ":ready y",
            ":ready n",
        ] {
            assert_eq!(meant(typed), None, "{typed}");
        }
        assert_eq!(meant(":erady no"), Some("ready no"));
    }

    #[test]
    fn completion_offers_matching_commands_by_name() {
        assert_eq!(complete(":bo"), ["board"]);
        assert_eq!(complete(":b"), ["backlog", "board"]);
        assert_eq!(complete("  :  b "), ["backlog", "board"]);
        assert_eq!(
            complete(":s"),
            [
                "saved", "settings", "shell", "shutdown", "sp", "split", "sprint", "sync"
            ]
        );
        assert_eq!(
            complete(":sprint"),
            ["sprint", "sprint close", "sprint create", "sprint start"]
        );
        assert_eq!(complete(": sprint  c"), ["sprint close", "sprint create"]);
        assert!(complete(":foo").is_empty());
    }

    #[test]
    fn completion_of_nothing_lists_every_usable_command() {
        assert_eq!(
            complete(":"),
            [
                "agents",
                "ai",
                "answers",
                "backlog",
                "board",
                "connect",
                "demo",
                "help",
                "hints",
                "improve",
                "link",
                "log",
                "log-time",
                "menu",
                "merge",
                "mute",
                "new",
                "noticed",
                "numbers",
                "pipelines",
                "pr",
                "q",
                "qa",
                "queue",
                "ready",
                "report",
                "repos",
                "rules",
                "run",
                "saved",
                "settings",
                "shell",
                "shutdown",
                "sp",
                "split",
                "sprint",
                "sync",
                "unsent",
                "vs",
                "vsplit",
                "why",
                "work"
            ]
        );
    }
}
