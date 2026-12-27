//! Lines above the screen.

use std::sync::mpsc;

use super::support::*;
use crate::protocol::{HISTORY_PAGE, ToUi};
use crate::terminal::Page;

/// Asks for lines above the one with this number.
async fn ask(looker: &mut Looker, before: u64, count: usize) -> Page {
    send(looker, before, count).await;
    answer(looker, before).await
}

async fn send(looker: &Looker, before: u64, count: usize) {
    let (terminals, client) = (&looker.terminals, &looker.client);
    let asked = terminals.history(looker.session, client, before, count);
    asked.await.expect("should ask");
}

async fn answer(looker: &mut Looker, before: u64) -> Page {
    looker
        .find(|message| match message {
            ToUi::History {
                before: about,
                page,
                ..
            } => (about == before).then_some(page),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn the_history_comes_in_pages() {
    let world = World::new();
    let session = world.start("seq 1000; echo ready; sleep 60").await;
    let mut looker = world.look_at(&session, SIZE);
    looker.until("ready").await;

    // 1,001 lines and the one of the cursor, less those on the screen.
    let first = looker.shown.first;
    assert_eq!(first, 1002 - 24);
    let page = ask(&mut looker, first, usize::MAX).await;

    assert_eq!(page.rows.len(), HISTORY_PAGE);
    assert!(page.more);
    assert_eq!(page.first, first - 200);
    assert_eq!(page.rows[HISTORY_PAGE - 1].text(), first.to_string());

    let page = ask(&mut looker, 78, 200).await;
    assert_eq!((page.first, page.rows.len()), (0, 78));
    assert_eq!(page.rows[0].text(), "1");
    assert!(!page.more);
}

/// How many lines there are above the screen.
async fn kept(looker: &mut Looker) -> u64 {
    let end = looker.shown.first;
    let mut first = end;
    loop {
        let page = ask(looker, first, HISTORY_PAGE).await;
        first = page.first;
        if !page.more {
            return end - first;
        }
    }
}

#[tokio::test]
async fn all_sessions_share_the_room_for_their_history() {
    let world = World::new();
    // At this width, 5,000 lines take about 60 MB.
    let wide = crate::terminal::Size {
        columns: 500,
        ..SIZE
    };
    let session = world
        .start("read -r x; seq 6000; echo ready; sleep 60")
        .await;
    let mut looker = world.look_at(&session, wide);
    looker.enter("").await;
    looker.until("ready").await;
    let first = looker.shown.first;
    let alone = kept(&mut looker).await;

    for _ in 0..9 {
        world.start("sleep 60").await;
    }
    let shared = kept(&mut looker).await;
    let page = ask(&mut looker, first, 1).await;

    assert!(shared * 8 < alone, "{alone} lines, then {shared}");
    // A tenth has room for about 560, and a ninth for 620.
    assert!(shared < 600, "{shared} lines after the last start");
    assert_eq!(
        page.rows[0].text(),
        (6002 - 24).to_string(),
        "the newest stay"
    );
}

/// On a busy computer, a session can hear of both at once.
#[tokio::test]
async fn a_smaller_share_counts_before_an_answer_that_waits() {
    // At this width, 1,000 lines take about 2 MB.
    let world = World::with_history(4 * 1024 * 1024);
    let session = world.start("seq 1000; echo ready; sleep 60").await;
    let mut looker = world.look_at(&session, SIZE);
    looker.until("ready").await;
    let first = looker.shown.first;
    let (release, blocked) = mpsc::channel();
    world.terminals.block(blocked).await;

    send(&looker, first, HISTORY_PAGE).await;
    // Room for about 100 lines.
    world.terminals.share_among(20);
    release.send(()).expect("should go on");
    let page = answer(&mut looker, first).await;

    let lines = page.rows.len();
    assert!((1..HISTORY_PAGE).contains(&lines), "{lines} lines");
    assert!(!page.more);
    let newest = page.rows[lines - 1].text();
    assert_eq!(newest, first.to_string(), "the newest stay");
}
