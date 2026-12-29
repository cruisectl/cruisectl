//! From the form of the user to a reviewed draft, with all parts as the program has them.
//! Only Jira, GitHub and the program of the agent are made up, and Git's servers are folders.

use std::ffi::OsString;
use std::sync::atomic::AtomicI64;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use tokio::task::JoinHandle;
use tokio::time::{advance, pause, resume, timeout};

use super::*;
use crate::agent::tests::with_login;
use crate::domain::fixtures::key;
use crate::domain::work::{HandOver, OwnWords, Phase, Step, WorkId, WorkRequest, WorkView};
use crate::domain::{
    AgentAnswer, AgentOffer, AgentRequest, AuthorStanding, IssueAuthor, Snapshot, StoryDetails,
    StoryKey,
};
use crate::engine::hosting::folders::tests::Site;
use crate::git::tests::world::{environment as made_up, git_in, has_sandbox};
use crate::github::tests::Living;
use crate::ports::{
    Ask, Fetched, Jira, PortError, Ports, RankMove, Refusal, SprintMove, StatusMove, StoryMoved,
    Unplanned,
};
use crate::protocol::ActionOutcome;
use crate::store::{StepPart, Store};
use crate::terminal::{Colors, Size};

const STORY: &str = "PAY-155";
/// Only passes with what the agent builds.
const SETTINGS: &str = "agents = [\"claude\"]\ntest = \"grep -rq sixty .\"";
/// All steps run for real, on a machine that can be busy.
const PATIENCE: Duration = Duration::from_secs(120);
/// Without any news for so long, nothing runs.
const QUIET: Duration = Duration::from_secs(1);

/// Answers each step in the words of Claude Code. The shape of the answer tells the step.
/// Like the real one, it lists the plugins that are part of it, unless they are switched off.
const AGENT: &str = r#"
task=$(cat)
tools='"Read", "Glob", "Grep", "StructuredOutput"'
case "$*" in
    *'"readiness"'*)
        answer='{"readiness": "ready", "reason": "", "parts": [], "questions": []}' ;;
    *'"criteria"'*)
        met() {
            echo "\"answer\": \"met\", \"words\": \"The file says so\", \"proof\":
                {\"kind\": \"change\", \"path\": \"src/cache.txt\", \"line\": $1, \"name\": null}"
        }
        findings='' earlier='' second=$(met 2)
        if ! grep -q forget src/cache.txt; then
            second='"answer": "not_met", "words": "Nothing clears it", "proof": null'
            findings='{"about": "code", "criterion": 2, "path": "src/cache.txt", "line": 1,
                "words": "An update has to clear the entry", "weight": "high"}'
        else
            earlier='{"number": 1, "now": "gone", "line": null, "words": "It is cleared"}'
        fi
        answer="{\"criteria\": [{\"number\": 1, $(met 1)}, {\"number\": 2, $second}],
            \"description\": \"fits\", \"findings\": [$findings], \"earlier\": [$earlier],
            \"checked\": [\"The cache\"]}" ;;
    *'"answers"'*)
        case "$task" in *'An update has to clear the entry'*) ;; *) exit 7 ;; esac
        tools='"Bash", "Read", "Edit", "Write", "Glob", "Grep", "StructuredOutput"'
        echo forget >>src/cache.txt || exit 8
        answer='{"answers": [{"number": 1, "how": "fixed", "reason": null}],
            "pull_request": {"title": "Cache the customer lookup",
            "summary": "Updates clear the entry.", "sections": []}, "cannot": null}' ;;
    *'"pull_request"'*)
        case "$task" in *'Use sixty seconds'*) ;; *) exit 3 ;; esac
        case "$task" in *'Cache customer lookup'*) ;; *) exit 4 ;; esac
        case "$task" in *'Add the cache'*) ;; *) exit 9 ;; esac
        tools='"Bash", "Read", "Edit", "Write", "Glob", "Grep", "StructuredOutput"'
        mkdir -p src && echo 'sixty' >src/cache.txt || exit 5
        answer='{"pull_request": {"title": "Cache the customer lookup",
            "summary": "Lookups are kept for a while.", "sections": []}, "cannot": null}' ;;
    *'"steps"'*)
        answer='{"steps": ["Add the cache"], "tests": ["It is asked once"], "risks": [],
            "checks": [
                {"number": 1, "check": {"kind": "test", "what": "It is asked once",
                    "path": "src/cache.txt"}},
                {"number": 2, "check": {"kind": "test", "what": "An update clears it",
                    "path": "src/cache.txt"}}],
            "cannot": null}' ;;
    *'"objection"'*)
        case "$task" in *'An update clears it'*) ;; *) exit 10 ;; esac
        answer='{"checks": [{"number": 1, "objection": null},
            {"number": 2, "objection": null}]}' ;;
    *) exit 6 ;;
