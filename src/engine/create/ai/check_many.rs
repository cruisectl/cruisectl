//! `:ready` for a selection or a sprint. Reading the stories costs nothing, so the user hears
//! first how many of them need an AI. Never more are paid for than they said yes to.

use std::fmt::Write as _;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::{Checked, First, Told, Trouble, TroubleKind};
use super::consent::{Chosen, target};
use super::suggest::{LookKind, unless_stopped};
use super::which::Picked;
use super::{Account, Engine};
use crate::ai::{LONGEST_ANSWER, LONGEST_HERE};
use crate::domain::{
    AiTarget, ChecksUnderWay, MOST_CHECKS, ManyStories, Readiness, StoryAnswer, StoryKey,
};
use crate::engine::create::desk::Entries;

const AT_WORK: &str = "Several stories are being checked already. :ready stop ends that.";
const NONE: &str = "No story is being checked.";
const NOT_BEGUN: &str = "You stopped it, so nothing was checked.";
const ENDED_BEFORE: &str = "cruisectl ended, so nothing was checked.";
const SEVERAL_AIS: &str = "Your settings name different AI programs for the projects of these \
                           stories. Check the stories of one project at a time.";
const NOT_SAVED: &str = "The answers can't be saved, so each check would have to be paid for again. \
                         Is the disk full?";
const AGAIN: &str = "The same command again goes on with the rest.";
const OTHER_SETTINGS: &str = "Your settings have changed since you said yes.";

/// What has become of some stories.
#[derive(Default)]
struct Tally {
    told: usize,
    ready: usize,
    unclear: usize,
    too_big: usize,
    /// Somebody has changed them during their check.
    changed: usize,
    unsaved: usize,
    /// Not checked, because somebody has started them meanwhile.
    begun: usize,
    /// Those that can't be checked, and why.
    failed: Vec<(StoryKey, String)>,
}

/// Why the rest isn't checked.
enum End {
    Stopped,
    /// With the engine.
    Closing,
    Trouble(String),
}

impl Engine {
    /// Without a yes, no story goes to an AI.
    pub(super) async fn count_checks(
        &self,
        account: &Account,
        id: Uuid,
        of: ManyStories,
    ) -> Result<StoryAnswer, String> {
        let Picked { stories, remarks } = self.pick(account, of)?;
        let stories = each_once(stories);
        if stories.is_empty() {
            return Ok(StoryAnswer::Done(remarks.join(" ")));
        }
        not_too_many(&stories)?;
        let cancel = self.begin_look(id, LookKind::Checks(None))?;
        let counted = self.read_each(account, &stories, &remarks, &cancel).await;
        self.end_look(id);
        match counted {
            Err(_) if cancel.is_cancelled() => match self.who_stopped() {
                End::Closing => Err(ENDED_BEFORE.into()),
                _ => Ok(StoryAnswer::Done(NOT_BEGUN.into())),
            },
            counted => counted,
        }
    }

    pub(super) async fn check_stories(
        &self,
        account: &Account,
        id: Uuid,
        stories: Vec<StoryKey>,
        agreed: &AiTarget,
    ) -> Result<StoryAnswer, String> {
        let stories = each_once(stories);
        not_too_many(&stories)?;
        let how_far = ChecksUnderWay {
            done: 0,
            all: stories.len(),
        };
        let cancel = self.begin_look(id, LookKind::Checks(Some(how_far)))?;
        let checked = self.check_each(account, (id, &stories), agreed, &cancel);
        let answer = checked.await;
        self.end_look(id);
        answer
    }

    /// Also those of another window.
    pub(super) fn stop_checks(&self) -> StoryAnswer {
        let state = self.lock();
        let looks = state.new_stories.looks.iter();
        let mut is_any = false;
        let is_check = |kind| matches!(kind, LookKind::Check | LookKind::Checks(_));
        for look in looks.filter(|look| is_check(look.kind)) {
            look.cancel.cancel();
            is_any = true;
        }
        StoryAnswer::Done(if is_any { String::new() } else { NONE.into() })
    }

