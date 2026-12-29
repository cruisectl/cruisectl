//! Apps that really start in the sandbox. A few lines of Perl play them, since Perl is
//! wherever Git is.

use std::time::Instant;

use super::*;
use crate::config::{AppAddress, AppSettings};
use crate::pty::network_tests::HOST;
use crate::pty::tests::fake::PATIENCE;
use crate::pty::{MemoryFull, start_piped};

/// A quarter of it is far more than any of these apps needs.
const LONG: Duration = Duration::from_secs(240);
/// The app gets two seconds of it.
const SHORT: Duration = Duration::from_secs(8);
const PORT: &str = "23456";

/// Answers each request with this line, and logs its first and its second one.
fn serving(status: &str) -> String {
    format!(
        r"exec perl -MIO::Socket::INET -e '
            $| = 1;
            $s = IO::Socket::INET->new(Listen => 5, LocalAddr => q(127.0.0.1),
                LocalPort => $ENV{{CRUISECTL_PORT}}, ReuseAddr => 1) or die qq(taken\n);
            while ($c = $s->accept) {{
                print scalar <$c>, scalar <$c>;
                while (<$c>) {{ last if /^\r/ }}
                print $c qq({status}\r\n\r\n);
                close $c;
            }}'"
    )
}

fn app(start: &str, limit: Duration) -> AppSettings {
    AppSettings {
        start: start.into(),
        ready: Some(AppAddress {
            port: None,
            path: "/health?a='b'%20".into(),
        }),
        limit,
    }
}

fn in_terminal(start: &str) -> AppSettings {
    AppSettings {
        ready: None,
        ..app(start, LONG)
    }
}

/// With a port of its own, as each story has one.
fn stage() -> Stage {
    let mut stage = Stage::new();
    stage.variables = vec![("CRUISECTL_PORT".into(), PORT.into())];
    stage
}

impl Stage {
    async fn try_start(&self, app: &AppSettings) -> Result<AppStart, String> {
        let stop = CancellationToken::new();
        self.runner.try_start(&self.place(), app, stop).await
    }

    /// How this ended.
    async fn end_of(&self, start: &str, limit: Duration) -> String {
        told(self.try_start(&app(start, limit)).await)
    }

    /// Does this in the sandbox, with the script that an agent gets as `app`.
    async fn with_script(&self, app: &AppSettings, command: &str) -> String {
        write(&self.fake.temp.join("app"), &app_script(app));
        let command = format!("app() {{ bash \"$TMPDIR/app\" \"$@\"; }}\n{command}");
        let stop = CancellationToken::new();
        let place = self.place();
        let end = self.runner.run_test(&place, &command, LONG, stop);
        let end = end.await.unwrap_or_else(|why| panic!("should run: {why}"));
        assert_eq!(end.code, Some(0), "{}", end.output);
        // What was the return at the end of a line is a space now.
        end.output.replace(" \n", "\n")
    }
}

/// Waits until an app has written this file.
async fn exists(file: &Path) {
    let looking = async {
        while !file.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let result = tokio::time::timeout(PATIENCE, looking).await;
    assert!(result.is_ok(), "{} is missing", file.display());
}

/// In words, since an end has no `Debug`: what the app wrote can be anything.
fn told(end: Result<AppStart, String>) -> String {
    match end {
        Ok(AppStart::Ready { .. }) => "ready".into(),
        Ok(AppStart::Ended { code, log }) => format!("ended {code:?}: {}", log.output),
        Ok(AppStart::NotReady { why, log }) => format!("not ready, {why}: {}", log.output),
        Ok(AppStart::OutOfMemory(full)) => format!("no memory: {full:?}"),
        Ok(AppStart::Stopped) => "stopped".into(),
        Err(why) => format!("error: {why}"),
    }
}

#[tokio::test]
async fn an_app_that_answers_is_ready() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    // Small servers leave out what comes behind the code.
    for status in ["HTTP/1.1 200 OK", "HTTP/1.0 399 Any", "HTTP/1.1 200"] {
        let app = app(&serving(status), LONG);
        assert_eq!(told(stage.try_start(&app).await), "ready", "{status}");
    }
    let log = stage
        .with_script(
            &app(&serving("HTTP/1.1 200 OK"), LONG),
            "app start\napp log",
        )
        .await;
    let asked = "GET /health?a='b'%20 HTTP/1.1\nHost: localhost:23456\n";
    assert!(log.contains(asked), "{log}");
}