esac
answer=$(echo "$answer" | tr '\n' ' ')
plugins=''
for plugin in agents-md telemetry plugin-authoring privacy flag-gate flag verbs; do
    plugin="cc-plugin-$plugin"
    case "$*" in *"\"$plugin@builtin\":false"*) continue ;; esac
    plugins="$plugins${plugins:+, }{\"name\": \"$plugin\", \"path\": \"builtin\",
        \"source\": \"$plugin@builtin\"}"
done
plugins=$(echo "$plugins" | tr '\n' ' ')
cat <<END
{"type": "system", "subtype": "init", "claude_code_version": "2.1.358", "tools": [$tools], "mcp_servers": [], "model": "made-up", "permissionMode": "dontAsk", "plugins": [$plugins]}
{"type": "assistant", "parent_tool_use_id": null, "message": {"id": "msg_1", "role": "assistant", "model": "made-up", "content": [{"type": "text", "text": "Done."}]}}
{"type": "result", "subtype": "success", "is_error": false, "num_turns": 1, "total_cost_usd": 0.01, "permission_denials": [], "result": "", "structured_output": $answer}
END
"#;

/// All that has to happen, with one finding that is fixed.
const STEPS: &[Step] = &[
    Step::Folder,
    Step::Prepare,
    Step::Readiness,
    Step::Plan,
    Step::Agree,
    Step::Build,
    Step::Test,
    Step::Commit,
    Step::Inspect,
    Step::Push,
    Step::Open,
    Step::Review,
    Step::Describe,
    Step::Fix,
    Step::Test,
    Step::Commit,
    Step::Inspect,
    Step::Push,
    Step::Review,
    Step::Describe,
];

/// The clock of the computer, but so many seconds ahead.
#[derive(Default)]
struct Ahead(AtomicI64);

impl Clock for Ahead {
    fn now(&self) -> Timestamp {
        Timestamp::now() + SignedDuration::from_secs(self.0.load(Ordering::Relaxed))
    }
}

/// The issue that stands in the place of the story, and who wrote it.
const ISSUE: &str = "shop/pay#155";

/// The demo, but its story is an issue by somebody of the repo.
struct WithIssue(Arc<dyn Jira>);

#[async_trait]
impl Jira for WithIssue {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        let mut fetched = self.0.fetch(ask).await?;
        let stories = fetched.data.iter_mut().flat_map(|data| &mut data.stories);
        for story in stories.filter(|story| story.key.0 == STORY) {
            story.key = key(ISSUE);
        }
        Ok(fetched)
    }

    async fn details(&self, key: &StoryKey, known: Option<u64>) -> Result<StoryDetails, PortError> {
        if key.0 != ISSUE {
            return self.0.details(key, known).await;
        }
        let story = self.0.details(&StoryKey(STORY.into()), known).await?;
        Ok(StoryDetails {
            key: key.clone(),
            author: Some(IssueAuthor {
                person: None,
                standing: AuthorStanding::OfRepo,
                changed_by: Some(Vec::new()),
            }),
            ..story
        })
    }

    async fn move_story(&self, change: &StatusMove) -> Result<StoryMoved, PortError> {
        self.0.move_story(change).await
    }

    async fn rank(&self, change: &RankMove) -> Result<(), PortError> {
        self.0.rank(change).await
    }

    async fn set_sprint(&self, change: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        self.0.set_sprint(change).await
    }
}

struct Whole {
    story: StoryKey,
    site: Site,
    github: Living,
    engine: Engine,
    clock: Arc<Ahead>,
    works: JoinHandle<()>,
}

impl Drop for Whole {
    fn drop(&mut self) {
        self.works.abort();
    }
}