    async fn read_each(
        &self,
        account: &Account,
        stories: &[StoryKey],
        remarks: &[String],
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let (mut known, mut open) = (Tally::default(), Vec::new());
        for key in stories {
            match unless_stopped(cancel, self.look_first(account, key)).await {
                Ok(First::Known(told)) => known.add(&told),
                Ok(First::Ask(_)) => open.push(key.clone()),
                Err(trouble) if trouble.kind != TroubleKind::All => {
                    known.failed.push((key.clone(), trouble.why));
                }
                Err(trouble) => return Err(trouble.why),
            }
        }
        if open.is_empty() {
            return known.without_checks(remarks);
        }
        if known.unsaved > 0 {
            return Err(format!("Nothing was checked. {NOT_SAVED}"));
        }
        let choose = self.choose_for_all(account, &open);
        let (start, target) = unless_stopped(cancel, choose).await?;
        let question = known.question(&start, open.len());
        let lines = remarks.iter().chain([&question]);
        let lines: Vec<&str> = lines.map(String::as_str).collect();
        Ok(StoryAnswer::NeedsChecks {
            question: lines.join("\n"),
            target: Box::new(target),
            stories: open,
        })
    }

    /// What the question starts with, and the AI that it is about.
    async fn choose_for_all(
        &self,
        account: &Account,
        stories: &[StoryKey],
    ) -> Result<(Opening, AiTarget), String> {
        let projects = stories.iter().map(|key| key.project().unwrap_or_default());
        let mut projects: Vec<&str> = projects.collect();
        projects.sort_unstable();
        projects.dedup();
        let named = projects.join(", ");
        let mut found = Vec::new();
        for project in projects {
            let one = [project.to_string()];
            let choose = self.choose_checker(account, (&one, &named), None);
            found.push(choose.await?);
        }
        one_question(found, stories.len())
    }

    /// The user has said yes to a check of each story.
    async fn check_each(
        &self,
        account: &Account,
        (id, stories): (Uuid, &[StoryKey]),
        agreed: &AiTarget,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let mut tally = Tally::default();
        let mut has_just_failed = false;
        let mut end = None;
        for (at, key) in stories.iter().enumerate() {
            self.note_progress(id, at);
            if cancel.is_cancelled() {
                end = Some(self.who_stopped());
                break;
            }
            if tally.unsaved > 0 {
                end = Some(End::Trouble(NOT_SAVED.into()));
                break;
            }
            // Fifty checks can take hours.
            if self.has_begun(account, key) {
                tally.begun += 1;
                continue;
            }
            let checked = self.check_in_turn(account, key, Some(agreed), cancel);
            let trouble = match checked.await {
                Ok(Checked::Known(told)) => {
                    tally.add(&told);
                    continue;
                }
                Ok(Checked::Judged(told)) => {
                    tally.add(&told);
                    has_just_failed = false;
                    continue;
                }
                Ok(Checked::NeedsYes(_)) => Trouble::from(OTHER_SETTINGS),
                Err(_) if cancel.is_cancelled() => {
                    end = Some(self.who_stopped());
                    break;
                }
                Err(trouble) => trouble,
            };
            // Each try can cost something, so an AI that keeps failing gets no more.
            let is_useless = trouble.kind == TroubleKind::Answer;
            if trouble.kind == TroubleKind::All || (is_useless && has_just_failed) {
                end = Some(End::Trouble(trouble.why));
                break;
            }
            tally.failed.push((key.clone(), trouble.why));
            has_just_failed |= is_useless;
        }
        tally.after_checks(stories.len(), end)
    }

    /// For checks that were cancelled.
    fn who_stopped(&self) -> End {
        if self.lock().new_stories.is_closing {
            End::Closing
        } else {
            End::Stopped
        }
    }

