//! What slides can be about, as Jira, GitHub and the works of agents know it together.

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::fake::{after, failing};
use super::login::Two;
use super::noted::{BREAK, run_sql};
use super::*;
use crate::domain::report::{MOST_DAYS, Missing, Period, ReportOf, Zone};
use crate::domain::samples::account_on_github;
use crate::domain::slides::{DemoMaterial, DemoStory, PrLine, StoryState};
use crate::domain::work::{Phase, Step as LoopStep, WorkId, Yield};
use crate::domain::{
    Actor, BoardKind, Content, Link, Pr, PrId, PrIssues, PrState, SprintFinish, SprintState,
    Status, StatusId, Story, Subject,
};
use crate::engine::report::slides;
use crate::engine::report::tests::*;
use crate::engine::works::farewell;
use crate::ports::{ActivePr, MergedPr, MergedPrs};
use crate::store::PrLink;

const FINISHED: &str = "PAY-130";

impl Setup {
    async fn try_material(&self, of: ReportOf) -> Result<DemoMaterial, String> {
        match *self.engine.look_at(Subject::Slides(of)).await? {
            Content::Slides(material) => Ok(*material),
            other => panic!("{other:?}"),
        }
    }

    /// Of the days around now.
    async fn days(&self) -> DemoMaterial {
        self.try_material(these_days()).await.expect("the stories")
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

fn whys(material: &DemoMaterial, what: Missing) -> Vec<&str> {
    let unread = material.unread.iter().filter(|unread| unread.what == what);
    unread.map(|unread| unread.why.as_str()).collect()
}

/// Somebody did that some days ago, so that the board knows the time.
fn changed(t: &Setup, name: &str, days: i64) {
    let at = Timestamp::now() - SignedDuration::from_hours(24 * days);
    t.engine.change(|state| {
        let mut stories = state.board.stories.iter_mut();
        let story = stories.find(|story| story.key == key(name));
        story.expect("the story").updated = Some(at);
    });
}

fn merged(repo: &str, number: u32, branch: &str, names: &[&str]) -> MergedPr {
    let pr = PrId {
        repo: repo.into(),
        number,
    };
    MergedPr {
        url: page(&pr),
        pr: ActivePr {
            id: pr,
            title: "Add card form".into(),
            branch: branch.into(),
            names: names.iter().map(|name| key(name)).collect(),
            issues: PrIssues::default(),
            commits: Vec::new(),
        },
    }
}

fn page(pr: &PrId) -> String {
    format!("https://github.com/{}/pull/{}", pr.repo, pr.number)
}

fn merged_on_github(t: &Setup, prs: impl Into<Vec<MergedPr>>) {
    let prs = prs.into();
    let unread = Vec::new();
    t.fake.merged.lock().expect("lock").1 = Ok(MergedPrs { prs, unread });
}

#[tokio::test(start_paused = true)]
async fn a_sprint_tells_its_stories_and_what_they_promise() {
    let t = with_sprint().await;
    t.act(move_to(STORY, "Done")).await;

    let material = t.material().await;

    let board = t.now();
    let known = board.sprints.iter().find(|sprint| sprint.id == 42);
    let known = known.expect("the sprint");
    assert_eq!(material.title, known.name);
    assert_eq!(material.goal.as_ref(), Some(&known.goal));
    assert_eq!(names(&material, StoryState::Done), [STORY, FINISHED]);
    let open = names(&material, StoryState::Open);
    // One of them is of another board.
    assert!(open.contains(&"PAY-133") && open.contains(&"WEB-12"));

    let (told, story) = (of(&material, STORY), t.story(STORY));
    assert_eq!(told.story.title.as_ref(), Some(&story.title));
    assert_eq!((&told.kind, told.points), (&story.kind, story.points));
    assert!(!told.criteria.is_empty());
    assert_eq!(of(&material, FINISHED).kind, "Task");
    assert_eq!(missing(&material), []);
    assert_eq!(*t.fake.closed_at.lock().expect("lock"), [None]);
}

/// Nobody announces as next what users have already, or what nobody will do.
#[tokio::test(start_paused = true)]
async fn a_story_that_may_be_finished_is_neither_shown_nor_next() {
    let t = with_sprint().await;
    let finishes = [
        (FINISHED, SprintFinish::NoColumn),
        (STORY, SprintFinish::Later),
        ("PAY-133", SprintFinish::Later),
        ("PAY-158", SprintFinish::Unclear),
    ];
    let finishes = finishes.map(|(name, finish)| (key(name), finish));
    *t.fake.finishes.lock().expect("lock") = finishes.into();

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done), [""; 0]);
    let mut unknown = names(&material, StoryState::Unknown);
    unknown.sort_unstable();
    assert_eq!(unknown, [FINISHED, "PAY-133", STORY, "PAY-158"]);
    let open = names(&material, StoryState::Open);
    assert!(unknown.iter().all(|name| !open.contains(name)));
    let mut whys = whys(&material, Missing::Finished);
    whys.sort_unstable();
    assert_eq!(whys.len(), 3, "{whys:?}");
    assert_eq!(
        whys[0],
        "Jira doesn't say whether these were finished when the sprint ended: PAY-158."
    );
    assert!(whys[1].starts_with("Only after the end of the sprint, somebody finished PAY-1"));
    assert!(whys[1].contains(STORY) && whys[1].contains("PAY-133"));
    let no_column = "The board has no column for the status of PAY-130.";
    assert_eq!(whys[2], no_column);
}

