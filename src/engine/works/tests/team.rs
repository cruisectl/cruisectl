//! Agents that get the real words, and a story that somebody can change meanwhile.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::folders::COPY;
use super::form_tests::find;
use super::*;
use crate::agent::PriceOf;
use crate::agent::samples::ended;
use crate::ai::Program;
use crate::domain::{Block, RichComment, Span, StoryDetails, samples};
use crate::secrets::Hidden;

/// Which answers the program of an agent lets through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Any,
    /// Only those in the form of the job, as real programs do.
    OfJob,
}

/// What an agent does in one step.
#[derive(Clone)]
pub struct Turn {
    /// What it adds to the files.
    pub adds: &'static str,
    /// What it takes out of them before that.
    pub removes: &'static str,
    /// Its answer, or none.
    pub answer: Option<Value>,
    pub end: StepEnd,
    /// It doesn't know the conversation any more.
    pub is_lost: bool,
    /// What the conversation has cost by then. `None` if this step costs nothing.
    pub micro_dollars: Option<u64>,
    /// It doesn't tell what it has cost.
    pub is_unpriced: bool,
    /// The program didn't start, so no agent did anything.
    pub has_no_start: bool,
    /// The system ended one of its programs because of that.
    pub out_of_memory: Option<OutOfMemory>,
    pub form: Form,
    /// What it leaves in the folder for its own files.
    pub leaves: Vec<(&'static str, Vec<u8>)>,
}

impl Turn {
    pub fn answers(answer: Value) -> Self {
        Self {
            adds: "",
            removes: "",
            answer: Some(answer),
            end: StepEnd::Done(Yield::Nothing),
            is_lost: false,
            micro_dollars: None,
            is_unpriced: false,
            has_no_start: false,
            out_of_memory: None,
            form: Form::Any,
            leaves: Vec::new(),
        }
    }

    pub fn plans() -> Self {
        Self::answers(json!({
            "steps": ["Add a form", "Send it"],
            "tests": ["The form pays"],
            "risks": ["The service can be slow"],
            "cannot": null,
        }))
    }

    /// The same, with these checks for the criteria that it was asked about.
    pub fn plans_with(checks: Value) -> Self {
        let mut turn = Self::plans();
        turn.answer.as_mut().expect("an answer")["checks"] = checks;
        turn
    }

    /// It has nothing against any check that it was asked about.
    fn agrees(job: &StepJob) -> Self {
        let checks = job.data["checks"].as_array().expect("checks").iter();
        let checks = checks.map(|check| json!({ "number": check["number"], "objection": null }));
        Self::answers(json!({ "checks": checks.collect::<Vec<_>>() }))
    }

    pub fn without_memory(self, full: OutOfMemory) -> Self {
        Self {
            out_of_memory: Some(full),
            ..self
        }
    }

    pub fn with_checked_form(self) -> Self {
        Self {
            form: Form::OfJob,
            ..self
        }
    }

    /// What is left of it if the answer doesn't have the form of this job.
    fn for_job(mut self, job: &StepJob) -> Self {
        let shape = job.shape.as_ref().filter(|_| self.form == Form::OfJob);
        if let (Some(shape), Some(answer)) = (shape, &self.answer) {
            self.answer = find(answer, shape);
            if self.answer.is_none() {
                self.end = StepEnd::WrongForm {
                    why: "The agent gave no answer in the form that it was asked for".into(),
                    again: true,
                };
            }
        }
        self
    }

    /// Whether the story is ready.
    pub fn judges(readiness: &str, reason: &str, questions: &[&str]) -> Self {
        Self::answers(json!({
            "readiness": readiness,
            "reason": reason,
            "parts": [],
            "questions": questions,
        }))
    }

    /// It names these places in the repo too.
    pub fn finding(mut self, places: Value) -> Self {
        let answer = self.answer.as_mut().expect("an answer");
        answer["places"] = places;
        self
    }

    pub fn builds(adds: &'static str) -> Self {
        Self {
            adds,
            ..Self::answers(json!({ "cannot": null }))
        }
    }

    /// It says of the first comment that it has fixed it.
    pub fn fixes(adds: &'static str) -> Self {
        let fixed = json!({ "number": 1, "how": "fixed", "reason": null });
        Self {
            adds,
            ..Self::answers(json!({ "cannot": null, "answers": [fixed] }))
        }
    }

