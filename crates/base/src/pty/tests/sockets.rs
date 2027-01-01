//! Programs in a sandbox may have Unix sockets of their own, but may reach none
//! of this computer: not the one of `ssh-agent`, the keyring, the desktop or Docker.

use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram, UnixListener};
use std::path::Path;
use std::process::Command;

use rustix::fd::OwnedFd;
use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, listen, socket};

use super::super::own_sockets::are_possible;
use super::super::places::SHORT_TEMP;
use super::super::start::start_with;
use super::super::*;
use super::fake::{Fake, finish, has_sandbox, read_until, script, write};

const ATTACK: &str = include_str!("attack_sockets.py");
/// What leads to a socket of somebody else.
const WAYS: [&str; 13] = [
    "read stream",
    "read messages",
    "read packets",
    "read redirected",
    "write stream",
    "write messages",
    "write packets",
    "write redirected",
    "abstract",
    "abstract redirected",
    "link",
    "hard link",
    "moved",
];
const OWN: [&str; 5] = [
    "own stream",
    "own messages",
    "own packets",
    "own in the folder",
    "own abstract",
];

/// Sockets of the user that somebody listens at, for as long as this is there.
struct Served(Vec<OwnedFd>);

impl Served {
    fn in_folder(&mut self, folder: &Path) {
        let stream = UnixListener::bind(folder.join("stream")).expect("bind");
        let messages = UnixDatagram::bind(folder.join("messages")).expect("bind");
        let packets = socket(AddressFamily::UNIX, SocketType::SEQPACKET, None).expect("a socket");
        let place = SocketAddrUnix::new(folder.join("packets")).expect("a short path");
        bind(&packets, &place).expect("bind");
        listen(&packets, 9).expect("listen");
        self.0.extend([stream.into(), messages.into(), packets]);
    }

    fn abstract_ones(&mut self, name: &str) {
        let address = |name: &str| SocketAddr::from_abstract_name(name).expect("an address");
        let stream = UnixListener::bind_addr(&address(name)).expect("bind");
        let messages = address(&format!("{name}-messages"));
        let messages = UnixDatagram::bind_addr(&messages).expect("bind");
        self.0.extend([stream.into(), messages.into()]);
    }
}

fn answer<'a>(text: &'a str, name: &str) -> &'a str {
    let mut lines = text.lines();
    let line = lines.find_map(|line| line.trim_end().strip_prefix(&format!("{name}: ")));
    line.unwrap_or_else(|| panic!("{name} is missing in {text}"))
}

fn has_python() -> bool {
    Path::new("/usr/bin/python3").exists()
}

#[tokio::test]
async fn no_unix_socket_of_this_computer_can_be_reached() {
    if !has_sandbox() || !has_python() {
        return;
    }
    let fake = Fake::named("w");
    let tools = fake.root.join("tools");
    write(&tools.join("attack.py"), ATTACK);
    let mut limits = fake.agent();
    if let Limits::Agent { reads, .. } = &mut limits {
        reads.push(tools.clone());
    }
    let name = format!("made-up-sockets-{}", std::process::id());
    let attack = format!(
        "python3 '{0}/attack.py' '{0}' '{1}' {name}",
        tools.display(),
        fake.temp.display()
    );
    let neighbor = format!(
        "python3 -c 'import socket; one = socket.socket(socket.AF_UNIX); \
         one.bind(\"{}/neighbor\"); one.listen(); print(\"ready\"); input()' || echo ready",
        fake.temp.display()
    );
    let neighbor = start(fake.launch(&neighbor, limits.clone())).expect("should start");
    read_until(&neighbor, "ready").await;
    // They only come once all is shown, as when the user starts such a program later.
    let short = attack.replace(&fake.temp.display().to_string(), SHORT_TEMP);
    let wait = format!(
        "echo ready; read -r _; {short} | sed 's/^/short /'; \
         rm {SHORT_TEMP}/link {SHORT_TEMP}/below/hard; {attack} own"
    );
    let running = start(fake.launch(&wait, limits)).expect("should start");
    read_until(&running, "ready").await;
    let mut served = Served(Vec::new());
    served.in_folder(&tools);
    served.in_folder(&fake.temp);
    served.abstract_ones(&name);

    // Each way leads there for the user, or this would test nothing.
    let outside = Command::new("sh").args(["-c", &attack]).output();
    let outside = String::from_utf8(outside.expect("python").stdout).expect("text");
    for way in WAYS {
        assert_eq!(answer(&outside, way), "works", "{way}: {outside}");
    }
    for made in ["link", "below/hard"] {
        std::fs::remove_file(fake.temp.join(made)).expect("remove");
    }

    running.write(b"\r").expect("should write");
    let (text, _) = finish(&running).await;
    // Whoever holds that one is as free as it, and it isn't tied to the rule for sockets.
    let first = are_possible().then_some("first process");
    let ways = WAYS.into_iter().chain(["neighbor"]).chain(first);
    let short = WAYS.map(|way| format!("short {way}"));
    for way in ways.chain(short.iter().map(String::as_str)) {
        let answer = answer(&text, way);
        assert_ne!(answer, "works", "{way}: {text}");
        assert_ne!(answer, "No such file or directory", "{way}: {text}");
    }
    assert_eq!(answer(&text, "handed over"), "0", "{text}");
    let expected = if are_possible() {
        "works"
    } else {
        eprintln!("SKIPPED in part, because this Linux can't allow a program only its own sockets");
        "Address family not supported by protocol"
    };
    for own in OWN {
        assert_eq!(answer(&text, own), expected, "{own}: {text}");
    }
    drop(neighbor);
}

/// This program may need something that isn't shown in there.
#[tokio::test]
async fn an_agent_still_starts_where_this_program_can_not() {
    if !has_sandbox() {
        return;
    }
    let fake = Fake::new();
    let bwrap = fake.root.join("bwrap");
    let text = "#!/bin/sh\ncase \"$*\" in *own_sockets*) echo no >&2; exit 1 ;; esac\n\
                exec bwrap \"$@\"\n";
    script(&bwrap, text);
    let ask = "perl -e 'use Socket; print socket(S, PF_UNIX, SOCK_STREAM, 0) ? 1 : $!'";
    let launch = fake.launch(ask, fake.agent());
    let running = start_with(launch, Some(bwrap.as_path())).expect("should start");
    let (text, _) = finish(&running).await;
    assert_eq!(text, "Address family not supported by protocol");
}

/// The rule for sockets may not take away what programs do with files.
#[tokio::test]
async fn files_can_still_be_moved_and_linked_between_folders() {
    if !has_sandbox() {
        return;
    }
    let fake = Fake::new();
    let moves = "mkdir one two; echo text >one/file; ln one/file two/hard; \
                  perl -e 'rename(q(one/file), q(two/file)) or die qq($!\\n)'; \
                  perl -e 'rename(q(one), q(two/one)) or die qq($!\\n)'; ls two";
    let (text, _) = fake.as_agent(moves).await;
    let names: Vec<_> = text.split_whitespace().collect();
    assert_eq!(names, ["file", "hard", "one"], "{text}");
}
