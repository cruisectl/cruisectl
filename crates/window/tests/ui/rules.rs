//! Which rules an AI suggests for a repo, and what the user makes of them.

use crossterm::event::KeyCode;
use cruisectl::domain::review::Said;
use cruisectl::domain::rule::{
    CommentHand, CommentHands, CommentSource, CommentSourceId, GuideEntry, GuideRemoval,
    KeptComment, RepoRules, RuleAnswer, RuleGaps, RuleSuggestion, RuleSuggestions, RuleWay,
    RulesPage, SuggestedRule, WhyRuleDropped,
};
use cruisectl::domain::{
    AiRequest, AiTarget, Content, FilePlace, Person, PrId, RemarkId, StoryAnswer, StoryRequest,
    Subject,
};
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;

use super::lists::*;
use super::new_story_support::{answer, asked};
use super::signs::{in_colors, look_of, on_white};
use super::support::*;

const PAY: &str = "shop/pay";
const WEB: &str = "shop/web";
const CLOCK: &str = "Find calls of `Instant::now` in src/domain.";
const UNIT: &str = "Name the unit of a number, such as `wait_seconds`.";
const REMOVED: &str = "- Run the tests before each commit";
const SAME: &str = "- Before a commit, run all tests";
const PASS_IT: &str = "Please pass the time in, or the test can't set it.";

