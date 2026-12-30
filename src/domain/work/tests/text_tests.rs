//! The words for the user.

use super::answer_tests::asks_for_words;
use super::support::*;
use crate::domain::agreed::{Agreed, Left, unanswered};
use crate::domain::fixtures::pr_id;
use crate::domain::work::*;
use crate::domain::{Gap, Readiness, ReadyAnswer, RemarkId, Sha, samples};

/// A "token limit" alone could be one of the service.
#[test]
fn a_question_about_tokens_says_whose_limit_it_is() {
    let text = |used, limit| Need::TokensUsed { used, limit }.to_string();
    let expected = "The agents have used 95.3 million tokens here without telling a price, so your \
        limit in dollars can't hold them. cruisectl stops at `million_tokens` under `[loop]` in \
        your settings instead. Go on for 30 million more, or drop the work.";
    assert_eq!(text(95_390_000, 30_000_000), expected);
    assert!(text(6_000_000, 6_000_000).contains("used 6 million tokens"));
}

/// Without that, it looks like any other failure, and nobody sees what going on can cost.
#[test]
fn a_question_about_an_unknown_price_says_so() {
    let question = |step, is_limited| {
        let why = "the agent stalled".into();
        let need = Need::PriceUnknown {
            step,
            why,
            is_limited,
        };
        need.to_string()
    };
    let text = "Building the story ended early: \"the agent stalled\". The agent \
        doesn't say how many dollars that cost, so no limit in dollars can count it. Go on to \
        try again, or drop the work.";
    assert_eq!(question(Step::Build, false), text);
    let limited = text.replace("to try again", "when you can use it again");
    assert_eq!(question(Step::Build, true), limited);
    for (step, is_named) in [
        (Step::Review, true),
        (Step::Agree, true),
        (Step::Reply, false),
    ] {
        let other = "another \"reviewer\" for this repo in your settings.";
        assert_eq!(question(step, false).ends_with(other), is_named);
    }
}

fn questions() -> Vec<(Need, &'static str)> {
    let open = || vec![open_check("lint"), Open::Remark(RemarkId("r".into()))];
    let failed = Need::StepFailed {
        step: Step::Push,
        why: "refused".into(),
    };
    let limit = Need::StepLimit {
        step: Step::Build,
        kind: LimitKind::Turns,
    };
    let stuck = |sign| Need::NoProgress { sign, open: open() };
    vec![
        (
            failed,
            "Pushing the branch failed: \"refused\". Fix the cause and go on.",
        ),
        (
            Need::Stalled(Step::Build),
            "Building the story keeps stalling. Go on to try again, or drop the work.",
        ),
        (
            limit,
            "Building the story reached its turn limit. Go on for as much again, or drop the work.",
        ),
        (
            Need::UsageLimit,
            "The usage limit of the agent is reached. Go on when you can use it again.",
        ),
        (
            Need::ReviewerLogin("opencode auth login".into()),
            "The second agent, which reviews the change, needs a login. Run \"opencode auth login\" and go on. You can also name another \"reviewer\" for this repo in your settings.",
        ),
        (
            Need::StepFailed {
                step: Step::Review,
                why: "OpenCode: It isn't installed".into(),
            },
            "The review by a second agent failed: \"OpenCode: It isn't installed\". Fix the cause and go on. You can also name another \"reviewer\" for this repo in your settings.",
        ),
        (
            Need::Login("claude login".into()),
            "The agent needs a login. Run \"claude login\" and go on.",
        ),
        (
            Need::GaveUp("Which form?".into()),
            "The agent gave up and says: \"Which form?\". Answer it, or go on once it is settled. You can also take over or drop the work.",
        ),
        (
            Need::StepUnclear(Step::Review),
            "It's unclear whether reviewing the change worked. Go on to look again.",
        ),
        (
            Need::ReviewsUsed,
            "The change was reviewed 8 times without an end. Go on for more reviews, tell the agent what to try, or take over.",
        ),
        (
            Need::MergesUsed,
            "The main branch was merged 5 times and conflicts again. Go on to merge it once more, or take over.",
        ),
        (
            Need::Disputed(open()),
            "Only you can settle 2 points. Decide each one: have it fixed, or leave it for a reason. You can also drop the work.",
        ),
        (
            Need::RoundsUsed(Vec::new()),
            "3 rounds are used up and the tests fail. Go on for 3 more, tell the agent what to try, or take over.",
        ),
        (
            stuck(Standstill::Undone),
            "The weakening is undone, so the files are as they were before, and 2 points are open. Go on to check them again, or tell the agent what to try. What has changed in the folder goes into the pull request, unless you undo it first.",
        ),
        (
            Need::TestsRed,
            "The tests failed 3 times in a row. Go on to run them again, and for more tries if they still fail, tell the agent what to try, or take over.",
        ),
        (
            Need::NoChange,
            "The agent changed nothing. Tell it what is missing, or drop the work.",
        ),
        (
            Need::WorkLimit(LimitKind::Price),
            "The work reached its price limit. Go on for as much again, or drop the work.",
        ),
        (
            Need::RoundsUsed(open()),
            "3 rounds are used up and 2 points are open. Go on for 3 more, tell the agent what to try, or take over.",
        ),
        (
            stuck(Standstill::NothingChanged),
            "The last fix changed no file, and 2 points are open. Go on to check again, or tell the agent what to try. What has changed in the folder goes into the pull request, unless you undo it first.",
        ),
        (
            stuck(Standstill::OldTree),
            "The folder has older files again, and 2 points are open. Go on to use them anyway, or drop the work. What has changed in the folder goes into the pull request, unless you undo it first.",
        ),
        (
            stuck(Standstill::SameFailure),
            "A check fails as before, and 2 points are open. Go on for 3 more rounds, or tell the agent what to try.",
        ),
    ]
}

