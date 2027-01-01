//! The criteria of a story with a Jira that answers as the real one does: its board never
//! names them, so each has to come from the story itself.

use serde_json::{Value, json};

use super::*;
use crate::domain::proof::{CriterionId, ProofPage};
use crate::engine::hosting::Now;
use crate::engine::works::tests::stage::{Stage, new_work, settings};
use crate::engine::works::tests::team::{Team, Turn};
use crate::engine::works::{Around, Sources};
use crate::jira::fake::data::Data;
use crate::jira::fake::{self, JiraReply, Reply};
use crate::ports::Ports;

const HOUR: Duration = Duration::from_secs(60 * 60);

fn description(criteria: &[&str]) -> Value {
    let words = |text: &str| json!([{ "type": "text", "text": text }]);
    let entries: Vec<Value> = criteria
        .iter()
        .map(|text| {
            let line = json!({ "type": "paragraph", "content": words(text) });
            json!({ "type": "listItem", "content": [line] })
        })
        .collect();
    let title = "Acceptance criteria";
    json!({ "type": "doc", "version": 1, "content": [
        { "type": "heading", "attrs": { "level": 2 }, "content": words(title) },
        { "type": "bulletList", "content": entries },
    ]})
}

struct Real {
    jira: fake::Fake,
    engine: Engine,
    stage: Stage,
    id: WorkId,
    _setup: Setup,
}

impl Real {
    /// A clean work for a story with the criterion "Visa works".
    async fn clean() -> Self {
        let mut data = Data::scrum();
        data.set(1, "description", description(&["Visa works"]));
        let (jira, cloud) = fake::cloud(data);
        let setup = new_engine();
        let ports = Ports {
            jira: Arc::new(cloud),
            ..setup.fake.ports()
        };
        let dir = tempfile::tempdir().expect("temp dir");
        let engine = Engine::with_pause(ports, open_store(&dir), false, Duration::ZERO);
        engine.sync().await;

        let review = Turn::answers(json!({
            "criteria": [{
                "number": 1,
                "answer": "met",
                "words": "The form takes one",
                "proof": { "kind": "test", "path": "src/pay.rs", "line": null, "name": "pays" },
            }],
            "description": "fits",
            "findings": [],
            "earlier": [],
            "checked": ["The form"],
        }));
        let team = Team::new([Turn::plans(), Turn::builds("+form"), review]);
        let now = Now::new(&engine, Arc::new(|_| Ok(Config::default())));
        *team.jira.lock().expect("Jira") = Some(Arc::new(now));
        let plan = Plan {
            message: Some("PAY-1 Story 1".into()),
            ..Plan::default()
        };
        let stage = Stage::with_team(plan, settings(), Some(team));
        stage.start().await;
        let id = stage.works.add(new_work(1)).await.expect("add");
        stage.until_phase(id, Phase::Clean).await;
        Self {
            jira,
            engine,
            stage,
            id,
            _setup: setup,
        }
    }

    /// A colleague writes other criteria, and the board hears that something changed.
    async fn change(&self, criteria: &[&str]) {
        sleep(MINUTE).await;
        self.jira
            .edit(|data| data.lena_writes(1, "description", description(criteria)));
        self.engine.sync().await;
        let board = self.engine.subscribe().borrow().clone();
        let mut stories = board.stories.iter();
        let story = stories.find(|it| it.key == key("PAY-1")).expect("PAY-1");
        assert!(story.criteria.is_empty(), "Jira tells them for one story");
    }

    async fn page(&self) -> ProofPage {
        let page = self.stage.works.proofs(self.id, Around::default()).await;
        page.expect("a page")
    }

    fn part(&self) -> String {
        self.stage.world.truth().prs[0]
            .part
            .clone()
            .expect("our part")
    }
}

fn names(page: &ProofPage) -> Option<Vec<&str>> {
    let criteria = page.criteria.as_ref()?.iter();
    Some(criteria.map(|proof| proof.text.as_str()).collect())
}

#[tokio::test(start_paused = true)]
async fn the_criteria_come_from_the_story_since_the_board_has_none() {
    let real = Real::clean().await;
    assert_eq!(names(&real.page().await), Some(vec!["Visa works"]));
    assert!(real.part().contains("* `Visa works`: "), "{}", real.part());

    real.change(&["Visa works", "Yen work"]).await;

    let page = real.page().await;
    assert_eq!(names(&page), Some(vec!["Visa works", "Yen work"]));
    sleep(HOUR).await;
    let part = real.part();
    assert!(part.contains("* `Yen work`: no proof. It is new"), "{part}");
    let about = ["Visa works", "Yen work"].map(CriterionId::of);
    let work = real.stage.work(real.id);
    assert_eq!(work.described_criteria, Some(about.to_vec()));
}

/// Each look at GitHub needs them, and that is every few minutes for each work.
#[tokio::test(start_paused = true)]
async fn a_story_is_read_again_only_after_a_change() {
    let real = Real::clean().await;
    real.page().await;
    let count = || {
        let seen = real.jira.seen();
        let of_story = |seen: &&fake::Seen| seen.url.path().ends_with("/issue/PAY-1");
        seen.iter().filter(of_story).count()
    };
    let before = count();

    sleep(3 * HOUR).await;
    real.page().await;
    assert_eq!(count(), before);

    real.change(&["Yen work"]).await;
    // A window and the work itself can ask at the same moment.
    let sources = real.stage.team.as_ref().expect("a team");
    let saved = real.stage.saved(real.id);
    let (one, other) = tokio::join!(sources.criteria(&saved), sources.criteria(&saved));
    assert_eq!((one.as_ref(), one.is_ok()), (other.as_ref(), true));
    assert_eq!(count(), before + 1);
}

/// It could have others by now, so the old ones would be a guess.
#[tokio::test(start_paused = true)]
async fn a_changed_story_that_nobody_can_read_has_no_known_criteria() {
    let real = Real::clean().await;
    let refused = || Reply::error(404, "Not here.");
    real.jira
        .edit(|data| data.once("/rest/api/3/issue/PAY-1", refused()));
    real.change(&["Yen work"]).await;

    let page = real.page().await;

    assert_eq!(page.criteria, None);
    let [why] = &page.unread[..] else {
        panic!("{:?}", page.unread);
    };
    assert!(
        why.starts_with("The story can't be read from Jira: "),
        "{why}"
    );
    assert!(why.ends_with('.') && !why.ends_with(".."), "{why}");
    // Jira would answer by now, but not each look asks again.
    assert_eq!(real.page().await.criteria, None);

    sleep(2 * MINUTE).await;
    assert_eq!(names(&real.page().await), Some(vec!["Yen work"]));
}