#[tokio::test(start_paused = true)]
async fn a_closed_sprint_is_asked_for_what_was_finished_by_its_end() {
    let t = with_sprint().await;
    let is_end = |t: &Setup, hours: i64| {
        let at = t.fake.closed_at.lock().expect("lock").pop();
        let at = at.expect("a question").expect("an end");
        let expected = Timestamp::now() - SignedDuration::from_hours(hours);
        at.duration_since(expected).abs() < SignedDuration::from_mins(1)
    };
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        let ago = |hours: i64| Some(Timestamp::now() - SignedDuration::from_hours(hours));
        sprint.state = SprintState::Closed;
        (sprint.starts, sprint.ends, sprint.closed) = (ago(700), ago(400), ago(380));
    };
    t.material().await;
    assert!(is_end(&t, 380));

    // Jira doesn't have the day for every old one.
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        let ago = |hours: i64| Some(Timestamp::now() - SignedDuration::from_hours(hours));
        sprint.state = SprintState::Closed;
        (sprint.starts, sprint.ends, sprint.closed) = (ago(700), ago(400), None);
    };
    t.material().await;
    assert!(is_end(&t, 400));
}

#[tokio::test(start_paused = true)]
async fn a_sprint_without_a_goal_has_none() {
    let t = with_sprint().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(24));
        sprint.goal = "  ".into();
    };

    assert_eq!(t.material().await.goal, None);
}