fn has_ipv6() -> bool {
    let interfaces = fs::read_to_string("/proc/net/if_inet6").unwrap_or_default();
    if interfaces.is_empty() {
        eprintln!("SKIPPED, because this computer has no IPv6");
    }
    !interfaces.is_empty()
}

/// Some servers take `localhost` for this address alone.
#[tokio::test]
async fn an_app_at_the_newer_localhost_is_ready_too() {
    if !has_sandbox() || !has_ipv6() {
        return;
    }
    let serving = serving("HTTP/1.1 200 OK")
        .replace("Socket::INET", "Socket::IP")
        .replace("LocalAddr => q(127.0.0.1)", "LocalHost => q(::1)");
    assert_eq!(stage().end_of(&serving, LONG).await, "ready");
}

#[tokio::test]
async fn an_app_may_forget_the_first_call() {
    if !has_sandbox() {
        return;
    }
    let forgetting =
        serving("HTTP/1.1 200 OK").replace("while ($c =", "$first = $s->accept; while ($c =");
    assert_eq!(stage().end_of(&forgetting, LONG).await, "ready");
}

/// It needs a moment, and the seconds say how long.
#[tokio::test]
async fn an_app_may_take_its_time() {
    if !has_sandbox() {
        return;
    }
    let app = app(&format!("sleep 2\n{}", serving("HTTP/1.1 204 No")), LONG);
    let Ok(AppStart::Ready { seconds }) = stage().try_start(&app).await else {
        panic!("should be ready");
    };
    assert!((2..30).contains(&seconds), "{seconds}");
}

#[tokio::test]
async fn an_app_that_ends_says_why() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let script = "echo 'it'\\''s here' # why\nprintf '\\033[31mno database\\033[0m\\n' >&2; exit 7";
    let end = stage.end_of(script, LONG).await;
    assert_eq!(end, "ended Some(7): it's here\nno database\n");
    // Each line counts, as in the tests.
    let end = stage.end_of("false\necho second", LONG).await;
    assert_eq!(end, "ended Some(1): ");
    // One that goes to the background isn't there for an agent either.
    let end = stage.end_of("true", LONG).await;
    assert_eq!(end, "ended Some(0): ");
}

#[tokio::test]
async fn an_app_that_was_killed_has_no_code() {
    if !has_sandbox() {
        return;
    }
    let app = app("echo begun\nkill -KILL 0", LONG);
    let stage = stage();
    // Perhaps its log was ended before its words got there.
    let end = told(stage.try_start(&app).await).replace("begun\n", "");
    assert_eq!(end, "ended None: ");
    let said = stage.with_script(&app, "app start || true").await;
    assert_eq!(said.replace("begun\n", ""), "The app ended.\n");
}

/// Its code can be fine, so nobody should look for a mistake in it.
#[tokio::test]
async fn an_app_that_did_not_start_without_enough_memory_says_so() {
    if !has_sandbox() {
        return;
    }
    let mut stage = stage();
    stage.runner.start =
        Arc::new(|launch, input| Ok(start_piped(launch, input)?.pretend_full(MemoryFull::Shared)));
    assert_eq!(stage.end_of("exit 137", LONG).await, "no memory: Shared");
    assert_eq!(stage.end_of("sleep 1000", SHORT).await, "no memory: Shared");
    // It could do without what was ended.
    let status = "HTTP/1.0 200 OK";
    assert_eq!(stage.end_of(&serving(status), LONG).await, "ready");
}

#[tokio::test]
async fn a_slow_app_runs_into_the_limit() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let begun = Instant::now();
    let end = stage.end_of("echo begun\nsleep 1000", SHORT).await;
    assert_eq!(end, "not ready, nothing listens at port 23456: begun\n");
    for (status, why) in [
        ("HTTP/1.1 500 No", "it answers with 500"),
        ("HTTP/1.1 404 No", "it answers with 404"),
        ("SSH-2.0 200 OK", "what it answers at port 23456 isn't HTTP"),
    ] {
        let end = stage.end_of(&serving(status), SHORT).await;
        let begin = format!("not ready, {why}: GET /health");
        assert!(end.starts_with(&begin), "{end}");
    }
    assert!(begun.elapsed() < Duration::from_secs(40));
}

