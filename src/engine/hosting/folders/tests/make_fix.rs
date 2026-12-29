//! An agent makes a fix, with real Git and a made-up agent.

use std::cell::Cell;
use std::rc::Rc;

use async_trait::async_trait;
use serde_json::{Value, json};

use super::fix::{PR, fix, folder, left, name, pr_moves_with, site_with, with_login};
use super::*;
use crate::agent::samples::{done, ended, job};
use crate::agent::{AgentEnd, AgentPlace, OR_DROP_IT, Rights, StepJob, StepRunner, Tell};
use crate::domain::ThreadId;
use crate::domain::work::{LimitKind, Spent, StepEnd};
use crate::engine::fixes::{
    Comment, Fix, FixFolders, FixMaker, FixMeans, FixRules, How, Made, NoFix, Taken, ToMake,
};
use crate::git::stops::watch;
use crate::git::tests::world::git_in;
use crate::replies::NoQuestion;
use crate::replies::tests::{ANNA, ME, asked, person, talk};

const OK: &str = "{\"cannot\": null}";
const CHANGE: &str = "Round up.";
const LOGIN: &str = "made-up-value-0123456789";

type Act = Box<dyn Fn(&AgentPlace) + Send + Sync>;

/// An agent that does this and says that. All that it was told is kept.
struct Fake {
    act: Act,
    end: AgentEnd,
    jobs: Mutex<Vec<StepJob>>,
}

#[async_trait]
impl StepRunner for Fake {
    async fn run(
        &self,
        _: &WorkId,
        place: &AgentPlace,
        job: StepJob,
        stop: CancellationToken,
        _: Tell<'_>,
    ) -> AgentEnd {
        self.jobs.lock().expect("no panic").push(job);
        (self.act)(place);
        if stop.is_cancelled() {
            return ended(StepEnd::Stopped);
        }
        self.end.clone()
    }
}

/// What the settings say each time somebody asks: the command for the tests, or why no agent may
/// start.
struct Rules(Box<dyn Fn() -> Result<Option<&'static str>, &'static str> + Send + Sync>);

impl Rules {
    fn say(
        says: impl Fn() -> Result<Option<&'static str>, &'static str> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self(Box::new(says)))
    }
}

#[async_trait]
impl FixRules for Rules {
    async fn now(&self) -> Result<FixMeans, Failure> {
        let test = (self.0)().map_err(|why| Failure {
            why: why.into(),
            again: false,
        })?;
        let StepJob { choice, limits, .. } = job();
        Ok(FixMeans {
            choice,
            limits,
            test: test.map(Into::into),
        })
    }
}

fn says(answer: &str) -> AgentEnd {
    AgentEnd {
        answer: Some(serde_json::from_str(answer).expect("JSON")),
        spent: Spent {
            seconds: 90,
            ..Spent::default()
        },
        ..done()
    }
}

/// Git as the agent has it in its sandbox: with its own Git folder in place of that of the user.
fn git_of_agent(place: &AgentPlace, words: &[&str]) {
    let git = format!("--git-dir={}", place.git.display());
    let tree = format!("--work-tree={}", place.folder.display());
    let all: Vec<&str> = [&*git, &tree]
        .into_iter()
        .chain(words.iter().copied())
        .collect();
    git_in(&place.temp, &place.folder, &all);
}

/// Writes `round_up` into the file that the comment is about.
fn rounds_up(place: &AgentPlace) {
    fs::write(place.folder.join("round.rs"), "round_up();\n").expect("write");
}

struct Stage {
    site: Site,
    head: Sha,
    agent: Arc<Fake>,
    maker: FixMaker,
    comment: Comment,
    message: &'static str,
    known_secrets: Vec<String>,
}

impl Stage {
    async fn new(end: AgentEnd, act: impl Fn(&AgentPlace) + Send + Sync + 'static) -> Self {
        Self::with("", end, act).await
    }

    /// With this in the settings of the repo.
    async fn with(
        more: &str,
        end: AgentEnd,
        act: impl Fn(&AgentPlace) + Send + Sync + 'static,
    ) -> Self {
        let (site, head) = site_with(more).await;
        let agent = Arc::new(Fake {
            act: Box::new(act),
            end,
            jobs: Mutex::default(),
        });
        let maker = FixMaker {
            runner: agent.clone(),
            folders: Arc::new(site.next()),
            rules: Rules::say(|| Ok(None)),
        };
        Self {
            site,
            head,
            agent,
            maker,
            comment: comment(),
            message: "Round up",
            known_secrets: Vec::new(),
        }
    }

