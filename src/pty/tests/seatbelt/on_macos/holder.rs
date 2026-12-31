//! The program that ends all others in the sandbox of an agent.

use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use super::super::super::super::holder::{Held, Hold, hold};
use super::*;

const ME: &str = "pty::tests::seatbelt::on_macos::holder::plays_the_holder";

/// Only does something if it is started with a command, by one of the others.
#[test]
#[ignore = "started by the others here, in a sandbox"]
fn plays_the_holder() {
    let mut words = std::env::args_os().skip_while(|word| word != "--").skip(1);
    if let Some(socket) = words.next() {
        let command: Vec<_> = words.collect();
        let code = hold(Path::new(&socket), &command).expect("should hold");
        std::process::exit(code);
    }
}

/// Starts this script as an agent, and waits until it has left a program behind.
fn agent(site: &Site, script: &str) -> (Child, Held, String) {
    let hold = Hold::new(&site.path("temp")).expect("a socket");
    let me = std::env::current_exe().expect("a path");
    let me = me.canonicalize().expect("a path");
    let mut command = site.command_of(&me, Access::Write, None);
    command.arg(&me).args(["--ignored", "--exact", ME, "--"]);
    command.arg(hold.socket()).args(["/bin/sh", "-c"]);
    command.arg(format!("{LEFT} && {script}"));
    command.stdout(Stdio::null());
    let child = command.spawn().expect("should start");
    let deadline = Instant::now() + Duration::from_secs(20);
    let held = hold.begin(deadline).expect("should come");
    let left = site.path("work/left");
    while !left.exists() {
        assert!(Instant::now() < deadline, "nothing was started");
        std::thread::sleep(Duration::from_millis(20));
    }
    (child, held, fs::read_to_string(left).expect("a number"))
}

fn ends_soon(id: &str) -> bool {
    let begun = Instant::now();
    while is_there(id) && begun.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    !is_there(id)
}

#[test]
#[ignore = "tries to break out, see above"]
fn all_end_with_the_agent_and_its_result_stays() {
    let site = Site::new();
    let (mut child, held, left) = agent(&site, "exit 3");
    assert_eq!(child.wait().expect("should end").code(), Some(3));
    assert!(held.end() && !is_there(&left));
}

#[test]
#[ignore = "tries to break out, see above"]
fn all_end_when_the_engine_says_so_or_is_gone() {
    for says_so in [true, false] {
        let site = Site::new();
        let (mut child, held, left) = agent(&site, "trap '' TERM HUP; sleep 100");
        if says_so {
            assert!(held.end());
        } else {
            drop(held);
        }
        assert!(ends_soon(&left), "says so: {says_so}");
        child.wait().expect("should end");
    }
}

/// Each one starts the next and is gone.
#[test]
#[ignore = "tries to break out, see above"]
fn who_always_starts_again_is_ended_too() {
    let site = Site::new();
    fs::write(site.path("work/again"), "echo $$ >now; /bin/sh again &\n").expect("write");
    let (mut child, held, _) = agent(&site, "/bin/sh again & sleep 100");
    let now = || fs::read_to_string(site.path("work/now")).unwrap_or_default();
    let first = now();
    std::thread::sleep(Duration::from_millis(300));
    assert_ne!(now(), first, "it proves nothing");
    assert!(held.end());
    child.wait().expect("should end");
    let last = now();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(now(), last);
}

/// What is left stays in the sandbox, but the engine has to know.
#[test]
#[ignore = "tries to break out, see above"]
fn an_agent_that_ends_its_holder_is_noticed() {
    let site = Site::new();
    let (mut child, held, left) = agent(&site, "kill -9 $PPID; sleep 100");
    child.wait().expect("should end");
    assert!(!held.end());
    assert!(is_there(&left));
    let _ = Command::new("/usr/bin/pkill")
        .args(["-9", "-g", &left])
        .status();
}