/// It takes the call, but never says a word.
#[tokio::test]
async fn a_silent_app_runs_into_the_limit() {
    if !has_sandbox() {
        return;
    }
    let script = "exec perl -MIO::Socket::INET -e '
        $s = IO::Socket::INET->new(Listen => 5, LocalAddr => q(127.0.0.1),
            LocalPort => $ENV{CRUISECTL_PORT}) or die;
        push @all, $c while $c = $s->accept'";
    let begun = Instant::now();
    let end = stage().end_of(script, SHORT).await;
    let silent = "something listens at port 23456, but doesn't answer";
    assert_eq!(end, format!("not ready, {silent}: "));
    assert!(begun.elapsed() < Duration::from_secs(9));
}

/// No time at all would mean to wait without an end.
#[tokio::test]
async fn an_app_that_is_silent_at_both_addresses_runs_into_the_limit() {
    if !has_sandbox() || !has_ipv6() {
        return;
    }
    let script = "exec perl -MIO::Socket::IP -e '
        @s = map { IO::Socket::IP->new(Listen => 5, LocalHost => $_, V6Only => 1,
            LocalPort => $ENV{CRUISECTL_PORT}) or die } q(127.0.0.1), q(::1);
        sleep 1000'";
    let begun = Instant::now();
    let end = stage().end_of(script, SHORT).await;
    let silent = "something listens at port 23456, but doesn't answer";
    assert_eq!(end, format!("not ready, {silent}: "));
    assert!(begun.elapsed() < Duration::from_secs(10));
}

/// Listens, but each call waits for minutes, though nobody ever takes it.
const FULL: &str = "perl -MIO::Socket::INET -e '
    $s = IO::Socket::INET->new(Listen => 1, LocalAddr => q(127.0.0.1),
        LocalPort => $ENV{CRUISECTL_PORT}) or die;
    $port = $s->sockport;
    push @all, IO::Socket::INET->new(PeerAddr => qq(127.0.0.1:$port), Blocking => 0)
        for 1..5;
    open U, q(>up);
    sleep 1000'";

#[tokio::test]
async fn an_app_that_takes_no_calls_keeps_its_log() {
    if !has_sandbox() {
        return;
    }
    let script = format!("echo begun\nexec {FULL}");
    let begun = Instant::now();
    let end = stage().end_of(&script, SHORT).await;
    let silent = "something listens at port 23456, but doesn't answer";
    assert_eq!(end, format!("not ready, {silent}: begun\n"));
    assert!(begun.elapsed() < Duration::from_secs(9));
}

#[tokio::test]
async fn a_second_start_waits_like_the_first() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let twice = "app start | head -n 1 || true; app start | head -n 1 || true";
    let wrong = app(&serving("HTTP/1.1 500 No"), SHORT);
    let said = stage.with_script(&wrong, twice).await;
    let end = "The app is not ready after 2 seconds: it answers with 500.\n";
    assert_eq!(said, end.repeat(2));

    let slow = format!("sleep 3\n{}", serving("HTTP/1.1 200 OK"));
    let slow = app(&slow, SHORT + SHORT / 2);
    let ask = "app start >/dev/null || true; app start";
    let said = stage.with_script(&slow, ask).await;
    assert_eq!(said, "The app is ready.\n");
}

/// Or its answer would count as the one of the app.
#[tokio::test]
async fn nobody_else_answers_for_the_app() {
    if !has_sandbox() {
        return;
    }
    let other = serving("HTTP/1.1 200 OK").replace("while ($c =", "open U, q(>up); while ($c =");
    let app = app(
        &format!("echo >begun\n{}", serving("HTTP/1.1 200 OK")),
        LONG,
    );
    let stage = stage();
    let ask = format!(
        "({other}) >/dev/null & until [ -e up ]; do sleep 0.05; done
         app start || echo refused; test -e begun || echo no; kill $!"
    );
    let said = stage.with_script(&app, &ask).await;
    let why = "Something else listens at port 23456 already, so nobody could tell whether the \
               app does.";
    assert_eq!(said, format!("{why}\nrefused\nno\n"));
}

