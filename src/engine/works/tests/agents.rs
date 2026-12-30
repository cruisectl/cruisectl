//! Agents in the made-up world, what they are told and what they answer.

use super::world::*;
use super::*;
use crate::agent::samples::{done, ended};
use crate::agent::{News, PriceOf};
use crate::ai::Program;
use crate::domain::work::{Act, AgentNow, Deed};
use crate::engine::works::outside::{Built, NoJob};

/// What each agent tells of its work, right after its start.
pub const AT_WORK: AgentNow = AgentNow {
    act: Some(Act::Does(Deed::Run)),
    turns: Some(2),
    tokens: None,
    cached: None,
    micro_dollars: None,
};

#[async_trait]
impl StepRunner for World {
    async fn why_company_stops(&self, program: Program) -> Option<String> {
        let stopped = self.truth().plan.company_stops;
        (stopped == Some(program)).then(|| format!("Your company stops {}.", program.name()))
    }

    async fn run(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: StepJob,
        stop: CancellationToken,
        tell: Tell<'_>,
    ) -> AgentEnd {
        self.point().await;
        let step = job
            .instructions
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        let is_writer = ["Build", "Fix"].contains(&step.as_str());
        assert_eq!(job.rights == Rights::Write, is_writer, "{step}");
        self.truth().runs.push((*work, step.clone()));
        let branch = place.folder.to_str().expect("a branch").to_string();
        let _agent = self.count_agent();
        let _user = self.enter(&branch);
        if job.conversation.is_started && self.takes(|plan| &mut plan.loses_conversation) {
            let why = "it knows no such conversation".into();
            return AgentEnd {
                is_conversation_lost: true,
                ..ended(StepEnd::Failed { why, again: false })
            };
        }
        if self.takes(|plan| &mut plan.has_no_start) {
            let why = "there is no such model".into();
            return AgentEnd::only(StepEnd::Failed { why, again: false });
        }
        tell(AT_WORK, News::Line);
        let (is_endless, is_chatty) = {
            let plan = &self.truth().plan;
            (plan.is_endless, plan.is_chatty)
        };
        let chatting = async {
            for turns in 3..=u64::MAX {
                sleep(Duration::from_millis(100)).await;
                let turns = Some(turns);
                tell(AgentNow { turns, ..AT_WORK }, News::Line);
            }
        };
        tokio::select! {
            () = chatting, if is_chatty => {}
            () = sleep(LONG), if !is_endless => {}
            () = stop.cancelled() => {
                // It takes a moment to end.
                sleep(SHORT).await;
                return ended(StepEnd::Stopped);
            }
        }
        if self.takes(|plan| &mut plan.has_usage_limit) {
            let until = Some(self.time() + SignedDuration::from_mins(30));
            return AgentEnd {
                spent: Spent {
                    seconds: LONG.as_secs(),
                    ..Spent::NO_AGENT
                },
                price_of: PriceOf::Step,
                ..ended(StepEnd::UsageLimit { until })
            };
        }
        let end = self.truth().work_as_agent(&branch, &job);
        self.point().await;
        end
    }
}

impl World {
    /// Whether this goes wrong now, which it does once.
    fn takes(&self, which: impl FnOnce(&mut Plan) -> &mut bool) -> bool {
        std::mem::take(which(&mut self.truth().plan))
    }
}

impl Truth {
    /// Does what it is told, and nothing more if that is done already.
    fn work_as_agent(&mut self, branch: &str, job: &StepJob) -> AgentEnd {
        let folder = self.folders.get_mut(branch).expect("a folder");
        let add = match job.instructions.lines().next().unwrap_or_default() {
            "Build" => "+form",
            // Of a conflict, only the marks have to go.
            "Fix" if job.data != serde_json::json!(["conflict"]) => "+fix",
            _ => "",
        };
        folder.files = folder.files.replace("conflict", "main");
        let tries_more = self.plan.agents_try_more && !add.is_empty();
        if tries_more || !folder.files.contains(add) {
            folder.files.push_str(add);
        }
        let price = self.prices.entry(job.conversation.id).or_default();
        *price += 100;
        let is_new = !job.conversation.is_started;
        AgentEnd {
            words: format!("{} is done.", job.instructions),
            out_of_memory: self.plan.agents_out_of_memory,
            spent: Spent {
                seconds: LONG.as_secs(),
                turns: Some(3),
                micro_dollars: is_new.then_some(100),
                is_price_complete: is_new,
                ..Spent::default()
            },
            conversation_micro_dollars: Some(*price),
            is_total_saved: true,
            ..done()
        }
    }
}

/// A story is ready here. Its check is an agent like any other.
#[async_trait]
impl Judge for World {
    async fn check(&self, saved: &SavedWork, record: &StepRecord) -> Result<FirstLook, Failure> {
        let Ok(Assignment { job, .. }) = self.job(saved, record).await else {
            unreachable!("there is a job for each check");
        };
        Ok(FirstLook::Ask(Box::new(Asked {
            job,
            story: crate::domain::Fingerprint::of_details(&crate::domain::samples::details()),
            updated: None,
            left_out: Vec::new(),
            known: None,
        })))
    }

