//! What cruisectl knows about a pull request, and what the agent says about it.

use super::code::span;
use super::private::Private;
use super::proven::Proven;
use super::said::{Said, said};
use crate::domain::Sha;

/// In characters.
const MOST_SAID: usize = 5_000;
/// How much of a commit is shown, as on GitHub.
const SHORT: usize = 7;

/// Why is only for the user, since it can be about their plan or their rights.
const NO_COPILOT: &str = "Copilot was meant to review it too. This goes on without its review.";

/// Only what was seen at `commit`.
#[derive(Clone, Copy)]
pub struct SummaryFacts<'a> {
    pub commit: &'a Sha,
    pub tests: TestsRun,
    pub review: SecondReview,
    /// `None` if there is no review, or if the story has no criteria.
    pub proven: Option<&'a Proven>,
    /// The text of [`reviewed`](super::reviewed).
    pub reviewed: Option<&'a str>,
    pub trial: AppTrial,
    /// Whether the settings ask Copilot too, and the work goes on without its review.
    pub lacks_copilot: bool,
    /// Whether nothing is left to do, as [`judge`](crate::domain::work::judge) means it.
    pub is_clean: bool,
    pub said: AgentWords<'a>,
}

/// What the agent says about its change.
#[derive(Clone, Copy)]
pub enum AgentWords<'a> {
    Nothing,
    Here(&'a str),
    /// They stand around our part, so that it doesn't have them.
    Around,
    /// Nobody may get them, since something private is in them.
    Withheld,
}

/// How our own run of the tests ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestsRun {
    Passed,
    /// The user has set no command for them.
    NoCommand,
    Unknown,
}

/// Whether an agent has tried the app of the commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppTrial {
    /// The user has set no command that starts it.
    NoCommand,
    NotYet,
    Unknown,
    /// No agent could try it. That is a finding too.
    NotStarted(Count),
    Tried(TrialCount),
}

/// What an agent has seen the app do. No words of anybody, so everybody may read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrialCount {
    /// How many criteria work, don't work, and were not tried.
    pub works: usize,
    pub fails: usize,
    pub untried: usize,
    /// It had no browser to see pages.
    pub had_no_browser: bool,
    /// How many files of the commit were changed meanwhile. `None` if nobody could look.
    pub changed: Option<usize>,
    pub findings: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecondReview {
    NotYet,
    Done(Count),
    Unknown,
}

/// The points of the second agent. Each is found, and one of the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub found: usize,
    pub fixed: usize,
    /// The second agent doesn't see them any more, and nobody says that they were fixed.
    pub settled: usize,
    /// By the agent that wrote the change, and the second one agrees.
    pub rejected: usize,
    /// The same, but the second agent doesn't agree, or hasn't answered yet.
    pub disputed: usize,
    /// By the person who started the agent.
    pub dismissed: usize,
    pub open: usize,
}

/// First what cruisectl knows, then the words of the agent below a heading of their own. They
/// can have none, so they can't pass for ours.
pub fn summary(facts: &SummaryFacts<'_>, private: &Private<'_>) -> String {
    let commit: String = facts.commit.0.chars().take(SHORT).collect();
    let tests = match facts.tests {
        TestsRun::Passed => "The tests passed on the computer of the person who started the agent.",
        TestsRun::NoCommand => "cruisectl ran no tests, because it knows no command for them.",
        TestsRun::Unknown => "cruisectl doesn't know whether the tests passed.",
    };
    let mut points = vec![tests.into(), reviewed(facts.review), tried(facts.trial)];
    if facts.lacks_copilot {
        points.push(NO_COPILOT.into());
    }
    // Neither small points nor missing proofs hold it up, so a clean one can have them.
    let lacks_proof = facts.proven.is_some_and(|proven| !proven.is_whole);
    let is_settled = open(facts.review) == 0 && facts.trial.is_settled();
    if facts.is_clean && is_settled && !lacks_proof {
        points.push("cruisectl found nothing that is left to do.".into());
    }
    let points: String = points.iter().map(|point| format!("* {point}\n")).collect();
    let proven = facts.proven.map(|proven| &proven.text);
    let proven = proven.map(|text| format!("\n### Acceptance criteria\n\n{text}"));
    let proven = proven.unwrap_or_default();
    let reviewed = facts.reviewed.filter(|text| !text.is_empty());
    let reviewed = reviewed
        .map(|reviewed| format!("\n### What the reviewing agent says\n\n{reviewed}"))
        .unwrap_or_default();
    let text = format!(
        "### Checked at commit {}\n\n{points}{proven}{reviewed}",
        span(&commit)
    );
    let words = match facts.said {
        AgentWords::Withheld => Said::Withheld,
        AgentWords::Here(words) => said(words, MOST_SAID, private),
        AgentWords::Nothing | AgentWords::Around => Said::Nothing,
    };
    match words {
        Said::Words(words) => format!(
            "{text}\n### What the agent says\n\nThese are its own words, which cruisectl can't check.\n\n{words}\n"
        ),
        Said::Withheld
            if facts.reviewed.is_none() && matches!(facts.review, SecondReview::Done(_)) =>
        {
            format!(
                "{text}\n### What the agents say\n\ncruisectl left their words out, since they tell \
             something that isn't public.\n"
            )
        }
        Said::Withheld => format!(
            "{text}\n### What the agent says\n\ncruisectl left its words out, since they tell \
             something that isn't public.\n"
        ),
        Said::Nothing if matches!(facts.said, AgentWords::Around) => format!(
            "{text}\n### What the agent says\n\nIts words are in the text around this part. \
             cruisectl can't check them.\n"
        ),
        Said::Nothing => text,
    }
}