#[tokio::test]
async fn nothing_of_it_runs_afterwards() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let child = "(setsid sleep 1000 &)\n";
    let serving = serving("HTTP/1.1 200 OK");
    for (script, end) in [
        (serving.as_str(), "ready"),
        ("exit 3", "ended Some(3): "),
        ("sleep 1000", "not ready, nothing listens at port 23456: "),
    ] {
        let app = app(&format!("{child}{script}"), SHORT);
        assert_eq!(told(stage.try_start(&app).await), end, "{script}");
        assert_eq!(stage.running(), 0, "{script}");
    }
}

#[tokio::test]
async fn a_stop_ends_it() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let app = app("echo >begun\nsleep 1000", LONG);
    let stop = CancellationToken::new();
    let place = stage.place();
    let begun = stage.fake.folder.join("begun");
    let stopping = async {
        exists(&begun).await;
        stop.cancel();
    };
    let trying = stage.runner.try_start(&place, &app, stop.clone());
    let (end, ()) = tokio::join!(trying, stopping);
    assert_eq!(told(end), "stopped");
    assert_eq!(stage.running(), 0);

    std::fs::remove_file(&begun).expect("remove");
    let end = stage.runner.try_start(&place, &app, stop).await;
    assert_eq!(told(end), "stopped");
    assert!(!begun.exists());
}

#[tokio::test]
async fn two_apps_run_at_once_on_the_same_port() {
    if !has_sandbox() {
        return;
    }
    let (one, other) = (stage(), stage());
    // Each one has the port and answers only once the other one has it too.
    let both = async {
        exists(&one.fake.folder.join("up")).await;
        exists(&other.fake.folder.join("up")).await;
        write(&one.fake.folder.join("go"), "");
        write(&other.fake.folder.join("go"), "");
    };
    let app = serving("HTTP/1.1 200 OK").replace(
        "while ($c =",
        "open U, q(>up); select undef, undef, undef, 0.05 until -e q(go); while ($c =",
    );
    let ends = tokio::join!(one.end_of(&app, LONG), other.end_of(&app, LONG), both);
    assert_eq!((ends.0.as_str(), ends.1.as_str()), ("ready", "ready"));
}

#[tokio::test]
async fn a_log_without_end_is_cut() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let script = "perl -e 'print q(x) x 99, qq(\\n) for 1..200000'\necho last; exit 3";
    let end = stage.end_of(script, LONG).await;
    assert!(end.starts_with("ended Some(3): xx"), "{}", &end[..40]);
    assert!(end.ends_with("x\nlast\n"), "{}", &end[end.len() - 40..]);
    // A hundred lines.
    assert_eq!(end.lines().count(), 100);
    let mut size = 0;
    for folder in fs::read_dir(&stage.fake.temp).expect("a folder") {
        let folder = folder.expect("an entry").path();
        if folder.is_dir() {
            let files = fs::read_dir(folder).expect("a folder");
            size += files
                .map(|file| file.expect("a file").metadata().expect("a size").len())
                .sum::<u64>();
        }
    }
    assert!((3_900_000..=10_000_000).contains(&size), "{size}");
    let end = stage.end_of("printf '%0100000d' 7; exit 3", LONG).await;
    assert!(
        end.ends_with("007\n") && end.len() < 21_000,
        "{}",
        end.len()
    );
    // It could begin inside a color.
    let script = "perl -e 'print q(first ), q(y) x 990, qq(\\n) for 1..50'\nexit 3";
    let end = stage.end_of(script, LONG).await;
    assert!(end.starts_with("ended Some(3): first y"), "{}", &end[..40]);
}

#[tokio::test]
async fn a_program_for_the_terminal_gets_one() {
    if !has_sandbox() {
        return;
    }
    let mut stage = stage();
    // The one of the user can be anything.
    stage.variables = vec![("SHELL".into(), "/bin/false".into())];
    let ask = "test -t 0 && test -t 1 || exit 9\nstty size; echo $TERM\nread -r _\nexit 8";
    assert_eq!(told(stage.try_start(&in_terminal(ask)).await), "ready");
    let log = stage
        // Some agents say that theirs can do nothing.
        .with_script(&in_terminal(ask), "export TERM=dumb\napp start\napp log")
        .await;
    assert!(log.contains("24 80\nxterm-256color\n"), "{log}");
    // Many of them only say something and end.
    assert_eq!(
        told(stage.try_start(&in_terminal("echo hi")).await),
        "ready"
    );
    let end = told(stage.try_start(&in_terminal("echo no\nexit 3")).await);
    assert_eq!(end, "ended Some(3): no\n");
}