    async fn judged(
        &self,
        _: &SavedWork,
        _: &Asked,
        _: &AgentEnd,
        _: &CancellationToken,
    ) -> Result<ReadyAnswer, StepEnd> {
        let left = self.truth().plan.unclear_checks;
        if left > 0 {
            self.truth().plan.unclear_checks = left - 1;
            return Ok(Readiness::Unclear("Nobody says who pays.".into()).into());
        }
        Ok(Readiness::Ready.into())
    }
}

#[async_trait]
impl Script for World {
    async fn look_again(&self, _: &SavedWork) -> Option<crate::store::ToldStory> {
        None
    }

    fn program(&self, _: &SavedWork, _: Step, _: &Settings) -> String {
        assert!(!self.truth().plan.has_no_program, "a mistake");
        "claude".into()
    }

    async fn job(&self, _: &SavedWork, record: &StepRecord) -> Result<Assignment, NoJob> {
        let left = self.truth().plan.failed_jobs;
        if record.step == Step::Build && left > 0 {
            self.truth().plan.failed_jobs = left - 1;
            let why = "the story could not be read".into();
            return Err(Failure { why, again: true }.into());
        }
        let job = StepJob {
            choice: ai::Choice {
                program: ai::Program::Claude,
                model: None,
                allowed: Vec::new(),
                services: Vec::new(),
                variables: Vec::new(),
            },
            conversation: Conversation {
                id: Uuid::nil(),
                is_started: true,
            },
            rights: Rights::Write,
            instructions: format!("{:?}", record.step),
            data: record.before.told.iter().map(kind).collect(),
            shape: None,
            limits: StepLimits {
                time: LONG,
                quiet: LONG,
                turns: 1,
                dollars: None,
            },
            beside: Vec::new(),
        };
        Ok(Assignment {
            job,
            story: None,
            given: None,
        })
    }

    async fn renew(&self, _: &SavedWork, _: Step, mut job: StepJob) -> Result<StepJob, NoJob> {
        job.choice.model = self.truth().plan.model.clone();
        Ok(job)
    }

    async fn read(
        &self,
        saved: &SavedWork,
        record: &StepRecord,
        _: Option<&Given>,
        _: &AgentEnd,
    ) -> Reading {
        let misreads = self.truth().plan.misreads;
        assert_ne!(misreads, Some(saved.work.id), "a mistake");
        match record.step {
            Step::Plan => Reading::Plan {
                text: "First the form".into(),
                checks: None,
            },
            Step::Review => Reading::Reviewed(vec![Note {
                id: "f1".into(),
                version: 1,
                json: "The name is odd".into(),
            }]),
            _ => Reading::Built(Built::default()),
        }
    }

    /// A mistake of ours could be in any of these.
    async fn message(&self, saved: &SavedWork) -> Result<String, Failure> {
        let mistake = self.truth().plan.mistake;
        assert_ne!(mistake, Some(saved.work.id), "a mistake");
        if self.truth().plan.has_slow_messages {
            sleep(SHORT).await;
        }
        Ok("Pay by card".into())
    }

    async fn wants_copilot(&self, _: &SavedWork) -> Result<bool, Failure> {
        Ok(true)
    }

    async fn deed(&self, saved: &SavedWork, record: &StepRecord) -> Result<Written, Failure> {
        let work = &saved.work;
        let pr = || work.pr.clone().expect("a pull request");
        let deed = match record.step {
            Step::Open => LoopDeed::Open {
                repo: work.repo.clone(),
                branch: work.branch.clone(),
                base: "main".into(),
                title: "Pay by card".into(),
                body: add_part("A form", "It is new.").expect("a part"),
            },
            Step::AskCopilot => LoopDeed::AskCopilot {
                pr: pr(),
                head: record.before.head.clone().expect("a commit"),
                effort: Effort::Lite,
            },
            Step::Describe => LoopDeed::Describe {
                pr: pr(),
                part: [
                    format!("clean: {:?}", work.described),
                    accepted(saved.beside.weakened.as_deref()).unwrap_or_default(),
                ]
                .join("\n"),
                was: PartHash(None),
                around: None,
            },
            Step::Rerun { run, attempt } => LoopDeed::Rerun {
                repo: work.repo.clone(),
                run,
                attempt,
                what: RerunWhat::Failed,
            },
            Step::Retitle => LoopDeed::Retitle {
                pr: pr(),
                title: "feat: pay by card".into(),
                was: "Pay by card".into(),
            },
            step => panic!("{step:?} is nothing for GitHub"),
        };
        Ok(deed.into())
    }

