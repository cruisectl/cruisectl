//! Two questions to a keyring that a test plays.

use std::os::unix::net::UnixListener;
use std::process::Command;
use std::sync::mpsc;

use super::super::*;

#[test]
#[ignore = "started by the next test, in a process with a keyring of its own"]
fn two_ask_the_keyring() {
    let ask = || Keyring::new("made-up").get(Service::Jira);
    thread::scope(|scope| {
        for asking in [scope.spawn(ask), scope.spawn(ask)] {
            let answer = asking.join().expect("no crash");
            assert_eq!(answer.err(), Some(SecretError::Unreachable));
        }
    });
}

/// So the owner of a locked keyring gets one question at a time, and one that starts
/// late is found.
#[test]
fn each_question_reaches_the_keyring_after_the_one_before() {
    const PATIENCE: Duration = Duration::from_secs(30);
    let folder = tempfile::tempdir().expect("a folder");
    let bus = folder.path().join("bus");
    let listener = UnixListener::bind(&bus).expect("a socket");
    let (sender, connections) = mpsc::channel();
    thread::spawn(move || listener.incoming().try_for_each(|x| sender.send(x)));
    let mut asking = Command::new(std::env::current_exe().expect("this program"))
        .args([
            "--exact",
            "secrets::tests::in_turn::two_ask_the_keyring",
            "--ignored",
        ])
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}", bus.display()),
        )
        .spawn()
        .expect("should start");

    let first = connections.recv_timeout(PATIENCE).expect("a question");
    let is_early = connections.recv_timeout(Duration::from_millis(300)).is_ok();
    drop(first);
    let has_second = is_early || connections.recv_timeout(PATIENCE).is_ok();

    assert!(asking.wait().expect("should end").success());
    assert!(!is_early, "both asked at once");
    assert!(has_second, "only one question arrived");
}
