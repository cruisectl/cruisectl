use super::*;
use crate::domain::BoardKind;
use crate::ui::Cmd;
use crate::ui::command::ReadyCmd;
use crate::ui::entries::{Entry, entries};
use crate::ui::key::parse_sequence;
use crate::ui::keymap::KeyMap;

/// The texts that fit, the best first.
fn among<'a>(typed: &str, texts: &[&'a str]) -> Vec<&'a str> {
    let findable = |text: &&'a str| Findable {
        texts: vec![*text],
        commands: &[],
        keys: &[],
    };
    let all: Vec<_> = texts.iter().map(findable).collect();
    let found = find(typed, &all).into_iter();
    found.map(|index| texts[index]).collect()
}

/// What fits of all that there is on a board with sprints.
fn found(typed: &str) -> Vec<Cmd> {
    let keymap = KeyMap::default();
    let entries = entries(BoardKind::Sprints);
    let findable = |entry: &Entry| Findable {
        texts: [entry.key_text(), entry.command_text()]
            .into_iter()
            .flatten()
            .collect(),
        commands: entry.command.map_or(&[], |command| command.names),
        keys: keymap
            .bindings()
            .iter()
            .find(|binding| binding.action.cmd == entry.cmd)
            .map_or(&[], |binding| &binding.keys),
    };
    let all: Vec<_> = entries.iter().map(findable).collect();
    let found = find(typed, &all).into_iter();
    found.map(|index| entries[index].cmd).collect()
}

#[test]
fn nothing_typed_keeps_the_order() {
    let texts = ["Undo", "Copy", "Back"];
    for typed in ["", "  ", ":", " : "] {
        assert_eq!(among(typed, &texts), texts, "{typed:?}");
    }
}

#[test]
fn the_better_a_word_fits_the_earlier_it_comes() {
    let texts = [
        "Open its ticket",
        "Rehistory",
        "Storyline",
        "Open the story",
        "Story",
        "Undo",
    ];
    let best = [
        "Story",
        "Open the story",
        "Storyline",
        "Rehistory",
        "Open its ticket",
    ];
    assert_eq!(among("story", &texts), best);
}

#[test]
fn what_fits_equally_well_keeps_its_order() {
    let texts = ["Open the log", "Close the log", "Read the log"];
    assert_eq!(among("log", &texts), texts);
}

/// The word that fits worst counts first, and then all of them.
#[test]
fn all_words_have_to_match() {
    let texts = ["Start an agent", "Start a sprint", "Restart a sprint"];
    let best = ["Start a sprint", "Restart a sprint"];
    assert_eq!(among("sprint start", &texts), best);
    assert!(among("sprint undo", &texts).is_empty());

    let texts = ["Sprinting starter", "Start a sprinter"];
    let best = ["Start a sprinter", "Sprinting starter"];
    assert_eq!(among("start sprint", &texts), best);

    let texts = ["Start a story", "Starting ticketing"];
    let best = ["Starting ticketing", "Start a story"];
    assert_eq!(among("start ticket", &texts), best);
}

#[test]
fn an_article_does_not_have_to_be_there() {
    let texts = ["Open a shell"];
    assert_eq!(among("open the shell", &texts), texts);
    assert_eq!(among("a", &["Undo", "Approve"]), ["Approve"]);
    assert_eq!(among("the", &["Undo", "Open the log"]), ["Open the log"]);
}

#[test]
fn capital_letters_do_not_matter() {
    let texts = ["Open My work"];
    assert_eq!(among("my WORK", &texts), texts);
    assert_eq!(among("ÜBER", &["Über"]), ["Über"]);
}

#[test]
fn one_and_several_are_the_same_word() {
    assert_eq!(among("stories", &["Open the story"]), ["Open the story"]);
    assert_eq!(among("story", &["Rehistory", "Stories"])[0], "Stories");
    assert_eq!(among("pane", &["Panel", "Equal panes"])[0], "Equal panes");
    assert_eq!(among("tickets", &["Open the story"]), ["Open the story"]);
}

#[test]
fn two_letters_find_only_the_start_of_a_word() {
    let texts = ["Undo", "Move down", "Do it"];
    assert_eq!(among("do", &texts), ["Do it", "Move down"]);
    assert_eq!(among("ndo", &texts), ["Undo"]);
    // "ticket" means the same as "story", but this can be the start of anything.
    assert!(among("ti", &["Open the story"]).is_empty());
}

#[test]
fn a_small_typo_still_finds_it() {
    let texts = ["Open the board", "Open the pipelines", "Open the log"];
    for typed in ["boadr", "bard", "boarx", "boardd"] {
        assert_eq!(among(typed, &texts), ["Open the board"], "{typed}");
    }
    assert_eq!(among("pipilenes", &texts), ["Open the pipelines"]);
    assert_eq!(among("open bard", &texts), ["Open the board"]);
}

#[test]
fn too_many_typos_find_nothing() {
    let texts = ["Open the board", "Open the pipelines"];
    // Two in a short word, three in a long one, one in the first letter, and two
    // letters that changed places with something else wrong behind them.
    for typed in ["bxxrd", "pipxxxnes", "voard", "baodr", "baordxx"] {
        assert!(among(typed, &texts).is_empty(), "{typed}");
    }
}