    async fn criteria(&self, _: &SavedWork) -> Result<Vec<String>, String> {
        let criteria = self.truth().plan.criteria.clone();
        if criteria.is_empty() {
            return Err("The plan has no criteria.".into());
        }
        Ok(criteria)
    }

    async fn for_others(&self, _: &SavedWork, reasons: &[String]) -> Vec<Option<String>> {
        let harmless =
            |reason: &String| (!reason.contains("secret")).then(|| reason.to_uppercase());
        reasons.iter().map(harmless).collect()
    }

    async fn facts(&self, _: &dyn GitHub, saved: &SavedWork) -> Facts {
        self.point().await;
        let time = self.truth().plan.facts_take.unwrap_or(SHORT);
        sleep(time).await;
        let mistake = self.truth().plan.mistake;
        assert_ne!(mistake, Some(saved.work.id), "a mistake");
        self.truth().facts(&saved.work)
    }
}

fn kind(point: &Open) -> &'static str {
    match point {
        Open::Conflict(_) => "conflict",
        _ => "another point",
    }
}

pub fn check(name: &str, run: u64, attempt: u32, state: CheckState) -> Check {
    Check {
        name: name.into(),
        workflow: Some(name.into()),
        workflow_id: Some(run),
        event: Some("pull_request".into()),
        pr: Some(1),
        app: Some(1),
        run: Some(run),
        attempt: Some(attempt),
        state,
        need: CheckNeed::Optional,
        job: Some(run),
        url: None,
        at: Some(fixtures::at(1)),
    }
}

impl Truth {
    fn is_red(&self, branch: &str) -> bool {
        self.plan.needs_fix && !self.remote[branch].files.contains("fix")
    }

    pub fn checks(&self, branch: &str) -> Vec<Check> {
        let attempt = self.attempts[&7];
        let is_cancelled = self.plan.is_cancelled && attempt == 1;
        let state = |is_bad, bad| if is_bad { bad } else { CheckState::Passed };
        let build = state(self.is_red(branch), CheckState::Failed);
        let build = if self.plan.still_runs {
            CheckState::Running
        } else {
            build
        };
        let e2e = state(is_cancelled, CheckState::Cancelled);
        let mut build = check("build", 1, 1, build);
        if self.plan.is_check_whole_run {
            build.job = None;
        }
        let mut checks = vec![build, check("e2e", 7, attempt, e2e)];
        checks.extend(self.plan.elsewhere.clone());
        let others = (100..).take(self.plan.others_fail);
        checks.extend(others.map(|run| check("other", run, 1, CheckState::Failed)));
        // Of several runs of one workflow, only the newest counts.
        let newest = self.seen_titles.iter().next_back();
        if let (Some(title), Some((run, seen))) = (self.plan.title_check, newest) {
            let state = state(!seen.starts_with(title.wants), CheckState::Failed);
            checks.push(Check {
                workflow: Some("CI".into()),
                workflow_id: Some(20),
                ..check(title.name, *run, self.attempts[run], state)
            });
        }
        checks
    }

    /// What GitHub shows for the newest commit.
    pub fn evidence(&self, branch: &str) -> Evidence {
        let remote = &self.remote[branch];
        let has_conflict = self.plan.has_moved_main && !remote.files.contains("main");
        Evidence {
            head: remote.sha.clone(),
            checks: self.checks(branch),
            runs: Some(Vec::new()),
            required: Vec::new(),
            ai_remarks: self.plan.talk.iter().flat_map(Talk::ai_remarks).collect(),
            conflict: Some(has_conflict),
            changed_checks: self.plan.changed_checks.clone(),
            gaps: Vec::new(),
        }
    }

    fn facts(&self, work: &Work) -> Facts {
        let evidence = self.evidence(&work.branch);
        let error = FirstError::of(&evidence.checks[0], "no fix".into());
        let is_red = self.is_red(&work.branch);
        let pr = self.prs.iter().rfind(|pr| pr.branch == work.branch);
        let title = pr.map(|pr| pr.title.clone()).unwrap_or_default();
        Facts {
            trial: None,
            findings: (work.reviewed.as_ref() == Some(&evidence.head)).then(Vec::new),
            copilot: self.copilot_review(pr, &evidence.head),
            evidence,
            disputes: Vec::new(),
            unjudged: Vec::new(),
            wants_review: false,
            weakened: Vec::new(),
            errors: is_red.then_some(error).into_iter().collect(),
            can_retitle: title == "Pay by card",
            title_waits: None,
            criteria: None,
            title,
            since_push: SignedDuration::from_mins(15),
            pr: match pr.map(|pr| pr.state) {
                Some(State::Merged(_)) => PrState::Merged,
                Some(State::Closed(_)) => PrState::Closed,
                _ if self.plan.is_sent => PrState::Ready,
                _ => PrState::Draft,
            },
            corrected: self.plan.corrected,
        }
    }
}