impl Whole {
    /// `None` without a sandbox.
    async fn new(story: &str) -> Option<Self> {
        let site = Site::with(SETTINGS).await;
        if !has_sandbox(&site.world.git) {
            return None;
        }
        site.world.script("bin/claude", AGENT);
        let remote = site.world.path("remote");
        let root = site.world.root.clone();
        let github = Living::new(Arc::new(move |branch: &str| {
            let name = format!("refs/heads/{branch}");
            git_in(&root, &remote, &["rev-parse", &name])
        }));
        let github = github.await;

        let demo = crate::demo::ports(Timestamp::now());
        let jira: Arc<dyn Jira> = if story == ISSUE {
            Arc::new(WithIssue(demo.jira.clone()))
        } else {
            demo.jira.clone()
        };
        let ports = Ports {
            jira,
            github: github.cloud.clone(),
            hands: github.cloud.clone(),
            ..demo
        };
        let store = Store::open(&site.world.path("data.db")).expect("store");
        let engine = Engine::new(ports, store, true);
        engine.sync().await;

        let data = site.world.path("works");
        let word = |part: OsString| part.into_string().expect("text");
        let bin = site.world.path("bin").display().to_string();
        let env = made_up(&site.world.root, &[]).into_iter();
        let env = env.map(|(name, value)| match word(name) {
            path if path == "PATH" => (path, format!("{bin}:{}", word(value))),
            name => (name, word(value)),
        });
        let runner = Arc::new(with_login(&data, env.collect()));
        let settings = site.read_settings();
        let folders = site.folders_for(runner.clone(), settings.clone());
        let clock = Arc::new(Ahead::default());
        let parts = Parts {
            runner,
            folders,
            settings,
            hidden: Hidden::default(),
            clock: clock.clone(),
        };
        engine.set_host(Host::put_together(&engine, &data, parts));
        let works = engine.clone();
        let works = tokio::spawn(async move { works.run_works().await });
        let mut updates = engine.subscribe();
        let loaded = timeout(PATIENCE, updates.wait_for(|now| now.works.is_some())).await;
        loaded.expect("in time").expect("an engine");
        Some(Self {
            story: key(story),
            site,
            github,
            engine,
            clock,
            works,
        })
    }

    fn now(&self) -> Arc<Snapshot> {
        self.engine.subscribe().borrow().clone()
    }

    /// As the form asks for it.
    async fn look(&self) -> AgentOffer {
        let screen = Size {
            columns: 80,
            rows: 24,
        };
        let screen = (screen, Colors::default());
        let look = AgentRequest::Look(self.story.clone());
        let account = self.now().account.clone();
        match self.engine.agent(account, look, screen).await {
            AgentAnswer::Offer(offer) => *offer,
            other => panic!("{other:?}"),
        }
    }

    /// Says yes to all that the form shows, and waits for the end of the work.
    async fn handed_over(&self) -> WorkView {
        let offer = self.look().await;
        assert!(offer.by_itself.is_some(), "the form offers it");
        let repo = &offer.repos[0];
        let agent = &repo.agents[0];
        let alone = agent.by_itself.clone().expect("it can");
        let now = self.now();
        let order = HandOver {
            story: offer.story.clone(),
            account: now.account.clone(),
            me: now.github_me.clone().map(|me| me.id),
            repo: repo.name.clone(),
            agent: Some(agent.id.clone()),
            model: alone.model,
            branch: repo.branch.clone().expect("a branch"),
            reviewer: alone.reviewer,
            words: OwnWords::of("Use sixty seconds.").expect("not too long"),
            asks_copilot: repo.asks_copilot,
            only_here: false,
            prepare: repo.prepare.clone(),
            setup: None,
            agreed_text: None,
        };

        let outcome = self.engine.work(WorkRequest::Start(Box::new(order))).await;

        let done = format!("{} is handed to claude.", self.story);
        assert_eq!(outcome, ActionOutcome::Done(done));
        self.until(Phase::Clean).await
    }

    /// What the work has begun so far, as it was saved. Some steps look first and so begin
    /// twice, and the folder is read again whenever somebody could have changed it.
    fn steps(&self, id: WorkId) -> Vec<Step> {
        let store = Store::open(&self.site.world.path("data.db")).expect("store");
        let lines = store.work_steps(id).expect("steps").items.into_iter();
        let begun = lines.filter_map(|line| match line.part {
            StepPart::Began(record) => Some(record.step),
            StepPart::Ended { .. } => None,
        });
        let mut steps: Vec<_> = begun.filter(|step| *step != Step::ReadFolder).collect();
        steps.dedup();
        steps
    }