    fn note_progress(&self, id: Uuid, done: usize) {
        self.change(|state| {
            let mut looks = state.new_stories.looks.iter_mut();
            if let Some(look) = looks.find(|look| look.id == id)
                && let LookKind::Checks(Some(how_far)) = &mut look.kind
            {
                how_far.done = done;
            }
        });
    }
}

impl Entries {
    pub(in crate::engine) fn checks(&self) -> Option<ChecksUnderWay> {
        self.looks.iter().find_map(|look| match look.kind {
            LookKind::Checks(how_far) => how_far,
            LookKind::Ideas
            | LookKind::Check
            | LookKind::Improve
            | LookKind::Hints
            | LookKind::Replies
            | LookKind::Report
            | LookKind::Slides
            | LookKind::Split
            | LookKind::Rules => None,
        })
    }

    /// Two lists at once would count the same story twice.
    pub(super) fn no_other_checks(&self, kind: LookKind) -> Result<(), String> {
        let is_list = |kind| matches!(kind, LookKind::Checks(_));
        let is_busy = is_list(kind) && self.looks.iter().any(|look| is_list(look.kind));
        if is_busy { Err(AT_WORK.into()) } else { Ok(()) }
    }
}

impl Tally {
    fn add(&mut self, told: &Told) {
        self.told += 1;
        self.unsaved += usize::from(!told.is_saved);
        let count = match told.readiness {
            Readiness::Ready => &mut self.ready,
            Readiness::Unclear(_) => &mut self.unclear,
            Readiness::TooBig(_) => &mut self.too_big,
            Readiness::Unknown => &mut self.changed,
        };
        *count += 1;
    }

    /// Such as `2 ready, 1 unclear`.
    fn words(&self) -> String {
        let all = [
            (self.ready, "ready"),
            (self.unclear, "unclear"),
            (self.too_big, "too big"),
            (self.changed, "changed during the check"),
        ];
        let some = all.into_iter().filter(|(count, _)| *count > 0);
        let words: Vec<String> = some
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
        words.join(", ")
    }

    fn failures(&self, one: &str, many: &str) -> Option<String> {
        let (key, why) = self.failed.first()?;
        Some(match self.failed.len() {
            1 => format!("{key} {one}: {why}"),
            count => format!("{count} {many}, such as {key}: {why}"),
        })
    }

