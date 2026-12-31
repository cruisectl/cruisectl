//! Pull requests and runs, as the engine keeps them.

use super::*;

#[tokio::test(start_paused = true)]
async fn the_runs_come_with_the_pull_requests() {
    let world = World::new(&SHOP[..2], &[7]).await;
    world.run("shop/pay", failed(1));

    let fetched = world.fetch(&whole()).await;

    assert_eq!((run_ids(&fetched), &fetched.missing), (vec![1], &vec![]));
    assert_eq!(fetched.problems, [""; 0]);
    let mut hub = Hub::default();
    hub.take(&whole(), fetched, Timestamp::now()).expect("data");
    let is_read = |repo: &Repo| repo.synced_at.is_some();
    assert!(hub.data.repos.iter().all(is_read), "{:?}", hub.data.repos);
}

/// Those of the list can be more than one page, and an old one may still wait.
#[tokio::test(start_paused = true)]
async fn a_list_of_runs_with_more_behind_it_is_cut() {
    let world = World::new(&SHOP[..1], &[7]).await;
    world.run("shop/pay", waiting(1));
    for id in 2..=60 {
        world.run("shop/pay", passed(id));
    }
    let mut hub = Hub::default();

    round(&world, &mut hub).await;

    let known = |hub: &Hub, id| hub.data.runs.iter().any(|run: &Run| run.id == id);
    assert!(known(&hub, 1), "it waits for somebody");
    // The next list isn't asked for old ones, and says nothing about it.
    after(65).await;
    let ask = next();
    let fetched = world.fetch(&ask).await;
    assert_eq!(fetched.cut, [runs_of("shop/pay")]);
    assert!(!run_ids(&fetched).contains(&1));
    hub.take(&ask, fetched, Timestamp::now()).expect("data");
    assert!(known(&hub, 1));
}

/// Such as with a token that may read no actions there.
#[tokio::test(start_paused = true)]
async fn a_repo_whose_runs_can_not_be_read_hides_no_others() {
    let world = World::new(&SHOP[..2], &[7]).await;
    world.run("shop/web", passed(3));
    world.breaks_runs("shop/pay", Reply::says(404, "Not Found"));
    let mut hub = Hub::default();
    let ask = hub.next_ask(Timestamp::now());

    let fetched = world.fetch(&ask).await;

    assert_eq!(ids(&fetched), ["shop/pay#7", "shop/web#7"]);
    assert_eq!(run_ids(&fetched), [3]);
    assert_eq!(fetched.missing, [runs_of("shop/pay")]);
    let problem = "shop/pay: The pipeline runs couldn't be read. \
                   Not found, or your login may not see it.";
    assert_eq!(fetched.problems, [problem]);
    hub.take(&ask, fetched, Timestamp::now()).expect("data");
    let read: Vec<_> = hub
        .data
        .repos
        .iter()
        .map(|x| x.synced_at.is_some())
        .collect();
    assert_eq!(read, [false, true]);
    assert!(hub.data.repos.iter().all(|repo| repo.knows_prs));

    // The engine forgets the problems of each round, and it's still there.
    after(20).await;
    assert_eq!(world.fetch(&next()).await.problems, [problem]);
}

/// Each of them has to be asked for by name, since they are behind the newest ones.
#[tokio::test(start_paused = true)]
async fn a_hundred_old_failures_cost_little() {
    let world = World::new(&SHOP, &[7]).await;
    let (began, now) = (Instant::now(), Timestamp::now());
    let clock = || now + SignedDuration::try_from(began.elapsed()).expect("short");
    let mut hub = Hub::default();
    let round = async |hub: &mut Hub| {
        let ask = hub.next_ask(clock());
        let fetched = world.fetch(&ask).await;
        hub.take(&ask, fetched, clock()).expect("data");
    };
    let at = now.to_string();
    let put = |id: u64, run: Value| {
        let repo = SHOP[usize::try_from(id % 5).expect("small")];
        let at = json!({"created_at": at, "run_started_at": at, "updated_at": at});
        world.run(repo, with(run, at));
    };
    (1..=100).for_each(|id| put(id, failed(id)));
    round(&mut hub).await;
    (101..=375).for_each(|id| put(id, passed(id)));
    after(65).await;
    round(&mut hub).await;
    assert_eq!(
        hub.data.runs.len(),
        350,
        "50 and 20 failed ones in each repo"
    );
    let before = world.fake.seen().len();

    for _ in 0..180 {
        after(20).await;
        round(&mut hub).await;
    }

    let seen = world.fake.seen();
    let runs = seen[before..].iter().filter(|seen| {
        let path = seen.url.path();
        path.contains("/actions/runs/") && !path.ends_with("/jobs")
    });
    let runs = runs.count();
    assert!((500..=700).contains(&runs), "{runs} of 5,000");
}

/// The list has only the open ones, so the engine asks for the others by name.
#[tokio::test(start_paused = true)]
async fn a_merged_pr_is_read_once_more() {
    let world = World::new(&SHOP[..1], &[7, 8]).await;
    let mut hub = Hub::default();
    let round = async |hub: &mut Hub| {
        let ask = hub.next_ask(Timestamp::now());
        let fetched = world.fetch(&ask).await;
        hub.take(&ask, fetched, Timestamp::now()).expect("data");
    };
    round(&mut hub).await;
    world.put("shop/pay", merged(7));

    for _ in 0..8 {
        after(20).await;
        round(&mut hub).await;
    }

    let known = hub.data.prs.iter().find(|pr| pr.id.number == 7);
    let state = known.map(|pr| pr.state);
    assert!(matches!(state, Some(PrState::Merged(_))), "{state:?}");
    assert_eq!(world.asked("OnePr").len(), 1);
    assert_eq!(hub.data.prs.len(), 2);
}
