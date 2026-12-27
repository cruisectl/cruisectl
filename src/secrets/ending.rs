//! A keyring can end while it shows a window. The answer to the question behind it
//! never comes then, so somebody has to look whether the keyring is still there.

use std::future::pending;
use std::thread;
use std::time::Duration;

use futures_util::StreamExt;
use tokio::runtime::Builder;
use tokio::select;
use tokio::sync::oneshot;
use tokio::time::timeout;
use zbus::Connection;
use zbus::fdo::{DBusProxy, NameOwnerChangedStream};

/// The name of every keyring on the bus.
const KEYRING: &str = "org.freedesktop.secrets";
/// Without a window, a question fails by itself when the keyring ends. That says more,
/// so it gets the time for it.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// The keyring ended while a question waited.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended;

/// Asks the question in a thread of its own, and doesn't wait for it any longer once the
/// keyring has ended. Nothing can end that thread, so it may stay.
pub fn unless_it_ends<T: Send + 'static>(
    question: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Ended> {
    let runtime = Builder::new_current_thread().enable_time().build();
    runtime.map_err(|_| Ended)?.block_on(async {
        // It looks before the question starts, or it could miss the end.
        let changes = changes().await.ok();
        unless(until_it_ends(changes), question).await
    })
}

async fn changes() -> zbus::Result<NameOwnerChangedStream> {
    changes_on(&Connection::session().await?).await
}

/// Tells each time that a keyring starts, ends, or takes the place of another one.
async fn changes_on(bus: &Connection) -> zbus::Result<NameOwnerChangedStream> {
    let bus = DBusProxy::new(bus).await?;
    let only = [(0, KEYRING)];
    bus.receive_name_owner_changed_with_args(&only).await
}

/// Waits forever if the bus doesn't tell. If the bus itself ends, the question fails.
async fn until_it_ends(changes: Option<NameOwnerChangedStream>) {
    if let Some(mut changes) = changes {
        while let Some(change) = changes.next().await {
            // Another keyring may have waited for the name. Then there is a new owner at
            // once, but it knows nothing of the window.
            if change.args().is_ok_and(|change| change.old_owner.is_some()) {
                return;
            }
        }
    }
    pending::<()>().await;
}

async fn unless<T: Send + 'static>(
    end: impl Future<Output = ()>,
    question: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Ended> {
    let (sender, mut answer) = oneshot::channel();
    let asking = thread::Builder::new().spawn(move || {
        // Nobody listens any more after the end.
        let _ = sender.send(question());
    });
    asking.map_err(|_| Ended)?;
    let in_time = select! {
        biased;
        answer = &mut answer => return answer.map_err(|_| Ended),
        () = end => timeout(LAST_WORDS, answer).await,
    };
    in_time.map_err(|_| Ended)?.map_err(|_| Ended)
}

#[cfg(test)]
mod tests;