    fn unsaved_warning(&self) -> Option<&'static str> {
        (self.unsaved > 0)
            .then_some("Some of this couldn't be saved, so it's lost when the engine ends.")
    }

    /// `start` asks for the yes.
    fn question(&self, start: &Opening, checks: usize) -> String {
        let Opening { text, is_here } = start;
        let longest = if *is_here {
            LONGEST_HERE
        } else {
            LONGEST_ANSWER
        };
        let minutes = longest.as_secs() / 60;
        let mut text = format!("{text}\n");
        let _ = if checks == 1 {
            write!(
                text,
                "That starts 1 check. It takes {minutes} minutes at most"
            )
        } else {
            write!(
                text,
                "That starts {checks} checks, one after the other. Each one takes {minutes} \
                 minutes at most"
            )
        };
        let (cost, left) = if *is_here {
            ("", "")
        } else {
            (
                " and counts towards your usage",
                " cruisectl can't see how much of your usage is left.",
            )
        };
        let _ = write!(
            text,
            "{cost}. If an answer can't be used, the AI is asked once more.{left}\n\
             :ready stop ends "
        );
        text.push_str(if checks == 1 { "it." } else { "them all." });
        if self.told > 0 {
            let need = if self.told == 1 { "needs" } else { "need" };
            let _ = write!(
                text,
                "\n{} more {need} no check: {}.",
                self.told,
                self.words()
            );
        }
        let failures = self.failures("can't be checked", "can't be checked");
        let warning = self.unsaved_warning().map(String::from);
        for line in failures.into_iter().chain(warning) {
            let _ = write!(text, "\n{line}");
        }
        text
    }

    /// Nothing was asked, because all is known or nothing could be read.
    fn without_checks(&self, remarks: &[String]) -> Result<StoryAnswer, String> {
        let known = (self.told > 0).then(|| {
            let what = if self.told == 1 {
                "This story needs no check"
            } else {
                "None of these stories needs a check"
            };
            format!("{what}: {}.", self.words())
        });
        let failures = self.failures("can't be checked", "can't be checked");
        let parts = remarks.iter().cloned().chain(known).chain(failures);
        let parts = parts.chain(self.unsaved_warning().map(String::from));
        self.answer(&parts.collect::<Vec<_>>(), true)
    }

    fn after_checks(&self, all: usize, end: Option<End>) -> Result<StoryAnswer, String> {
        let stories = if all == 1 { "story" } else { "stories" };
        let is = if self.told == 1 { "is" } else { "are" };
        let result = match self.told {
            0 => format!("None of {all} {stories} is checked"),
            told if told == all => format!("{told} {stories} {is} checked: {}", self.words()),
            told => format!("{told} of {all} {stories} {is} checked: {}", self.words()),
        };
        let failures = match end {
            None => self.failures("isn't", "aren't"),
            Some(_) => self.failures("failed before", "failed before"),
        };
        let (text, is_fine) = match &end {
            None if self.changed > 0 => {
                let again = "The same command again checks what has changed.";
                (format!("{result}. {again}"), true)
            }
            None => (format!("{result}."), true),
            Some(End::Stopped) => (format!("You stopped the checks. {result}."), true),
            Some(End::Closing) => {
                let text = format!("cruisectl ended during the checks. {result}. {AGAIN}");
                (text, false)
            }
            Some(End::Trouble(_)) if self.told == 0 => (format!("{result}."), false),
            Some(End::Trouble(_)) => (format!("Only {result}. {AGAIN}"), false),
        };
        let begun = match self.begun {
            0 => None,
            1 => Some("1 has started meanwhile, so it needs no check.".to_string()),
            many => Some(format!(
                "{many} have started meanwhile, so they need no check."
            )),
        };
        let parts = [text].into_iter().chain(begun).chain(failures);
        let parts = parts.chain(self.unsaved_warning().map(String::from));
        // It can end with a command to type, so nothing may follow it.
        let reason = end.and_then(|end| match end {
            End::Trouble(why) => Some(format!("The checks ended: {why}")),
            End::Stopped | End::Closing => None,
        });
        self.answer(&parts.chain(reason).collect::<Vec<_>>(), is_fine)
    }

    /// Whatever went wrong is told as a failure.
    fn answer(&self, parts: &[String], is_fine: bool) -> Result<StoryAnswer, String> {
        let text = parts.join(" ");
        if is_fine && self.failed.is_empty() && self.unsaved == 0 {
            Ok(StoryAnswer::Done(text))
        } else {
            Err(text)
        }
    }
}

/// What the question about many checks starts with.
#[derive(Debug, PartialEq)]
struct Opening {
    text: String,
    /// Whether the model runs on this computer, so that it is slow and costs nothing.
    is_here: bool,
}

/// A yes is about one program and address, and each project can have its own. What the user
/// has to know about one of the projects is in the question for all.
fn one_question(found: Vec<Chosen>, stories: usize) -> Result<(Opening, AiTarget), String> {
    let whom = |chosen: &Chosen| match chosen {
        Chosen::Go { choice, .. } => target(choice),
        Chosen::Ask(ask) => ask.target.clone(),
    };
    let target = found.first().map(whom).ok_or(NONE)?;
    if found.iter().any(|chosen| whom(chosen) != target) {
        return Err(SEVERAL_AIS.into());
    }
    let is_here = found.iter().all(|chosen| match chosen {
        Chosen::Go { is_here, .. } => *is_here,
        Chosen::Ask(ask) => ask.is_here,
    });
    let (mut name, mut asks) = ("", Vec::new());
    for chosen in found {
        match chosen {
            Chosen::Go { choice, .. } => name = choice.program.name(),
            Chosen::Ask(ask) => asks.push(ask),
        }
    }
    let mut asks = asks.into_iter();
    let Some(mut ask) = asks.next() else {
        let text = format!("Check {} with {name}?", number(stories));
        return Ok((Opening { text, is_here }, target));
    };
    for problem in asks.flat_map(|other| other.problems) {
        if !ask.problems.contains(&problem) {
            ask.problems.push(problem);
        }
    }
    let text = ask.text();
    Ok((Opening { text, is_here }, target))
}