fn said(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn source(pr: u32, nth: usize) -> CommentSource {
    CommentSource {
        pr: PrId {
            repo: PAY.into(),
            number: pr,
        },
        id: CommentSourceId::Remark(RemarkId(format!("{pr}/{nth}"))),
    }
}

fn rule(way: RuleWay, words: &str) -> RuleSuggestion {
    RuleSuggestion::Rule(SuggestedRule {
        way,
        words: said(words),
        comments: vec![source(85, 0), source(88, 0), source(88, 1)],
    })
}

fn clock() -> RuleSuggestion {
    rule(RuleWay::Linter, CLOCK)
}

fn unit() -> RuleSuggestion {
    let why = said("A tool can't know what a number counts.");
    rule(RuleWay::Sentence { why }, UNIT)
}

fn entry(first: usize, line: &str) -> GuideEntry {
    GuideEntry {
        first,
        lines: vec![line.into()],
    }
}

fn removal() -> RuleSuggestion {
    RuleSuggestion::Removal(GuideRemoval {
        file: "AGENTS.md".into(),
        entry: entry(3, REMOVED),
        same_as: Some(entry(17, SAME)),
        why: said("Both ask for the same."),
    })
}

fn comment(from: CommentSource, words: &str) -> KeptComment {
    KeptComment {
        from,
        words: said(words),
        place: Some(FilePlace {
            path: "src/domain/due.rs".into(),
            line: Some(7),
        }),
        at: ago(3 * 24 * 60),
        is_rejected: false,
        hands: CommentHands::Known {
            author: CommentHand {
                who: Person {
                    id: "7".into(),
                    name: "lena".into(),
                },
                is_bot: false,
            },
            others: Vec::new(),
        },
    }
}

fn answered(good: Vec<RuleSuggestion>) -> RulesPage {
    RulesPage {
        rules: RepoRules {
            answer: Some(RuleAnswer {
                by: "Claude Code".into(),
                at: ago(120),
                said: RuleSuggestions {
                    good,
                    ..RuleSuggestions::default()
                },
                gaps: RuleGaps::default(),
            }),
            ..RepoRules::default()
        },
        comments: vec![
            comment(source(85, 0), PASS_IT),
            comment(source(88, 0), "Same here: take the time from outside."),
        ],
        unread: None,
        new_comments: 7,
        unnamed: 0,
        hindered: None,
        problems: Vec::new(),
        site: Some("https://github.com".into()),
    }
}

fn suggested() -> RulesPage {
    answered(vec![clock(), unit(), removal()])
}

fn unasked() -> RulesPage {
    RulesPage {
        rules: RepoRules::default(),
        comments: Vec::new(),
        ..suggested()
    }
}

type Told<'a> = &'a [(&'a str, Result<RulesPage, &'a str>)];

fn tell(ui: &mut Ui, repos: Told) {
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match &at {
            Subject::Repos => {
                let names = repos.iter().map(|(name, _)| (*name).to_owned());
                Ok(Box::new(Content::Repos(names.collect())))
            }
            Subject::Rules(repo) => {
                let page = repos.iter().find(|(name, _)| name == repo);
                let page = page.expect("a known repo").1.clone();
                let page = page.map(|page| Box::new(Content::Rules(Box::new(page))));
                page.map_err(str::to_owned)
            }
            other => panic!("{other:?}"),
        };
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
}

fn list_of(repos: Told) -> Ui {
    let mut ui = open(":rules", real_snapshot());
    tell(&mut ui, repos);
    ui
}

/// The page of one repo.
fn page_of(page: RulesPage) -> Ui {
    let mut ui = list_of(&[(PAY, Ok(page.clone()))]);
    ui.key(ENTER);
    tell(&mut ui, &[(PAY, Ok(page))]);
    ui
}

#[track_caller]
fn wanted(effects: &[Effect]) -> (u64, AiRequest) {
    match asked(effects) {
        (ask, StoryRequest::Ai(request)) => (ask, request),
        other => panic!("a question about an AI, not {other:?}"),
    }
}

fn rows_with(ui: &Ui, text: &str) -> Vec<String> {
    let lines = ui.lines().into_iter();
    lines.filter(|line| line.contains(text)).collect()
}

#[test]
fn the_list_says_for_each_repo_what_waits_there() {
    let nothing_left = RulesPage {
        rules: RepoRules {
            declined: vec![clock()],
            ..answered(vec![clock()]).rules
        },
        new_comments: 0,
        ..suggested()
    };
    let ui = list_of(&[
        (PAY, Ok(suggested())),
        (WEB, Ok(unasked())),
        ("shop/app", Ok(nothing_left)),
        ("shop/old", Err("The comments of reviews couldn't be read.")),
    ]);

    assert!(cursor_row(&ui).contains("3 suggestions"), "{}", ui.text());
    assert_shows(&ui, &["7 new comments", "2h"]);
    assert!(rows_with(&ui, WEB)[0].contains("No rules yet"));
    assert!(rows_with(&ui, "shop/app")[0].contains("Nothing to decide"));
    let unread = &rows_with(&ui, "shop/old")[0];
    assert!(unread.contains("Not read"), "{unread}");
    assert!(!unread.contains("Nothing"), "{unread}");
    insta::assert_snapshot!("rules_80x24", ui.text());
}

#[test]
fn a_page_shows_each_rule_and_who_could_watch_over_it() {
    let mut ui = page_of(suggested());
    assert_shows(
        &ui,
        &[
            PAY,
            "Claude Code looked 2h ago",
            "7 comments are new since",
            "Linter",
            "Sentence",
            "Remove",
            "A linter could find this",
            "3 comments in 2 pull requests",
        ],
    );
    // Whoever reads it must not think that cruisectl has written it anywhere.
    assert_shows(&ui, &["cruisectl doesn't change the repo"]);
    insta::assert_snapshot!("rules_page_80x24", ui.text());

    go_to(&mut ui, "Name the unit");
    assert_shows(
        &ui,
        &[
            "A sentence for the guide",
            "A tool can't know what a number",
        ],
    );
}

/// Such words could pass for a sentence of ours.
#[test]
fn what_others_wrote_has_a_bar() {
    let mut ui = page_of(suggested());
    for (row, words) in [
        ("Linter", "Find calls of"),
        ("Sentence", "Name the unit"),
        ("Sentence", "A tool can't know"),
        ("Remove", "Both ask for the same"),
    ] {
        go_to(&mut ui, row);
        let barred = format!("│ {words}");
        assert!(ui.shows(&barred), "{barred}\n{}", ui.text());
    }
}

#[test]
fn a_rule_to_remove_shows_both_lines_and_whose_word_it_is() {
    let mut ui = page_of(suggested());
    go_to(&mut ui, "Remove");
    assert_shows(
        &ui,
        &[
            "AGENTS.md, line 3",
            &format!("│ {REMOVED}"),
            "The AI says that line 17 says the same",
            "│ Both ask for the same.",
            "This would stay:",
            &format!("│ {SAME}"),
        ],
    );
    insta::assert_snapshot!("rules_removal_80x24", ui.text());

    let outdated = RuleSuggestion::Removal(GuideRemoval {
        file: "AGENTS.md".into(),
        entry: entry(3, REMOVED),
        same_as: None,
        why: said("The tests run by themselves now."),
    });
    let mut ui = page_of(answered(vec![outdated]));
    go_to(&mut ui, "Remove");
    assert_shows(&ui, &["The AI says that it is out of date"]);
}

#[test]
fn enter_shows_the_comments_behind_a_rule() {
    let mut ui = page_of(suggested());
    assert!(!ui.shows("#85"), "{}", ui.text());
    ui.key(ENTER);
    assert_shows(&ui, &["#85", "#88"]);

    ui.keys("j");
    assert_shows(&ui, &["lena", "src/domain/due.rs:7", "3d ago"]);
    assert_shows(&ui, &[&format!("│ {PASS_IT}")]);
    insta::assert_snapshot!("rules_comment_80x24", ui.text());

    // The third one is gone, and nobody hides that.
    ui.keys("jj");
    assert_shows(&ui, &["cruisectl doesn't have this comment any more"]);

    go_to(&mut ui, "Linter");
    ui.key(ENTER);
    assert!(!ui.shows("#85"), "{}", ui.text());
}

#[test]
fn a_comment_leads_to_its_pull_request() {
    let mut ui = page_of(suggested());
    ui.key(ENTER);
    ui.keys("j");
    let effects = ui.keys("o");
    let page = "https://github.com/shop/pay/pull/85";
    assert_eq!(effects, [Effect::Browse(page.into())]);

    // Its address is made of what the engine tells, and only GitHub is opened.
    for site in [None, Some("https://evil.example"), Some("file:///etc")] {
        let mut ui = page_of(RulesPage {
            site: site.map(String::from),
            ..suggested()
        });
        ui.key(ENTER);
        ui.keys("j");
        assert_eq!(ui.keys("o"), [], "{site:?}");
        assert!(ui.bottom().contains("isn't known"), "{}", ui.bottom());
    }
}

#[test]
fn no_comment_goes_to_an_ai_before_a_yes() {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: "May Claude Code look for rules in shop/pay?".into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    let mut ui = page_of(unasked());
    let (ask, request) = wanted(&ui.keys("r"));
    let AiRequest::Rules { repo, agreed, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!((repo.as_str(), agreed), (PAY, None));
    assert_shows(&ui, &["AI looks for rules"]);

    answer(&mut ui, ask, question.clone());
    assert_shows(&ui, &["May Claude Code look for rules"]);
    let (_, request) = wanted(&ui.keys("y"));
    let AiRequest::Rules { repo, agreed, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!((repo.as_str(), agreed), (PAY, Some(target)));

    let mut ui = page_of(unasked());
    let (ask, _) = wanted(&ui.keys("r"));
    answer(&mut ui, ask, question);
    assert_eq!(ui.keys("n"), []);
    assert_shows(&ui, &["Nothing was sent."]);
}

#[test]
fn looking_at_the_page_asks_no_ai() {
    let mut ui = page_of(unasked());
    let sent = format!("{:?}", ui.app.on_tick(now()));
    assert!(!sent.contains("NewStory"), "{sent}");
    assert_shows(
        &ui,
        &["No AI has suggested rules for it yet.", "7 comments"],
    );
}

#[test]
fn the_same_key_stops_the_ai_of_this_repo_only() {
    let both: Told = &[(PAY, Ok(suggested())), (WEB, Ok(unasked()))];
    let mut ui = list_of(both);
    let (_, request) = wanted(&ui.keys("r"));
    let AiRequest::Rules { id, .. } = request else {
        panic!("{request:?}");
    };
    // The other repo has a question of its own.
    ui.keys("j");
    let (_, request) = wanted(&ui.keys("r"));
    assert!(matches!(&request, AiRequest::Rules { repo, .. } if repo == WEB));

    ui.keys("k");
    let (_, request) = wanted(&ui.keys("r"));
    assert_eq!(request, AiRequest::Stop { id });
}

#[test]
fn a_new_answer_shows_at_once() {
    let mut ui = page_of(unasked());
    let (ask, _) = wanted(&ui.keys("r"));
    assert_eq!(ui.looks_for(now()), None, "nothing is due yet");
    let done = "Claude Code has looked at the review comments of shop/pay.";
    answer(&mut ui, ask, StoryAnswer::Done(done.into()));
    assert_shows(&ui, &["Claude Code has looked", ":rules shows"]);

    tell(&mut ui, &[(PAY, Ok(suggested()))]);
    assert_shows(&ui, &["Linter"]);
}

#[test]
fn a_failure_says_why_and_reads_the_page_again() {
    let mut ui = page_of(unasked());
    let (ask, _) = wanted(&ui.keys("r"));
    answer(
        &mut ui,
        ask,
        StoryAnswer::Failed("No AI is allowed here.".into()),
    );
    assert!(ui.bottom().contains("No AI is allowed here."));
    assert!(ui.looks_for(now()).is_some());
}

#[test]
fn a_declined_rule_goes_down_and_comes_back() {
    let mut ui = page_of(suggested());
    let (ask, request) = wanted(&ui.keys("x"));
    let rule = Box::new(clock());
    let repo = PAY.to_owned();
    assert_eq!(request, AiRequest::DeclineRule { repo, rule });
    assert_shows(&ui, &["Press x there to take it back."]);

    let mut now = suggested();
    now.rules.declined.push(clock());
    answer(&mut ui, ask, StoryAnswer::Done(String::new()));
    tell(&mut ui, &[(PAY, Ok(now))]);
    // The next one is what the user decides about now.
    assert!(cursor_row(&ui).contains("Name the unit"), "{}", ui.text());
    assert_shows(&ui, &["Declined"]);

    go_to(&mut ui, "Linter");
    assert_shows(&ui, &["You declined this"]);
    let (_, request) = wanted(&ui.keys("x"));
    let (repo, rule) = (PAY.to_owned(), Box::new(clock()));
    assert_eq!(request, AiRequest::TakeBackRule { repo, rule });
}

#[test]
fn what_stands_behind_a_rule_is_not_declined() {
    let mut ui = page_of(suggested());
    ui.key(ENTER);
    ui.keys("j");
    assert_eq!(ui.keys("x"), []);
    assert_shows(&ui, &["Go to a suggestion first."]);
}

#[test]
fn copy_takes_the_whole_text() {
    let mut ui = page_of(suggested());
    assert_eq!(ui.keys("y"), [Effect::Copy(CLOCK.into())]);
    go_to(&mut ui, "Remove");
    assert_eq!(ui.keys("y"), [Effect::Copy(REMOVED.into())]);
}

#[test]
fn what_the_answer_lacks_stands_at_the_end() {
    let mut page = suggested();
    page.hindered = Some("Claude Code isn't logged in.".into());
    page.problems = vec!["1 comment of a review couldn't be read.".into()];
    let answer = page.rules.answer.as_mut().expect("an answer");
    answer.gaps = RuleGaps {
        files: vec!["CLAUDE.md, since it isn't a text".into()],
        older: 2,
        unknown: 1,
        unnamed: 3,
        unread: vec!["2 comments of a review can't be read.".into()],
    };
    answer.said.dropped = [(WhyRuleDropped::TooFew, 2), (WhyRuleDropped::MadeUp, 1)].into();
    let mut ui = page_of(page);
    assert_shows(&ui, &["Not all of it is here"]);
    ui.size = (120, 50);
    assert_shows(
        &ui,
        &[
            "Last look by itself",
            "It came to nothing: Claude Code isn't logged in.",
            "1 comment of a review couldn't be read.",
            "all of CLAUDE.md, since it isn't a text",
            "2 older comments",
            "2 comments of a review can't be read.",
            "3 suggestions of the AI were left out",
        ],
    );
    insta::assert_snapshot!("rules_gaps_120x50", ui.text());

    // The list cuts it, but not the text below.
    go_to(&mut ui, "all of CLAUDE.md");
    assert_shows(
        &ui,
        &["since it isn't a text, so it can suggest what is in it."],
    );
}

#[test]
fn a_page_that_cannot_be_read_is_never_empty() {
    let why = "What an AI suggested for shop/pay can't be read any more.";
    let mut ui = list_of(&[(PAY, Err(why))]);
    ui.key(ENTER);
    assert_shows(&ui, &[PAY, why]);
    assert!(!ui.shows("No AI has"), "{}", ui.text());
}

/// Else it would look like any other text above a list, and nobody would notice it.
#[test]
fn each_row_of_a_problem_above_a_list_has_its_color() {
    let why = format!(
        "Nobody could read this. {} So look again later.",
        PASS_IT.repeat(3)
    );
    let mut ui = list_of(&[(PAY, Err(&why))]);
    ui.key(ENTER);
    let ui = in_colors(ui);
    let (first, last) = ("Nobody could", "again later");
    assert!(ui.place_of(first).1 < ui.place_of(last).1, "{}", ui.text());
    for words in [first, last] {
        assert_eq!(look_of(&ui, words).0, on_white().warning().fg, "{words}");
    }
}

const DAMAGED: &str = "What an AI suggested for shop/pay, and what you declined there, can't be \
                       read any more, so no AI looks for rules for it.";

/// The engine still knows the comments then, so there is a page.
#[test]
fn saved_rules_that_cannot_be_read_are_not_called_none() {
    let damaged = RulesPage {
        unread: Some(DAMAGED.into()),
        // The look by itself found out the same.
        hindered: Some(DAMAGED.into()),
        ..unasked()
    };
    let ui = list_of(&[(PAY, Ok(damaged.clone()))]);
    let row = &rows_with(&ui, PAY)[0];
    assert!(row.contains("Not read"), "{row}");
    assert!(row.contains("What an AI suggested"), "{row}");

    let mut ui = page_of(damaged);
    ui.size = (120, 50);
    assert_shows(
        &ui,
        &[
            "What an AI suggested for it, and what you declined, can't be read.",
            "Not all of it is here",
            "They can't be read.",
        ],
    );
    for wrong in ["No AI has", "None yet", "came to nothing"] {
        assert!(!ui.shows(wrong), "{wrong}\n{}", ui.text());
    }
    go_to(&mut ui, "What an AI suggested for shop/pay");
    assert_shows(&ui, &["any more, so no AI looks for rules for"]);
}

/// The texts are clean when cruisectl takes them in, but this window may have got them from an
/// engine or a database that nobody knows.
#[test]
fn nothing_from_outside_reaches_the_terminal_as_it_is() {
    const EVIL: &str = "Fine\u{1b}[2J\u{202e}hidden";
    let unclean = || serde_json::from_value::<Said>(EVIL.into()).expect("a text");
    let hand = |is_bot| CommentHand {
        who: Person {
            id: "9".into(),
            name: EVIL.into(),
        },
        is_bot,
    };
    let sentence = RuleSuggestion::Rule(SuggestedRule {
        way: RuleWay::Sentence { why: unclean() },
        words: unclean(),
        comments: vec![source(85, 0)],
    });
    let removal = RuleSuggestion::Removal(GuideRemoval {
        file: format!("AGENTS{EVIL}.md"),
        entry: entry(3, EVIL),
        same_as: Some(entry(4, EVIL)),
        why: unclean(),
    });
    let mut page = answered(vec![sentence, removal]);
    page.comments = vec![KeptComment {
        words: unclean(),
        place: Some(FilePlace {
            path: EVIL.into(),
            line: None,
        }),
        hands: CommentHands::Known {
            author: hand(true),
            others: vec![hand(false)],
        },
        ..comment(source(85, 0), PASS_IT)
    }];
    page.hindered = Some(EVIL.into());
    page.problems = vec![EVIL.into()];
    let answer = page.rules.answer.as_mut().expect("an answer");
    answer.by = EVIL.into();
    answer.gaps.files = vec![EVIL.into()];
    answer.gaps.unread = vec![format!("{EVIL} too")];

    let mut ui = page_of(page);
    ui.size = (120, 50);
    go_to(&mut ui, "Remove");
    ui.key(ENTER);
    go_to(&mut ui, "Sentence");
    ui.key(ENTER);
    let mut seen = 0;
    loop {
        let text = ui.text();
        assert!(text.contains("Fine"), "{text}");
        assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
        let row = cursor_place(&ui);
        ui.keys("j");
        seen += 1;
        if cursor_place(&ui) == row {
            break;
        }
    }
    // Both suggestions, what stands behind them, and four that say what is missing.
    assert_eq!(seen, 11);
}

/// Where the cursor is, since rows can say the same.
fn cursor_place(ui: &Ui) -> Option<usize> {
    let rows = ui.lines().into_iter();
    rows.enumerate()
        .find(|(_, row)| row.trim_start().starts_with('❯'))
        .map(|(nth, _)| nth)
}

#[test]
fn the_list_says_what_could_not_be_read() {
    let hindered = RulesPage {
        hindered: Some("Claude Code isn't logged in.".into()),
        ..suggested()
    };
    let unread = RulesPage {
        problems: vec!["1 comment of a review couldn't be read.".into()],
        ..hindered.clone()
    };
    let ui = list_of(&[(PAY, Ok(hindered)), (WEB, Ok(unread))]);
    assert!(rows_with(&ui, PAY)[0].contains("Nothing came of the last look"));
    assert!(rows_with(&ui, WEB)[0].contains("Not all could be read"));
}

/// There can be too few comments, or the user has said no yes yet.
#[test]
fn a_look_that_came_to_nothing_leaves_nothing_out() {
    let why = "Only 3 of the 30 new comments count. An AI looks once there are 30.";
    let mut ui = page_of(RulesPage {
        hindered: Some(why.into()),
        ..suggested()
    });
    assert!(!ui.shows("Not all of it is here"), "{}", ui.text());
    assert!(!ui.shows("Not complete"), "{}", ui.text());
    go_to(&mut ui, "It came to nothing");
    let told = format!("The last look by itself came to nothing: {why}");
    assert_shows(&ui, &[&told[..70]]);
    assert_eq!(ui.keys("x"), []);
}

#[test]
fn an_ai_that_gave_no_answer_has_got_the_comments() {
    let mut page = unasked();
    page.rules.tried = Some(ago(30));
    page.new_comments = 0;
    let ui = list_of(&[(PAY, Ok(page.clone()))]);
    let row = &rows_with(&ui, PAY)[0];
    assert!(row.contains("No rules yet"), "{row}");

    let mut ui = page_of(page);
    ui.size = (120, 50);
    assert_shows(
        &ui,
        &[
            "No AI has suggested rules for it yet. An AI got the comments 30m ago",
            "No new comment",
        ],
    );
}

fn with_gaps(gaps: RuleGaps) -> RulesPage {
    let mut page = suggested();
    page.rules.answer.as_mut().expect("an answer").gaps = gaps;
    page
}

/// Each of them alone, since all together would hide that one is forgotten.
#[test]
fn everything_that_is_missing_is_told() {
    let none = RuleGaps::default;
    let files = vec!["AGENTS.md".into()];
    let unread = vec!["2 comments of a review can't be read.".into()];
    let gaps = [
        (
            RuleGaps { files, ..none() },
            "The AI didn't get all of AGENTS.md",
        ),
        (
            RuleGaps { unread, ..none() },
            "2 comments of a review can't be",
        ),
        (
            RuleGaps {
                unknown: 2,
                ..none()
            },
            "The AI didn't get 2 comments, since cruisectl couldn't find out whether everybody \
             whose words are in them may change the repo.",
        ),
        (
            RuleGaps {
                unknown: 1,
                ..none()
            },
            "The AI didn't get 1 comment, since cruisectl couldn't find out whether everybody \
             whose words are in it may change the repo.",
        ),
        (
            RuleGaps {
                unnamed: 1,
                ..none()
            },
            "The AI didn't get 1 comment, since cruisectl didn't know which issues its pull \
             request names. cruisectl can know more by now, so ask the AI again if it should look at \
             all.",
        ),
    ];
    let gaps = gaps.map(|(gaps, says)| (with_gaps(gaps), says));
    let now = [
        (
            RulesPage {
                unread: Some(DAMAGED.into()),
                ..unasked()
            },
            "What an AI suggested for shop/pay",
        ),
        (
            RulesPage {
                problems: vec!["1 comment of a review couldn't be read.".into()],
                ..suggested()
            },
            "1 comment of a review couldn't be read.",
        ),
        (
            RulesPage {
                unnamed: 3,
                ..suggested()
            },
            "3 comments don't count yet, since cruisectl doesn't know which issues their pull \
             requests name. Look at the pull requests again while they're on your list.",
        ),
        (
            RulesPage {
                unnamed: 1,
                ..suggested()
            },
            "1 comment doesn't count yet, since cruisectl doesn't know which issues its pull \
             request names. Look at the pull request again while it's on your list.",
        ),
    ];
    for (page, says) in gaps.into_iter().chain(now) {
        let mut ui = page_of(page);
        ui.size = (220, 50);
        assert_shows(&ui, &["Not all of it is here", "Not complete", says]);
    }

    // That the AI gets only the newest ones is as it should be.
    let older = RuleGaps { older: 2, ..none() };
    let mut ui = page_of(with_gaps(older));
    ui.size = (220, 50);
    assert_shows(&ui, &["2 older comments"]);
    assert!(!ui.shows("Not all of it is here"), "{}", ui.text());
}

#[test]
fn what_the_ai_lacked_and_still_lacks_stands_there_once() {
    let twice = "Could not read 1 comment of a review, so it was skipped.";
    let page = RulesPage {
        problems: vec![twice.into()],
        unnamed: 2,
        ..with_gaps(RuleGaps {
            unnamed: 2,
            unread: vec![twice.into()],
            ..RuleGaps::default()
        })
    };
    let mut ui = page_of(page);
    ui.size = (220, 50);
    assert_eq!(rows_with(&ui, twice).len(), 1, "{}", ui.text());
    assert_eq!(rows_with(&ui, "which issues").len(), 1, "{}", ui.text());
}

/// Those that count by now were there before the answer, so nobody calls them new.
#[test]
fn comments_that_the_ai_could_get_now_are_told() {
    let gaps = RuleGaps {
        unnamed: 5,
        ..RuleGaps::default()
    };
    let mut ui = page_of(RulesPage {
        unnamed: 1,
        ..with_gaps(gaps)
    });
    ui.size = (220, 50);
    let both = [
        "1 comment doesn't count yet",
        "The AI didn't get 5 comments",
    ];
    assert_shows(&ui, &both);
}

/// cruisectl can have comments that don't count, such as those of people who may not change
/// the repo.
#[test]
fn comments_that_do_not_count_are_not_denied() {
    let mut ui = page_of(RulesPage {
        new_comments: 0,
        unnamed: 3,
        ..unasked()
    });
    ui.size = (120, 50);
    assert_shows(&ui, &["cruisectl has no comment that counts for it yet."]);
}

#[test]
fn one_suggestion_that_was_left_out_is_one() {
    let mut page = suggested();
    let answer = page.rules.answer.as_mut().expect("an answer");
    answer.said.dropped = [(WhyRuleDropped::MadeUp, 1)].into();
    let mut ui = page_of(page);
    ui.size = (120, 50);
    let says = "1 suggestion of the AI was left out: something in it isn't there (1).";
    assert_shows(&ui, &[says]);
}

/// The newest answer doesn't have it, so it doesn't go up again.
#[test]
fn an_old_rule_that_is_taken_back_does_not_vanish_without_a_word() {
    let mut page = answered(vec![clock()]);
    page.rules.declined = vec![unit(), clock()];
    let gone = "The newest answer lacks it, so it goes away. An AI can suggest it again.";
    let mut ui = page_of(page.clone());
    go_to(&mut ui, "Sentence");
    let (_, request) = wanted(&ui.keys("x"));
    assert!(matches!(request, AiRequest::TakeBackRule { .. }));
    assert!(ui.bottom().contains(gone), "{}", ui.bottom());

    let mut ui = page_of(page);
    go_to(&mut ui, "Linter");
    wanted(&ui.keys("x"));
    assert!(!ui.bottom().contains(gone), "{}", ui.bottom());
}

#[test]
fn a_look_without_an_answer_is_told() {
    let mut page = suggested();
    page.rules.tried = Some(ago(30));
    let told = "An AI got the comments 30m ago, and there is no answer to that.";
    let mut ui = page_of(page.clone());
    ui.size = (120, 50);
    assert_shows(&ui, &["Claude Code looked 2h ago.", told]);

    // That is over once an answer has come.
    page.rules.tried = Some(ago(120));
    let mut ui = page_of(page);
    ui.size = (120, 50);
    assert!(!ui.shows("there is no answer"), "{}", ui.text());
}

#[test]
fn a_comment_says_whose_words_are_in_it() {
    let hand = |name: &str, is_bot| CommentHand {
        who: Person {
            id: name.into(),
            name: name.into(),
        },
        is_bot,
    };
    let bot = CommentHands::Known {
        author: hand("helper", true),
        others: vec![hand("ben", false), hand("mia", false)],
    };
    for (hands, words) in [
        (
            bot,
            vec![
                "helper (a bot), 3d ago",
                "Words of others can be in it: ben, mia.",
            ],
        ),
        (
            CommentHands::OwnReviewer,
            vec!["The reviewer of cruisectl, 3d ago"],
        ),
        (
            CommentHands::Unknown,
            vec!["cruisectl doesn't know whose words are in it"],
        ),
    ] {
        let mut page = suggested();
        page.comments[0].hands = hands;
        page.comments[0].is_rejected = true;
        let mut ui = page_of(page);
        ui.key(ENTER);
        ui.keys("j");
        assert_shows(&ui, &words);
        assert_shows(&ui, &["You or an agent said that it isn't right."]);
    }
}

#[test]
fn a_small_window_says_that_there_is_more() {
    let lines = (1..40).map(|nth| format!("  part {nth}"));
    let long = RuleSuggestion::Removal(GuideRemoval {
        file: "AGENTS.md".into(),
        entry: GuideEntry {
            first: 3,
            lines: lines.collect(),
        },
        same_as: None,
        why: said("Nobody needs it."),
    });
    let mut ui = page_of(answered(vec![long]));
    assert_shows(&ui, &["lines 3 to 41", "so does a larger window."]);
    ui.size = (80, 80);
    assert_shows(&ui, &["part 39", "Nobody needs it."]);
    assert!(!ui.shows("larger window"), "{}", ui.text());
}

#[test]
fn all_about_a_long_removal_can_be_read_in_a_small_window() {
    let lines = |what: &str| (1..12).map(|nth| format!("  {what} {nth}")).collect();
    let long = RuleSuggestion::Removal(GuideRemoval {
        file: "AGENTS.md".into(),
        entry: GuideEntry {
            first: 3,
            lines: lines("goes"),
        },
        same_as: Some(GuideEntry {
            first: 30,
            lines: lines("stays"),
        }),
        why: said("Nobody needs both."),
    });
    let mut ui = page_of(answered(vec![long]));
    assert_shows(&ui, &["│ Nobody needs both.", "so does a larger window"]);
    ui.key(ENTER);
    ui.keys("jj");
    assert_shows(&ui, &["goes 11"]);
    ui.keys("j");
    assert_shows(&ui, &["stays 11"]);
}

/// As long as they may be, on a page that has all else too.
#[test]
fn a_long_reason_can_be_read_in_a_small_window() {
    let long = |what: &str, length: usize| {
        let words = format!("{what} ").repeat(length);
        said(&format!("{}the end of {what}", &words[..length - 25]))
    };
    let sentence = RuleSuggestion::Rule(SuggestedRule {
        way: RuleWay::Sentence {
            why: long("reason", 500),
        },
        words: long("rule", 200),
        comments: vec![source(85, 0), source(88, 0), source(88, 1)],
    });
    let removal = RuleSuggestion::Removal(GuideRemoval {
        file: "AGENTS.md".into(),
        entry: entry(3, REMOVED),
        same_as: Some(entry(17, SAME)),
        why: long("reason", 500),
    });
    for (it, kind) in [(sentence, "Sentence"), (removal, "Remove")] {
        let mut page = suggested();
        let answer = page.rules.answer.as_mut().expect("an answer");
        answer.said.good = vec![
            it,
            clock(),
            rule(RuleWay::Linter, "One."),
            rule(RuleWay::Linter, "Two."),
            rule(RuleWay::Test, "Three."),
        ];
        page.unnamed = 3;
        page.rules.tried = Some(ago(30));
        let mut ui = page_of(page);
        go_to(&mut ui, kind);
        ui.key(ENTER);
        ui.keys("j");
        assert!(cursor_row(&ui).contains("Why"), "{}", ui.text());
        assert_shows(&ui, &["the end of reason"]);
        assert_eq!(ui.keys("x"), []);
        let effects = ui.keys("y");
        let is_reason =
            |it: &Effect| matches!(it, Effect::Copy(text) if text.ends_with("the end of reason"));
        assert!(effects.iter().any(is_reason), "{effects:?}");
    }
}

/// The next frame can take a second, and the user decides about what stands there.
#[test]
fn the_text_belongs_to_the_row_under_the_cursor_at_once() {
    let mut ui = list_of(&[(PAY, Ok(suggested()))]);
    ui.app.on_message(same_version());
    ui.key(ENTER);
    let first = ui.text();
    assert!(first.contains("A linter could find this"), "{first}");
    assert_eq!(first, ui.text());

    let mut ui = page_of(suggested());
    let (ask, _) = wanted(&ui.keys("x"));
    answer(&mut ui, ask, StoryAnswer::Done(String::new()));
    let mut page = suggested();
    page.rules.declined.push(clock());
    let (ask, at) = ui.looks_for(now()).expect("a look");
    let content = Content::Rules(Box::new(page));
    // `tell` would draw once more.
    ui.app.on_message(ToUi::Look {
        ask,
        at,
        answer: Ok(Box::new(content)),
    });
    let first = ui.text();
    assert!(first.contains("│ Name the unit"), "{first}");
    assert_eq!(first, ui.text());
}

#[test]
fn a_long_text_leaves_the_row_that_it_belongs_to() {
    let mut page = suggested();
    page.comments[0].words = said(&"many words ".repeat(130));
    let mut ui = page_of(page);
    ui.key(ENTER);
    ui.keys("j");
    assert!(cursor_row(&ui).contains("#85"), "{}", ui.text());
    assert_shows(&ui, &["▾ Linter", "A larger window shows more."]);
}

/// Otherwise the second click of two would hit another row.
#[test]
fn the_list_stays_in_its_place_for_a_long_suggestion() {
    let long = rule(RuleWay::Linter, &"many words ".repeat(120));
    let others = ["One.", "Two.", "Three."].map(|words| rule(RuleWay::Test, words));
    let good = [vec![long], others.to_vec()].concat();
    let mut ui = page_of(answered(good));
    assert_shows(&ui, &["larger window", "Three."]);
    ui.double_click("many words");
    assert_shows(&ui, &["▾ Linter"]);
}

#[test]
fn the_last_one_that_was_declined_comes_first() {
    let mut page = suggested();
    page.rules.declined = vec![clock(), unit()];
    let ui = page_of(page);
    let lines = ui.lines();
    let row = |text: &str| lines.iter().position(|line| line.contains(text));
    assert!(row("Declined") < row("Sentence"), "{}", ui.text());
    assert!(row("Sentence") < row("Linter"), "{}", ui.text());
}

/// Two keys can come before the next frame.
#[test]
fn a_key_never_decides_about_the_repo_from_before() {
    let mut ui = list_of(&[(PAY, Ok(suggested())), (WEB, Ok(answered(Vec::new())))]);
    ui.key(ENTER);
    tell(&mut ui, &[(PAY, Ok(suggested())), (WEB, Ok(unasked()))]);
    let keys = [ESC, KeyCode::Char('j'), ENTER, KeyCode::Char('x')];
    let effects = keys.into_iter().flat_map(|key| ui.blind_key(key));
    assert_eq!(effects.collect::<Vec<_>>(), [], "{}", ui.text());
}

#[test]
fn a_story_over_the_page_gets_the_keys() {
    let mut ui = page_of(suggested());
    ui.keys("gn");
    assert!(!ui.shows("A linter could find this"), "{}", ui.text());
    let effects = format!("{:?}", ui.keys("x"));
    assert!(!effects.contains("DeclineRule"), "{effects}");
}

#[test]
fn a_look_that_ended_with_the_engine_can_begin_again() {
    let mut ui = page_of(unasked());
    ui.keys("r");
    ui.app.on_message(ToUi::Bye);
    assert_shows(&ui, &["The engine stopped while an AI looked for rules."]);
}

#[test]
fn the_demo_opens_no_page() {
    let mut ui = Ui::demo();
    ui.command(":rules");
    let page = suggested();
    tell(&mut ui, &[(PAY, Ok(page.clone()))]);
    ui.key(ENTER);
    tell(&mut ui, &[(PAY, Ok(page))]);
    ui.key(ENTER);
    ui.keys("j");
    assert_eq!(ui.keys("o"), []);
    assert_shows(&ui, &["The pull requests of the demo have no page."]);
}

#[test]
fn the_mouse_does_it_all_too() {
    let mut ui = page_of(suggested());
    ui.click("Name the unit");
    assert!(cursor_row(&ui).contains("Name the unit"), "{}", ui.text());
    ui.double_click("Name the unit");
    assert_shows(&ui, &["#85"]);
    let effects = ui.click("Decline");
    assert!(matches!(wanted(&effects).1, AiRequest::DeclineRule { .. }));
    let effects = ui.click("Ask an AI");
    assert!(matches!(wanted(&effects).1, AiRequest::Rules { .. }));
    ui.key(ESC);
    assert!(ui.shows("Repos"), "{}", ui.text());
}

#[test]
fn esc_goes_one_step_out() {
    let mut ui = page_of(suggested());
    ui.keys("/unit");
    ui.key(ENTER);
    assert!(!ui.shows("Find calls"), "{}", ui.text());
    ui.key(ESC);
    assert_shows(&ui, &["Find calls"]);
    ui.key(ESC);
    assert_shows(&ui, &["3 suggestions"]);
}

#[test]
fn settings_without_a_repo_say_what_to_do() {
    let ui = list_of(&[]);
    assert_shows(&ui, &["Your settings name no repo."]);
}

#[test]
fn nothing_is_asked_without_the_engine() {
    let mut ui = page_of(suggested());
    ui.app.on_disconnect();
    for key in ["r", "x"] {
        let effects = ui.keys(key);
        let is_sent = |effect: &Effect| matches!(effect, Effect::Send(_));
        assert!(!effects.iter().any(is_sent), "{key}: {effects:?}");
    }
    // With the engine back, nothing says that the rule was declined.
    ui.app.on_message(same_version());
    assert!(!ui.shows("It goes to"), "{}", ui.text());
}

#[test]
fn the_message_of_a_look_names_the_key_of_the_user() {
    let mut ui = page_of(unasked());
    wanted(&ui.keys("r"));
    assert!(
        ui.bottom().contains("Press r there to stop it."),
        "{}",
        ui.bottom()
    );
}