#[tokio::test]
async fn an_agent_can_start_it_anew_and_read_its_log() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let script = format!(
        "echo x >>starts\necho \"start $(wc -l <starts)\"\n{}",
        serving("HTTP/1.1 200 OK")
    );
    let ask =
        "(exec 3<>/dev/tcp/127.0.0.1/$CRUISECTL_PORT) 2>/dev/null && echo open || echo closed";
    let said = stage
        .with_script(
            &app(&script, LONG),
            &format!(
                "app log; app stop\n: $(app start); app start\n{ask}
                 app restart >/dev/null; app log | grep start; app log 1
                 app stop; {ask}; app what || echo refused"
            ),
        )
        .await;
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(
        lines[..3],
        ["The app is ready.", "open", "start 2"],
        "{said}"
    );
    assert!(
        lines[3].starts_with("GET ") || lines[3].starts_with("Host: "),
        "{said}"
    );
    assert_eq!(lines[4], "closed", "{said}");
    assert_eq!(lines.last(), Some(&"refused"), "{said}");
}

/// It could keep the look at the port for minutes.
#[tokio::test]
async fn whoever_takes_no_calls_has_the_port_too() {
    if !has_sandbox() {
        return;
    }
    let ask = format!(
        "{FULL} & until [ -e up ]; do sleep 0.05; done
         timeout 10 bash \"$TMPDIR/app\" start || echo \"refused $?\"; kill $!"
    );
    let app = app(&serving("HTTP/1.1 200 OK"), LONG);
    let said = stage().with_script(&app, &ask).await;
    let why = "Something else listens at port 23456 already, so nobody could tell whether the \
               app does.";
    assert_eq!(said, format!("{why}\nrefused 6\n"));
}

/// An agent can do more than one thing at a time.
#[tokio::test]
async fn two_starts_at_once_start_it_once() {
    if !has_sandbox() {
        return;
    }
    let app = app(&serving("HTTP/1.1 200 OK"), LONG);
    let ask = "for _ in 1 2 3; do app start & done; wait; pgrep -xc perl
               app restart & app restart & wait; pgrep -xc perl
               app stop & app stop & wait; pgrep -x perl || echo none";
    let said = stage().with_script(&app, ask).await;
    let ready = "The app is ready.\n";
    assert_eq!(
        said,
        format!("{}1\n{}1\nnone\n", ready.repeat(3), ready.repeat(2))
    );
}

#[tokio::test]
async fn a_start_that_is_cut_off_is_in_nobodys_way() {
    if !has_sandbox() {
        return;
    }
    let slow = format!("sleep 2\n{}", serving("HTTP/1.1 200 OK"));
    // The app itself goes on, and the next ones find it.
    let ask = "timeout -s KILL 1 bash \"$TMPDIR/app\" start || echo cut
               timeout 20 bash \"$TMPDIR/app\" start
               timeout 20 bash \"$TMPDIR/app\" stop; pgrep -x perl || echo none";
    let said = stage().with_script(&app(&slow, LONG), ask).await;
    assert!(said.ends_with("cut\nThe app is ready.\nnone\n"), "{said}");
}

/// A slow app keeps the first start busy for a minute.
#[tokio::test]
async fn a_stop_does_not_wait_for_an_app_that_is_not_ready() {
    if !has_sandbox() {
        return;
    }
    let slow = format!("touch begun; sleep 777\n{}", serving("HTTP/1.1 200 OK"));
    for more in ["", "app start & sleep 1;"] {
        let ask = format!(
            "app start >said & until [ -e begun ]; do sleep 0.05; done; {more}
             timeout 20 bash \"$TMPDIR/app\" stop && echo stopped; rm begun; wait
             pgrep sleep || echo none"
        );
        let said = stage().with_script(&app(&slow, LONG), &ask).await;
        assert!(said.contains("stopped\n"), "{more}: {said}");
        assert!(said.ends_with("none\n"), "{more}: {said}");
    }
}