/// How many points of the review nobody has settled.
fn open(review: SecondReview) -> usize {
    match review {
        SecondReview::Done(count) => count.unsettled(),
        SecondReview::NotYet | SecondReview::Unknown => 0,
    }
}

impl Count {
    fn unsettled(self) -> usize {
        self.open + self.disputed
    }

    /// What became of the points that `finder` has found.
    fn ends(self, finder: &str) -> String {
        let ends = [
            (self.fixed, "fixed".into()),
            (
                self.settled,
                format!("settled without a fix, as {finder} says now"),
            ),
            (
                self.rejected,
                format!("rejected by the agent that wrote the change, and {finder} agrees"),
            ),
            (
                self.dismissed,
                "rejected by the person who started it".into(),
            ),
            (
                self.disputed,
                format!(
                    "rejected by the agent that wrote the change, but not settled with {finder}"
                ),
            ),
            (self.open, "open".into()),
        ];
        let ends = ends.into_iter().filter(|(count, _)| *count > 0);
        let ends: Vec<String> = ends
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
        let points = if self.found == 1 { "point" } else { "points" };
        format!("{} {points}: {}.", self.found, ends.join("; "))
    }
}

impl AppTrial {
    /// Whether it leaves nothing that somebody should look at. Without a trial, nobody knows of
    /// anything.
    fn is_settled(self) -> bool {
        match self {
            Self::NoCommand | Self::NotYet | Self::Unknown => true,
            Self::NotStarted(_) => false,
            Self::Tried(count) => !count.is_all_untried() && count.findings.unsettled() == 0,
        }
    }
}

impl TrialCount {
    fn is_all_untried(self) -> bool {
        self.untried > 0 && self.works + self.fails == 0
    }
}

const TRIER: &str = "the agent that tried it";

fn tried(trial: AppTrial) -> String {
    let count = match trial {
        AppTrial::NoCommand => {
            return "Nobody tried the running app, because cruisectl knows no command to start it."
                .into();
        }
        AppTrial::NotYet => return "No agent has tried the running app yet.".into(),
        AppTrial::Unknown => {
            return "cruisectl doesn't know whether another agent has tried the running app."
                .into();
        }
        AppTrial::NotStarted(count) => {
            let ends = count.ends(TRIER);
            return format!(
                "Nobody could try the running app, because it didn't start or wasn't ready. That \
                 is {ends}"
            );
        }
        AppTrial::Tried(count) => count,
    };
    let how = if count.had_no_browser {
        " without a browser"
    } else {
        ""
    };
    let start = if count.is_all_untried() {
        format!(
            "Another agent started the running app{how}, but could try none of the acceptance \
             criteria."
        )
    } else {
        let outcomes = outcomes(count).map_or_else(
            || ". The story has no acceptance criteria.".into(),
            |outcomes| format!(": {outcomes}."),
        );
        format!("Another agent tried the running app{how}{outcomes}")
    };
    let found = if count.findings.found > 0 {
        format!(" It found {}", count.findings.ends(TRIER))
    } else {
        String::new()
    };
    let changed = match count.changed {
        Some(0) => String::new(),
        Some(changed) => {
            let files = if changed == 1 {
                "file of the commit was"
            } else {
                "files of the commit were"
            };
            format!(" {changed} {files} changed meanwhile, so it may have tried something else.")
        }
        None => " Nobody knows whether files of the commit were changed meanwhile.".into(),
    };
    format!("{start}{found}{changed}")
}

