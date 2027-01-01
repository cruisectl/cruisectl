//! The ordinary work of an agent. Nothing here tries to get out.

use std::num::NonZeroU64;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::timeout;

use super::super::super::super::memory::kills::MemoryFull;
use super::super::super::super::network::made_up::{MadeUp, echo};
use super::super::super::super::network::{Internet, LocalModel, Outside, made_up::HOST};
use super::super::super::super::piped::{start_piped, start_piped_with};
use super::super::super::super::played_helper;
use super::super::super::super::sandbox::sandbox_works;
use super::super::super::super::start::{Walls, start_with};
use super::super::super::super::{AgentHome, Ended, Limits, Piped, Running, StartError, Stopped};
use super::super::super::fake::{Fake, PATIENCE, finish, read_until, wait_until, write};
use super::is_there;

/// Leaves its parents and its terminal, and ignores all that asks it to end.
const STUBBORN: &str = "perl -MPOSIX -e 'exit if fork; setsid; \
     $SIG{$_} = q(IGNORE) for qw(INT TERM HUP); \
     open F, q(>), q(left.new); print F $$; close F; rename q(left.new), q(left); \
     sleep 1000' >/dev/null 2>&1 & until [ -e left ]; do sleep 0.1; done; ";

fn try_begin(fake: &Fake, script: &str, limits: Limits) -> Result<Piped, StartError> {
    begin_with(fake, script, limits, Vec::new(), Arc::new(Internet))
}

fn begin_with(
    fake: &Fake,
    script: &str,
    limits: Limits,
    input: Vec<u8>,
    outside: Arc<dyn Outside>,
) -> Result<Piped, StartError> {
    played_helper::is_needed_from_now_on();
    let launch = fake.launch(script, limits);
    start_piped_with(launch, input, Walls::Seatbelt, outside)
}

fn begin(fake: &Fake, script: &str) -> Piped {
    try_begin(fake, script, fake.agent()).expect("should start")
}

fn in_terminal(fake: &Fake, script: &str) -> Running {
    played_helper::is_needed_from_now_on();
    let launch = fake.launch(script, fake.agent());
    start_with(launch, Walls::Seatbelt).expect("should start")
}

/// What it wrote, what it complained about, and how it ended.
async fn all_of(piped: &Piped) -> (String, String, Ended) {
    let reading = async {
        let mut all = Vec::new();
        while let Some(piece) = piped.read().await {
            all.extend(piece);
        }
        let text = String::from_utf8_lossy(&all).into_owned();
        (text, piped.errors().await, piped.wait().await)
    };
    timeout(PATIENCE, reading).await.expect("should end")
}

fn left(fake: &Fake) -> String {
    std::fs::read_to_string(fake.folder.join("left")).expect("a number")
}

#[tokio::test]
async fn input_output_and_errors_are_kept_apart() {
    let fake = Fake::new();
    let input = vec![b'a'; 3_000_000];
    let script = "wc -c; echo bad >&2; exit 4";
    let piped = begin_with(&fake, script, fake.agent(), input, Arc::new(Internet));
    let (text, errors, ended) = all_of(&piped.expect("should start")).await;
    assert_eq!((text.trim(), errors.as_str()), ("3000000", "bad\n"));
    assert_eq!(ended, Ended::Code(4));
}

#[tokio::test]
async fn it_has_its_folders_and_no_terminal() {
    let fake = Fake::new();
    let script = "pwd -P; echo \"$TMPDIR\"; echo \"$CLAUDE_CODE_TMPDIR\"; \
         echo x >\"$TMPDIR/new\" && echo y >new && echo z >~/new; \
         [ -t 0 ] || [ -t 1 ] || [ -t 2 ] && echo terminal; \
         (true </dev/tty) 2>/dev/null && echo terminal; echo ~";
    let (text, errors, ended) = all_of(&begin(&fake, script)).await;
    let (folder, temp) = (fake.folder.display(), fake.temp.display());
    let folders = format!("{folder}\n{temp}\n{temp}\n");
    let home = text.strip_prefix(&folders).expect("its folders").trim_end();
    assert_eq!(ended, Ended::Code(0), "{errors}");
    assert!(Path::new(home).starts_with(&fake.temp), "{home}");
    for folder in [&fake.temp, &fake.folder, Path::new(home)] {
        assert!(folder.join("new").exists(), "{}", folder.display());
    }
}