/// It could come between the parts of a start.
#[tokio::test]
async fn a_stop_waits_for_its_turn() {
    if !has_sandbox() {
        return;
    }
    let ask = "app start
               flock \"$TMPDIR\"/cruisectl-app-*/turn sh -c 'echo >held; sleep 2; echo >free' &
               until [ -e held ]; do sleep 0.05; done
               app stop; test -e free && echo waited; pgrep -x perl || echo none";
    let app = app(&serving("HTTP/1.1 200 OK"), LONG);
    let said = stage().with_script(&app, ask).await;
    assert_eq!(said, "The app is ready.\nwaited\nnone\n");
}

/// The limit that marks the app can be the one of everything around it.
#[tokio::test]
async fn a_stop_ends_only_the_app() {
    if !has_sandbox() {
        return;
    }
    let app = app(&serving("HTTP/1.1 200 OK"), LONG);
    for limit in ["-S -i 4321", "-i 500", "-S -i 499; ulimit -H -i 500"] {
        let ask = format!(
            "ulimit {limit}; sleep 777 & app start; app stop
             pgrep -x perl || echo none; pgrep -xc sleep; kill $!"
        );
        let said = stage().with_script(&app, &ask).await;
        assert_eq!(said, "The app is ready.\nnone\n1\n", "{limit}");
    }
}

/// Such a server often lets the port go only after a moment.
#[tokio::test]
async fn a_stop_waits_until_it_is_gone() {
    if !has_sandbox() {
        return;
    }
    let script = "trap 'sleep 1; echo gone >ends; echo bye; exit 0' TERM\n\
                  while :; do sleep 0.1; done";
    let stage = stage();
    let ask = "app start >/dev/null || true; app stop; cat ends; app log 1";
    let said = stage.with_script(&app(script, SHORT), ask).await;
    assert_eq!(said, "gone\nbye\n");
    let stubborn = app("trap '' TERM\nwhile :; do sleep 0.1; done", SHORT);
    let ask = "app start >/dev/null || true; app stop; pgrep sleep || echo none";
    assert_eq!(stage.with_script(&stubborn, ask).await, "none\n");
}

/// Databases do that. The next start would find the one of before.
#[tokio::test]
async fn a_stop_ends_what_went_to_the_background() {
    if !has_sandbox() {
        return;
    }
    let database = "perl -MPOSIX -MIO::Socket::INET -e '
        $s = IO::Socket::INET->new(Listen => 5, LocalAddr => q(127.0.0.1), LocalPort => 25432)
            or die qq(another one runs already\\n);
        exit if fork; POSIX::setsid(); %ENV = ();
        open $_, q(+</dev/null) for STDIN, STDOUT, STDERR;
        sleep 1000'";
    let app = app(&format!("{database}\n{}", serving("HTTP/1.1 200 OK")), LONG);
    // Its mark can't be above the limit that all have there.
    let small = "ulimit -i 500; app start; app stop; pgrep -x perl || echo none";
    let said = stage().with_script(&app, small).await;
    assert_eq!(said, "The app is ready.\nnone\n");
    // It and the server, and in the end also what writes the log.
    let ask = "app start; app restart; pgrep -xc perl; app stop; pgrep -x perl || echo none
               pgrep -f '[/]app start' || echo none";
    let said = stage().with_script(&app, ask).await;
    assert_eq!(
        said,
        "The app is ready.\nThe app is ready.\n2\nnone\nnone\n"
    );
}

#[tokio::test]
async fn a_program_in_the_terminal_ends_by_itself() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    // The terminal alone would give it less time.
    let polite = "perl -e '$| = 1; $SIG{TERM} = sub { sleep 3; print qq(bye\\n); exit };
                  print qq(hi\\n); sleep 1 while 1'
                  echo over";
    let ask = "app start; app stop; app log";
    let said = stage.with_script(&in_terminal(polite), ask).await;
    assert_eq!(said, "The app is ready.\nhi\nbye\n");

    let stubborn = "trap '' TERM HUP; (sleep 777) & while :; do sleep 0.3; done";
    let ask = "app start; app stop; pgrep sleep || echo none";
    let said = stage.with_script(&in_terminal(stubborn), ask).await;
    assert_eq!(said, "The app is ready.\nnone\n");
}