#[test]
fn three_letters_allow_no_typo() {
    assert!(among("lgo", &["Open the log"]).is_empty());
    assert!(among("lug", &["Open the log"]).is_empty());
}

/// Otherwise "start" would come up for everybody who types "stat" for "status".
#[test]
fn a_typo_counts_only_if_nothing_else_fits() {
    let texts = ["Start a sprint", "Change status"];
    assert_eq!(among("stat", &texts), ["Change status"]);
    assert_eq!(among("stert", &texts), ["Start a sprint"]);
}

#[test]
fn another_word_finds_it_too() {
    let texts = ["Merge a pull request", "Open the story", "Undo"];
    for (typed, text) in [
        ("ticket", "Open the story"),
        ("open issue", "Open the story"),
        ("tick", "Open the story"),
        ("tiket", "Open the story"),
        ("pr", "Merge a pull request"),
        ("merge pr", "Merge a pull request"),
        ("merge requests", "Merge a pull request"),
    ] {
        assert_eq!(among(typed, &texts), [text], "{typed}");
    }
    let texts = ["Link a PR to a story"];
    assert_eq!(among("pull request", &texts), texts);
    assert_eq!(among("link pull request", &texts), texts);
    // It needs both words, and next to each other.
    assert!(among("pull", &texts).is_empty());
    assert!(among("pr", &["Request a pull", "Pull"]).is_empty());
}

#[test]
fn ticket_finds_story() {
    assert!(found("ticket").contains(&Cmd::NewStory));
    assert_eq!(found("create ticket")[0], Cmd::NewStory);
    assert_eq!(found("merge pr")[0], Cmd::Merge);
}

/// Otherwise a word of ours was renamed, and the table was forgotten.
#[test]
fn every_other_word_leads_somewhere() {
    for word in SAME.iter().copied().flatten() {
        assert!(!found(word).is_empty(), "{word}");
    }
}

#[test]
fn no_word_has_two_meanings() {
    let words: Vec<_> = SAME.iter().copied().flatten().collect();
    for word in &words {
        let count = words.iter().filter(|other| *other == word).count();
        assert_eq!(count, 1, "{word}");
    }
}

#[test]
fn an_exact_command_comes_first() {
    for (typed, cmd) in [
        (":log", Cmd::Show(crate::ui::ScreenId::Log)),
        ("log", Cmd::Show(crate::ui::ScreenId::Log)),
        ("log-time", Cmd::LogTime),
        (":ready", Cmd::Ready(ReadyCmd::Check)),
        (" : Ready   YES ", Cmd::Ready(ReadyCmd::Yes)),
        (":q", Cmd::Quit),
        ("pr", Cmd::OpenPr),
    ] {
        assert_eq!(found(typed).first(), Some(&cmd), "{typed}");
    }
}

#[test]
fn an_exact_key_comes_first() {
    for (typed, cmd) in [
        ("c", Cmd::Comment),
        ("C", Cmd::Answer),
        ("ctrl+w x", Cmd::Pane(crate::ui::PaneCmd::Swap)),
        ("Ctrl+W  x", Cmd::Pane(crate::ui::PaneCmd::Swap)),
        ("gg", Cmd::Top),
        ("g g", Cmd::Top),
        ("?", Cmd::Help),
        (":", Cmd::CommandPrompt),
    ] {
        assert_eq!(found(typed).first(), Some(&cmd), "{typed}");
    }
    // It is no word, so nothing else can fit.
    assert_eq!(found("?"), [Cmd::Help]);
    assert!(found("§").is_empty());
}

#[test]
fn the_keys_of_the_user_count() {
    let keys = [parse_sequence("ctrl+e").expect("a key")];
    let all = [
        Findable {
            texts: vec!["Undo"],
            commands: &[],
            keys: &[],
        },
        Findable {
            texts: vec!["Copy"],
            commands: &[],
            keys: &keys,
        },
    ];
    assert_eq!(find("ctrl+e", &all), [1]);
}

/// Pieces of what users type, and of what they may paste.
#[test]
fn any_text_is_fine_and_nothing_is_found_twice() {
    const PIECES: [&str; 20] = [
        "story",
        "pull",
        "request",
        "the",
        "Open",
        "tiket",
        "pr",
        "s",
        "ies",
        " ",
        " ",
        " ",
        ":",
        "ctrl+",
        "ß",
        "İ",
        "\u{301}",
        "\u{1b}[31m",
        "\n",
        "日本",
    ];
    let mut random = fastrand::Rng::with_seed(7);
    for _ in 0..100 {
        let count = random.usize(0..6);
        let typed: String = (0..count)
            .map(|_| PIECES[random.usize(..PIECES.len())])
            .collect();
        let found = found(&typed);
        for cmd in &found {
            let count = found.iter().filter(|other| *other == cmd).count();
            assert_eq!(count, 1, "{typed:?} {cmd:?}");
        }
    }
}

/// Comparing a whole pasted page would make every key slow.
#[test]
fn a_long_text_finds_nothing() {
    let typed = "story ".repeat(LONGEST / 6);
    assert!(!found(&typed).is_empty());
    assert!(found(&format!("{typed} story")).is_empty());
}
