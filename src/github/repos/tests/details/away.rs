//! GitHub can't be reached for a while, and has nothing new afterwards.

use super::*;
use crate::domain::is_mergeable;

/// What the engine and the reader of the lists make of it together.
struct Watching {
    world: World,
    hub: Hub,
    began: Instant,
    problems: Vec<String>,
}

impl Watching {
    async fn new(pr: Value, on_screen: bool) -> Self {
        let mut hub = Hub::default();
        let item = on_screen.then(|| ItemRef::Pr(id(PAY, 7)));
        hub.show(uuid::Uuid::from_u128(1), item);
        Self {
            world: world(pr).await,
            hub,
            began: Instant::now(),
            problems: Vec::new(),
        }
    }

    async fn round(&mut self) {
        let passed = jiff::SignedDuration::try_from(self.began.elapsed()).expect("short");
        let now = Timestamp::UNIX_EPOCH + passed;
        let ask = self.hub.next_ask(now);
        // An error changes nothing.
        if let Ok(fetched) = self.world.cloud.fetch(&ask).await {
            self.problems = self.hub.take(&ask, fetched, now).expect("data");
        }
    }

    fn pr(&self) -> Pr {
        self.hub.shown_prs().remove(0)
    }

    fn goes_away_after(&self, requests: usize, reply: &Reply) {
        let away = Some((requests, reply.clone()));
        self.world.fake.edit(|github| github.away = away);
    }

    fn comes_back(&self) {
        self.world.fake.edit(|github| github.away = None);
    }
}

/// The connection can break between any two requests of a round.
#[tokio::test(start_paused = true)]
async fn what_was_ready_stays_ready_while_github_is_away() {
    let lost = Reply::json(200, &json!({})).lost();
    let without_checks = node(7);
    for (kind, reply) in [
        ("lost", lost),
        ("502", Reply::says(502, "Bad gateway")),
        ("400", Reply::says(400, "No.")),
    ] {
        for pr in [fine(), without_checks.clone()] {
            for on_screen in [false, true] {
                for requests in 0..8 {
                    let mut watching = Watching::new(pr.clone(), on_screen).await;
                    // The rules are read again after ten minutes, which the cut hits too.
                    for _ in 0..29 {
                        watching.round().await;
                        after(20).await;
                    }
                    let known = watching.pr();
                    assert!(is_mergeable(&known), "{:?} {:?}", known.merge, known.clean);

                    watching.goes_away_after(requests, &reply);
                    for round in 0..12 {
                        if round == 5 {
                            watching.comes_back();
                        }
                        watching.round().await;
                        let pr = watching.pr();
                        let when = format!("{kind} {on_screen} {requests} {round}");
                        assert_eq!(
                            (&pr.merge, &pr.clean),
                            (&known.merge, &known.clean),
                            "{when}"
                        );
                        after(20).await;
                    }
                    let problems = &watching.problems;
                    assert_eq!(*problems, [""; 0], "{kind} {on_screen} {requests}");
                }
            }
        }
    }
}

/// The message about the lost connection asks for exactly this.
#[tokio::test(start_paused = true)]
async fn what_was_ready_stays_ready_after_a_sync_by_hand_without_github() {
    for reply in [
        Reply::json(200, &json!({})).lost(),
        Reply::says(502, "Bad gateway"),
    ] {
        for on_screen in [false, true] {
            for requests in 0..4 {
                let mut watching = Watching::new(fine(), on_screen).await;
                for _ in 0..6 {
                    watching.round().await;
                    after(20).await;
                }
                watching.goes_away_after(requests, &reply);
                watching.world.cloud.try_login_again();
                for round in 0..8 {
                    if round == 2 {
                        watching.comes_back();
                    }
                    watching.round().await;
                    let pr = watching.pr();
                    let when = format!("{on_screen} {requests} {round}");
                    assert!(is_mergeable(&pr) && is_clean(&pr), "{when}: {:?}", pr.clean);
                    after(20).await;
                }
                let problems = &watching.problems;
                assert_eq!(*problems, [""; 0], "{on_screen} {requests}");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_first_look_that_breaks_off_is_soon_made_up_for() {
    for requests in 0..8 {
        let mut watching = Watching::new(fine(), true).await;
        watching.goes_away_after(requests, &Reply::says(502, "Bad gateway"));
        watching.round().await;
        watching.comes_back();
        for _ in 0..5 {
            after(20).await;
            watching.round().await;
        }
        let pr = watching.pr();
        assert!(
            is_mergeable(&pr) && is_clean(&pr),
            "{requests}: {:?}",
            pr.clean
        );
        assert_eq!(watching.problems, [""; 0], "{requests}");
    }
}

/// Nothing else would ask for it again.
#[tokio::test(start_paused = true)]
async fn a_failed_look_is_repeated_after_the_user_has_gone_on() {
    let mut watching = Watching::new(fine(), true).await;
    for _ in 0..90 {
        watching.round().await;
        after(20).await;
    }
    watching.world.gives_only_lists();
    for _ in 0..4 {
        watching.round().await;
        after(20).await;
    }
    assert_eq!(watching.problems.len(), 1, "{:?}", watching.problems);
    assert!(is_mergeable(&watching.pr()));

    watching.hub.show(uuid::Uuid::from_u128(1), None);
    watching.world.edit(|shop| shop.whole = None);
    for _ in 0..7 {
        watching.round().await;
        after(20).await;
    }
    assert_eq!(watching.problems, [""; 0]);
}

/// Each look costs a part of what GitHub allows in an hour.
#[tokio::test(start_paused = true)]
async fn a_failure_that_lasts_is_looked_at_less_and_less_often() {
    let mut watching = Watching::new(fine(), false).await;
    watching.world.gives_only_lists();
    let mut looks = Vec::new();
    for _ in 0..3 {
        let before = watching.world.asked("WholePr").len();
        for _ in 0..30 {
            watching.round().await;
            after(20).await;
        }
        looks.push(watching.world.asked("WholePr").len() - before);
    }
    assert!(looks[0] > looks[2] && looks[2] <= 3, "{looks:?}");
    assert_eq!(watching.problems.len(), 1, "{:?}", watching.problems);
}

/// Then nobody knows what was read before about the older commit.
#[tokio::test(start_paused = true)]
async fn a_new_commit_that_can_not_be_read_is_not_ready() {
    let mut watching = Watching::new(fine(), false).await;
    for _ in 0..5 {
        watching.round().await;
        after(20).await;
    }
    assert!(is_mergeable(&watching.pr()));

    let mut pushed = fine();
    pushed["headRefOid"] = json!("b2");
    pushed["commits"]["nodes"][0]["commit"]["oid"] = json!("b2");
    watching.world.put(PAY, pushed);
    watching.world.gives_only_lists();
    for _ in 0..5 {
        watching.round().await;
        after(20).await;
    }

    let pr = watching.pr();
    assert_eq!(pr.head.0, "b2");
    assert!(!is_mergeable(&pr), "{:?}", pr.clean);
    let failed = Gap::SourceFailed("all of the pull request".into());
    assert!(unproven(&pr).contains(&failed), "{:?}", pr.clean);
}