#[tokio::test]
async fn an_app_goes_on_when_its_log_can_not_be_written() {
    if !has_sandbox() {
        return;
    }
    let script = format!(
        "cd \"$TMPDIR\"/cruisectl-app-*; until rm -f log; mkdir log; do :; done 2>/dev/null; cd - >/dev/null
         for i in $(seq 200); do echo x; sleep 0.005; done\n{}",
        serving("HTTP/1.1 200 OK")
    );
    assert_eq!(stage().end_of(&script, LONG).await, "ready");
}

#[tokio::test]
async fn it_says_why_it_could_not_start_the_app() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    for (program, why) in [
        ("script", "which gives the app a terminal"),
        ("flock", "which lets only one start or stop run at a time"),
    ] {
        let ask = format!(
            "mkdir {program}s
             for folder in ${{PATH//:/ }}; do ln -s $folder/* {program}s 2>/dev/null || true; done
             rm {program}s/{program}
             PATH=$PWD/{program}s app start || true; test -e begun || echo no"
        );
        let said = stage.with_script(&in_terminal("echo >begun"), &ask).await;
        let why = format!("The program \"{program}\" is missing, {why}.");
        assert_eq!(said, format!("{why}\nno\n"));
    }

    let closed = std::os::unix::fs::PermissionsExt::from_mode(0o500);
    fs::set_permissions(&stage.fake.temp, closed).expect("rights");
    let end = stage.end_of("true", LONG).await;
    let begin = "error: The app could not be started. mkdir: ";
    assert!(
        end.starts_with(begin) && end.ends_with("Permission denied"),
        "{end}"
    );
}

/// The number of a process there can be somebody else here.
#[tokio::test]
async fn what_another_sandbox_left_counts_for_nothing() {
    if !has_sandbox() {
        return;
    }
    let stage = stage();
    let app = in_terminal("echo >begun; sleep 1000");
    stage.with_script(&app, "app start; rm begun").await;
    // Each of these is a group of its own, so one of them has the number of the app there.
    let said = stage
        .with_script(
            &app,
            "set -m; for n in $(seq 300); do sleep 99 & done
             app stop; jobs -r | wc -l; app start; cat begun; kill $(jobs -p)",
        )
        .await;
    assert_eq!(said, "300\nThe app is ready.\n\n");
}

/// The command is over, but a part of it still has the port.
#[tokio::test]
async fn a_new_start_ends_what_the_last_one_left() {
    if !has_sandbox() {
        return;
    }
    let left = serving("HTTP/1.1 500 No").replace("exec perl", "perl");
    let first = format!("test -e once || {{ >once; {left} & sleep 1; exit 3; }}");
    let app = app(&format!("{first}\n{}", serving("HTTP/1.1 200 OK")), LONG);
    let said = stage()
        .with_script(&app, "app start | head -n 1 || true; app start")
        .await;
    assert_eq!(said, "The app ended with the code 3.\nThe app is ready.\n");
}

#[tokio::test]
async fn it_says_what_it_could_not_reach() {
    if !has_sandbox() {
        return;
    }
    let mut stage = stage();
    stage.network.hosts = vec![HOST.into()];
    let _internet = stage.with_internet().await;
    let script = "(exec 3<>\"/dev/tcp/${HTTPS_PROXY#http://127.0.0.1:}\") || true
         exec 3<>\"/dev/tcp/127.0.0.1/${HTTPS_PROXY##*:}\"
         printf 'CONNECT other.example.com:443 HTTP/1.1\\r\\n\\r\\n' >&3
         head -n 1 <&3 >/dev/null; exit 3";
    let Ok(AppStart::Ended { log, .. }) = stage.try_start(&app(script, LONG)).await else {
        panic!("should end");
    };
    assert_eq!(
        log.blocked,
        ["other.example.com isn't on the list of allowed hosts"]
    );
}

#[tokio::test]
async fn without_a_port_of_the_story_it_does_not_start() {
    let stage = Stage::new();
    let end = stage.end_of("echo >begun", LONG).await;
    let why = "error: The story has no port of its own, which \"ready\" needs.";
    assert_eq!(end, why);
    assert!(!stage.fake.folder.join("begun").exists());
}