fn open_checks(criteria: &[&str]) -> Agreed {
    let criteria: Vec<String> = criteria.iter().map(ToString::to_string).collect();
    let list = Agreed::of(&criteria);
    let none = unanswered(&list, Left::Check);
    list.with(&none)
}

fn questions_about_the_story() -> Vec<(Need, &'static str)> {
    let unclear = |questions: &[&str]| {
        Need::NotReady(ReadyAnswer {
            readiness: Readiness::Unclear("Nobody says who pays.".into()),
            questions: questions.iter().map(ToString::to_string).collect(),
        })
    };
    vec![
        (
            unclear(&[]),
            "The story isn't clear enough: \"Nobody says who pays\". Tell the agent what to do, change the story and check again, or go on anyway.",
        ),
        (
            unclear(&["Who pays?"]),
            "The story isn't clear enough: \"Nobody says who pays\". 1 question is open. Answer the agent, change the story and check again, or go on anyway.",
        ),
        (
            unclear(&["Who pays?", "When?"]),
            "The story isn't clear enough: \"Nobody says who pays\". 2 questions are open. Answer the agent, change the story and check again, or go on anyway.",
        ),
        (
            Need::NotReady(Readiness::TooBig("It is two stories.".into()).into()),
            "The story is too big for one pull request: \"It is two stories\". Tell the agent what to do, change the story and check again, or go on anyway.",
        ),
        (
            Need::NotChecked("the agent kept stalling".into()),
            "Nobody could check whether the story is ready: \"the agent kept stalling\". Check again, which costs something, go on without the check, or drop the work.",
        ),
        (
            Need::ChecksNotSettled {
                step: Step::Agree,
                why: "OpenCode: It isn't installed.".into(),
            },
            "The second agent couldn't read how the criteria will be checked: \"OpenCode: It isn't installed\". Fix the cause and check again, or go on to decide about the checks yourself. You can also name another \"reviewer\" for this repo in your settings.",
        ),
        (
            Need::ChecksNotSettled {
                step: Step::Reply,
                why: "the agent kept stalling".into(),
            },
            "The agent that builds couldn't answer what the second one has against its checks: \"the agent kept stalling\". Fix the cause and check again, or go on to decide about them yourself.",
        ),
        (
            Need::ChecksOpen(open_checks(&["Visa works"])),
            "Before the story is built: it's open how to check 1 criterion. Go on without a check, or tell it what you want instead. Also go on if it doesn't have to build that part.",
        ),
        (
            Need::ChecksUnread,
            "This version can't read how the criteria of the story will be checked. Update cruisectl, or go on without that.",
        ),
    ]
}

