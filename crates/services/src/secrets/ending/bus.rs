//! What the bus of the desktop says about the keyring.

use std::future::pending;

use futures_util::StreamExt;
use zbus::Connection;
use zbus::fdo::{DBusProxy, NameOwnerChangedStream};

/// The name of every keyring on the bus.
const KEYRING: &str = "org.freedesktop.secrets";

pub(super) async fn changes() -> zbus::Result<NameOwnerChangedStream> {
    changes_on(&Connection::session().await?).await
}

/// Tells each time that a keyring starts, ends, or takes the place of another one.
async fn changes_on(bus: &Connection) -> zbus::Result<NameOwnerChangedStream> {
    let bus = DBusProxy::new(bus).await?;
    let only = [(0, KEYRING)];
    bus.receive_name_owner_changed_with_args(&only).await
}

/// Waits forever if the bus doesn't tell. If the bus itself ends, the question fails.
pub(super) async fn until_it_ends(changes: Option<NameOwnerChangedStream>) {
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

#[cfg(test)]
mod tests;
