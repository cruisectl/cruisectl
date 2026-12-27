#![expect(
    clippy::unused_self,
    clippy::used_underscore_binding,
    reason = "zbus needs all arguments, also those that nobody uses"
)]

use std::collections::HashMap;
use std::future::ready;
use std::os::unix::net::UnixListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use zbus::message::Message;
use zbus::{Guid, OwnedObjectPath, OwnedVariant, Variant, connection, interface};

use super::*;
use crate::cli::Service;
use crate::secrets::{Keyring, SecretError, SecretStore};

const PATIENCE: Duration = Duration::from_secs(30);
/// The bus itself, which has no number.
const BUS: &str = "org.freedesktop.DBus";
/// The number of the keyring that ends.
const FIRST: &str = ":1.3";

#[tokio::test]
async fn an_answer_counts_as_long_as_the_keyring_is_there() {
    assert_eq!(unless(pending(), || 7).await, Ok(7));
}

#[tokio::test]
async fn nobody_waits_for_a_keyring_that_has_ended() {
    let (_window, answered) = channel::<()>();

    let answer = unless(ready(()), move || answered.recv().is_ok()).await;

    assert_eq!(answer, Err(Ended));
}

/// Then the caller knows that it was no window, and can ask the next keyring.
#[tokio::test]
async fn a_question_that_fails_with_the_keyring_still_says_why() {
    let (keyring, answered) = channel();
    let end = async move { keyring.send("no answer").expect("a question") };
    let question = move || {
        let answer = answered.recv();
        thread::sleep(Duration::from_millis(50));
        answer
    };

    let answer = unless(end, question).await;

    assert_eq!(answer, Ok(Ok("no answer")));
}

/// A bus with a locked keyring, which ends as soon as it shows its window. The next one
/// is open and has no logins.
#[derive(Clone)]
struct MadeUp {
    has_ended: Arc<AtomicBool>,
    windows: Sender<()>,
}

struct Bus;

#[interface(name = "org.freedesktop.DBus")]
impl Bus {
    fn hello(&self) -> &'static str {
        ":1.2"
    }

    fn add_match(&self, _rule: &str) {}

    fn remove_match(&self, _rule: &str) {}

    fn get_name_owner(&self, name: &str) -> &'static str {
        if name == BUS { BUS } else { FIRST }
    }
}

struct Secrets(MadeUp);

#[interface(name = "org.freedesktop.Secret.Service")]
impl Secrets {
    fn open_session(&self, _way: &str, _key: Variant<'_>) -> (OwnedVariant, OwnedObjectPath) {
        let key = Variant::from(vec![2_u8; 128]);
        (key.try_into().expect("a key"), path("/session"))
    }

    fn search_items(
        &self,
        _attributes: HashMap<String, String>,
    ) -> (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) {
        let is_locked = !self.0.has_ended.load(Ordering::Relaxed);
        let locked = is_locked.then(|| path("/login"));
        (Vec::new(), locked.into_iter().collect())
    }

    fn unlock(&self, _items: Vec<OwnedObjectPath>) -> (Vec<OwnedObjectPath>, OwnedObjectPath) {
        (Vec::new(), path("/window"))
    }
}

struct Window(MadeUp);

#[interface(name = "org.freedesktop.Secret.Prompt")]
impl Window {
    fn prompt(&self, _parent: &str) {
        self.0.has_ended.store(true, Ordering::Relaxed);
        self.0.windows.send(()).expect("the test");
    }
}

fn path(path: &str) -> OwnedObjectPath {
    path.try_into().expect("a path")
}

/// Serves all who come to this bus. Tells who came, and when a window opens.
fn serve(listener: UnixListener) -> (Receiver<Connection>, Receiver<()>) {
    let (windows, opened) = channel();
    let made_up = MadeUp {
        has_ended: Arc::default(),
        windows,
    };
    let (sender, clients) = channel();
    thread::spawn(move || {
        let runtime = Builder::new_current_thread().build().expect("a runtime");
        for stream in listener.incoming() {
            let client = connection::Builder::unix_stream(stream.expect("a client"))
                .server(Guid::generate())
                .p2p()
                .serve_at("/org/freedesktop/DBus", Bus)
                .serve_at("/org/freedesktop/secrets", Secrets(made_up.clone()))
                .serve_at("/window", Window(made_up.clone()))
                .build();
            let client = runtime.block_on(client).expect("a client");
            if sender.send(client).is_err() {
                return;
            }
        }
    });
    (clients, opened)
}

/// Tells these clients that a program has another number now, or none.
fn tell(clients: &[Connection], name: &str, before: &str, now: &str) {
    let news = Message::signal("/org/freedesktop/DBus", BUS, "NameOwnerChanged")
        .sender(BUS)
        .build(&(name, before, now))
        .expect("a signal");
    let runtime = Builder::new_current_thread().build().expect("a runtime");
    for client in clients {
        runtime.block_on(client.send(&news)).expect("should send");
    }
}

#[test]
#[ignore = "started by the next test, in a process with a keyring of its own"]
fn asks_two_times() {
    let keyring = Keyring::new("made-up");

    let first = keyring.get(Service::Jira);
    let second = keyring.get(Service::Jira);

    assert_eq!(first.err(), Some(SecretError::Unreachable));
    assert!(matches!(second, Ok(None)), "the next keyring has no login");
}

/// The signal that its window is done never comes, and all others waited for that.
#[test]
fn a_keyring_that_ends_behind_its_window_does_not_block_the_next_one() {
    let folder = tempfile::tempdir().expect("a folder");
    let address = folder.path().join("bus");
    let (clients, opened) = serve(UnixListener::bind(&address).expect("a socket"));
    let test = "secrets::ending::tests::asks_two_times";
    let mut asking = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", test, "--ignored"])
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}", address.display()),
        )
        .spawn()
        .expect("should start");

    opened.recv_timeout(PATIENCE).expect("a window");
    // The question and the look at the keyring.
    let first = [(); 2].map(|()| clients.recv_timeout(PATIENCE).expect("a client"));
    tell(&first, KEYRING, "", FIRST);
    tell(&first, "org.example.Other", ":1.4", "");
    let next = clients.recv_timeout(LAST_WORDS + Duration::from_millis(300));
    tell(&first, KEYRING, FIRST, "");
    let other = clients.recv_timeout(PATIENCE);

    if other.is_err() {
        asking.kill().expect("should end");
    }
    assert!(asking.wait().expect("a process").success());
    assert!(next.is_err(), "the keyring was still there");
}