fn questions_about_the_pr() -> Vec<(Need, &'static str)> {
    let open = vec![open_check("lint"), Open::Remark(RemarkId("r".into()))];
    vec![
        (
            Need::NoTidyUp("a dependency is changed: Cargo.toml".into()),
            "This is more than tidying up: \"a dependency is changed: Cargo.toml\". Go on to keep it all the same, tell the agent what to change, or drop the work.",
        ),
        (
            Need::RerunsUsed { run: 7 },
            "Run 7 was cancelled again after 2 new starts. Find out why, then go on.",
        ),
        (
            Need::ForeignCommit,
            "The branch on GitHub has a commit that isn't from here. Take it out there and go on, or take over, merge it into the work folder and hand it back.",
        ),
        (
            Need::PrClosed(pr_id(1)),
            "\"shop/pay#1\" is closed or merged. Open it again and go on, or drop the work.",
        ),
        (
            Need::ConflictUnclear,
            "GitHub sees a conflict, but there is nothing to merge. Look at the pull request, then go on.",
        ),
        (
            Need::CheckNeedsYou("deploy".into()),
            "The check \"deploy\" needs you. Look at it on GitHub, then go on.",
        ),
        (
            Need::CheckElsewhere {
                name: "sonar".into(),
                page: Some("https://sonar.example/1".into()),
                more: Vec::new(),
            },
            "The check \"sonar\" failed. It isn't a run of GitHub Actions, so there is no log of it. Go on once it has passed, or tell the agent what to fix. Its page: https://sonar.example/1",
        ),
        (
            Need::CheckElsewhere {
                name: "sonar".into(),
                page: None,
                more: Vec::new(),
            },
            "The check \"sonar\" failed. It isn't a run of GitHub Actions, so there is no log of it. Go on once it has passed, or tell the agent what to fix.",
        ),
        (
            Need::CheckElsewhere {
                name: "sonar".into(),
                page: Some("https://sonar.example/1".into()),
                more: vec!["vercel".into(), "e2e".into()],
            },
            "The check \"sonar\" and 2 other checks failed. They aren't runs of GitHub Actions, so there are no logs of them. Go on once all have passed, or tell the agent what to fix. The page of the first: https://sonar.example/1",
        ),
        (
            Need::Unproven(vec![Gap::ChecksNotReadable]),
            "It isn't proven to be clean. The checks can't be read. Log in to GitHub with a token that may read them.",
        ),
        (
            Need::NotCleanWithTeam(open),
            "The team has it, and 2 new points are open. Send it back to the agent, or go on to leave it so.",
        ),
        (
            Need::WaitedTooLong(Why::Unreachable),
            "GitHub doesn't answer, for too long now. Look into it, then go on.",
        ),
        (
            Need::WaitedTooLong(Why::Jira),
            "The type of the story isn't known, for too long now. Check your connection and your login to Jira or GitHub, then go on.",
        ),
        (
            Need::WaitedTooLong(Why::OwnData),
            "The settings, the work folder or the database can't be read, for too long now. Look into it, then go on.",
        ),
        (
            Need::NotReadable(vec!["phase".into()]),
            "This version can't read a part of the saved work: \"phase\". Update cruisectl, or go on from a safe step.",
        ),
    ]
}

#[test]
fn each_question_says_what_to_do_next() {
    let all = [
        questions(),
        questions_about_the_story(),
        questions_about_the_pr(),
    ];
    for (need, text) in all.into_iter().flatten() {
        assert_eq!(need.to_string(), text);
    }
}

/// Where only the question stands, nobody sees the answers below it.
#[test]
fn a_question_names_good_enough_if_it_can_be_answered_like_that() {
    let finding = || Open::Finding(FindingId("f".into()));
    let used_up = |open| Need::RoundsUsed(open).to_string();
    let unchanged = |open| {
        let sign = Standstill::NothingChanged;
        Need::NoProgress { sign, open }.to_string()
    };
    let enough = "or call the findings good enough";
    assert!(used_up(vec![finding()]).ends_with(&format!("take over, {enough}.")));
    assert!(used_up(vec![finding(), open_check("lint")]).contains(enough));
    assert!(!used_up(vec![open_check("lint")]).contains(enough));
    assert!(unchanged(vec![finding()]).contains(enough));
    // Going on settles the check too, so it can't be answered like that.
    assert!(!unchanged(vec![finding(), open_check("lint")]).contains(enough));
}

