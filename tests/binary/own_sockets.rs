//! The command with which the sandbox starts a program that reaches only its own sockets.

use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Command, Output};

use landlock::{AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, Scope};

/// Perl is there wherever Git is.
const TRY: &str = "use Socket; my ($outside, $own) = @ARGV;
    socket(my $server, PF_UNIX, SOCK_STREAM, 0) or die; bind($server, sockaddr_un($own)) or die;
    listen($server, 1) or die;
    for my $path ($own, $outside) {
        socket(my $one, PF_UNIX, SOCK_STREAM, 0) or die;
        print connect($one, sockaddr_un($path)) ? qq(works\\n) : qq($!{EACCES}\\n);
    }";

/// Whether this kernel can do it, without asking the program that is tested.
fn can_be_done() -> bool {
    let rules = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::ResolveUnix)
        .and_then(|rules| rules.scope(Scope::AbstractUnixSocket));
    rules.and_then(Ruleset::create).is_ok()
}

fn try_with(before: &[&str], [outside, own]: [&Path; 2]) -> Output {
    let mut words = before.iter().copied().chain(["perl", "-e", TRY]);
    let mut command = Command::new(words.next().expect("a program"));
    let output = command.args(words).args([outside, own]).output();
    output.expect("should run")
}

#[test]
fn it_starts_a_program_that_reaches_only_its_own_sockets() {
    let folder = tempfile::TempDir::new().expect("a folder");
    let path = |name: &str| folder.path().join(name);
    let outside = path("outside");
    let _listener = UnixListener::bind(&outside).expect("bind");
    // Without the command, both work, or this would test nothing.
    let free = try_with(&[], [&outside, &path("free")]);
    assert_eq!(text(&free.stdout), "works\nworks\n", "{free:?}");

    let program = [env!("CARGO_BIN_EXE_cruisectl"), "own-sockets", "--"];
    let output = try_with(&program, [&outside, &path("own")]);
    if can_be_done() {
        assert_eq!(text(&output.stdout), "works\n13\n", "{output:?}");
        assert!(output.status.success());
        return;
    }
    eprintln!("SKIPPED in part, because this Linux can't allow a program only its own sockets");
    assert!(!output.status.success() && output.stdout.is_empty());
    assert!(!path("own").exists(), "it started");
    let why = text(&output.stderr);
    let why = why.strip_prefix("Only the engine can use this command: ");
    // The log is the only place that says why agents have no sockets.
    let why = why.expect("the reason");
    assert!(why.len() > 10 && !why.contains("other error"), "{why}");
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("text")
}