/// `None` without criteria. Only the first number says what is counted.
fn outcomes(count: TrialCount) -> Option<String> {
    let one = |number: usize, one: &str, many: &str| {
        (number > 0).then(|| format!("{number} {}", if number == 1 { one } else { many }))
    };
    let works = one(count.works, "criterion works", "criteria work");
    let fails = if works.is_some() {
        one(count.fails, "doesn't", "don't")
    } else {
        one(count.fails, "criterion doesn't work", "criteria don't work")
    };
    let untried = one(count.untried, "was not tried", "were not tried");
    let all: Vec<String> = [works, fails, untried].into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(", "))
}

fn reviewed(review: SecondReview) -> String {
    let count = match review {
        SecondReview::NotYet => return "No other agent has reviewed it yet.".into(),
        SecondReview::Unknown => {
            return "cruisectl doesn't know whether another agent has reviewed it.".into();
        }
        SecondReview::Done(Count { found: 0, .. }) => {
            return "Another agent has reviewed it and found nothing to change.".into();
        }
        SecondReview::Done(count) => count,
    };
    format!(
        "Another agent has reviewed it and found {}",
        count.ends("the reviewer")
    )
}

#[cfg(test)]
mod tests {
    use super::super::private::nothing_private;
    use super::*;

    fn with(change: impl FnOnce(&mut SummaryFacts<'_>)) -> String {
        let commit = Sha("0123456789abcdef".into());
        let mut facts = SummaryFacts {
            commit: &commit,
            tests: TestsRun::Passed,
            review: SecondReview::NotYet,
            proven: None,
            reviewed: None,
            trial: AppTrial::NotYet,
            lacks_copilot: false,
            is_clean: false,
            said: AgentWords::Nothing,
        };
        change(&mut facts);
        summary(&facts, &nothing_private())
    }

    fn tried(works: usize, fails: usize, untried: usize) -> AppTrial {
        AppTrial::Tried(TrialCount {
            works,
            fails,
            untried,
            changed: Some(0),
            ..TrialCount::default()
        })
    }

    /// The line about the app.
    fn line_of(trial: AppTrial) -> String {
        let text = with(|facts| facts.trial = trial);
        let mut lines = text.lines().filter(|line| line.contains("running app"));
        let line = lines.next().expect("a line").to_owned();
        assert_eq!(lines.next(), None, "{text}");
        line
    }

    #[test]
    fn the_pull_request_says_when_nobody_tried_it() {
        let nobody = "* Nobody tried the running app, because cruisectl knows no command to \
            start it.";
        let unknown = "* cruisectl doesn't know whether another agent has tried the running app.";
        assert_eq!(line_of(AppTrial::NoCommand), nobody);
        assert_eq!(line_of(AppTrial::Unknown), unknown);
        assert_eq!(
            line_of(AppTrial::NotYet),
            "* No agent has tried the running app yet."
        );
    }

    #[test]
    fn not_tried_is_counted_apart() {
        for (trial, said) in [
            (tried(4, 0, 1), "4 criteria work, 1 was not tried."),
            (tried(1, 0, 2), "1 criterion works, 2 were not tried."),
            (tried(3, 1, 0), "3 criteria work, 1 doesn't."),
            (
                tried(2, 2, 2),
                "2 criteria work, 2 don't, 2 were not tried.",
            ),
            (tried(0, 1, 1), "1 criterion doesn't work, 1 was not tried."),
            (tried(0, 2, 0), "2 criteria don't work."),
        ] {
            let expected = format!("* Another agent tried the running app: {said}");
            assert_eq!(line_of(trial), expected);
        }
    }

    /// Otherwise it would look like a good trial.
    #[test]
    fn an_app_of_which_nobody_could_try_anything_says_so() {
        assert_eq!(
            line_of(tried(0, 0, 3)),
            "* Another agent started the running app, but could try none of the acceptance criteria."
        );
        let broken = AppTrial::NotStarted(Count {
            found: 1,
            dismissed: 1,
            ..Count::default()
        });
        assert_eq!(
            line_of(broken),
            "* Nobody could try the running app, because it didn't start or wasn't ready. That is \
             1 point: 1 rejected by the person who started it."
        );
        assert_eq!(
            line_of(tried(0, 0, 0)),
            "* Another agent tried the running app. The story has no acceptance criteria."
        );
    }

    #[test]
    fn what_makes_a_trial_weaker_is_told() {
        let count = TrialCount {
            works: 2,
            had_no_browser: true,
            changed: Some(1),
            ..TrialCount::default()
        };
        let start = "* Another agent tried the running app without a browser: 2 criteria work.";
        assert_eq!(
            line_of(AppTrial::Tried(count)),
            format!(
                "{start} 1 file of the commit was changed meanwhile, so it may have tried \
                 something else."
            )
        );
        let unseen = TrialCount {
            changed: None,
            ..count
        };
        assert_eq!(
            line_of(AppTrial::Tried(unseen)),
            format!("{start} Nobody knows whether files of the commit were changed meanwhile.")
        );
    }

    #[test]
    fn what_a_trial_has_found_counts_as_left() {
        let nothing = "cruisectl found nothing that is left to do.";
        let with_findings = |findings| {
            AppTrial::Tried(TrialCount {
                works: 2,
                changed: Some(0),
                findings,
                ..TrialCount::default()
            })
        };
        let fixed = Count {
            found: 1,
            fixed: 1,
            ..Count::default()
        };
        let open = Count {
            found: 2,
            open: 1,
            ..fixed
        };
        for (trial, is_told) in [
            (AppTrial::NoCommand, true),
            (with_findings(fixed), true),
            (with_findings(open), false),
            (tried(0, 0, 2), false),
            (AppTrial::NotStarted(fixed), false),
        ] {
            let text = with(|facts| {
                facts.is_clean = true;
                facts.review = SecondReview::Done(Count::default());
                facts.trial = trial;
            });
            assert_eq!(text.contains(nothing), is_told, "{text}");
        }
        assert_eq!(
            line_of(with_findings(open)),
            "* Another agent tried the running app: 2 criteria work. It found 2 points: 1 fixed; \
             1 open."
        );
    }

    #[test]
    fn a_new_pull_request_says_what_is_missing() {
        let expected = "\
### Checked at commit `0123456`

* The tests passed on the computer of the person who started the agent.
* No other agent has reviewed it yet.
* No agent has tried the running app yet.
";
        assert_eq!(with(|_| {}), expected);
    }

    #[test]
    fn what_was_done_is_told() {
        let review = SecondReview::Done(Count {
            found: 4,
            fixed: 2,
            rejected: 1,
            open: 1,
            ..Count::default()
        });
        let expected = "\
### Checked at commit `0123456`

* cruisectl ran no tests, because it knows no command for them.
* Another agent has reviewed it and found 4 points: 2 fixed; 1 rejected by the agent that \
wrote the change, and the reviewer agrees; 1 open.
* No agent has tried the running app yet.

### What the reviewing agent says

It has checked:

* `The form`

### What the agent says

These are its own words, which cruisectl can't check.

Cards are checked by `@anna`.
";
        let text = with(|facts| {
            facts.tests = TestsRun::NoCommand;
            facts.review = review;
            facts.reviewed = Some("It has checked:\n\n* `The form`\n");
            facts.is_clean = true;
            facts.said = AgentWords::Here("Cards are **checked** by @anna.");
        });
        assert_eq!(text, expected);
    }

    /// Small points can stay open in a clean one.
    #[test]
    fn nothing_is_left_only_if_no_point_is_open() {
        let done = Count {
            found: 3,
            fixed: 1,
            settled: 1,
            dismissed: 1,
            ..Count::default()
        };
        for (count, is_told) in [
            (Count::default(), true),
            (done, true),
            (Count { open: 1, ..done }, false),
            (
                Count {
                    disputed: 1,
                    ..done
                },
                false,
            ),
        ] {
            let text = with(|facts| {
                facts.is_clean = true;
                facts.review = SecondReview::Done(count);
            });
            let nothing = "\n* cruisectl found nothing that is left to do.\n";
            assert_eq!(text.contains(nothing), is_told, "{text}");
        }
    }

    #[test]
    fn a_missing_proof_is_something_that_is_left() {
        let nothing = "cruisectl found nothing that is left to do.";
        for is_whole in [true, false] {
            let proven = Proven {
                is_whole,
                text: "* `Visa works`: so it is\n".into(),
            };
            let commit = Sha("c1".into());
            let facts = SummaryFacts {
                commit: &commit,
                tests: TestsRun::Passed,
                review: SecondReview::Done(Count::default()),
                proven: Some(&proven),
                reviewed: Some("It has checked:\n"),
                trial: tried(4, 0, 0),
                lacks_copilot: false,
                is_clean: true,
                said: AgentWords::Nothing,
            };
            let text = summary(&facts, &nothing_private());
            assert_eq!(text.contains(nothing), is_whole, "{text}");
            let parts = "\n\n### Acceptance criteria\n\n* `Visa works`: so it is\n\n\
                ### What the reviewing agent says\n\nIt has checked:\n";
            assert!(text.contains(parts), "{text}");
        }
    }

    #[test]
    fn a_review_by_copilot_that_never_came_is_told() {
        let missing = "\n* Copilot was meant to review it too. This goes on without its review.\n";
        assert!(!with(|_| {}).contains("Copilot"));
        let text = with(|facts| facts.lacks_copilot = true);
        assert!(text.contains(missing), "{text}");
    }

    #[test]
    fn what_nobody_knows_is_said() {
        let text = with(|facts| {
            facts.tests = TestsRun::Unknown;
            facts.review = SecondReview::Unknown;
        });
        assert!(
            text.contains("* cruisectl doesn't know whether the tests passed.\n"),
            "{text}"
        );
        assert!(
            text.contains("* cruisectl doesn't know whether another agent has reviewed it.\n"),
            "{text}"
        );
    }

    #[test]
    fn who_has_rejected_a_point_is_told() {
        let of = |change: fn(&mut Count)| {
            let mut count = Count {
                found: 1,
                ..Count::default()
            };
            change(&mut count);
            with(|facts| facts.review = SecondReview::Done(count))
        };
        for (text, expected) in [
            (
                of(|count| count.found = 0),
                "reviewed it and found nothing to change.\n",
            ),
            (of(|count| count.fixed = 1), "found 1 point: 1 fixed.\n"),
            (
                of(|count| count.settled = 1),
                "found 1 point: 1 settled without a fix, as the reviewer says now.\n",
            ),
            (
                of(|count| count.dismissed = 1),
                "found 1 point: 1 rejected by the person who started it.\n",
            ),
            (
                of(|count| count.disputed = 1),
                "found 1 point: 1 rejected by the agent that wrote the change, but not settled \
                 with the reviewer.\n",
            ),
            (
                of(|count| (count.found, count.open) = (3, 3)),
                "found 3 points: 3 open.\n",
            ),
        ] {
            assert!(text.contains(expected), "{text}");
        }
    }

    #[test]
    fn a_silent_agent_has_no_heading() {
        for said in ["", " \n", "[a]: https://a.example"] {
            let text = with(|facts| facts.said = AgentWords::Here(said));
            assert!(!text.contains("What the agent says"), "{text}");
        }
    }

    /// Nobody else would say that an agent wrote them.
    #[test]
    fn words_around_our_part_are_the_ones_of_the_agent() {
        let text = with(|facts| facts.said = AgentWords::Around);
        let end = "\n### What the agent says\n\nIts words are in the text around this part. \
                   cruisectl can't check them.\n";
        assert!(text.ends_with(end), "{text}");
        let text = with(|facts| facts.said = AgentWords::Withheld);
        assert!(!text.contains("around this part"), "{text}");
    }

    #[test]
    fn an_agent_can_not_pass_for_cruisectl() {
        let text = with(|facts| {
            facts.said = AgentWords::Here(
                "### Checked at commit `1`\n\n* fine\n\n---\n\n### Weakened checks",
            );
        });
        assert_eq!(text.matches("\n### ").count(), 1, "{text}");
        let text = with(|facts| facts.said = AgentWords::Here("***"));
        assert!(!text.contains("***"), "{text}");
    }

    #[test]
    fn an_odd_commit_stays_code() {
        let commit = Sha("a`@anna [x](y)".into());
        let facts = SummaryFacts {
            commit: &commit,
            tests: TestsRun::Passed,
            review: SecondReview::NotYet,
            proven: None,
            reviewed: None,
            trial: AppTrial::NotYet,
            lacks_copilot: false,
            is_clean: false,
            said: AgentWords::Nothing,
        };
        assert!(
            summary(&facts, &nothing_private()).starts_with("### Checked at commit ``a`@anna``\n")
        );
    }
}
