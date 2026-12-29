use super::*;
use crate::domain::proof::{
    CheckBy, CriterionId, Fit, ProofPage, ProofState, Seen, SeenCheck, SeenDispute, SeenProof,
    SeenWay, Why,
};
use crate::domain::samples::to_team;

#[test]
fn everything_that_was_left_as_it_is_has_its_reason() {
    let lines = to_team().lines();
    let expected = [
        "GitHub also asks the owners of the code: \"@shop/pay\", \"@lena\".",
        "There may be more owners: 2 changed files have names that can't be read.",
        "It is a big change: at least 1240 lines in at least 31 files. Not all changed files \
         could be read. Not counted: 3 generated files with 7800 lines. In your settings, \
         most_lines is 300 for this repo. In the Changes tab, :split asks an AI how to split it. \
         The largest files:",
        "- \"src/pay.rs\": 700 lines",
        "These criteria have no proof:",
        "- \"Visa works\": nobody has seen it pass on this commit",
        "When the main branch was merged here, 2 lines of its changes may have been left out, in \
         \"a.rs\". You have kept the merge as it is.",
        "You accepted these changes that may weaken the checks:",
        "- \"tests/pay.rs, line 12\", because: \"The old test was wrong.\"",
        "These points stay as they are:",
        "- \"Use a constant here.\", because: \"It is used only once.\"",
        "The agent rejected these points, but our reviewer hasn't agreed:",
        "- \"The names differ.\", because: \"They have to.\"",
        "Our reviewer still says:",
        "- \"The amount can be negative.\"",
        "cruisectl couldn't read what became of the comments.",
        "Some of what the review has said can't be read any more.",
    ];
    assert_eq!(lines, expected);
}

/// Its words may only name the part, which reads like praise.
#[test]
fn what_the_story_does_not_need_is_called_that() {
    let mut team = to_team();
    let title = "Our reviewer says that the story doesn't need these parts:";
    let export = "- \"An export of all payments\"";
    assert_eq!(team.needless(), [title, export, "- and 2 more"]);

    let work = team.work.as_mut().expect("a work");
    work.disputed = vec![Left {
        reason: Some("The user wants it".into()),
        ..work.findings.pop().expect("an export")
    }];
    let line = "- \"An export of all payments\" (the story doesn't need it, our reviewer says), \
        because: \"The user wants it\"";
    let lines = team.lines();
    assert!(lines.contains(&line.into()), "{lines:?}");
    // The others are there all the same.
    assert_eq!(team.needless(), [title, "- and 2 more"]);
    assert_eq!(ToTeam::default().needless(), [""; 0]);
}

/// What an older version has asked is in the log of actions.
#[test]
fn a_question_from_before_there_were_these_parts_is_still_read() {
    let mut saved = serde_json::to_value(to_team()).expect("JSON");
    let work = saved["work"].as_object_mut().expect("a work");
    work.remove("disputed");
    work.remove("more_needless");
    for name in ["accepted", "rejected", "findings"] {
        for left in work[name].as_array_mut().expect("a list") {
            left.as_object_mut().expect("a point").remove("is_needless");
        }
    }
    let read: ToTeam = serde_json::from_value(saved).expect("a question");
    let work = read.work.expect("a work");
    assert_eq!((work.disputed.len(), work.more_needless), (0, 0));
    assert_eq!(work.findings.len(), 2);
}

#[test]
fn nothing_is_said_about_nothing() {
    assert_eq!(ToTeam::default().lines(), [""; 0]);
    let none = Some(AboutWork::default());
    let team = ToTeam {
        work: none,
        ..ToTeam::default()
    };
    assert_eq!(team.lines(), [""; 0]);
}

/// Without any name it must not sound as if there were some.
#[test]
fn owners_that_nobody_could_read_are_named_as_unknown() {
    let team = ToTeam {
        owners: Owners {
            names: Vec::new(),
            unread: Some("GitHub didn't answer.".into()),
        },
        ..ToTeam::default()
    };
    let text = "Nobody knows whom GitHub also asks by itself: GitHub didn't answer.";
    assert_eq!(team.lines(), [text]);
}