    fn work(&self) -> WorkView {
        let now = self.now();
        let only = now.works.iter().flatten().next();
        only.expect("a work").clone()
    }

    /// The only work, once it got there or needs the user. The minutes in which it only waits
    /// for GitHub are left out.
    async fn until(&self, phase: Phase) -> WorkView {
        let end = Instant::now() + PATIENCE;
        let mut updates = self.engine.subscribe();
        loop {
            self.github.take_pushes();
            let work = self.work();
            let seen = (work.phase, &work.hold, &work.trouble);
            if work.phase == phase || work.needs_user() {
                assert_eq!(seen, (phase, &None, &None));
                return work;
            }
            assert!(Instant::now() < end, "it stays: {seen:?} {:?}", work.wait);
            let is_quiet = timeout(QUIET, updates.changed()).await.is_err();
            if is_quiet && work.phase == Phase::Checking && work.step.is_none() {
                self.clock.0.fetch_add(60, Ordering::Relaxed);
                pause();
                advance(Duration::from_secs(60)).await;
                resume();
            }
        }
    }
}

#[tokio::test]
async fn a_story_goes_from_the_form_to_a_draft_whose_findings_are_fixed() {
    let Some(whole) = Whole::new(STORY).await else {
        return;
    };
    let main = whole.site.world.commit_of("remote", "main");
    let work = whole.handed_over().await;
    let branch = work.branch.clone();

    assert_eq!(whole.steps(work.id), STEPS);
    let world = &whole.site.world;
    let shown = whole.github.shown();
    let [draft] = &shown[..] else {
        panic!("{shown:?}");
    };
    assert!(draft.is_draft);
    assert_eq!(draft.title, "PAY-155 Cache customer lookup");
    for part in [
        "Story: `PAY-155`",
        "Written by `claude`",
        "* The tests passed on the computer of the person who started the agent.",
        "* Another agent has reviewed it and found 1 point: 1 fixed.",
        "* cruisectl found nothing that is left to do.",
        "2 of 2 acceptance criteria have a proof at this commit.",
        "* `Updating a customer clears its entry`: the change adds line 2 of `src/cache.txt`.",
        "Updates clear the entry.",
    ] {
        assert!(draft.body.contains(part), "{part}: {}", draft.body);
    }
    assert_eq!(work.pr.map(|pr| pr.to_string()), Some("shop/pay#8".into()));
    let git = |words: &[&str]| world.git_in("remote", words);
    assert_eq!(git(&["rev-parse", &branch]), draft.head);
    assert_eq!(
        git(&["show", &format!("{branch}:src/cache.txt")]),
        "sixty\nforget"
    );
    assert_eq!(
        world.commit_of("remote", "main"),
        main,
        "only its own branch"
    );
    // One draft, and nothing else than its description.
    let changes = whole.github.changes();
    let (first, others) = changes.split_first().expect("a change");
    assert_eq!(first, "POST /repos/shop/pay/pulls");
    assert!(others.iter().all(|name| name == "Describe"), "{others:?}");
    // Neither a copy of the login nor a temporary folder is left.
    let is_empty = |path: &str| {
        let mut all = std::fs::read_dir(world.path("works").join(path)).expect("a folder");
        all.next().is_none()
    };
    assert!(is_empty("agent-homes/claude/steps"));
    assert!(is_empty("agent-temp"));
}

#[tokio::test]
async fn an_issue_goes_from_the_form_to_a_draft_that_closes_it() {
    let Some(whole) = Whole::new(ISSUE).await else {
        return;
    };

    let work = whole.handed_over().await;

    assert_eq!(whole.steps(work.id), STEPS);
    assert!(work.branch.contains("155"), "{}", work.branch);
    assert!(!work.branch.contains("shop"), "{}", work.branch);
    let shown = whole.github.shown();
    let [draft] = &shown[..] else {
        panic!("{shown:?}");
    };
    assert!(draft.is_draft);
    assert_eq!(draft.title, "Cache customer lookup");
    for part in ["\nCloses #155\n", "Written by `claude`"] {
        assert!(draft.body.contains(part), "{part}: {}", draft.body);
    }
    assert!(!draft.body.contains("Story: "), "{}", draft.body);
}
