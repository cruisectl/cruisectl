//! What calls the user, on its way to the windows.

use super::*;
use crate::domain::{Caller, Cause, Reason};
use crate::engine::notify::WindowNews;

fn news(number: usize) -> WindowNews {
    WindowNews {
        text: format!("PAY-{number}: claude failed"),
        account: None,
        cause: Some(Cause {
            from: Caller::Session(Uuid::from_u128(1)),
            why: Reason::Failed,
        }),
    }
}

async fn heard(client: &mut DuplexStream) -> WindowNews {
    loop {
        if let ToUi::News {
            text,
            account,
            cause,
        } = read(client).await.expect("a message")
        {
            return WindowNews {
                text,
                account: account.map(|account| *account),
                cause,
            };
        }
    }
}

#[tokio::test(start_paused = true)]
async fn every_open_window_hears_the_news_once() {
    let setup = Setup::synced().await;
    // Nobody is there yet.
    let _ = setup.server.engine.news().send(news(1));
    let (mut one, _served) = setup.connect(1 << 20).await;
    let (mut two, _served_too) = setup.connect(1 << 20).await;

    for number in [2, 3] {
        setup
            .server
            .engine
            .news()
            .send(news(number))
            .expect("two windows");
    }

    for client in [&mut one, &mut two] {
        assert_eq!(heard(client).await, news(2));
        assert_eq!(heard(client).await, news(3));
    }
}

#[tokio::test(start_paused = true)]
async fn a_window_that_is_behind_misses_only_the_older_news() {
    let setup = Setup::synced().await;
    let (mut client, _served) = setup.connect(1 << 20).await;

    for number in 1..=40 {
        setup
            .server
            .engine
            .news()
            .send(news(number))
            .expect("a window");
    }

    let first = heard(&mut client).await;
    assert_ne!(first, news(1));
    let mut last = first;
    while last != news(40) {
        last = heard(&mut client).await;
    }
    // The talk goes on.
    send(&mut client, ToEngine::Mute(true)).await;
    loop {
        match read(&mut client).await.expect("a message") {
            ToUi::Snapshot(s) if s.is_muted() => break,
            _ => {}
        }
    }
}