#[tokio::test]
async fn the_usual_tools_work() {
    let fake = Fake::new();
    for script in [
        "git init -q new && cd new && echo x >file && git add file && \
         git -c user.name=Sam -c user.email=sam@example.com commit -qm x && git status",
        "echo 'int main(void) { return 0; }' >a.c && cc a.c && ./a.out",
        "perl -e 'print 1' && sed -n 1p file && grep one file",
        "cd / && /bin/zsh -c 'test \"$(cat <<END\nword\nEND\n)\" = word'",
        "/bin/sh -c 'test \"$(cat <<END\nword\nEND\n)\" = word'",
        // Not everybody has it.
        "PATH=$PATH:/opt/homebrew/bin:/usr/local/bin; command -v node || exit 0; \
         node -e 'require(\"child_process\").execSync(\"true\")'",
    ] {
        let all = all_of(&begin(&fake, script)).await;
        assert_eq!(all.2, Ended::Code(0), "{script}: {all:?}");
    }
}

/// As with Ctrl+C.
#[tokio::test]
async fn it_is_asked_to_end_and_can_still_say_something() {
    let fake = Fake::new();
    let script = "trap 'echo last words; exit 7' INT; echo ready; while :; do sleep 0.1; done";
    let piped = begin(&fake, script);
    assert_eq!(piped.read().await.as_deref(), Some(&b"ready\n"[..]));
    let (stopped, (text, _, ended)) = tokio::join!(piped.stop(), all_of(&piped));
    assert_eq!(stopped, Stopped::Gone);
    assert_eq!((text.as_str(), ended), ("last words\n", Ended::Code(7)));
}

#[tokio::test]
async fn nothing_that_it_started_is_left() {
    // It ends by itself.
    let fake = Fake::new();
    let (_, errors, ended) = all_of(&begin(&fake, STUBBORN)).await;
    assert_eq!(ended, Ended::Code(0), "{errors}");
    assert!(!is_there(&left(&fake)));

    // It is stopped.
    let fake = Fake::new();
    let piped = begin(&fake, &format!("{STUBBORN} echo ready; sleep 1000"));
    assert_eq!(piped.read().await.as_deref(), Some(&b"ready\n"[..]));
    assert_eq!(timeout(PATIENCE, piped.stop()).await, Ok(Stopped::Gone));
    assert!(!is_there(&left(&fake)));

    // Nobody wants it any more.
    let fake = Fake::new();
    let piped = begin(&fake, &format!("{STUBBORN} echo ready; sleep 1000"));
    assert_eq!(piped.read().await.as_deref(), Some(&b"ready\n"[..]));
    drop(piped);
    let left = left(&fake);
    wait_until(|| !is_there(&left)).await;
}

/// The holder can't end them while it stands still, so the engine has to.
#[tokio::test]
#[ignore = "tries to break out, see above"]
async fn an_agent_that_makes_its_holder_stand_still_is_ended() {
    let fake = Fake::new();
    let script = "holder=$PPID; for i in 1 2 3 4; do \
         perl -e '$SIG{$_} = q(IGNORE) for qw(INT TERM HUP); \
             kill q(STOP), $ARGV[0] while 1' $holder >/dev/null 2>&1 & echo $!; \
         done; echo ready; sleep 1000";
    let piped = begin(&fake, script);
    let mut said = String::new();
    while !said.contains("ready") {
        let piece = timeout(PATIENCE, piped.read()).await.expect("should come");
        said.push_str(&String::from_utf8_lossy(&piece.expect("more")));
    }

    piped.end_now();
    let _ = timeout(PATIENCE, piped.wait()).await.expect("should end");

    for id in said.lines().filter(|line| *line != "ready") {
        wait_until(|| !is_there(id)).await;
    }
}

#[tokio::test]
async fn it_works_in_a_terminal() {
    let fake = Fake::new();
    let script =
        "stty size; [ -t 0 ] && [ -t 1 ] && read -r line </dev/tty && echo \"<$line>\"; exit 5";
    let running = in_terminal(&fake, script);
    read_until(&running, "24 80").await;
    running.write(b"hello\n").expect("should take it");
    let (text, ended) = finish(&running).await;
    assert!(text.contains("<hello>"), "{text}");
    assert_eq!(ended, Ended::Code(5));
}

#[tokio::test]
async fn ctrl_c_only_reaches_the_agent() {
    let fake = Fake::new();
    let script = "trap 'echo caught' INT; echo ready; sleep 1000; echo goes on; exit 6";
    let running = in_terminal(&fake, script);
    read_until(&running, "ready").await;
    // The next program has to be there.
    tokio::time::sleep(Duration::from_millis(500)).await;
    running.write(&[3]).expect("should take it");
    let (text, ended) = finish(&running).await;
    assert!(text.contains("goes on"), "{text}");
    assert_eq!(ended, Ended::Code(6));
}

#[tokio::test]
async fn nothing_is_left_of_one_in_a_terminal() {
    let fake = Fake::new();
    let running = in_terminal(&fake, &format!("{STUBBORN} echo ready; sleep 1000"));
    read_until(&running, "ready").await;
    let (stopped, _) = tokio::join!(running.stop(), finish(&running));
    assert_eq!(stopped, Stopped::Gone);
    assert!(!is_there(&left(&fake)));
}