/// Whoever reads a question has to be able to do what it says.
#[test]
fn a_question_offers_only_what_a_key_can_do() {
    let all = questions().into_iter().chain(questions_about_the_pr());
    let mut holds: Vec<Hold> = all.map(|(need, _)| Hold::Needs(need)).collect();
    holds.extend(samples::holds());
    let about_words = asks_for_words(&[]);
    holds.extend(about_words.hold.clone());
    let phase = Phase::Checking;
    for hold in holds {
        let text = hold.to_string().to_lowercase();
        let hold = Some(hold);
        let asked = Work {
            hold: hold.clone(),
            phase,
            ..about_words.clone()
        };
        let work = WorkView {
            hold,
            phase,
            wrong_words: asked.wrong_words(),
            ..samples::work_views().remove(0)
        };
        if text.contains("take over") {
            assert!(work.can_be_taken_over(), "{text}");
        }
        if text.contains("hand it back") && !text.contains("take over") {
            assert!(work.can_be_handed_back(), "{text}");
        }
        if text.contains("go on") {
            assert!(work.can_go_on(), "{text}");
        }
        let is_told = ["tell ", "answer it", "send it back"];
        if is_told.iter().any(|words| text.contains(words)) {
            assert!(work.can_be_told(), "{text}");
        }
        let is_settled = [
            "accept that",
            "have it undone",
            "have it fixed",
            "leave it for",
            "leave the finding for",
        ];
        if is_settled.iter().any(|words| text.contains(words)) {
            assert!(work.asks_to_settle(), "{text}");
        }
    }
}

#[test]
fn what_is_left_over_has_a_name() {
    let wish = |text: &str| order(1, text);
    let named = |left, points| {
        let text = Need::NotFinished { left, points }.to_string();
        let middle = text.strip_prefix("People can read the pull request now, but ");
        let end = ". Go on to finish and push it, or leave the pull request as it is.";
        middle
            .and_then(|text| text.strip_suffix(end))
            .expect("the frame")
            .to_owned()
    };
    let left = LeftOver {
        orders: vec![wish("rename x")],
        done: vec![wish("add y")],
        commit: Some(Sha("a1".into())),
        change: Change::Yes,
        is_incomplete: false,
    };
    assert_eq!(
        named(left.clone(), vec![open_check("lint")]),
        "\"rename x\" and the check \"lint\" aren't done, and \"add y\", the commit \"a1\" and uncommitted changes aren't pushed"
    );
    assert_eq!(
        left.to_string(),
        "Left behind: \"rename x\" isn't done, and \"add y\", the commit \"a1\" and uncommitted changes aren't pushed."
    );
    let others = vec![
        Open::Remark(RemarkId("r".into())),
        Open::Finding(FindingId("f".into())),
        Open::Conflict(Vec::new()),
        Open::Weakened(WeakId("w".into())),
        wish("z"),
    ];
    assert_eq!(
        named(LeftOver::default(), others),
        "a comment of an AI, a finding of our review, a conflict and 2 more aren't done"
    );
    let change = |change| LeftOver {
        change,
        ..LeftOver::default()
    };
    assert_eq!(
        named(change(Change::Yes), Vec::new()),
        "uncommitted changes aren't pushed"
    );
    assert_eq!(
        named(change(Change::Unread), Vec::new()),
        "nobody has looked at the folder since a step was cut short"
    );
    assert_eq!(
        named(change(Change::Theirs), Vec::new()),
        "you still had the folder"
    );
    let incomplete = LeftOver {
        commit: Some(Sha("a1".into())),
        is_incomplete: true,
        ..LeftOver::default()
    };
    assert_eq!(
        incomplete.to_string(),
        "Left behind: the commit \"a1\" isn't pushed, and perhaps more than cruisectl \
         knows, since a part of what it saved can't be read."
    );
    let undone = LeftOver {
        done: vec![Open::Undo {
            id: OrderId(2),
            check: WeakId("w".into()),
        }],
        ..LeftOver::default()
    };
    assert_eq!(
        named(undone, Vec::new()),
        "undoing a weakened check isn't pushed"
    );
    assert_eq!(
        named(LeftOver::default(), Vec::new()),
        "a change isn't pushed"
    );
}

#[test]
fn text_from_outside_can_not_disturb_a_question() {
    let need = Need::GaveUp("a\u{1b}[31m\u{202e}\n\"b\"".into());
    let text = need.to_string();
    assert!(text.contains("\"a[31m 'b'\""), "{text}");
}

