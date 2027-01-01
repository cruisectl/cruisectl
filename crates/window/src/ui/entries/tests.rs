use super::*;
use crate::ui::actions::ACTIONS;
use crate::ui::command::{COMMANDS, ReadyCmd, ReportCmd, SlidesCmd};
use crate::ui::layout::{Arrangement, Direction, Flow};
use crate::ui::{PaneCmd, ScreenId, SprintCmd};

const KINDS: [BoardKind; 5] = [
    BoardKind::Sprints,
    BoardKind::Columns,
    BoardKind::ColumnsAndBacklog,
    BoardKind::BacklogColumn,
    BoardKind::Unclear,
];

/// Every value of an enum: those without a field, and then those with one. It
/// doesn't compile until a new one is named here too.
macro_rules! every {
    ($of:ident { $($plain:ident),* $(,)? } $($with:ident($values:expr)),* $(,)?) => {{
        let _is_complete = |value: $of| match value {
            $($of::$plain)|* $(| $of::$with(_))* => (),
        };
        let plain = vec![$($of::$plain),*];
        [plain $(, $values.into_iter().map($of::$with).collect())*].concat()
    }};
}

fn every_pane_cmd() -> Vec<PaneCmd> {
    let flows = || every!(Flow { Row, Column });
    every!(
        PaneCmd {
            New,
            Next,
            Previous,
            Last,
            Swap,
            Equal,
            Zoom,
            Close,
            Only,
            NewTab,
            ToNewTab,
            NextTab,
            PreviousTab,
            Choose,
            TypeTogether,
        }
        Split(flows()),
        Grow(flows()),
        Shrink(flows()),
        Move(every!(Direction { Left, Down, Up, Right })),
        Arrange(every!(Arrangement { Columns, Rows, Large, Grid })),
    )
}

fn every_cmd() -> Vec<Cmd> {
    every!(
        Cmd {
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
            ScrollDown,
            ScrollUp,
            NextBlock,
            PreviousBlock,
            Center,
            Open,
            Back,
            WayBack,
            WayForward,
            Menu,
            CommandPrompt,
            Filter,
            NextMatch,
            PreviousMatch,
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
            NextChange,
            PreviousChange,
            OnlyNew,
            Help,
            ToggleSprint,
            ToSprint,
            StartAgent,
            Approve,
            Stop,
            Comment,
            Answer,
            EditComment,
            LogTime,
            Unsent,
            Why,
            Edit,
            Status,
            Rerun,
            Reload,
            TakeOver,
            SendToTeam,
            Browser,
            Undo,
            NewStory,
            AskAi,
            Improve,
            Hints,
            ProposeSplit,
            ChangeSplit,
            PrepareAnswers,
            Redraw,
            Sync,
            Mute,
            OpenNews,
            Connect,
            Settings,
            NextNeed,
            Close,
            Quit,
            Shutdown,
            Shell,
            Type,
            LeaveTyping,
            Copy,
            Story,
            Sprints,
            Link,
            Merge,
            OpenPr,
            StartRun,
            LeaveRest,
            WithoutCopilot,
            Pause,
        }
        Tab(1..=6),
        Pane(every_pane_cmd()),
        Show(every!(ScreenId { Work, Board, Backlog, Pipelines, Agents, Queue, Log, Report, Slides, Noticed, Numbers, PutAside, Repos, Rules })),
        Sprint(every!(SprintCmd { Create, Start, Close })),
        Ready(every!(ReadyCmd { Check, Ask, Yes, No, Sprint, Stop })),
        Report(every!(ReportCmd { Open, Save, Client, Full, Text })),
        Slides(every!(SlidesCmd { Open, Save, Text })),
    )
}

fn cmds(board: BoardKind) -> Vec<Cmd> {
    entries(board).iter().map(|entry| entry.cmd).collect()
}

fn entry(cmd: Cmd, board: BoardKind) -> Entry {
    let mut entries = entries(board).into_iter();
    entries.find(|entry| entry.cmd == cmd).expect("an entry")
}

