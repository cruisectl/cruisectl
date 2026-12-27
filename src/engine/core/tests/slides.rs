//! What slides can be about, as Jira, GitHub and the works of agents know it together.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::fake::{after, failing};
use super::login::Two;
use super::noted::{BREAK, run_sql};
use super::*;
use crate::domain::report::{MOST_DAYS, Missing, Period, ReportOf, Zone};
use crate::domain::slides::{DemoMaterial, DemoStory, PrLine, StoryState};
use crate::domain::work::{Step as LoopStep, WorkId, Yield};
use crate::domain::{BoardKind, Content, IssueId, SprintItem, SprintState, Subject};
use crate::engine::report::tests::*;
use crate::ports::{ActivePr, GitHubActivity};

const FINISHED: &str = "PAY-130";

impl Setup {
    async fn try_material(&self, of: ReportOf) -> Result<DemoMaterial, String> {
        match *self.engine.look_at(Subject::Slides(of)).await? {
            Content::Slides(material) => Ok(*material),
            other => panic!("{other:?}"),
        }
    }

    async fn material(&self) -> DemoMaterial {
        self.try_material(sprint()).await.expect("the stories")
    }
}

/// Its sprint started some days ago, as the made-up Jira lives in the past.
async fn with_sprint() -> Setup {
    let t = synced_engine().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(24 * 10));
    };
    t
}

fn sprint() -> ReportOf {
    ReportOf::Sprint(42, Zone::of(&TimeZone::UTC))
}

/// The days around now.
fn these_days() -> ReportOf {
    let day = SignedDuration::from_hours(24);
    let now = Timestamp::now();
    let period = Period::around(now - day, now + day, &TimeZone::UTC);
    ReportOf::Days(period.expect("a period"))
}

fn of<'a>(material: &'a DemoMaterial, name: &str) -> &'a DemoStory {
    let mut stories = material.stories.iter();
    let found = stories.find(|candidate| candidate.story.key == key(name));
    found.unwrap_or_else(|| panic!("{name} isn't there"))
}

fn names(material: &DemoMaterial, state: StoryState) -> Vec<&str> {
    let stories = material.stories.iter();
    let stories = stories.filter(|candidate| candidate.state == state);
    stories.map(|x| x.story.key.0.as_str()).collect()
}

fn missing(material: &DemoMaterial) -> Vec<Missing> {
    material.unread.iter().map(|unread| unread.what).collect()
}

fn beside(name: &str, is_done: bool, of: Option<&str>) -> SprintItem {
    SprintItem {
        id: IssueId(name.replace("WEB-", "300")),
        key: key(name),
        title: format!("The story {name}"),
        is_done,
        sub_task_of: of.map(key),
        is_on_board: false,
    }
}

#[tokio::test(start_paused = true)]
async fn a_sprint_tells_its_stories_and_what_the_finished_ones_promise() {
    let t = with_sprint().await;
    t.act(move_to(STORY, "Done")).await;

    let material = t.material().await;

    let board = t.now();
    let known = board.sprints.iter().find(|sprint| sprint.id == 42);
    let known = known.expect("the sprint");
    assert_eq!(material.title, known.name);
    assert_eq!(material.goal.as_ref(), Some(&known.goal));
    assert_eq!(names(&material, StoryState::Done), [STORY, FINISHED]);
    assert!(names(&material, StoryState::Open).contains(&"PAY-133"));

    let (told, story) = (of(&material, STORY), t.story(STORY));
    assert_eq!(told.story.title.as_ref(), Some(&story.title));
    assert_eq!((&told.kind, told.points), (&story.kind, story.points));
    assert!(!told.criteria.is_empty());
    assert_eq!(of(&material, FINISHED).kind, "Task");
    assert_eq!(missing(&material), []);
}

#[tokio::test(start_paused = true)]
async fn stories_of_other_boards_are_told_and_sub_tasks_are_not() {
    let t = with_sprint().await;
    t.fake.put_beside(beside("WEB-1", true, None));
    t.fake.put_beside(beside("WEB-2", true, Some(FINISHED)));

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done), [FINISHED, "WEB-1"]);
    // The made-up Jira has no page of it.
    assert_eq!(missing(&material), [Missing::Criteria]);
}

