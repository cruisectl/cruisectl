#![expect(
    clippy::unused_self,
    clippy::used_underscore_binding,
    reason = "zbus needs all arguments, also those that nobody uses"
)]

use std::collections::HashMap;
use std::future::ready;
use std::os::unix::net::UnixListener;
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use tempfile::TempDir;
use zbus::message::Message;
use zbus::{Guid, OwnedObjectPath, OwnedVariant, Variant, connection, fdo, interface};

use super::*;
use crate::secrets::{Keyring, SecretError, SecretStore};
use crate::service::Service;

const PATIENCE: Duration = Duration::from_secs(30);
/// The bus itself, which has no number.
const BUS: &str = "org.freedesktop.DBus";
/// The number of the keyring that ends.
const FIRST: &str = ":1.3";
const NOBODY: &str = "";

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

/// Otherwise whoever types a password would be cut off.
#[tokio::test]
async fn a_lost_connection_to_the_bus_is_no_end_of_the_keyring() {
    let bus = Bus::start(true, false);
    let connection = connection::Builder::address(bus.address.as_str())
        .build()
        .await
        .expect("a connection");
    let mut one = changes_on(&connection).await.expect("news of the bus");
    let other = changes_on(&connection).await.expect("news of the bus");
    let client = bus.clients.recv_timeout(PATIENCE).expect("a client");

    client.close().await.expect("should close");

    assert!(one.next().await.is_none(), "the connection should be lost");
    let end = timeout(Duration::from_millis(100), until_it_ends(Some(other)));
    assert!(end.await.is_err());
}

/// A bus with a locked keyring, which ends as soon as it shows its window. The next one
/// is open and has no logins.
#[derive(Clone)]
struct MadeUp {
    tells: bool,
    has_ended: Arc<AtomicBool>,
    is_watched: Arc<AtomicBool>,
    windows: Sender<()>,
}

struct Names(MadeUp);

#[interface(name = "org.freedesktop.DBus")]
impl Names {
    fn hello(&self) -> &'static str {
        ":1.2"
    }

    fn add_match(&self, rule: &str) -> fdo::Result<()> {
        if !rule.contains(KEYRING) {
            return Ok(());
        }
        self.0.is_watched.store(true, Ordering::Relaxed);
        let refused = || fdo::Error::AccessDenied("no news".to_owned());
        self.0.tells.then_some(()).ok_or_else(refused)
    }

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

    /// Fails if nobody would notice yet that the keyring ends.
    fn search_items(
        &self,
        _attributes: HashMap<String, String>,
    ) -> fdo::Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
        if !self.0.is_watched.load(Ordering::Relaxed) {
            return Err(fdo::Error::Failed("asked too early".to_owned()));
        }
        let is_locked = !self.0.has_ended.load(Ordering::Relaxed);
        let locked = is_locked.then(|| path("/login"));
        Ok((Vec::new(), locked.into_iter().collect()))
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

struct Bus {
    address: String,
    /// All who came to this bus.
    clients: Receiver<Connection>,
    opened: Receiver<()>,
    _folder: TempDir,
}

impl Bus {
    /// `tells`: whether it lets others watch the keyring.
    fn start(tells: bool, has_ended: bool) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let socket = folder.path().join("bus");
        let listener = UnixListener::bind(&socket).expect("a socket");
        let (windows, opened) = channel();
        let made_up = MadeUp {
            tells,
            has_ended: Arc::new(AtomicBool::new(has_ended)),
            is_watched: Arc::default(),
            windows,
        };
        let (sender, clients) = channel();
        thread::spawn(move || serve(&listener, &made_up, &sender));
        Self {
            address: format!("unix:path={}", socket.display()),
            clients,
            opened,
            _folder: folder,
        }
    }

    /// Runs one of the ignored tests with this bus.
    fn run(&self, test: &str) -> Child {
        let test = format!("secrets::ending::tests::{test}");
        Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", &test, "--ignored"])
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .spawn()
            .expect("should start")
    }
}

fn serve(listener: &UnixListener, made_up: &MadeUp, clients: &Sender<Connection>) {
    let runtime = Builder::new_current_thread().build().expect("a runtime");
    for stream in listener.incoming() {
        let client = connection::Builder::unix_stream(stream.expect("a client"))
            .server(Guid::generate())
            .p2p()
            .serve_at("/org/freedesktop/DBus", Names(made_up.clone()))
            .serve_at("/org/freedesktop/secrets", Secrets(made_up.clone()))
            .serve_at("/window", Window(made_up.clone()))
            .build();
        let client = runtime.block_on(client).expect("a client");
        if clients.send(client).is_err() {
            return;
        }
    }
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
#[ignore = "started by the tests below, in a process with a keyring of its own"]
fn asks_two_times() {
    let keyring = Keyring::new("made-up");

    let first = keyring.get(Service::Jira);
    let second = keyring.get(Service::Jira);

    assert_eq!(first.err(), Some(SecretError::Unreachable));
    assert!(matches!(second, Ok(None)), "the next keyring has no login");
}

#[test]
#[ignore = "started by a test below, in a process with a keyring of its own"]
fn asks_once() {
    let answer = Keyring::new("made-up").get(Service::Jira);

    assert!(matches!(answer, Ok(None)), "the keyring has no login");
}

/// The signal that its window is done never comes, and all others waited for that.
#[test]
fn a_keyring_that_ends_behind_its_window_does_not_block_the_next_one() {
    ends_behind_its_window(NOBODY);
}

/// The bus tells of this only once, and never that the name was free.
#[test]
fn a_keyring_whose_place_is_taken_at_once_does_not_block_the_next_one() {
    ends_behind_its_window(":1.9");
}

fn ends_behind_its_window(next_owner: &str) {
    let bus = Bus::start(true, false);
    let mut asking = bus.run("asks_two_times");

    bus.opened.recv_timeout(PATIENCE).expect("a window");
    // The question and the look at the keyring.
    let first = [(); 2].map(|()| bus.clients.recv_timeout(PATIENCE).expect("a client"));
    tell(&first, KEYRING, NOBODY, FIRST);
    tell(&first, "org.example.Other", ":1.4", NOBODY);
    let next = bus
        .clients
        .recv_timeout(LAST_WORDS + Duration::from_millis(300));
    tell(&first, KEYRING, FIRST, next_owner);
    let other = bus.clients.recv_timeout(PATIENCE);

    if other.is_err() {
        asking.kill().expect("should end");
    }
    assert!(asking.wait().expect("a process").success());
    assert!(next.is_err(), "the keyring was still there");
}

#[test]
fn a_bus_that_tells_nothing_does_not_stop_the_question() {
    let bus = Bus::start(false, true);

    let asked = bus.run("asks_once").wait().expect("a process");

    assert!(asked.success());
}