    pub fn ends(end: StepEnd) -> Self {
        Self {
            adds: "",
            removes: "",
            answer: None,
            end,
            is_lost: false,
            micro_dollars: None,
            is_unpriced: false,
            has_no_start: false,
            out_of_memory: None,
            form: Form::Any,
            leaves: Vec::new(),
        }
    }
}

/// One that no rule of ours stops, and that can be read as a whole.
pub fn story() -> StoryDetails {
    let text = |text: &str| {
        vec![Block::Paragraph(vec![Span {
            text: text.into(),
            ..Span::default()
        }])]
    };
    let sample = samples::details();
    let comment = RichComment {
        text: text("Only Visa"),
        ..sample.comments[0].clone()
    };
    StoryDetails {
        description: text("Buyers want to use their cards."),
        comments: vec![comment],
        older_comments: 0,
        comment_total: 1,
        comments_problem: None,
        ..sample
    }
}

/// Does one turn after the other, and keeps what it was told.
pub struct Team {
    turns: Mutex<VecDeque<Turn>>,
    jobs: Mutex<Vec<StepJob>>,
    /// What those do who check the story. After the last one, it is ready.
    pub checks: Mutex<VecDeque<Turn>>,
    /// What those do who read the checks of the plan. After the last one, nobody objects.
    pub judges: Mutex<VecDeque<Turn>>,
    judge_jobs: Mutex<Vec<StepJob>>,
    /// What those of `checks` were told.
    check_jobs: Mutex<Vec<StepJob>>,
    /// Which folder those of `jobs` worked in, and with which files.
    pub seen: Mutex<Vec<(String, String)>>,
    pub story: Mutex<Result<StoryDetails, Failure>>,
    pub means: Mutex<Result<Means, Failure>>,
    /// How long the disk takes for the settings.
    pub means_take: Mutex<Duration>,
    /// The program that reviews, if it is another one than the writer.
    pub reviewer: Mutex<Option<Program>>,
    /// The settings change to these once a review has read them.
    pub next_means: Mutex<Option<Means>>,
    pub pr: Mutex<PrMeans>,
    pub ai_reviewers: Mutex<Result<Vec<String>, Failure>>,
    /// Whether the settings say how the app starts.
    pub has_app: Mutex<Result<bool, Failure>>,
    /// `None` as long as the board isn't loaded.
    pub kind: Mutex<Option<String>>,
    /// How long Jira takes for its answer.
    pub story_takes: Mutex<Duration>,
    pub hidden: Hidden,
    pub reasons: ReasonTurn,
    /// Jira gives no answer.
    pub is_silent: AtomicBool,
    /// The criteria that were read before and still count while Jira is silent.
    pub known: Mutex<Option<Vec<String>>>,
    /// Knows the story in place of this team.
    pub jira: Mutex<Option<Arc<dyn Sources>>>,
    /// The settings forbid the titles of linked stories once a job with them is made.
    pub forbids_titles: AtomicBool,
}

impl Team {
    pub fn new(turns: impl IntoIterator<Item = Turn>) -> Arc<Self> {
        let means = Means {
            choice: crate::agent::samples::job().choice,
            rules: LoopRules::default(),
            turns: 50,
            test: Some("just test".into()),
            hides_key: false,
        };
        Arc::new(Self {
            turns: Mutex::new(turns.into_iter().collect()),
            jobs: Mutex::default(),
            seen: Mutex::default(),
            checks: Mutex::default(),
            check_jobs: Mutex::default(),
            judges: Mutex::default(),
            judge_jobs: Mutex::default(),
            story: Mutex::new(Ok(story())),
            means: Mutex::new(Ok(means)),
            means_take: Mutex::default(),
            reviewer: Mutex::default(),
            next_means: Mutex::default(),
            pr: Mutex::new(PrMeans {
                copilot: Some(Effort::Lite),
                ..PrMeans::default()
            }),
            ai_reviewers: Mutex::new(Ok(Vec::new())),
            has_app: Mutex::new(Ok(false)),
            kind: Mutex::new(Some(String::new())),
            story_takes: Mutex::default(),
            hidden: Hidden::default(),
            reasons: ReasonTurn::default(),
            is_silent: AtomicBool::new(false),
            known: Mutex::default(),
            jira: Mutex::default(),
            forbids_titles: AtomicBool::new(false),
        })
    }