#[test]
fn one_point_is_not_many() {
    let need = Need::RoundsUsed(vec![open_check("lint")]);
    assert!(need.to_string().contains("1 point is open"), "{need}");
}

#[test]
fn holds_have_words_too() {
    let weak = |count: usize| {
        let ids = (0..count).map(|id| WeakId(id.to_string()));
        Hold::Weakened(ids.collect()).to_string()
    };
    assert_eq!(Hold::Paused.to_string(), "Paused. Go on when you like.");
    assert_eq!(
        Hold::TakenOver.to_string(),
        "You have taken over. Hand it back when you are done."
    );
    assert_eq!(
        Hold::AskPush.to_string(),
        "Ready to push. Look at the commits, then go on."
    );
    assert!(weak(1).starts_with("1 change may weaken the checks."));
    assert!(weak(2).starts_with("2 changes may weaken the checks."));
    let need = Need::TestsRed;
    assert_eq!(Hold::Needs(need.clone()).to_string(), need.to_string());
}

#[test]
fn every_wait_and_step_has_words() {
    use Why::*;
    for why in [
        Slot,
        UsageLimit,
        ChecksRunning,
        ChecksStarting,
        ChecksDown,
        AiReview,
        OwnReview,
        Answers,
        Unreachable,
        Conflicts,
        Jira,
        OwnData,
        OtherHead,
        StepUnclear,
    ] {
        assert!(!why.to_string().is_empty());
    }
    let rerun = Step::Rerun { run: 7, attempt: 1 };
    assert_eq!(rerun.to_string(), "starting run 7 again");
}

#[test]
fn a_standstill_names_every_order_that_going_on_would_drop() {
    let question = |sign, open: &[Open]| {
        let open = open.to_vec();
        Need::NoProgress { sign, open }.to_string()
    };
    let one = [order(1, "rename x"), open_check("lint")];
    assert_eq!(
        question(Standstill::NothingChanged, &one),
        "The last fix changed no file: 1 point is open, and \"rename x\" still counts as open. \
         Go on without it if that is done or not needed, or tell the agent what to try. What has changed in the folder goes into the pull request, unless you undo it first."
    );
    let many: Vec<Open> = (1..=5).map(|nth| order(nth, &format!("x{nth}"))).collect();
    assert_eq!(
        question(Standstill::OldTree, &many),
        "The folder has older files again: \"x1\", \"x2\", \"x3\", \"x4\" and \"x5\" still \
         count as open. Go on without them if they are done or not needed, or tell the agent what to try. What has changed in the folder goes into the pull request, unless you undo it first."
    );
    let undo = Open::Undo {
        id: OrderId(1),
        check: WeakId("w".into()),
    };
    assert_eq!(
        question(Standstill::Undone, &[undo]),
        "The weakening is undone, so the files are as they were before. \
         Go on to check them again, or tell the agent what to try. What has changed in the folder goes into the pull request, unless you undo it first."
    );
    assert_eq!(
        question(Standstill::MaybeOldTree, &[]),
        "These may be older files, as nobody has seen all that were there. \
         Go on to use them anyway, or drop the work. What has changed in the folder goes into the pull request, unless you undo it first."
    );
}

/// Whoever answers has to know all of it, but reads nothing twice.
#[test]
fn a_question_names_every_text_that_its_words_lack() {
    let failed = |why: &str| {
        let step = Step::Push;
        let why = why.into();
        Hold::Needs(Need::StepFailed { step, why }).unsaid()
    };
    let nothing: [&str; 0] = [];
    assert_eq!(failed("refused"), nothing);
    assert_eq!(failed("the hook says \"no\""), nothing);
    assert_eq!(failed(" "), nothing);
    let long = format!("{} the end", "a reason ".repeat(100));
    assert_eq!(failed(&long), [&*long]);

    let many: Vec<Open> = (1..=9).map(|nth| order(nth, &format!("x{nth}"))).collect();
    let used = Hold::Needs(Need::RoundsUsed(many));
    let said = used.to_string();
    let unsaid = used.unsaid();
    for nth in 1..=9 {
        let text = format!("x{nth}");
        assert!(
            said.contains(&text) != unsaid.contains(&text),
            "{text}: {said}"
        );
    }
    assert_eq!(Hold::Paused.unsaid(), nothing);
}