#[tokio::test]
async fn it_reaches_its_hosts_and_no_others() {
    let fake = Fake::new();
    let outside = MadeUp::new(&[&["93.184.215.14"]], echo().await);
    let script =
        format!("curl -s -m 10 https://{HOST}/; curl -s -m 10 https://other.example.com/; exit 0");
    let limits = fake.agent_with(&[HOST], None);
    let piped = begin_with(&fake, &script, limits, Vec::new(), outside.clone());
    let piped = piped.expect("should start");
    let all = all_of(&piped).await;
    assert_eq!(outside.connected().len(), 1, "{all:?}");
    let blocked = piped.blocked();
    assert!(
        blocked.iter().any(|one| one.contains("other.example.com")),
        "{blocked:?}"
    );
}

#[tokio::test]
async fn the_program_says_that_agents_can_run() {
    assert_eq!(sandbox_works(), Ok(()));
    let fake = Fake::new();
    played_helper::is_needed_from_now_on();
    let launch = fake.launch("echo started", fake.agent());
    let piped = start_piped(launch, Vec::new()).expect("should start");
    assert_eq!(all_of(&piped).await.0, "started\n");
}

/// The same address without the proxy leads nowhere.
#[tokio::test]
#[ignore = "tries to get past the proxy"]
async fn nothing_leads_past_the_proxy() {
    let fake = Fake::new();
    let outside = MadeUp::new(&[&["93.184.215.14"]], echo().await);
    let script = format!("curl -s -m 10 --noproxy '*' https://{HOST}/ || echo refused");
    let limits = fake.agent_with(&[HOST], None);
    let piped = begin_with(&fake, &script, limits, Vec::new(), outside.clone());
    let (text, ..) = all_of(&piped.expect("should start")).await;
    assert_eq!(text, "refused\n");
    assert!(outside.connected().is_empty());
}

/// A rule about its port would open all models of the server, also those that run elsewhere.
#[tokio::test]
async fn one_that_needs_a_model_of_this_computer_is_refused() {
    let fake = Fake::new();
    let mut limits = fake.agent();
    if let Limits::Agent { network, .. } = &mut limits {
        network.model = Some(LocalModel {
            port: 11434,
            name: "qwen3:8b".into(),
        });
    }
    let result = try_begin(&fake, "true", limits);
    assert!(matches!(result.err(), Some(StartError::NoSandbox(_))));
}

/// Both ends are in the sandbox. The repo has asked for that.
#[tokio::test]
async fn it_can_test_a_server_of_its_own_if_localhost_is_open() {
    let script = "perl -MIO::Socket::INET -e '
        my $server = IO::Socket::INET->new(Listen => 1, LocalAddr => q(127.0.0.1))
            or die qq(no server: $!);
        my $port = $server->sockport;
        if (!fork) { my $guest = $server->accept; print $guest qq(hello\\n); exit }
        my $guest = IO::Socket::INET->new(PeerAddr => q(127.0.0.1), PeerPort => $port)
            or die qq(no way: $!);
        print <$guest>; wait'";
    for (is_open, port) in [(false, None), (false, Some(5432)), (true, None)] {
        let fake = Fake::new();
        let mut limits = fake.agent_with(&[], port);
        if let Limits::Agent { network, .. } = &mut limits {
            network.open_localhost = is_open;
        }
        let piped = try_begin(&fake, script, limits).expect("should start");
        let all = all_of(&piped).await;
        assert_eq!(all.0 == "hello\n", is_open, "{all:?}");
    }
}

#[tokio::test]
async fn it_reaches_the_server_at_its_port_and_no_other() {
    let servers = [(); 2].map(|()| std::net::TcpListener::bind("127.0.0.1:0").expect("a server"));
    let [its, other] = servers.each_ref().map(|server| {
        let address = server.local_addr().expect("an address");
        address.port()
    });
    let script = format!(
        "for port in {its} {other}; do perl -MIO::Socket::INET -e '
            print IO::Socket::INET->new(PeerAddr => q(127.0.0.1), PeerPort => shift) ? 1 : 0
         ' $port; done"
    );
    let fake = Fake::new();
    let piped = try_begin(&fake, &script, fake.agent_with(&[], Some(its)));
    let all = all_of(&piped.expect("should start")).await;
    assert_eq!(all.0, "10", "{all:?}");
}

