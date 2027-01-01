//! Only a look with the real Claude Code and a made-up service, never merged.

use super::*;
use crate::agent::live::{LiveAgents, Opened};
use crate::pty::{self, Limits};
use std::fmt::Write as _;
use std::process::Command;
use std::time::Instant;

fn sh(script: &str) -> String {
    let out = Command::new("/bin/sh")
        .args(["-c", script])
        .output()
        .expect("sh");
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[tokio::test]
#[ignore = "only a look"]
async fn look_at_the_real_claude_code() {
    let mut told = String::new();
    let at = tempfile::tempdir().expect("dir");
    let at = at.path().canonicalize().expect("path");
    let real = std::env::var("LOOK_CLAUDE").unwrap_or_else(|_| {
        let d = at.display();
        told.push_str(&sh(&format!("cd '{d}' && curl -sfL https://registry.npmjs.org/@anthropic-ai/claude-code-darwin-arm64/-/claude-code-darwin-arm64-2.1.352.tgz | tar xz; ls package; python3 --version; id -u")));
        format!("{d}/package/claude")
    });
    let uid = sh("id -u").trim().to_owned();
    let shared = format!("/tmp/claude-{uid}");
    for (name, beforehand, own_temp) in [
        ("as before", true, false),
        ("as before, no folder", false, false),
        ("folder is there", true, true),
        ("no folder", false, true),
    ] {
        if cfg!(target_os = "linux") && !own_temp {
            continue;
        }
        if cfg!(target_os = "macos") {
            sh(&format!("rm -rf {shared}"));
            if beforehand {
                sh(&format!("mkdir -m 700 {shared}; echo mine >{shared}/note"));
            }
        }
        writeln!(told, "\n######## {name}").expect("say");
        look(&mut told, &real, own_temp).await;
        writeln!(told, "-- shared: {}", sh(&format!("ls -la {shared}"))).expect("say");
    }
    writeln!(told, "\n######## by itself").expect("say");
    alone(&mut told, &real).await;
    panic!("{told}");
}

async fn look(told: &mut String, real: &str, own_temp: bool) {
    let stage = Stage::new();
    let bin = stage.fake.root.join("bin");
    fs::create_dir_all(&bin).expect("dir");
    fs::copy(real, bin.join("claude")).expect("copy");
    write(
        &stage.login(),
        r#"{"claudeAiOauth":{"accessToken":"made-up-token-called-look","refreshToken":"made-up-fresh-called-look","expiresAt":4102444800000,"scopes":["user:inference","user:profile"],"subscriptionType":"max"}}"#,
    );
    let (port, log, mut api) = service(&stage);

    let opened = stage.runner.open(&stage.place(), live::live_job()).await;
    let Opened { mut launch, login } = opened.expect("opens");
    let Limits::Agent { network, home, .. } = &mut launch.limits else {
        panic!("it has to be in the sandbox");
    };
    // Nothing of the real service is open.
    network.hosts.clear();
    network.local_port = Some(port);
    let home = home.as_mut().expect("a home");
    home.variables.push((
        "ANTHROPIC_BASE_URL".into(),
        format!("http://127.0.0.1:{port}"),
    ));
    if !own_temp {
        home.variables
            .push(("CLAUDE_CODE_TMPDIR".into(), "/tmp".into()));
    }
    launch.size = pty::Size {
        rows: 50,
        columns: 150,
    };
    let size = launch.size;
    let mut raw = Vec::new();
    let start = Instant::now();
    let running = tokio::task::spawn_blocking(move || pty::start(launch)).await;
    let running = running.expect("no panic").expect("should start");
    let mut screen = vt100::Parser::new(
        size.rows.try_into().expect("rows"),
        size.columns.try_into().expect("columns"),
        200,
    );
    let (mut last_key, mut says_end, mut shown) = (Instant::now(), false, String::new());
    while start.elapsed() < Duration::from_secs(limit()) {
        match tokio::time::timeout(Duration::from_millis(500), running.read()).await {
            Ok(Some(piece)) => {
                raw.extend_from_slice(&piece);
                let seen = String::from_utf8_lossy(&piece).into_owned();
                for (ask, answer) in [("\u{1b}[c", "\u{1b}[?62;22c"), ("\u{1b}[6n", "\u{1b}[1;1R")]
                {
                    if seen.contains(ask) {
                        let _ = running.write(answer.as_bytes());
                    }
                }
                screen.process(&piece);
                continue;
            }
            Ok(None) => break,
            Err(_) => {}
        }
        if last_key.elapsed() < Duration::from_secs(2) {
            continue;
        }
        let text = screen.screen().contents();
        let key = if text.contains("ALL DONE HERE") && !says_end {
            says_end = true;
            "/exit"
        } else if text.contains("❯ No, exit") || text.contains("❯ 2. No, exit") {
            "\u{1b}[B"
        } else if says_end || text.contains("❯ 1. Yes") || text.contains("❯ Yes") {
            "\r"
        } else {
            continue;
        };
        if text != shown {
            writeln!(told, "-- {:?} {key:?}\n{}", start.elapsed(), text.trim()).expect("say");
            shown = text;
        }
        let _ = running.write(key.as_bytes());
        last_key = Instant::now();
    }
    let some = String::from_utf8_lossy(&raw[..raw.len().min(900)]).into_owned();
    writeln!(told, "-- raw, {} bytes: {some:?}", raw.len()).expect("say");
    let text = screen.screen().contents();
    writeln!(
        told,
        "-- at the end, {:?}\n{}",
        start.elapsed(),
        text.trim()
    )
    .expect("say");
    let _ = running.stop().await;
    writeln!(told, "-- ended: {:?}", running.wait().await).expect("say");
    let _ = (api.kill(), api.wait());
    let asked = fs::read_to_string(&log).unwrap_or_default();
    writeln!(told, "-- asked\n{asked}").expect("say");
    let temp = stage.fake.temp.display();
    let tree = sh(&format!(
        "cd '{temp}' && find . | grep -v '/home/' | head -40"
    ));
    writeln!(told, "-- temp\n{tree}").expect("say");
    let debug = sh(&format!(
        "cd '{}' && find . -path '*debug*' -type f | head -3 | xargs cat | grep -iE 'EPERM|EACCES|error|not permitted' | cut -c1-300 | head -40",
        stage.data.display()
    ));
    writeln!(told, "-- debug\n{debug}").expect("say");
    writeln!(told, "-- login: {:?}", login.finish().await).expect("say");
}

fn limit() -> u64 {
    let limit = std::env::var("LOOK_SECONDS").ok();
    limit.and_then(|text| text.parse().ok()).unwrap_or(75)
}

/// Its port, what it was asked, and the made-up service itself.
fn service(stage: &Stage) -> (u16, PathBuf, std::process::Child) {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
    let port = socket.local_addr().expect("port").port();
    drop(socket);
    let bash =
        |command: &str| serde_json::json!(["Bash", {"command": command, "description": "look"}]);
    let steps = serde_json::json!([
        bash("env | grep -iE 'tmp|^HOME'; pwd; head -2 \"$TMPDIR/cruisectl-task.md\""),
        ["Read", {"file_path": stage.fake.temp.join("cruisectl-task.md")}],
        ["Write", {"file_path": stage.fake.folder.join("made.txt"), "content": "one\ntwo\n"}],
        ["Edit", {"file_path": stage.fake.folder.join("made.txt"), "old_string": "two", "new_string": "three"}],
        bash("cat <<END >here.txt\nx\nEND\ngit add made.txt here.txt && git -c user.name=a -c user.email=a@example.com commit -qm made; git log --oneline | head -3; git status --short"),
        ["Grep", {"pattern": "three", "path": stage.fake.folder}],
        bash("rg three . ; find . -name made.txt; grep -rn three . | head"),
        bash("cd /tmp && ls; echo x >/tmp/look-should-fail; python3 -c 'import tempfile; print(tempfile.mkdtemp())'; echo end"),
        bash("sleep 1 & wait; (sleep 0.2; echo late) | cat; exit 3"),
    ]);
    let (files, log) = (
        stage.fake.root.join("steps.json"),
        stage.fake.root.join("log"),
    );
    write(&files, &steps.to_string());
    let server = stage.fake.root.join("look.py");
    write(&server, include_str!("look.py"));
    let api = Command::new("python3")
        .arg(&server)
        .arg(port.to_string())
        .args([&log, &files])
        .spawn()
        .expect("python3");
    (port, log, api)
}

async fn alone(told: &mut String, real: &str) {
    let mut stage = Stage::new();
    let bin = stage.fake.root.join("bin");
    fs::create_dir_all(&bin).expect("dir");
    fs::copy(real, bin.join("claude")).expect("copy");
    write(
        &stage.login(),
        r#"{"claudeAiOauth":{"accessToken":"made-up-token-called-look","refreshToken":"made-up-fresh-called-look","expiresAt":4102444800000,"scopes":["user:inference","user:profile"],"subscriptionType":"max"}}"#,
    );
    let (port, log, mut api) = service(&stage);
    tokio::time::sleep(Duration::from_secs(2)).await;
    stage.runner.start = Arc::new(move |mut launch, input| {
        let Limits::Agent { network, home, .. } = &mut launch.limits else {
            panic!("it has to be in the sandbox");
        };
        // Nothing of the real service is open.
        network.hosts.clear();
        network.local_port = Some(port);
        let home = home.as_mut().expect("a home");
        home.variables.push((
            "ANTHROPIC_BASE_URL".into(),
            format!("http://127.0.0.1:{port}"),
        ));
        pty::start_piped(launch, input)
    });
    let start = Instant::now();
    let limits = with_limits(Duration::from_secs(90), Duration::from_secs(60));
    let end = stage.run(limits).await;
    writeln!(
        told,
        "-- {:?}: {:?}\nwords {:?}\nrefused {:?}\nlogin {:?}",
        start.elapsed(),
        end.end,
        end.words,
        end.refused,
        end.about_login
    )
    .expect("say");
    let _ = (api.kill(), api.wait());
    let asked = fs::read_to_string(&log).unwrap_or_default();
    writeln!(told, "-- asked\n{asked}").expect("say");
}