#[tokio::test(start_paused = true)]
async fn a_story_has_its_pull_requests_and_each_once() {
    let t = with_sprint().await;
    let on_board = t.now();
    let known = on_board.prs.iter().find(|pr| pr.story.is_some());
    let known = known.expect("one with a story");
    let story = known.story.clone().expect("a story");
    let own = merged(REPO, 7, "feat/pay-130", &[FINISHED]);
    // GitHub tells of one on the board too.
    let twice = merged(&known.id.repo, known.id.number, "x", &[&story.0]);
    merged_on_github(&t, [own.clone(), twice]);

    let material = t.material().await;

    let own = PrLine {
        pr: own.pr.id,
        link: Some(own.url),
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

/// It leads to an attempt that somebody threw away.
#[tokio::test(start_paused = true)]
async fn a_pull_request_that_was_closed_without_a_merge_is_left_out() {
    let t = with_sprint().await;
    let mut saved = work(None);
    t.save_work(&saved, &[]);
    let has_it = |material: &DemoMaterial, id: &PrId| {
        let mut prs = of(material, STORY).prs.iter();
        prs.any(|line| line.pr == *id)
    };
    let on_board = t.now();
    let mut prs = on_board.prs.iter();
    let known = prs.find(|pr| pr.story == Some(key(STORY)));
    let id = known.expect("one of the story").id.clone();
    // The work of an agent leads to the same one.
    saved.work.pr = Some(id.clone());
    t.save_work(&saved, &[]);
    assert!(has_it(&t.material().await, &id));

    t.engine.change(|state| {
        let mut prs = state.github.data.prs.iter_mut();
        let pr = prs.find(|pr| pr.id == id).expect("the pull request");
        pr.state = PrState::Closed(Timestamp::now());
    });

    assert!(!has_it(&t.material().await, &id));
}

/// GitHub only tells the new name, and the work has the old one.
#[tokio::test(start_paused = true)]
async fn a_repo_with_a_new_name_gives_a_pull_request_once() {
    let t = with_sprint().await;
    t.save_work(&work(None), &[]);
    let new = merged("shop/new", 7, BRANCH, &[STORY]);
    merged_on_github(&t, [new.clone()]);

    let material = t.material().await;

    let prs = of(&material, STORY).prs.iter();
    let prs: Vec<&PrId> = prs.map(|line| &line.pr).collect();
    assert!(prs.contains(&&new.pr.id), "{prs:?}");
    assert!(!prs.contains(&&pr_of(REPO)), "{prs:?}");
}

/// A story is often merged on Friday and moved to the last column in the next sprint.
#[tokio::test(start_paused = true)]
async fn an_agent_that_was_ready_before_the_sprint_is_known_too() {
    let days = |days: i64| Timestamp::now() - SignedDuration::from_hours(24 * days);
    let is_told = async |t: &Setup| {
        let material = t.material().await;
        let story = of(&material, STORY);
        assert!(!of(&material, FINISHED).by_agent);
        story.by_agent && story.prs.iter().any(|line| line.pr == pr_of(REPO))
    };
    let t = with_sprint().await;
    let mut saved = work(None);
    saved.work.since = days(12);
    t.save_work(&saved, &[]);
    assert!(is_told(&t).await, "a work from before the sprint");

    let t = with_sprint().await;
    t.write_log(&farewell(&saved, Actor::Me, days(12)));
    assert!(is_told(&t).await, "a forgotten one");

    let t = with_sprint().await;
    *t.fake.sprint_dates.lock().expect("lock") = |sprint| {
        sprint.starts = Some(Timestamp::now() - SignedDuration::from_hours(24 * 200));
    };
    saved.work.since = days(150);
    t.save_work(&saved, &[]);
    assert!(is_told(&t).await, "the first days of a long sprint");
}

/// What was thrown away isn't what the slide shows. If somebody merged it all the same, it is.
#[tokio::test(start_paused = true)]
async fn a_dropped_work_only_counts_if_it_was_merged() {
    let t = with_sprint().await;
    let mut dropped = work(None);
    dropped.work.phase = Phase::Dropped;
    t.save_work(&dropped, &steps());
    let mut on_board = t.now().prs[0].clone();
    t.engine.change(|state| state.github.data.prs.clear());

    let material = t.material().await;
    assert!(!of(&material, STORY).by_agent);
    assert_eq!(of(&material, STORY).prs, []);

    // Whoever merges it can begin with the branch.
    for number in [pr_of(REPO).number, 99] {
        merged_on_github(&t, [merged(REPO, number, BRANCH, &[])]);
        let material = t.material().await;
        assert!(of(&material, STORY).by_agent, "{number}");
        let prs = of(&material, STORY).prs.iter();
        let numbers: Vec<u32> = prs.map(|line| line.pr.number).collect();
        assert_eq!(numbers, [number]);
    }
    merged_on_github(&t, [merged(REPO, 99, "another", &[STORY])]);
    assert!(!of(&t.material().await, STORY).by_agent);

    // The board knows of it for longer than the sprint.
    merged_on_github(&t, []);
    on_board.id = pr_of(REPO);
    on_board.state = PrState::Open;
    t.engine
        .change(|state| state.github.data.prs.push(on_board));
    assert!(!of(&t.material().await, STORY).by_agent);
    let merged = PrState::Merged(Timestamp::now());
    t.engine
        .change(|state| state.github.data.prs[0].state = merged);
    assert!(of(&t.material().await, STORY).by_agent);
}

#[tokio::test(start_paused = true)]
async fn a_work_that_waits_for_its_turn_has_done_nothing() {
    let t = with_sprint().await;
    let mut queued = work(None);
    queued.work.phase = Phase::Queued;
    queued.work.pr = None;
    t.save_work(&queued, &[]);
    assert!(!of(&t.material().await, STORY).by_agent);

    queued.work.phase = Phase::Doing(LoopStep::Build);
    t.save_work(&queued, &[]);
    assert!(of(&t.material().await, STORY).by_agent);
}

/// GitHub doesn't show all of its repos to everybody.
#[tokio::test(start_paused = true)]
async fn what_github_lacks_is_named() {
    let t = with_sprint().await;
    let unread = crate::domain::report::Unread {
        what: Missing::PullRequests,
        place: Some(REPO.into()),
        why: "No answer.".into(),
    };
    t.fake.merged.lock().expect("lock").1 = Ok(MergedPrs {
        prs: Vec::new(),
        unread: vec![unread.clone()],
    });

    assert_eq!(t.material().await.unread, [unread]);
}

/// As on a board of issues on GitHub.
fn add_issue(t: &Setup, name: &str) {
    t.engine.change(|state| {
        let mut stories = state.board.stories.iter();
        let other = stories.find(|story| story.key == key(STORY));
        let other = other.expect("the story").clone();
        let key = key(name);
        state.board.stories.push(Story { key, ..other });
    });
}

#[tokio::test(start_paused = true)]
async fn an_issue_has_the_pull_requests_that_close_it() {
    let t = with_sprint().await;
    let issue = "shop/pay#3";
    add_issue(&t, issue);
    let mut found = Vec::new();
    for (closes, knows_closed) in [(true, true), (false, true), (false, false)] {
        let mut pr = merged(REPO, 9, "patch-1", &[]);
        let closes = closes.then(|| (key("Shop/Pay#3"), Link::Closes));
        pr.pr.issues = PrIssues {
            named: closes.into_iter().collect(),
            knows_closed,
        };
        merged_on_github(&t, [pr]);
        let material = t.days().await;
        let unread = material.unread.iter();
        let mut unread = unread.filter(|unread| unread.what == Missing::PullRequests);
        let place = unread.next().map(|unread| unread.place.clone());
        found.push((of(&material, issue).prs.len(), place));
    }
    let unread = Some(Some(REPO.into()));
    assert_eq!(found, [(1, None), (0, None), (0, unread)]);
}

/// The issue would look as if it had no pull request.
#[tokio::test(start_paused = true)]
async fn one_on_the_board_that_may_close_an_issue_is_a_gap() {
    let t = with_sprint().await;
    add_issue(&t, "shop/pay#3");
    let mut pr = t.now().prs[0].clone();
    pr.id = pr_of(REPO);
    pr.branch = "patch-1".into();
    pr.title = "Add card form".into();
    pr.also = Vec::new();
    pr.issues = PrIssues::default();
    // GitHub told that it closes none.
    let mut told = pr.clone();
    told.issues.knows_closed = true;
    t.engine
        .change(|state| state.github.data.prs = vec![told.clone()]);
    let unread = t.days().await.unread;
    let unread = unread.iter().map(|unread| unread.what);
    assert_eq!(unread.collect::<Vec<_>>(), [Missing::Something]);

    let show = |state: PrState| {
        t.engine.change(|all| {
            let pr = Pr {
                state,
                ..pr.clone()
            };
            all.github.data.prs = vec![pr];
        });
        assert_eq!(t.now().prs[0].link, Link::Unread);
    };
    let lacks = async || {
        let material = t.days().await;
        let unread = material.unread.into_iter();
        let unread = unread.filter(|unread| unread.what == Missing::PullRequests);
        unread.map(|unread| unread.place).collect::<Vec<_>>()
    };
    let gap = [Some(REPO.to_string())];

    show(PrState::Open);
    assert_eq!(lacks().await, gap);
    // A merged one of the same repo lacks it too.
    let id = pr.id.clone();
    let other = merged(REPO, id.number + 1, "patch-2", &[]);
    merged_on_github(&t, [other]);
    assert_eq!(lacks().await, gap);

    // There is nothing to show of it.
    merged_on_github(&t, []);
    show(PrState::Closed(Timestamp::now()));
    assert_eq!(lacks().await, []);

    // Since the last sync, GitHub told that it closes none.
    show(PrState::Merged(Timestamp::now()));
    let mut told = merged(REPO, id.number, "patch-1", &[]);
    told.pr.issues.knows_closed = true;
    merged_on_github(&t, [told]);
    assert_eq!(lacks().await, []);

    // The work of an agent knows its story.
    merged_on_github(&t, []);
    let mut saved = work(None);
    saved.work.pr = Some(id);
    t.save_work(&saved, &[]);
    assert_eq!(lacks().await, []);
}

/// A board without sprints has no list of what was finished when.
#[tokio::test(start_paused = true)]
async fn days_have_the_finished_stories_of_the_board() {
    let t = with_sprint().await;
    changed(&t, FINISHED, 20);
    let before = t.days().await;
    assert_eq!(names(&before, StoryState::Done), [""; 0]);
    assert_eq!(names(&before, StoryState::Unknown), [""; 0]);
    // Nobody shows an unfinished one.
    assert_eq!(t.fake.criteria_of.lock().expect("lock").len(), 0);
    changed(&t, FINISHED, 0);

    let material = t.days().await;

    assert_eq!(names(&material, StoryState::Done), [FINISHED]);
    let open = names(&material, StoryState::Open);
    assert!(open.contains(&STORY));
    // What is only in the backlog isn't next.
    assert!(!open.contains(&"PAY-160"), "{open:?}");
    assert_eq!((material.title.as_str(), &material.goal), ("", &None));
    // Nobody knows the day on which each was finished, and that is said.
    assert_eq!(missing(&material), [Missing::Something]);
    assert_eq!(*t.fake.criteria_of.lock().expect("lock"), [[key(FINISHED)]]);
}

/// Jira can still refuse it.
#[tokio::test(start_paused = true)]
async fn for_days_a_move_that_jira_doesnt_have_yet_isnt_told_as_finished() {
    let t = with_sprint().await;
    changed(&t, STORY, 20);
    t.fake.on_change(after(600));
    let (engine, me) = (t.engine.clone(), t.me);
    let moving = tokio::spawn(async move { engine.act(me, 0, move_to(STORY, "Done"), true).await });
    sleep(Duration::from_secs(1)).await;
    assert_eq!(t.now().pending, [key(STORY)]);

    let material = t.days().await;

    assert_eq!(names(&material, StoryState::Unknown), [STORY]);
    let why = format!("Jira hasn't taken the last change yet of {STORY}.");
    assert_eq!(whys(&material, Missing::Finished), [why]);
    moving.abort();
}

/// The board has the time of its last change only after the next sync.
#[tokio::test(start_paused = true)]
async fn for_days_an_old_story_counts_as_soon_as_it_is_moved() {
    let t = with_sprint().await;
    changed(&t, STORY, 20);
    changed(&t, FINISHED, 20);
    t.act(move_to(STORY, "Done")).await;
    // This says nothing about when it was finished.
    t.write_log(&[line(Timestamp::now(), "answer a comment", FINISHED)]);

    let material = t.days().await;

    assert_eq!(names(&material, StoryState::Done), [STORY]);
    assert_eq!(names(&material, StoryState::Unknown), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn for_days_a_status_without_a_column_isnt_open() {
    let t = with_sprint().await;
    t.engine.change(|state| {
        let mut stories = state.board.stories.iter_mut();
        let story = stories.find(|story| story.key == key(FINISHED));
        let status = &mut story.expect("the story").status;
        *status = Status {
            id: StatusId("nowhere".into()),
            name: "Released".into(),
        };
    });
    changed(&t, FINISHED, 0);

    let material = t.days().await;

    assert_eq!(names(&material, StoryState::Unknown), [FINISHED]);
    let why = "The board has no column for the status of PAY-130.";
    assert_eq!(whys(&material, Missing::Finished), [why]);

    // Otherwise all that a team ever released would be there.
    changed(&t, FINISHED, 20);
    let material = t.days().await;
    assert_eq!(names(&material, StoryState::Unknown), [""; 0]);
    assert!(!names(&material, StoryState::Open).contains(&FINISHED));
}

#[tokio::test(start_paused = true)]
async fn for_days_a_board_that_is_old_says_so() {
    let t = with_sprint().await;
    assert_eq!(whys(&t.days().await, Missing::Stories), [""; 0]);
    let synced_at = t.now().synced_at.expect("a sync");
    t.fake.on_fetch(failing(PortError::Offline));
    t.engine.sync().await;

    let material = t.days().await;

    let at = synced_at.strftime("%Y-%m-%d %H:%M");
    let why =
        format!("The last sync with Jira failed, so the board can be old. It is from {at} UTC.");
    assert_eq!(whys(&material, Missing::Stories), [why]);
}

#[tokio::test(start_paused = true)]
async fn for_days_a_story_whose_promise_cant_be_read_stays_and_is_named() {
    let t = with_sprint().await;
    changed(&t, FINISHED, 0);
    assert_eq!(missing(&t.days().await), [Missing::Something]);
    t.fake.hidden.lock().expect("lock").push(key(FINISHED));
    let gap = |material: &DemoMaterial| {
        assert_eq!(names(material, StoryState::Done), [FINISHED]);
        assert_eq!(of(material, FINISHED).criteria, [""; 0]);
        let gap = material.unread.last().expect("a gap").clone();
        assert_eq!(gap.what, Missing::Criteria);
        assert_eq!(gap.place.as_deref(), Some(FINISHED));
        gap.why
    };
    let why = gap(&t.days().await);
    assert_eq!(why, "Jira doesn't show these stories right now.");

    t.fake.on_story(failing(PortError::Offline));
    assert_eq!(gap(&t.days().await), PortError::Offline.to_string());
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

#[test]
fn a_gap_names_only_a_few_stories() {
    let keys: Vec<StoryKey> = (1..8).map(|number| key(&format!("PAY-{number}"))).collect();
    let keys: Vec<&StoryKey> = keys.iter().collect();

    assert_eq!(slides::named(&keys[..1]), "PAY-1");
    let few = "PAY-1, PAY-2, PAY-3, PAY-4, PAY-5";
    assert_eq!(slides::named(&keys[..5]), few);
    assert_eq!(slides::named(&keys), format!("{few} and 2 more"));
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
    t.fake.merged.lock().expect("lock").1 = Err(PortError::Offline);

    let material = t.material().await;

    assert_eq!(names(&material, StoryState::Done), [FINISHED]);
    let mut all = missing(&material);
    all.dedup();
    assert_eq!(all, [Missing::PullRequests, Missing::WhoDidIt]);
}

#[tokio::test(start_paused = true)]
async fn without_jira_there_is_nothing_to_show() {
    let t = with_sprint().await;
    t.fake.on_looks([Some(PortError::Offline)]);

    let began = Instant::now();
    t.fake.merged.lock().expect("lock").0 = Duration::from_secs(20);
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
    two.t.fake.merged.lock().expect("lock").0 = Duration::from_secs(10);
    let engine = two.t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Slides(sprint())).await });
    sleep(Duration::from_secs(5)).await;

    two.change();

    let answer = asked.await.expect("an answer");
    assert_eq!(answer.expect_err("nothing"), "The login changed meanwhile.");
}

/// The link is from the time in which the stories came from Jira.
#[tokio::test(start_paused = true)]
async fn slides_of_issues_do_not_follow_a_link_to_a_story_of_jira() {
    let t = Two::of(account_on_github()).await.t;
    changed(&t, FINISHED, 0);
    let pr = merged("shop/other", 7, "patch-1", &[FINISHED]);
    let id = pr.pr.id.clone();
    merged_on_github(&t, [pr]);
    t.engine.change(|state| {
        state.links.load([PrLink {
            pr: id.clone(),
            story: Some(key("PAY-160")),
        }]);
    });

    let material = t.days().await;

    let mut prs = of(&material, FINISHED).prs.iter();
    assert!(prs.any(|line| line.pr == id), "{material:?}");
}

/// Their pages are elsewhere too, and nobody may be sent to Jira for them.
#[tokio::test(start_paused = true)]
async fn slides_of_issues_have_their_pages_and_say_what_github_lacks() {
    let t = Two::of(account_on_github()).await.t;
    changed(&t, FINISHED, 0);
    t.fake.hidden.lock().expect("lock").push(key(FINISHED));
    t.fake.on_change(after(600));
    let (engine, me) = (t.engine.clone(), t.me);
    let moving = tokio::spawn(async move { engine.act(me, 0, move_to(STORY, "Done"), true).await });
    sleep(Duration::from_secs(1)).await;
    t.fake.on_fetch(failing(PortError::Offline));
    t.engine.sync().await;
    let before = t.days().await;
    let open = names(&before, StoryState::Open)[0];
    t.engine.change(|state| {
        let mut stories = state.board.stories.iter_mut();
        let story = stories.find(|story| story.key == key(open));
        story.expect("a story").key = key("shop/pay#7");
    });

    let material = t.days().await;

    let page = "https://github.com/shop/pay/issues/7";
    let link = &of(&material, "shop/pay#7").story.link;
    assert_eq!(link.as_deref(), Some(page));
    let told: Vec<_> = material.unread.iter().map(|x| x.why.as_str()).collect();
    for part in [
        "such as those that GitHub hides.",
        "GitHub hasn't taken the last change yet of PAY-142.",
        "The last sync with GitHub failed,",
        "GitHub doesn't show these stories right now.",
    ] {
        assert!(
            told.iter().any(|why| why.contains(part)),
            "{part}\n{told:?}"
        );
    }
    assert!(!told.join("\n").contains("Jira"), "{told:?}");
    moving.abort();
}