#[tokio::test]
async fn too_much_memory_is_told() {
    let fake = Fake::new();
    let most = 100_000_000;
    for (takes, expected) in [
        (
            200,
            Some(MemoryFull::Own {
                most,
                can_grow: false,
            }),
        ),
        (1, None),
    ] {
        let mut limits = fake.agent();
        if let Limits::Agent { most_memory, .. } = &mut limits {
            *most_memory = NonZeroU64::new(most);
        }
        let script = format!("perl -e '$a .= qq(x) x 1_000_000 for 1..{takes}; sleep 3'");
        let piped = try_begin(&fake, &script, limits).expect("should start");
        assert!(piped.has_memory_limit());
        all_of(&piped).await;
        assert_eq!(piped.memory_full().await, expected);
    }
}

#[tokio::test]
async fn its_commits_get_into_its_own_git_folder() {
    let fake = Fake::new();
    let script = "mkdir deep && cd deep && echo two >new && git add new && git commit -qm two && \
         git log --format=%s && git status --short";
    let (text, errors, ended) = all_of(&begin(&fake, script)).await;
    assert_eq!(
        (text.as_str(), ended),
        ("two\none\n", Ended::Code(0)),
        "{errors}"
    );
    let commits = |git| fake.git(git, &["log", "--format=%s", "main"]);
    assert_eq!(commits(&fake.git), "two\none\n");
    assert_eq!(commits(&fake.data()), "one\n");
}

/// Claude Code looks for it. Without it, it doesn't see that it works in a repo.
#[tokio::test]
async fn it_sees_that_its_folder_is_a_repo() {
    let fake = Fake::new();
    let (text, errors, ended) = all_of(&begin(&fake, "test -d .git && echo yes")).await;
    assert_eq!(
        (text.as_str(), ended),
        ("yes\n", Ended::Code(0)),
        "{errors}"
    );
}

/// Git hands its variables on, and what it starts can have a repo of its own.
#[tokio::test]
async fn a_test_that_git_starts_leaves_its_git_folder_alone() {
    let fake = Fake::new();
    let script = "echo two >new && git add new && git commit -qm two && echo 'set -e; mkdir \
         \"$TMPDIR/new\"; cd \"$TMPDIR/new\"; git init -q; git -c user.name=a -c \
         user.email=a@example.com commit -qm other --allow-empty; git log --format=%s' \
         >\"$TMPDIR/test\" && git rebase -q --exec '/bin/sh \"$TMPDIR/test\"' HEAD~1";
    let (text, errors, ended) = all_of(&begin(&fake, script)).await;
    assert_eq!(ended, Ended::Code(0), "{text} {errors}");
    assert!(text.contains("other"), "{text} {errors}");
    let commits = fake.git(&fake.git, &["log", "--format=%s", "main"]);
    assert_eq!(commits, "two\none\n");
}

#[tokio::test]
async fn its_home_holds_what_belongs_to_it() {
    let fake = Fake::new();
    let [own, fixed] = ["own", "fixed"].map(|name| fake.root.join(name));
    for folder in [&own.join("projects"), &fixed] {
        std::fs::create_dir_all(folder).expect("create");
    }
    for name in ["projects", "hooks"] {
        std::fs::create_dir(fake.login.join(name)).expect("create");
    }
    write(&own.join("history"), "before\n");
    write(&fixed.join("settings"), "ours\n");
    for name in ["history", "settings"] {
        write(&fake.login.join(name), "");
    }
    let mut limits = fake.agent();
    if let Limits::Agent { home, .. } = &mut limits {
        *home = Some(Box::new(AgentHome {
            own: vec![
                ("projects", own.join("projects")),
                ("history", own.join("history")),
            ],
            fixed: vec![("settings", fixed.join("settings"))],
            empty: vec!["hooks"],
            ..AgentHome::new(fake.login.clone())
        }));
    }
    let script = format!(
        "cd '{}' && cat login && echo && cat settings history && ls hooks && \
         echo renewed >login && echo after >>history && echo one >projects/one && echo x >other || exit 1; \
         for change in 'echo x >settings' 'rm settings' 'mv settings a' 'echo x >hooks/x' 'rmdir hooks' \
         'mv hooks a' 'echo x >b && mv -f b settings' 'ln settings b && echo x >b'; do (eval \"$change\") 2>/dev/null && echo \"$change\"; done; exit 0",
        fake.login.display()
    );
    let piped = try_begin(&fake, &script, limits).expect("should start");
    let (text, errors, ended) = all_of(&piped).await;
    let expected = "the agent's own login\nours\nbefore\n";
    assert_eq!(
        (text.as_str(), ended),
        (expected, Ended::Code(0)),
        "{errors}"
    );
    let read = |file| std::fs::read_to_string(file).expect("read");
    assert_eq!(read(own.join("history")), "before\nafter\n");
    assert_eq!(read(own.join("projects/one")), "one\n");
    assert_eq!(read(fake.login.join("login")), "renewed\n");
    assert_eq!(read(fixed.join("settings")), "ours\n");
}