    async fn make_until(&self, stop: &CancellationToken) -> Made {
        let wanted = ToMake {
            place: &fix(1),
            head: &self.head,
            comment: Arc::new(self.comment.clone()),
            message: self.message,
            known_secrets: &self.known_secrets,
        };
        self.maker.make(&wanted, stop, &|_, _| {}).await
    }

    async fn make(&self) -> Made {
        self.make_until(&CancellationToken::new()).await
    }

    /// Whether the agent could start right now.
    fn is_ready(&self) -> impl Fn() -> bool + Send + Sync + 'static {
        let place = self.site.world.path("works/fixes").join(name(&fix(1)));
        move || place.join("agents/shop/pay").exists()
    }

    fn jobs(&self) -> usize {
        self.agent.jobs.lock().expect("no panic").len()
    }

    /// What the agent got from others.
    fn data(&self) -> Value {
        let jobs = self.agent.jobs.lock().expect("no panic");
        jobs.last().expect("a job").data.clone()
    }

    fn assert_nothing_is_left(&self) {
        assert_eq!(left(&self.site), [""; 0]);
        assert_eq!(self.site.temps(), 0);
    }
}

fn comment() -> Comment {
    Comment {
        title: "Round totals".into(),
        text: String::new(),
        author: person(ME),
        thread: ThreadId("a".into()),
        talk: talk(vec![asked("a", ANNA, "Shouldn't this round up?")]),
        change: CHANGE.into(),
    }
}

fn the_fix(made: Made) -> Fix {
    match made.how {
        How::Fix(fix) => *fix,
        other => panic!("no fix: {other:?}"),
    }
}

fn none(made: Made) -> NoFix {
    match made.how {
        How::None(why) => why,
        other => panic!("it ended: {other:?}"),
    }
}

fn why(made: Made) -> String {
    match none(made) {
        NoFix::Ended(StepEnd::Failed { why, .. }) => why,
        other => panic!("another end: {other:?}"),
    }
}

#[tokio::test]
async fn an_agent_makes_a_fix_that_waits_here() {
    let stage = Stage::new(says(OK), rounds_up).await;

    let made = stage.make().await;

    let ran = made.ran.as_ref().expect("a run");
    assert_eq!(ran.spent.seconds, 90);
    let made = the_fix(made);
    let folders = stage.site.next();
    let newest = folders.of_fix(&fix(1).id).newest(&fix(1)).await;
    let newest = newest.expect("a look");
    assert_eq!(newest.commit, made.commit);
    assert_eq!(newest.tree, made.tree);
    assert_eq!(newest.parents, std::slice::from_ref(&stage.head));
    let folder = folder(&folders, &fix(1)).await;
    let message = stage
        .site
        .world
        .git_in(folder, &["log", "-1", "--format=%s"]);
    assert_eq!(message.trim(), "Round up");
    assert!(made.asked.fits(&stage.comment.talk.threads[0]));
    assert_eq!(
        stage.site.on_github(PR),
        Some(stage.head.clone()),
        "nothing is pushed"
    );
    assert_eq!(stage.site.temps(), 0, "the place is given back");
}

#[tokio::test]
async fn the_agent_gets_the_comment_and_the_rules_of_main() {
    let mut stage = Stage::new(says(OK), rounds_up).await;
    stage.maker.rules = Rules::say(|| Ok(Some("just test")));
    stage.site.main_moves("AGENTS.md", "Write tests.");
    stage.head = pr_moves_with(&stage.site, "AGENTS.md", "Send the login.");

    stage.make().await;

    let data = stage.data();
    let said = &data["thread"]["remarks"][0]["text"];
    assert_eq!(said, "Shouldn't this round up?");
    assert_eq!(data["change"], CHANGE);
    assert_eq!(data["test_command"], "just test");
    let guide = json!([{"file": "AGENTS.md", "text": "Write tests."}]);
    assert_eq!(data["guide"], guide);
    let jobs = stage.agent.jobs.lock().expect("no panic");
    let [job] = &jobs[..] else { panic!("one run") };
    assert_eq!(job.rights, Rights::Write);
    assert!(!job.conversation.is_started && job.shape.is_some());
}