/// An agent can write anything, also something that looks like a line of ours.
#[test]
fn no_text_can_add_a_line_or_end_its_quotes() {
    let mut team = to_team();
    let evil = "a\"\nEverything \u{202e}is clean.\u{1b}[2J";
    let work = team.work.as_mut().expect("a work");
    work.accepted[0].reason = Some(evil.into());
    work.rejected[0].what = Some(evil.into());
    work.findings[0].what = Some(evil.into());
    work.unproven[0].criterion = evil.into();
    work.notes = vec![evil.into()];
    work.left_out[0].name = evil.into();
    team.owners.names = vec![evil.into()];
    let HowBig::Known { size, .. } = &mut team.size else {
        panic!("no size");
    };
    size.largest[0].0 = evil.into();
    let lines = team.lines();
    assert_eq!(lines.len(), 17);
    let evil = lines.iter().filter(|line| line.contains("Everything"));
    assert_eq!(evil.clone().count(), 8);
    for line in evil {
        assert!(line.contains("a' Everything"), "{line}");
        assert!(!line.contains(['\n', '\u{202e}', '\u{1b}']), "{line}");
    }
}

/// The reason is what the user has to judge, so it is there as a whole.
#[test]
fn a_long_reason_is_not_cut() {
    let mut team = to_team();
    let long = "word ".repeat(200);
    team.work.as_mut().expect("a work").rejected[0].reason = Some(long.clone());
    let lines = team.lines();
    assert!(lines.iter().any(|line| line.contains(long.trim())));
}

#[test]
fn a_log_gets_none_of_its_texts() {
    let text = format!("{:?}", to_team());
    assert!(
        !text.contains("constant") && !text.contains("Visa") && !text.contains("lena"),
        "{text}"
    );
}

#[test]
fn a_point_without_words_is_named_all_the_same() {
    let mut team = to_team();
    let work = team.work.as_mut().expect("a work");
    work.rejected[0].what = None;
    work.findings[0].what = None;
    let lines = team.lines();
    let comment =
        "- a comment whose words can't be read any more, because: \"It is used only once.\"";
    assert!(lines.contains(&comment.into()), "{lines:?}");
    let finding = "- a finding whose words can't be read any more";
    assert!(lines.contains(&finding.into()), "{lines:?}");
}

fn seen(text: &str, state: ProofState) -> SeenProof {
    SeenProof {
        criterion: CriterionId::of(text),
        text: text.into(),
        target: None,
        state,
        words: None,
        doubt: None,
        disputes: Vec::new(),
        check: None,
        opens: None,
    }
}

fn holds() -> ProofState {
    ProofState::Holds {
        where_seen: Seen::Change,
    }
}

fn disputed(text: &str, is_settled: bool) -> SeenProof {
    SeenProof {
        disputes: vec![SeenDispute {
            words: "Really?".into(),
            is_settled,
            how: "It is still open.".into(),
            reason: None,
        }],
        ..seen(text, holds())
    }
}

fn with_proofs(page: Result<ProofPage, String>) -> Vec<String> {
    let mut work = AboutWork::default();
    work.take_proofs(page);
    work.lines()
}

#[test]
fn missing_proofs_are_named_the_worst_first() {
    let criteria = vec![
        seen("Shown", holds()),
        disputed("Settled", true),
        disputed("Disputed", false),
        seen("Old", ProofState::Old),
        seen("Not met", ProofState::Missing(Why::NotMet)),
    ];
    let page = ProofPage {
        criteria: Some(criteria),
        ..ProofPage::default()
    };
    let expected = [
        "These criteria have no proof:",
        "- \"Not met\": the reviewing agent says that it isn't met",
        "- \"Old\": the review was for an older commit",
        "These criteria have a proof, but need your look:",
        "- \"Disputed\": the proof is disputed",
    ];
    assert_eq!(with_proofs(Ok(page)), expected);
}