#[test]
fn everything_is_in_the_list_or_left_out_on_purpose() {
    let listed = cmds(BoardKind::Sprints);

    for cmd in every_cmd() {
        // The first one works only while typing, where no list can open. The
        // others are there as `Cmd::Report` and `Cmd::Slides`, which also read what
        // they show.
        let is_left_out = matches!(
            cmd,
            Cmd::LeaveTyping | Cmd::Show(ScreenId::Report | ScreenId::Slides)
        );
        assert_eq!(listed.contains(&cmd), !is_left_out, "{cmd:?}");
    }
}

#[test]
fn every_action_and_every_command_is_in_the_list() {
    let entries = entries(BoardKind::Sprints);

    let names = entries.iter().filter_map(|entry| entry.command);
    let names: Vec<_> = names.map(|command| command.names).collect();
    let expected: Vec<_> = COMMANDS.iter().map(|command| command.names).collect();
    assert_eq!(names, expected);

    let count = entries
        .iter()
        .filter(|entry| entry.action.is_some())
        .count();
    assert_eq!(count, ACTIONS.len());
}

#[test]
fn a_key_and_a_command_for_the_same_are_one_entry() {
    let shell = entry(Cmd::Shell, BoardKind::Sprints);

    assert_eq!(shell.action.map(|action| action.name), Some("shell"));
    let names = shell.command.map(|command| command.names);
    assert_eq!(names, Some(["shell"].as_slice()));
}

#[test]
fn nothing_is_in_the_list_twice() {
    for board in KINDS {
        let cmds = cmds(board);
        for cmd in &cmds {
            let count = cmds.iter().filter(|other| *other == cmd).count();
            assert_eq!(count, 1, "{cmd:?}");
        }
    }
}

#[test]
fn everything_in_the_list_has_a_text() {
    for entry in KINDS.into_iter().flat_map(entries) {
        let texts = [entry.key_text(), entry.command_text()];
        assert!(texts.iter().any(Option::is_some), "{:?}", entry.cmd);
        for text in texts.into_iter().flatten() {
            assert!(!text.trim().is_empty(), "{:?}", entry.cmd);
        }
    }
}

#[test]
fn only_a_board_with_sprints_has_something_for_sprints() {
    let everything = cmds(BoardKind::Sprints);
    for board in KINDS {
        let listed = cmds(board);
        for &cmd in &everything {
            let expected = match cmd {
                Cmd::ToggleSprint => board.has_backlog(),
                Cmd::Sprints | Cmd::Sprint(_) | Cmd::ToSprint | Cmd::Ready(ReadyCmd::Sprint) => {
                    board.has_sprints()
                }
                _ => true,
            };
            assert_eq!(listed.contains(&cmd), expected, "{board:?} {cmd:?}");
        }
    }
}

/// It lists all three, and the commands for each of them stand beside it.
#[test]
fn the_text_of_sprint_covers_all_that_it_offers() {
    let sprints = entry(Cmd::Sprints, BoardKind::Sprints);

    let text = "What you can do with sprints";
    assert_eq!(sprints.command_text(), Some(text));
}

#[test]
fn a_text_fits_to_the_board() {
    for (board, backlog) in [
        (BoardKind::Sprints, "Open the backlog"),
        (BoardKind::Columns, "Open the list of stories"),
        (BoardKind::ColumnsAndBacklog, "Open the backlog"),
    ] {
        let entry = entry(Cmd::Show(ScreenId::Backlog), board);
        assert_eq!(entry.command_text(), Some(backlog), "{board:?}");
    }
    for (board, toggle) in [
        (BoardKind::Sprints, "Toggle sprint"),
        (BoardKind::ColumnsAndBacklog, "Board or backlog"),
    ] {
        let entry = entry(Cmd::ToggleSprint, board);
        assert_eq!(entry.key_text(), Some(toggle), "{board:?}");
    }
}
