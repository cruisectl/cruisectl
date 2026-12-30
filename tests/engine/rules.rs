//! The engine looks for rules by itself, but only as far as the settings and the user allow.

use cruisectl::domain::rule::KeptComment;
use cruisectl::domain::{Content, Person, PrId, Subject};
use cruisectl::paths::Profile;
use cruisectl::store::{CommentsOfPr, Store};
use jiff::Timestamp;
use rusqlite::Connection;
use serde_json::{from_value, json};

use super::*;

const REPO: &str = "shop/pay";

/// As if somebody had read one comment of a review with an engine before.
fn save_a_comment(world: &World) {
    let me = Person {
        id: "7".into(),
        name: "alex".into(),
    };
    let pr = PrId {
        repo: REPO.into(),
        number: 12,
    };
    let now = Timestamp::now();
    let comment = json!({
        "from": {"id": {"Remark": "a"}, "pr": pr},
        "words": "Don't read the clock here.",
        "place": {"path": "src/engine.rs", "line": 7},
        "at": now,
        "is_rejected": false,
        "hands": {"Known": {"author": {"who": me, "is_bot": false}, "others": []}},
    });
    let comment: KeptComment = from_value(comment).expect("a comment");
    let read = CommentsOfPr {
        whose: me.id.clone(),
        pr,
        comments: vec![comment],
        is_whole: true,
        named: Some(Vec::new()),
        read_at: now,
    };
    let mut store = Store::open(&world.paths.database).expect("store");
    store.save_github(&[me], &[], &[], &[]).expect("save");
    store.keep_comments(&read).expect("save");
}

/// One comment is too few for a rule, so no AI gets anything. The page of the repo says so.
#[tokio::test]
async fn an_engine_that_starts_looks_for_rules_by_itself() {
    let world = World::new(&Profile::default());
    world.paths.create_dirs().expect("folders");
    let folder = world.paths.data_dir.join("pay");
    fs::create_dir(&folder).expect("folder");
    let settings = format!(
        "[jira]\nsite = \"a.atlassian.net\"\nemail = \"a@example.com\"\nboard = 7\n\n\
         [[repos]]\npath = \"{}\"\ngithub = \"{REPO}\"\nagents = [\"claude\"]\nrules_after = 1\n",
        folder.display()
    );
    fs::write(&world.paths.config_file, settings).expect("write");
    save_a_comment(&world);

    let mut client = world.connect().await;
    let end = Instant::now() + PATIENCE;
    let why = loop {
        let at = Subject::Rules(REPO.into());
        client
            .send(ToEngine::Look { ask: 1, at })
            .expect("should send");
        let page = find(&mut client, |message| match message {
            ToUi::Look { ask: 1, answer, .. } => Some(answer),
            _ => None,
        });
        let page = page.await;
        let Content::Rules(page) = *page.expect("the page") else {
            panic!("another page");
        };
        if let Some(why) = page.hindered {
            break why;
        }
        assert!(Instant::now() < end, "it doesn't look");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };

    assert!(why.contains("so nothing was sent"), "{why}");
    assert_stopped(&world.run(&["stop"]).await);
    // Those of the demo are made up, so they never get to a real one.
    let disk = Connection::open(&world.paths.database).expect("open");
    let count = "SELECT count(*) FROM review_comments";
    let kept: i64 = disk
        .query_row(count, [], |row| row.get(0))
        .expect("a number");
    assert_eq!(kept, 1);
}