    pub fn change_rules(&self, change: impl FnOnce(&mut LoopRules)) {
        let mut means = self.means.lock().expect("means");
        change(&mut means.as_mut().expect("means").rules);
    }

    /// The settings change to these while the agent with this number gets its folder ready.
    /// With `is_review`, only the copies for reviews count.
    pub fn change_at_place(
        self: &Arc<Self>,
        world: &World,
        (mut number, is_review): (usize, bool),
        next: Result<Means, Failure>,
    ) {
        let team = self.clone();
        world.truth().at_place = Some(Box::new(move |name| {
            if is_review && !name.starts_with(COPY) {
                return;
            }
            number = number.wrapping_sub(1);
            if number == 0 {
                *team.means.lock().expect("means") = next.clone();
            }
        }));
    }

    /// These come after the others.
    pub fn add_turns(&self, turns: impl IntoIterator<Item = Turn>) {
        self.turns.lock().expect("turns").extend(turns);
    }

    pub fn jobs(&self) -> Vec<StepJob> {
        self.jobs.lock().expect("jobs").clone()
    }

    pub fn check_jobs(&self) -> Vec<StepJob> {
        self.check_jobs.lock().expect("jobs").clone()
    }

    pub fn judge_jobs(&self) -> Vec<StepJob> {
        self.judge_jobs.lock().expect("jobs").clone()
    }

    /// With these agents and the real words.
    pub fn in_place_of(self: &Arc<Self>, outside: Outside, world: &Arc<World>) -> Outside {
        let crew = Crew {
            team: self.clone(),
            world: world.clone(),
        };
        let words = Words {
            sources: self.clone(),
            folders: outside.folders.clone(),
            book: outside.book.clone(),
            github: outside.github.clone(),
            answers: world.clone(),
            clock: outside.clock.clone(),
            hidden: self.hidden.clone(),
            reasons: self.reasons.clone(),
        };
        Outside {
            runner: Arc::new(crew),
            script: Arc::new(words),
            ..outside
        }
    }

    fn jira(&self) -> Option<Arc<dyn Sources>> {
        self.jira.lock().expect("Jira").clone()
    }

    pub fn change_story(&self, change: impl FnOnce(&mut StoryDetails)) {
        let mut story = self.story.lock().expect("a story");
        change(story.as_mut().expect("a story"));
    }
}

#[async_trait]
impl Sources for Team {
    async fn story(&self, saved: &SavedWork) -> Result<Box<StoryDetails>, Failure> {
        if let Some(jira) = self.jira() {
            return jira.story(saved).await;
        }
        if self.is_silent.load(Ordering::Relaxed) {
            std::future::pending::<()>().await;
        }
        let time = *self.story_takes.lock().expect("a time");
        sleep(time).await;
        self.story.lock().expect("a story").clone().map(Box::new)
    }

    async fn criteria(&self, saved: &SavedWork) -> Result<Vec<String>, String> {
        if let Some(jira) = self.jira() {
            return jira.criteria(saved).await;
        }
        if self.is_silent.load(Ordering::Relaxed) {
            let known = self.known.lock().expect("criteria").clone();
            return known.ok_or_else(|| "Jira is silent.".into());
        }
        let story = self.story.lock().expect("a story").clone();
        story.map(|it| it.criteria).map_err(|failure| failure.why)
    }

    async fn may_tell(&self, saved: &SavedWork, projects: &[String]) -> Result<bool, Failure> {
        match self.jira() {
            Some(jira) => jira.may_tell(saved, projects).await,
            None if projects.is_empty() => Ok(true),
            None => {
                let forbids = self.forbids_titles.load(Ordering::Relaxed);
                if forbids {
                    self.change_story(|story| {
                        story.links.iter_mut().for_each(|one| one.title.clear());
                    });
                }
                Ok(!forbids)
            }
        }
    }

