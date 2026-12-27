//! The same news inside of cruisectl. They also come if the engine wasn't started from a
//! desktop.

use std::future::ready;

use tokio::sync::broadcast;

use super::Listener;
use crate::domain::{Cause, JiraAccount};
use crate::engine::Engine;

/// How many a window can be behind. It misses the older ones.
const MOST_WAITING: usize = 16;

/// Something that just began to call the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowNews {
    pub text: String,
    /// Whose data it is about. A window can have that of another account by then.
    pub account: Option<JiraAccount>,
    /// `None` if it is about more than one.
    pub cause: Option<Cause>,
}

pub fn no_news_yet() -> broadcast::Sender<WindowNews> {
    broadcast::Sender::new(MOST_WAITING)
}

impl Engine {
    /// Tells all open windows until the engine stops.
    pub(in crate::engine) async fn tell_windows(&self) {
        tokio::select! {
            () = self.wait_for_stop() => {}
            () = self.notify_windows() => {}
        }
    }

    async fn notify_windows(&self) {
        let mut listener = Listener::new(self);
        while listener.wait(|| ready(Some(()))).await.is_some() {
            // It makes no noise and doesn't light up a dark room, so quiet hours don't count.
            if let Some(told) = listener.take(|_| false).await {
                // Without a window, nobody wants to know: the lists have it all.
                let _ = self.news().send(WindowNews {
                    text: told.text,
                    account: told.account,
                    cause: told.cause,
                });
            }
        }
    }
}