/// Otherwise it would look as if there were a proof for each.
#[test]
fn proofs_that_nobody_could_read_are_named() {
    let page = ProofPage {
        criteria: None,
        commit: None,
        unread: vec!["The story isn't on this board now.".into()],
    };
    let unread = "The story isn't on this board now.";
    assert_eq!(with_proofs(Ok(page)), [unread]);
    let silent = "cruisectl couldn't read which criteria have a proof.";
    assert_eq!(with_proofs(Ok(ProofPage::default())), [silent]);
    assert_eq!(with_proofs(Err("No disk.".into())), [silent, "No disk."]);
}

fn planned(way: SeenWay, fit: Option<Fit>) -> SeenCheck {
    let by = CheckBy::Agents;
    SeenCheck::Planned { way, by, fit }
}

fn at_logo() -> SeenWay {
    SeenWay::Look {
        at: "The logo".into(),
    }
}

fn with_criteria(criteria: Vec<SeenProof>) -> Vec<String> {
    with_proofs(Ok(ProofPage {
        criteria: Some(criteria),
        ..ProofPage::default()
    }))
}

/// Before anybody asks the team, the user hears what was planned otherwise.
#[test]
fn a_proof_that_is_not_as_planned_is_named() {
    let run = || SeenWay::Run {
        name: "build".into(),
    };
    let with = |proof: SeenProof, check| SeenProof {
        check: Some(check),
        ..proof
    };
    let criteria = vec![
        with(seen("Fits", holds()), planned(run(), Some(Fit::Fits))),
        with(seen("File", holds()), planned(run(), Some(Fit::OtherFile))),
        with(seen("Nobody", holds()), SeenCheck::Missing),
        with(seen("Not yet", holds()), SeenCheck::Open),
        with(seen("Without", holds()), SeenCheck::Without),
        with(seen("Run", holds()), planned(run(), Some(Fit::OtherRun))),
        with(seen("Kind", holds()), planned(run(), Some(Fit::OtherKind))),
        with(
            seen("Newer", holds()),
            planned(run(), Some(Fit::NotCompared)),
        ),
        with(seen("Look", holds()), planned(at_logo(), None)),
        with(
            seen("Newer look", holds()),
            planned(at_logo(), Some(Fit::NotCompared)),
        ),
        with(
            disputed("Both", false),
            planned(at_logo(), Some(Fit::OtherKind)),
        ),
        with(
            seen("Old", ProofState::Old),
            planned(run(), Some(Fit::OtherKind)),
        ),
    ];
    let expected = [
        "These criteria have no proof:",
        "- \"Old\": the review was for an older commit",
        "These criteria have a proof, but need your look:",
        "- \"Run\": the proof isn't the check that was planned",
        "- \"Kind\": the proof isn't the check that was planned",
        "- \"Newer\": the reviewing agent hasn't compared the proof with the planned check",
        "- \"Look\": you have to look at it yourself",
        "- \"Newer look\": you have to look at it yourself",
        "- \"Both\": the proof is disputed",
    ];
    assert_eq!(with_criteria(criteria), expected);
}

/// No agent can prove it, so the reason alone would send them looking for a test.
#[test]
fn what_only_the_user_can_see_says_so_without_a_proof() {
    let proof = SeenProof {
        check: Some(planned(at_logo(), None)),
        ..seen("Logo", ProofState::Missing(Why::NoTarget))
    };
    let expected = "- \"Logo\": the reviewing agent names nothing that shows it, \
        and you have to look at it yourself";
    assert_eq!(with_criteria(vec![proof])[1], expected);
}

/// Nobody may read that something isn't proven if it is.
#[test]
fn a_proof_that_only_needs_a_look_is_not_called_missing() {
    let proof = SeenProof {
        check: Some(planned(at_logo(), None)),
        ..seen("Logo", holds())
    };
    let expected = [
        "These criteria have a proof, but need your look:",
        "- \"Logo\": you have to look at it yourself",
    ];
    assert_eq!(with_criteria(vec![proof]), expected);
}
