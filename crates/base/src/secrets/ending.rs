//! A keyring can end while it shows a window. The answer to the question behind it
//! never comes then, so somebody has to look whether the keyring is still there.

#[cfg(target_os = "linux")]
mod bus;

#[cfg(not(target_os = "linux"))]
use std::future::pending;
use std::thread;
use std::time::Duration;

use tokio::runtime::Builder;
use tokio::select;
use tokio::sync::oneshot;
use tokio::time::timeout;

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
        #[cfg(target_os = "linux")]
        let end = bus::until_it_ends(bus::changes().await.ok());
        // Nothing else tells of it.
        #[cfg(not(target_os = "linux"))]
        let end = pending();
        unless(end, question).await
    })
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