/// Each is a question to Jira, and nobody shows an unfinished one.
#[tokio::test(start_paused = true)]
async fn only_finished_stories_are_read_in_full() {
    let t = with_sprint().await;
    t.fake.details_of.lock().expect("lock").clear();

    t.material().await;

    assert_eq!(*t.fake.details_of.lock().expect("lock"), [key(FINISHED)]);
}

#[tokio::test(start_paused = true)]
async fn a_finished_story_that_cant_be_read_stays_and_is_named() {
    let t = with_sprint().await;
    t.fake.on_story(failing(PortError::Offline));

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done), [FINISHED]);
    assert_eq!(of(&material, FINISHED).criteria, [""; 0]);
    let gap = &material.unread[0];
    assert_eq!(gap.what, Missing::Criteria);
    assert_eq!(gap.place.as_deref(), Some(FINISHED));
}

/// Somebody waits for it.
#[tokio::test(start_paused = true)]
async fn a_slow_jira_costs_criteria_and_not_the_stories() {
    let t = with_sprint().await;
    let finished = [FINISHED, STORY, "PAY-158", "PAY-129", "PAY-155", "PAY-157"];
    for name in &finished[1..] {
        let moved = t.act(move_to(name, "Done")).await;
        assert!(!matches!(moved, Failed(_)), "{name}: {moved:?}");
    }
    t.fake.on_story(after(600));

    let began = Instant::now();
    let material = t.material().await;

    assert!(began.elapsed() < Duration::from_secs(30));
    assert_eq!(names(&material, StoryState::Done).len(), finished.len());
    assert_eq!(missing(&material), [Missing::Criteria]);
    let place = material.unread[0].place.as_deref().unwrap_or_default();
    assert!(place.ends_with(" and 1 more"), "{place}");
    assert_eq!(place.matches("PAY-").count(), 5, "{place}");

    // The list of the stories may take longer than one of them.
    t.fake.on_story(after(1));
    t.fake.look_takes(Duration::from_secs(20));
    let began = Instant::now();
    let material = t.material().await;
    assert_eq!(missing(&material), []);
    // Not all at once: Jira counts the questions.
    assert!(began.elapsed() >= Duration::from_secs(22));
}

#[tokio::test(start_paused = true)]
async fn different_reasons_are_not_told_as_one() {
    let t = with_sprint().await;
    t.fake.on_story(failing(PortError::Offline));
    t.fake.put_beside(beside("WEB-1", true, None));

    let material = t.material().await;

    assert_eq!(missing(&material), [Missing::Criteria]);
    let why = &material.unread[0].why;
    assert!(why.starts_with("The first of them: "), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_sprint_without_a_goal_has_none() {
    let t = with_sprint().await;
    t.fake.edit_sprint(|sprint| sprint.goal = "  ".into());

    assert_eq!(t.material().await.goal, None);
}

#[tokio::test(start_paused = true)]
async fn of_very_many_finished_stories_the_last_ones_come_without_criteria() {
    let t = with_sprint().await;
    for number in 100..140 {
        t.fake
            .put_beside(beside(&format!("WEB-{number}"), true, None));
    }
    t.fake.details_of.lock().expect("lock").clear();

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done).len(), 41);
    assert_eq!(t.fake.details_of.lock().expect("lock").len(), 30);
    // One gap for those that failed, and one for those that nobody asked for.
    assert_eq!(missing(&material), [Missing::Criteria; 2]);
    let place = material.unread[1].place.as_deref().unwrap_or_default();
    assert!(place.starts_with("WEB-129, "), "{place}");
}