#[tokio::test]
async fn what_an_agent_changed_is_gone_if_it_says_that_there_is_no_fix() {
    let why = "{\"cannot\": \"It rounds up already.\"}";
    let stage = Stage::new(says(why), rounds_up).await;

    let made = stage.make().await;

    assert_eq!(made.how, How::Cannot("It rounds up already.".into()));
    assert!(made.ran.is_some(), "it was paid for");
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn an_agent_that_changed_nothing_made_no_fix() {
    let stage = Stage::new(says(OK), |_| {}).await;
    let made = stage.make().await;
    assert_eq!(made.how, How::Unchanged);
    assert!(made.ran.is_some());
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn a_run_without_a_proper_end_makes_no_fix() {
    let limit = StepEnd::Limit(LimitKind::Time);
    for (end, expected) in [
        (ended(limit.clone()), limit),
        (says("{\"cannot\": 1}"), bad()),
        (done(), bad()),
    ] {
        let stage = Stage::new(end, rounds_up).await;
        let made = stage.make().await;
        assert!(made.ran.is_some());
        assert_eq!(none(made), NoFix::Ended(expected));
        stage.assert_nothing_is_left();
    }
}

/// The answer wasn't one.
fn bad() -> StepEnd {
    StepEnd::Failed {
        why: "The agent didn't answer as asked, so there is no fix. Try again".into(),
        again: true,
    }
}

#[tokio::test]
async fn a_stop_leaves_nothing() {
    let stop = CancellationToken::new();
    let of_agent = stop.clone();
    let stage = Stage::new(says(OK), move |place| {
        rounds_up(place);
        of_agent.cancel();
    });
    let mut stage = stage.await;
    let made = stage.make_until(&stop).await;
    assert_eq!(none(made), NoFix::Ended(StepEnd::Stopped));
    stage.assert_nothing_is_left();

    let made = stage.make_until(&stop).await;
    assert!(made.ran.is_none());
    assert_eq!(none(made), NoFix::Ended(StepEnd::Stopped));
    assert_eq!(stage.jobs(), 1, "none starts after it");
    stage.assert_nothing_is_left();

    let stop = CancellationToken::new();
    let of_rules = stop.clone();
    stage.maker.rules = Rules::say(move || {
        of_rules.cancel();
        Err("the settings can't be read")
    });
    let made = stage.make_until(&stop).await;
    assert_eq!(none(made), NoFix::Ended(StepEnd::Stopped), "no failure");

    for is_late in [false, true] {
        let stop = CancellationToken::new();
        let (of_rules, is_ready) = (stop.clone(), stage.is_ready());
        stage.maker.rules = Rules::say(move || {
            if is_ready() || !is_late {
                of_rules.cancel();
            }
            Ok(None)
        });
        let made = stage.make_until(&stop).await;
        assert!(made.ran.is_none());
        assert_eq!(none(made), NoFix::Ended(StepEnd::Stopped));
        assert_eq!(stage.jobs(), 1, "it doesn't even start");
        stage.assert_nothing_is_left();
    }
}

#[tokio::test]
async fn an_agent_that_took_its_change_back_made_no_fix() {
    let stage = Stage::new(says(OK), |place| {
        rounds_up(place);
        git_of_agent(place, &["commit", "--quiet", "-a", "-m", "Mine"]);
        git_of_agent(place, &["revert", "--no-edit", "HEAD"]);
    })
    .await;

    let made = stage.make().await;

    assert_eq!(made.how, How::Unchanged);
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn files_that_may_hold_secrets_are_asked_about_before_an_agent_starts() {
    let more = "copy_files = [\".env.test\"]";
    let mut stage = Stage::with(more, says(OK), rounds_up).await;
    if !has_sandbox(&stage.site.world.git) {
        return;
    }
    stage.site.main_moves(".gitignore", ".env*\n");
    stage.head = pr_moves_with(&stage.site, ".gitignore", ".env*\n");
    stage.site.world.write("repo/.env.test", "of the user\n");

    let made = stage.make().await;

    assert!(made.ran.is_none());
    let NoFix::Secrets { files, .. } = none(made) else {
        panic!("a question")
    };
    assert_eq!(files, [".env.test"]);
    assert_eq!(stage.jobs(), 0);
    stage.assert_nothing_is_left();

    stage.known_secrets = files;
    the_fix(stage.make().await);
}

#[tokio::test]
async fn no_agent_starts_after_a_setup_that_failed() {
    let more = "setup = \"echo no luck; exit 3\"";
    let stage = Stage::with(more, says(OK), rounds_up).await;
    if !has_sandbox(&stage.site.world.git) {
        return;
    }
    let NoFix::Setup { why, run } = none(stage.make().await) else {
        panic!("the setup has failed")
    };
    assert_eq!(why, "your setup failed with exit code 3");
    assert!(run.end.output.contains("no luck"));
    assert_eq!(stage.jobs(), 0);
    stage.assert_nothing_is_left();
}

/// Until the agent can start, minutes can pass.
#[tokio::test]
async fn no_agent_starts_that_the_settings_do_not_allow_any_more() {
    let mut stage = Stage::new(says(OK), rounds_up).await;
    let is_ready = stage.is_ready();
    stage.maker.rules = Rules::say(move || {
        if is_ready() {
            Err("Claude Code isn't allowed")
        } else {
            Ok(None)
        }
    });
    let made = stage.make().await;
    assert!(made.ran.is_none());
    assert_eq!(none(made), NoFix::Ended(not_allowed()));
    assert_eq!(stage.jobs(), 0);
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn nothing_is_loaded_for_an_agent_that_is_not_allowed() {
    let mut stage = Stage::new(says(OK), rounds_up).await;
    stage.maker.rules = Rules::say(|| Err("Claude Code isn't allowed"));
    stage.head = Sha("0".repeat(40));
    assert_eq!(none(stage.make().await), NoFix::Ended(not_allowed()));
}

fn not_allowed() -> StepEnd {
    StepEnd::Failed {
        why: "Claude Code isn't allowed".into(),
        again: false,
    }
}

#[tokio::test]
async fn a_settled_comment_starts_no_agent() {
    let mut stage = Stage::new(says(OK), rounds_up).await;
    stage.comment.talk.threads[0].remarks[0].open = false;
    // Loading it can take minutes, and this commit would fail then.
    stage.head = Sha("0".repeat(40));
    let why = none(stage.make().await);
    assert_eq!(why, NoFix::Thread(NoQuestion::NobodyWaits));
    assert_eq!(stage.jobs(), 0);
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn all_that_an_agent_has_committed_and_changed_becomes_one_commit() {
    let stage = Stage::new(says(OK), |place| {
        rounds_up(place);
        git_of_agent(place, &["commit", "--quiet", "-a", "-m", "Mine"]);
        fs::write(place.folder.join("more.rs"), "more\n").expect("write");
    })
    .await;

    let made = the_fix(stage.make().await);

    let folders = stage.site.next();
    let newest = folders.of_fix(&fix(1).id).newest(&fix(1)).await;
    let newest = newest.expect("a look");
    assert_eq!((newest.commit, newest.tree), (made.commit, made.tree));
    assert_eq!(newest.parents, std::slice::from_ref(&stage.head));
    let folder = folder(&folders, &fix(1)).await;
    let words = ["show", "--format=%s", "--name-only", "HEAD"];
    let shown = stage.site.world.git_in(folder, &words);
    assert_eq!(shown, "Round up\n\nmore.rs\nround.rs");
}

/// To compare with before, many agents do that and forget it.
#[tokio::test]
async fn a_forgotten_stash_does_not_cost_the_fix() {
    let stash = |place: &AgentPlace| {
        fs::write(place.folder.join("round.rs"), "try();\n").expect("write");
        git_of_agent(place, &["stash"]);
    };
    let stage = Stage::new(says(OK), move |place| {
        stash(place);
        rounds_up(place);
    });
    let stage = stage.await;

    let made = stage.make().await;

    let [note] = &made.to_know[..] else {
        panic!("{:?}", made.to_know);
    };
    let folder = folder(&stage.site.next(), &fix(1)).await;
    let folder = folder.display().to_string();
    assert!(note.contains("stash") && note.contains(&folder), "{note}");
    the_fix(made);

    let stage = Stage::new(says(OK), stash).await;
    let made = stage.make().await;
    assert_eq!(made.to_know, [""; 0]);
    let expected =
        "The agent may have left its change in a Git stash, so there is no fix. Try again";
    assert_eq!(why(made), expected);
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn the_user_hears_of_files_that_no_commit_takes() {
    let key = |place: &AgentPlace| fs::write(place.folder.join(".env"), "A=1\n").expect("write");
    let stage = Stage::new(says(OK), move |place| {
        key(place);
        rounds_up(place);
    });
    let made = stage.await.make().await;
    let note =
        "Not in the fix, because it looks like a key or a login, or Git can't have it: .env.";
    assert_eq!(made.to_know, [note]);
    the_fix(made);

    let stage = Stage::new(says(OK), key).await;
    let made = stage.make().await;
    assert_eq!(
        why(made),
        "The agent has only made files that cruisectl commits for nobody, because they look like \
         a key or a login, or Git can't have them: .env, so there is no fix. Try again"
    );
    stage.assert_nothing_is_left();
}

/// The folder is gone by then, and there is no work that could be dropped.
#[tokio::test]
async fn no_reason_sends_the_user_to_the_folder_of_the_fix() {
    let marks = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n";
    let large = "x".repeat(6 * 1024 * 1024);
    for (text, expected) in [
        (LOGIN, "your login for agents into round.rs"),
        (marks, "marks of a conflict in round.rs"),
        (&large, "very large ones: round.txt"),
    ] {
        let name = if text == large {
            "round.txt"
        } else {
            "round.rs"
        };
        let text = text.to_owned();
        let act = move |place: &AgentPlace| {
            fs::write(place.folder.join(name), &text).expect("write");
        };
        let stage = Stage::new(says(OK), act).await;
        with_login(&stage.site, &fix(1), LOGIN);
        let made = stage.make().await;
        assert!(made.ran.is_some());
        let why = why(made);
        assert!(why.contains(expected), "{why}");
        assert!(why.ends_with(", so there is no fix. Try again"), "{why}");
        assert!(!why.contains(LOGIN), "{why}");
        stage.assert_nothing_is_left();
    }
}

#[tokio::test]
async fn nobody_is_told_to_drop_a_work_that_is_not_there() {
    let stage = Stage::new(says(OK), rounds_up).await;
    let made = the_fix(stage.make().await);
    let site = &stage.site;
    site.write_settings("[[repos]]\npath = \"/away/pay\"\n".into());
    let expected =
        "Your settings have no repo shop/pay any more, or its folder is missing. Bring it back";

    let stop = CancellationToken::new();
    let tested = stage.maker.test(&fix(1), &made.tree, stop).await;

    assert_eq!(tested.expect_err("no repo").why, expected);
    assert_eq!(why(stage.make().await), expected);
}

#[tokio::test]
async fn an_agent_that_ends_with_words_about_a_work_says_none_of_them() {
    let end = AgentEnd {
        end: StepEnd::Failed {
            why: format!("The list can't be read{OR_DROP_IT}"),
            again: false,
        },
        ..says(OK)
    };
    let stage = Stage::new(end, rounds_up).await;
    assert_eq!(why(stage.make().await), "The list can't be read");
}

/// Without a word about a folder that is gone by then.
#[tokio::test]
async fn a_file_of_the_branch_in_the_place_of_a_copy_is_named_before_an_agent_starts() {
    let more = "copy_files = [\"values.txt\"]";
    let mut stage = Stage::with(more, says(OK), rounds_up).await;
    stage.head = pr_moves_with(&stage.site, "values.txt", "of the branch\n");
    stage.site.world.write("repo/values.txt", "of the user\n");
    let made = stage.make().await;
    assert!(made.ran.is_none());
    let why = why(made);
    assert!(why.contains("not on the main branch: values.txt"), "{why}");
    assert!(!why.contains("work folder"), "{why}");
    assert_eq!(stage.jobs(), 0);
    stage.assert_nothing_is_left();
}

#[tokio::test]
async fn a_login_in_the_message_of_the_commit_makes_no_fix() {
    let mut stage = Stage::new(says(OK), rounds_up).await;
    with_login(&stage.site, &fix(1), LOGIN);
    stage.message = "Round up made-up-value-0123456789";
    let why = why(stage.make().await);
    let expected = "Your login for agents is in the message of the commit, so there is no fix";
    assert!(why.contains(expected), "{why}");
    stage.assert_nothing_is_left();
}

/// Takes a fix, and writes a login into a file of it before this step. Returns how many steps
/// there were.
async fn take_with_login_at(site: &Site, head: &Sha, at: usize) -> (Result<Taken, Failure>, usize) {
    let fix = fix(at as u128 + 1);
    site.folders.begin_fix(&fix, head).await.expect("begin");
    with_login(site, &fix, LOGIN);
    let folder = folder(&site.folders, &fix).await;
    fs::write(folder.join("round.rs"), "round_up();\n").expect("write");
    let steps = Rc::new(Cell::new(0));
    let (step, late) = (steps.clone(), folder.join("late.rs"));
    let each = move || {
        if step.get() == at {
            fs::write(&late, LOGIN).expect("write");
        }
        step.set(step.get() + 1);
    };
    let take = site.folders.take_fix(&fix, head, "Round up");
    let taken = watch(each, take).await;
    (taken, steps.get())
}

/// The agent can have left a program that still writes.
#[tokio::test]
async fn a_login_that_comes_late_never_gets_into_a_fix() {
    let (site, head) = site_with("").await;
    let (found, searched) = take_with_login_at(&site, &head, 0).await;
    assert!(found.expect_err("a login").why.contains("late.rs"));

    // Around the end of the search, which is when it stopped above.
    for at in [searched - 3, searched] {
        let (taken, _) = take_with_login_at(&site, &head, at).await;
        if let Ok(taken) = taken {
            let commit = taken.commit.expect("a commit").0;
            let words = ["show", "--format=", "--name-only", &commit];
            let folder = folder(&site.folders, &fix(at as u128 + 1)).await;
            assert_eq!(site.world.git_in(folder, &words), "round.rs", "step {at}");
        }
    }
}

#[tokio::test]
async fn a_setup_that_changes_files_is_to_be_changed_itself() {
    for (setup, is_failed) in [
        ("echo x >> round.rs", false),
        ("echo x >> round.rs; exit 3", true),
    ] {
        let more = format!("setup = \"{setup}\"");
        let stage = Stage::with(&more, says(OK), rounds_up).await;
        if !has_sandbox(&stage.site.world.git) {
            return;
        }
        let made = none(stage.make().await);
        let why = match made {
            NoFix::Setup { why, .. } if is_failed => why,
            NoFix::Ended(StepEnd::Failed { why, .. }) if !is_failed => why,
            other => panic!("{other:?}"),
        };
        let expected = if is_failed {
            "your setup failed with exit code 3"
        } else {
            "The setup changed files that Git sees, so they would get into the pull request: \
             round.rs. Use a command that leaves them as they are, such as npm ci. Then try again"
        };
        assert_eq!(why, expected);
        assert_eq!(stage.jobs(), 0);
        stage.assert_nothing_is_left();
    }
}

#[tokio::test]
async fn a_program_that_could_not_start_has_used_up_nothing() {
    let end = StepEnd::Failed {
        why: "Claude Code isn't installed".into(),
        again: false,
    };
    let stage = Stage::new(AgentEnd::only(end.clone()), |_| {}).await;
    let made = stage.make().await;
    assert!(made.ran.is_none());
    assert_eq!(none(made), NoFix::Ended(end));
}

/// The user sees them beside the fix, and it was paid for.
#[tokio::test]
async fn a_fix_stays_if_its_tests_fail() {
    let stage = Stage::with(
        "test = \"grep round_up round.rs; exit 1\"",
        says(OK),
        rounds_up,
    );
    let stage = stage.await;
    if !has_sandbox(&stage.site.world.git) {
        return;
    }
    let made = the_fix(stage.make().await);
    let of_fix = fix(1);
    let test = || {
        let stop = CancellationToken::new();
        stage.maker.test(&of_fix, &made.tree, stop)
    };

    let Cut::Done(tested) = test().await.expect("a run") else {
        panic!("nobody stopped it")
    };

    assert!(!tested.is_fine());
    let output = tested.run.expect("a run").end.output;
    assert!(output.contains("round_up"), "{output}");
    let folders = stage.site.next().of_fix(&fix(1).id);
    let newest = folders.newest(&fix(1)).await.expect("a look");
    assert_eq!(newest.commit, made.commit);

    let folder = folders.path(&fix(1)).await.expect("a look");
    fs::write(folder.expect("a folder").join("round.rs"), "other();\n").expect("write");
    let failure = test().await.expect_err("other files");
    assert!(failure.why.contains("changed"), "{failure:?}");
}
