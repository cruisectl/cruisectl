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
    let found = find(typed, &all).places.into_iter();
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
    let found = find(typed, &all).places.into_iter();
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
        "Rehistory",
        "Storyline",
        "Open its ticket",
        "Open the story",
        "Story",
        "Undo",
    ];
    let best = [
        "Story",
        "Open the story",
        "Open its ticket",
        "Storyline",
        "Rehistory",
    ];
    assert_eq!(among("story", &texts), best);
}

#[test]
fn what_fits_equally_well_keeps_its_order() {
    let texts = ["Open the log", "Close the log", "Read the log"];
    assert_eq!(among("log", &texts), texts);
}

/// It is a guess, while a whole word says what is meant.
#[test]
fn the_beginning_of_another_word_comes_last() {
    let texts = ["Open the story", "Antics", "Ticking"];
    let best = ["Ticking", "Antics", "Open the story"];
    assert_eq!(among("tic", &texts), best);
}

#[test]
fn the_best_place_counts() {
    let texts = ["Read the login", "Open the log of the backlog"];
    let best = ["Open the log of the backlog", "Read the login"];
    assert_eq!(among("log", &texts), best);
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

    let texts = ["Start a misprint", "Starting sprinters"];
    let best = ["Starting sprinters", "Start a misprint"];
    assert_eq!(among("start sprint", &texts), best);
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
fn eight_letters_allow_two_typos() {
    let texts = ["Pipeline", "Comment"];
    assert_eq!(among("pixelinx", &texts), ["Pipeline"]);
    assert!(among("cormenx", &texts).is_empty());
}

/// The menu searches at each letter. Who sees an empty list stops typing.
#[test]
fn what_is_found_is_found_while_typing_too() {
    for (whole, first) in [
        ("apprvoe", 3),
        ("boadr", 3),
        ("pipelnie", 3),
        ("pippeline", 3),
        ("workfolw", 3),
        // Three letters allow no typo.
        ("aprov", 4),
        ("tikcet", 4),
        ("link pull request", 8),
        ("link the merge request", 12),
        ("open merge requests", 8),
        ("go to board", 9),
    ] {
        for end in first..=whole.len() {
            let typed = &whole[..end];
            assert!(!found(typed).is_empty(), "{typed}");
        }
    }
}

#[test]
fn the_beginning_of_a_key_finds_all_that_begin_with_it() {
    let panes = found("ctrl+w");
    assert!(panes.contains(&Cmd::Pane(crate::ui::PaneCmd::Swap)));
    assert!(!panes.contains(&Cmd::Comment));
    assert_eq!(found("Ctrl+W"), panes);

    let keys = ["ctrl+e x", "ctrl+e", "g x"];
    let keys = keys.map(|keys| [parse_sequence(keys).expect("a key")]);
    let all = keys.each_ref().map(|keys| Findable {
        texts: vec!["Undo"],
        commands: &[],
        keys,
    });
    assert_eq!(find("ctrl+e", &all).places, [1, 0]);
    // This is rather the start of a word.
    assert!(find("g", &all).places.is_empty());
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
    assert_eq!(among("link pull requ", &texts), texts);
    let texts = ["Pulling requests", "Merge a pull request"];
    let best = ["Merge a pull request", "Pulling requests"];
    assert_eq!(among("pull request", &texts), best);
    let texts = ["Fullscreening", "Full screen"];
    let best = ["Full screen", "Fullscreening"];
    assert_eq!(among("fullscreen", &texts), best);
    assert_eq!(among("run again", &["Rerun it"]), ["Rerun it"]);
    // Both words have to be there, and next to each other.
    assert!(among("pr", &["Request a pull", "Pull"]).is_empty());
}

#[test]
fn ticket_finds_story() {
    assert!(found("ticket").contains(&Cmd::NewStory));
    assert_eq!(found("create ticket")[0], Cmd::NewStory);
    assert_eq!(found("merge pr")[0], Cmd::Merge);
    assert_eq!(found("pr")[..3], [Cmd::OpenPr, Cmd::Link, Cmd::Merge]);
}

#[test]
fn the_setup_is_found_by_every_name_for_it() {
    for typed in ["setup", "set up", "login", "log in", "account"] {
        assert_eq!(found(typed)[0], Cmd::Connect, "{typed}");
    }
}

/// They are a file, and the setup only writes some of them.
#[test]
fn the_settings_are_found_by_every_name_for_them() {
    for typed in [
        "settings",
        "preferences",
        "options",
        "config",
        "configuration",
    ] {
        assert_eq!(found(typed), [Cmd::Settings], "{typed}");
    }
}

/// They are what there is to connect, and not another word for the setup.
#[test]
fn an_account_is_found_by_its_service() {
    for typed in [
        "connect jira",
        "jira login",
        "set up jira",
        "connect github",
    ] {
        assert_eq!(found(typed), [Cmd::Connect], "{typed}");
    }
    for typed in ["jira", "github"] {
        assert!(found(typed).contains(&Cmd::Connect), "{typed}");
    }

    let connect = "Connect your accounts";
    let texts = ["Show what isn't on GitHub yet", connect];
    assert_eq!(among("setup", &texts), [connect]);
    assert_eq!(among("connect github", &texts), [connect]);
    assert_eq!(among("github", &texts), texts);
}

/// How other programs call it.
#[test]
fn words_that_people_bring_along_find_it() {
    for (typed, text) in [
        ("show board", "Open the board"),
        ("view log", "Open the log"),
        ("go to board", "Open the board"),
        ("log work", "Log time on the story"),
        ("worklog", "Log time on the story"),
        ("cancel", "Stop or reject"),
        ("abort", "Stop or reject"),
        ("rerun", "Run again or go on"),
        ("retry", "Run again or go on"),
        ("restart", "Run again or go on"),
        ("reply", "Answer a comment"),
        ("write a comment", "Comment on the story"),
        ("reload", "Get the newest data now"),
        ("update", "Edit a story or code"),
        ("finish sprint", "Complete a sprint"),
        ("zoom", "Full screen and back"),
        ("fullscreen", "Full screen and back"),
        ("shortcuts", "Show all keys"),
        ("mr", "Merge a pull request"),
    ] {
        let entries = entries(BoardKind::Sprints);
        let is_it = |entry: &&Entry| [entry.key_text(), entry.command_text()].contains(&Some(text));
        let cmd = entries.iter().find(is_it).expect(text).cmd;
        assert!(found(typed).contains(&cmd), "{typed}");
    }
    assert!(!found("update").contains(&Cmd::Sync));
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
        (":q", Cmd::Close),
        ("qa", Cmd::Quit),
        ("quit", Cmd::Quit),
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
    assert_eq!(find("ctrl+e", &all).places, [1]);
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