#[tokio::test(start_paused = true)]
async fn a_story_has_its_pull_requests_and_each_once() {
    let t = with_sprint().await;
    let mut did = github(REPO, "feat/pay-130", [opened(later(0), REPO)]);
    did.prs[0].names = vec![key(FINISHED)];
    let page = "https://github.com/shop/pay/pull/7";
    let without_page = did.facts.items[0].clone();
    did.facts.items.insert(0, without_page);
    did.facts.items[1].link = Some(page.into());
    // GitHub tells of one on the board too.
    let on_board = t.now();
    let known = on_board.prs.iter().find(|pr| pr.story.is_some());
    let known = known.expect("one with a story");
    let twice = ActivePr {
        id: known.id.clone(),
        branch: String::new(),
        names: known.story.iter().cloned().collect(),
        ..did.prs[0].clone()
    };
    did.prs.push(twice);
    t.fake.did_on_github(did);

    let material = t.material().await;

    let own = PrLine {
        pr: pr_of(REPO),
        link: Some(page.into()),
    };
    assert_eq!(of(&material, FINISHED).prs, [own]);
    // Those that are on the board come with their pages too.
    let known = on_board.prs.iter().filter(|pr| pr.story.is_some());
    let mut count = 0;
    for pr in known {
        let story = pr.story.as_ref().expect("a story");
        let line = PrLine {
            pr: pr.id.clone(),
            link: Some(pr.url.clone()),
        };
        let all = of(&material, &story.0).prs.iter();
        let found: Vec<&PrLine> = all.filter(|x| x.pr == line.pr).collect();
        assert_eq!(found, [&line], "{story}");
        count += 1;
    }
    assert!(count > 1);
    assert_eq!(missing(&material), []);
}

#[tokio::test(start_paused = true)]
async fn a_story_says_whether_an_agent_worked_on_it() {
    let t = with_sprint().await;
    assert!(!of(&t.material().await, STORY).by_agent);
    let mut saved = work(None);
    saved.work.since = Timestamp::now();
    t.save_work(&saved, &[]);

    let material = t.material().await;

    assert!(of(&material, STORY).by_agent);
    assert!(!of(&material, FINISHED).by_agent);
    // The work knows its pull request, also if GitHub doesn't tell.
    let pr = pr_of(REPO);
    assert!(of(&material, STORY).prs.iter().any(|line| line.pr == pr));
}

#[tokio::test(start_paused = true)]
async fn an_agent_in_a_terminal_counts_too() {
    let t = with_sprint().await;
    t.write_log(&[line(Timestamp::now(), "start claude", STORY)]);

    let material = t.material().await;

    assert!(of(&material, STORY).by_agent);
    assert!(!of(&material, FINISHED).by_agent);
}

/// Otherwise the slides could hide that an agent did it.
#[tokio::test(start_paused = true)]
async fn what_cant_be_read_of_agents_is_named_once() {
    let sqls = [
        "UPDATE works SET beside = 'hidden'",
        "INSERT INTO action_log (entry) VALUES ('hidden')",
        // As if an older version had thrown them away.
        "DELETE FROM works",
    ];
    for sql in sqls {
        let t = with_sprint().await;
        for id in 1..3 {
            let mut saved = work(None);
            saved.work.id = WorkId(Uuid::from_u128(id));
            let given = Yield::Nothing;
            let steps = step(Timestamp::now(), LoopStep::Build, given, 60);
            t.save_work(&saved, &steps);
        }
        run_sql(&t, sql);

        assert_eq!(missing(&t.material().await), [Missing::WhoDidIt], "{sql}");
    }
}

#[tokio::test(start_paused = true)]
async fn without_github_or_the_log_the_stories_are_told() {
    let t = with_sprint().await;
    run_sql(&t, BREAK);
    t.fake.github_did.lock().expect("lock").1 = Err(PortError::Offline);

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done), [FINISHED]);
    let mut all = missing(&material);
    all.dedup();
    assert_eq!(all, [Missing::PullRequests, Missing::WhoDidIt]);
}

/// What is missing about reviews and commits says nothing about a slide.
#[tokio::test(start_paused = true)]
async fn only_gaps_that_matter_for_slides_are_named() {
    let t = with_sprint().await;
    let mut did = GitHubActivity::default();
    did.facts.unread = [Missing::Reviews, Missing::PullRequests, Missing::Commits]
        .map(|what| crate::domain::report::Unread {
            what,
            place: None,
            why: "No answer.".into(),
        })
        .into();
    t.fake.did_on_github(did);

    assert_eq!(missing(&t.material().await), [Missing::PullRequests]);
}