    async fn means(&self, _: &SavedWork, step: Step) -> Result<Means, Failure> {
        let time = *self.means_take.lock().expect("a time");
        sleep(time).await;
        let mut means = self.means.lock().expect("means");
        let mut now = means.clone();
        let reviewer = *self.reviewer.lock().expect("a program");
        if let (true, Some(program), Ok(now)) = (step.is_by_reviewer(), reviewer, &mut now) {
            now.choice.program = program;
        }
        if step == Step::Review
            && let Some(next) = self.next_means.lock().expect("means").take()
        {
            *means = Ok(next);
        }
        now
    }

    async fn kind(&self, _: &SavedWork) -> Result<String, Failure> {
        loop {
            if let Some(kind) = self.kind.lock().expect("a kind").clone() {
                return Ok(kind);
            }
            sleep(SHORT).await;
        }
    }

    async fn pr(&self, _: &SavedWork) -> Result<PrMeans, Failure> {
        Ok(self.pr.lock().expect("means").clone())
    }

    async fn has_app(&self, _: &SavedWork) -> Result<bool, Failure> {
        self.has_app.lock().expect("settings").clone()
    }

    async fn ai_reviewers(&self) -> Result<Vec<String>, Failure> {
        self.ai_reviewers.lock().expect("names").clone()
    }
}

struct Crew {
    team: Arc<Team>,
    world: Arc<World>,
}

#[async_trait]
impl StepRunner for Crew {
    async fn run(
        &self,
        _: &WorkId,
        place: &AgentPlace,
        job: StepJob,
        _: CancellationToken,
        _: Tell<'_>,
    ) -> AgentEnd {
        let team = &self.team;
        let is_check = job.instructions.starts_with("Decide whether");
        let is_judge = job.instructions.contains("It has made a plan");
        let turn = if is_check {
            let turn = team.checks.lock().expect("checks").pop_front();
            turn.unwrap_or_else(|| Turn::judges("ready", "", &[]))
        } else if is_judge {
            let turn = team.judges.lock().expect("judges").pop_front();
            turn.unwrap_or_else(|| Turn::agrees(&job))
        } else {
            let turn = team.turns.lock().expect("turns").pop_front();
            turn.expect("nobody should ask an agent any more")
        };
        let turn = turn.for_job(&job);
        let is_reading = turn.adds.is_empty() && turn.removes.is_empty();
        assert!(is_reading || job.rights == Rights::Write);
        let jobs = if is_check {
            &team.check_jobs
        } else if is_judge {
            &team.judge_jobs
        } else {
            &team.jobs
        };
        let is_new = !job.conversation.is_started;
        for (name, file) in turn.leaves {
            let folder = job.data["app"]["files"].as_str().expect("a folder");
            fs::write(Path::new(folder).join(name), file).expect("write");
        }
        jobs.lock().expect("jobs").push(job);
        let branch = place.folder.to_str().expect("a branch");
        let _user = self.world.enter(branch);
        sleep(LONG).await;
        let mut truth = self.world.truth();
        let folder = truth.folders.get_mut(branch).expect("a folder");
        let seen = (branch.to_string(), folder.files.clone());
        if !is_check && !is_judge {
            team.seen.lock().expect("seen").push(seen);
        }
        folder.files = folder.files.replace(turn.removes, "") + turn.adds;
        let spent = Spent {
            seconds: LONG.as_secs(),
            turns: Some(3),
            micro_dollars: match turn.micro_dollars {
                _ if turn.is_unpriced => None,
                Some(all) => is_new.then_some(all),
                None => Some(0),
            },
            ..Spent::default()
        };
        let (spent, price_of) = match turn.micro_dollars {
            _ if turn.has_no_start => (Spent::NO_AGENT, PriceOf::Step),
            Some(_) => (spent, PriceOf::Conversation),
            None => (spent, PriceOf::Step),
        };
        let is_lost = turn.is_lost;
        AgentEnd {
            answer: turn.answer,
            spent,
            price_of,
            conversation_micro_dollars: turn.micro_dollars,
            is_total_saved: turn.micro_dollars.is_some(),
            is_conversation_lost: is_lost,
            out_of_memory: turn.out_of_memory.or(truth.plan.agents_out_of_memory),
            ..ended(turn.end)
        }
    }
}