fn not_too_many(stories: &[StoryKey]) -> Result<(), String> {
    if stories.len() <= MOST_CHECKS {
        return Ok(());
    }
    Err(format!(
        "These are {} stories, and at most {MOST_CHECKS} can be checked at once. Select fewer \
         with v.",
        stories.len()
    ))
}

/// In the same order.
fn each_once(stories: Vec<StoryKey>) -> Vec<StoryKey> {
    let mut each: Vec<StoryKey> = Vec::with_capacity(stories.len());
    for key in stories {
        if !each.contains(&key) {
            each.push(key);
        }
    }
    each
}

fn number(stories: usize) -> String {
    match stories {
        1 => "1 story".into(),
        many => format!("{many} stories"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{Choice, Program};
    use crate::engine::create::ai::consent::AskFirst;

    fn go(program: Program) -> Chosen {
        let choice = Choice {
            program,
            model: None,
            allowed: vec![program],
            services: Vec::new(),
            variables: Vec::new(),
        };
        Chosen::Go {
            choice,
            is_here: false,
        }
    }

    fn ask(problems: &[&str]) -> Chosen {
        Chosen::Ask(AskFirst {
            problems: problems.iter().map(|line| (*line).into()).collect(),
            question: "May Claude Code?".into(),
            target: claude(),
            is_here: false,
        })
    }

    fn opening(text: &str) -> Opening {
        Opening {
            text: text.into(),
            is_here: false,
        }
    }

    fn claude() -> AiTarget {
        AiTarget {
            program: "claude".into(),
            provider: None,
            services: Vec::new(),
            secrets: Vec::new(),
        }
    }

    #[test]
    fn projects_with_different_ais_are_not_asked_about_at_once() {
        let one = one_question(vec![go(Program::Claude), go(Program::Claude)], 2);
        let question = "Check 2 stories with Claude Code?";
        assert_eq!(one, Ok((opening(question), claude())));

        for other in [go(Program::Claude), ask(&[])] {
            let several = one_question(vec![other, go(Program::Copilot)], 2);
            assert_eq!(several, Err(SEVERAL_AIS.into()));
        }
    }

    /// The AI isn't the first choice of each project.
    #[test]
    fn whatever_one_project_has_to_ask_is_in_the_question_for_all() {
        let found = vec![
            go(Program::Claude),
            ask(&["Copilot isn't logged in."]),
            ask(&["Copilot isn't logged in.", "OpenCode isn't installed."]),
        ];

        let (question, _) = one_question(found, 3).expect("a question");

        assert_eq!(
            question.text,
            "Copilot isn't logged in.\nOpenCode isn't installed.\nMay Claude Code?"
        );
    }

    #[test]
    fn an_answer_that_is_not_saved_is_told_as_a_failure() {
        let tally = Tally {
            told: 1,
            ready: 1,
            unsaved: 1,
            ..Tally::default()
        };
        let lost = "Some of this couldn't be saved, so it's lost when the engine ends.";

        let ends = [
            None,
            Some(End::Stopped),
            Some(End::Closing),
            Some(End::Trouble("No.".into())),
        ];
        for end in ends {
            let told = tally.after_checks(2, end);
            assert!(
                told.as_ref().is_err_and(|text| text.contains(lost)),
                "{told:?}"
            );
        }
        let question = tally.question(&opening("Check 1 story?"), 1);
        assert!(question.ends_with(lost), "{question}");
        assert!(tally.without_checks(&[]).is_err());
    }
}