#[tokio::test(start_paused = true)]
async fn without_jira_there_is_nothing_to_show() {
    let t = with_sprint().await;
    t.fake.on_looks([Some(PortError::Offline)]);

    let began = Instant::now();
    t.fake.github_did.lock().expect("lock").0 = Duration::from_secs(20);
    let why = t.try_material(sprint()).await.expect_err("nothing");

    assert_eq!(why, PortError::Offline.to_string());
    // Nobody waits for GitHub then.
    assert!(began.elapsed() < Duration::from_secs(20));
}

#[tokio::test(start_paused = true)]
async fn a_sprint_that_hasnt_started_has_no_slides() {
    let t = with_sprint().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| sprint.state = SprintState::Future;

    let why = t.try_material(sprint()).await.expect_err("nothing");

    assert!(why.contains("hasn't started"), "{why}");
}

/// Nobody asked for the pull requests of its first days.
#[tokio::test(start_paused = true)]
async fn a_very_long_sprint_says_that_pull_requests_can_be_missing() {
    let t = with_sprint().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(24 * 200));
    };

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done), [FINISHED]);
    assert_eq!(missing(&material), [Missing::PullRequests]);
    let why = &material.unread[0].why;
    assert!(why.contains(&MOST_DAYS.to_string()), "{why}");
}

/// A board without sprints has no list of what was finished when.
#[tokio::test(start_paused = true)]
async fn days_have_the_finished_stories_of_the_board() {
    let t = with_sprint().await;
    let changed = |name: &str, hours: i64| {
        let at = Timestamp::now() - SignedDuration::from_hours(hours);
        t.engine.change(|state| {
            let mut stories = state.board.stories.iter_mut();
            let story = stories.find(|story| story.key == key(name));
            story.expect("the story").updated = Some(at);
        });
    };
    changed(FINISHED, 24 * 20);
    let before = t.try_material(these_days()).await.expect("the stories");
    assert_eq!(names(&before, StoryState::Done), [""; 0]);
    changed(FINISHED, 1);

    let material = t.try_material(these_days()).await.expect("the stories");

    assert_eq!(names(&material, StoryState::Done), [FINISHED]);
    let open = names(&material, StoryState::Open);
    assert!(open.contains(&STORY));
    // What is only in the backlog isn't next.
    assert!(!open.contains(&"PAY-160"), "{open:?}");
    assert_eq!((material.title.as_str(), &material.goal), ("", &None));
    // Nobody knows the day on which each was finished, and that is said.
    assert_eq!(missing(&material), [Missing::Something]);
}

#[tokio::test(start_paused = true)]
async fn only_what_is_on_the_board_now_is_told_in_its_order() {
    let t = synced_engine().await;
    let told = async |board: BoardKind| {
        t.engine.change(|state| {
            state.board.board = board;
            for story in &mut state.board.stories {
                // The last one comes first.
                story.rank = 1000 - u32::from(story.key.0 == STORY);
                story.sprint = match &*story.key.0 {
                    "PAY-160" => None,
                    "PAY-163" => Some(43),
                    _ => Some(42),
                };
                let is_part = story.key.0 == "PAY-133";
                story.sub_task_of = is_part.then(|| key(FINISHED));
            }
        });
        let material = t.try_material(these_days()).await.expect("the stories");
        let open = names(&material, StoryState::Open);
        assert_eq!(open[0], STORY, "{board:?}");
        assert!(!open.contains(&"PAY-133"), "{board:?}");
        ["PAY-160", "PAY-163"].map(|name| open.contains(&name))
    };

    // The backlog, and a sprint that hasn't started.
    assert_eq!(told(BoardKind::Sprints).await, [false, false]);
    assert_eq!(told(BoardKind::ColumnsAndBacklog).await, [false, true]);
    assert_eq!(told(BoardKind::Columns).await, [true, true]);
}

#[tokio::test(start_paused = true)]
async fn days_need_a_board() {
    let t = new_engine();

    let why = t.try_material(these_days()).await.expect_err("nothing");

    assert!(why.contains("board"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn after_another_login_nothing_of_the_old_one_is_told() {
    let two = Two::new().await;
    two.t.fake.github_did.lock().expect("lock").0 = Duration::from_secs(10);
    let engine = two.t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Slides(sprint())).await });
    sleep(Duration::from_secs(5)).await;

    two.change();

    let answer = asked.await.expect("an answer");
    assert_eq!(answer.expect_err("nothing"), "The login changed meanwhile.");
}
