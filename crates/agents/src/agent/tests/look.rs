//! Only a look with the real Codex and a made-up service, never merged.

use super::*;
use crate::agent::live::{LiveAgents, Opened};
use crate::ai::{Choice, Program};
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

macro_rules! say { ($told:expr, $($rest:tt)*) => { writeln!($told, $($rest)*).expect("say") }; }

/// How one try reaches its service.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Plain,
    OwnCertificate,
    OwnCertificateUnknown,
    Real,
    RealWithList,
}

#[tokio::test]
#[ignore = "only a look"]
async fn look_at_the_real_codex() {
    let mut told = String::new();
    let at = tempfile::tempdir().expect("dir");
    let at = at.path().canonicalize().expect("path");
    let release = std::env::var("LOOK_CODEX").unwrap_or_else(|_| {
        let d = at.display();
        told.push_str(&sh(&format!("cd '{d}' && curl -sfL https://registry.npmjs.org/@openai/codex/-/codex-0.180.0-darwin-arm64.tgz | tar xz; ls package/vendor/*; python3 --version; id -u; ls -la /etc/codex /etc/ssl")));
        format!("{d}/package/vendor/aarch64-apple-darwin")
    });
    let d = at.display();
    told.push_str(&sh(&format!("cd '{d}' && printf '[req]\\ndistinguished_name=d\\nprompt=no\\n[d]\\nCN=Look CA\\n[ca]\\nbasicConstraints=critical,CA:TRUE\\nkeyUsage=critical,keyCertSign\\n[leaf]\\nsubjectAltName=DNS:localhost,IP:127.0.0.1\\nbasicConstraints=CA:FALSE\\nextendedKeyUsage=serverAuth\\n' >c.cnf && (openssl req -x509 -newkey rsa:2048 -nodes -days 30 -keyout ca.key -out cert.pem -config c.cnf -extensions ca; openssl req -newkey rsa:2048 -nodes -keyout k.pem -out l.csr -config c.cnf -subj /CN=localhost; openssl x509 -req -in l.csr -CA cert.pem -CAkey ca.key -set_serial 7 -days 30 -out leaf.pem -extfile c.cnf -extensions leaf) 2>&1 | grep -i error; cat k.pem leaf.pem >both.pem; ls -la *.pem")));
    for way in [
        Way::Plain,
        Way::OwnCertificate,
        Way::OwnCertificateUnknown,
        Way::Real,
        Way::RealWithList,
    ] {
        if cfg!(target_os = "linux") && matches!(way, Way::Real | Way::RealWithList) {
            continue;
        }
        if std::env::var("LOOK_ONLY").is_ok_and(|only| !only.contains(&format!("{way:?},"))) {
            continue;
        }
        say!(told, "\n######## by itself, {way:?}");
        alone(&mut told, &release, way, &at).await;
    }
    for rules in ["none", "etc", "folders"] {
        if std::env::var("LOOK_RULES").is_ok_and(|only| only != rules) {
            continue;
        }
        if rules == "etc" && cfg!(target_os = "macos") {
            continue;
        }
        say!(told, "\n######## in a terminal, rules: {rules}");
        terminal(&mut told, &release, &at, rules).await;
    }
    panic!("{told}");
}

fn stage(release: &str) -> Stage {
    let stage = Stage::new();
    let bin = stage.fake.root.join("bin");
    fs::create_dir_all(&bin).expect("dir");
    std::os::unix::fs::symlink(Path::new(release).join("bin/codex"), bin.join("codex"))
        .expect("link");
    write(
        &stage.data.join("agent-homes/codex/login/.credentials.json"),
        r#"{"auth_mode":"apikey","OPENAI_API_KEY":"sk-made-up-look-0123456789"}"#,
    );
    stage
}

fn choice() -> Choice {
    Choice {
        program: Program::Codex,
        model: Some("gpt-6-sol".into()),
        allowed: vec![Program::Codex],
        services: Vec::new(),
        variables: Vec::new(),
    }
}

fn exec(command: &str) -> serde_json::Value {
    let command = serde_json::json!(command);
    serde_json::json!({"type": "custom_tool_call", "name": "exec", "input": format!("text(await tools.exec_command({{cmd:{command}}}))")})
}

fn patch(text: &str) -> serde_json::Value {
    serde_json::json!({"type": "custom_tool_call", "name": "exec", "input": format!("text(await tools.apply_patch(`*** Begin Patch\n{text}\n*** End Patch\n`).catch(e=>'ERR '+e))")})
}

fn words(text: &str) -> serde_json::Value {
    serde_json::json!({"type": "message", "content": [{"type": "output_text", "text": text}]})
}

/// Its port, what it was asked, and the made-up service itself.
fn service(
    stage: &Stage,
    steps: &serde_json::Value,
    pem: &str,
) -> (u16, PathBuf, std::process::Child) {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
    let port = socket.local_addr().expect("port").port();
    drop(socket);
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
        .arg(pem)
        .spawn()
        .expect("python3");
    (port, log, api)
}

fn lead_to(launch: &mut pty::Launch, way: Way, port: u16, at: &Path) {
    let Limits::Agent { network, home, .. } = &mut launch.limits else {
        panic!("it has to be in the sandbox");
    };
    let home = home.as_mut().expect("a home");
    let list = match way {
        Way::OwnCertificate => Some(at.join("cert.pem")),
        Way::RealWithList => Some("/etc/ssl/cert.pem".into()),
        _ => None,
    };
    if let Some(list) = list {
        if way == Way::OwnCertificate {
            home.reads.push(list.clone());
        }
        home.variables
            .push(("CODEX_CA_CERTIFICATE".into(), list.display().to_string()));
    }
    if matches!(way, Way::Real | Way::RealWithList) {
        return;
    }
    // Nothing of the real service is open.
    network.hosts.clear();
    network.local_port = Some(port);
    let kind = if way == Way::Plain { "http" } else { "https" };
    let base = format!("openai_base_url=\"{kind}://127.0.0.1:{port}/v1\"");
    launch.args.splice(0..0, ["-c".into(), base.into()]);
}

async fn alone(told: &mut String, release: &str, way: Way, at: &Path) {
    let mut stage = stage(release);
    let folder = stage.fake.folder.display().to_string();
    let steps = if way == Way::Plain {
        serde_json::json!([
            exec("env | grep -iE 'tmp|^HOME|codex|cert'; pwd; git status --short; ls -la"),
            patch("*** Add File: made.txt\n+one\n+two"),
            patch("*** Update File: made.txt\n@@\n one\n-two\n+three"),
            exec(
                "cat <<END >here.txt\nx\nEND\ngit add made.txt here.txt && git -c user.name=a -c user.email=a@example.com commit -qm made; git log --oneline | head -3; git status --short"
            ),
            exec(
                "rg three . ; find . -name made.txt; cd /tmp && ls; echo x >/tmp/look-should-fail; python3 -c 'import tempfile; print(tempfile.mkdtemp())'; echo end"
            ),
            exec(
                "sleep 1 & wait; (sleep 0.2; echo late) | cat; cat \"$CODEX_HOME/auth.json\" | wc -c; ls -la \"$CODEX_HOME\"; exit 3"
            ),
            words("ALL DONE HERE"),
        ])
    } else {
        serde_json::json!([exec("echo hello"), words("ALL DONE HERE")])
    };
    let pem = at.join("both.pem").display().to_string();
    let (port, log, mut api) = service(&stage, &steps, if way == Way::Plain { "-" } else { &pem });
    tokio::time::sleep(Duration::from_secs(2)).await;
    let at = at.to_path_buf();
    stage.runner.start = Arc::new(move |mut launch, input| {
        if launch.args.first().is_some_and(|first| first == "exec") {
            lead_to(&mut launch, way, port, &at);
        }
        pty::start_piped(launch, input)
    });
    let start = Instant::now();
    let mut job = with_limits(Duration::from_secs(70), Duration::from_secs(50));
    job.choice = choice();
    let end = stage.run(job).await;
    say!(
        told,
        "-- {:?}: {:?}\nwords {:?}\nrefused {:?}\nlogin {:?}\nspent {:?}",
        start.elapsed(),
        end.end,
        end.words,
        end.refused,
        end.about_login,
        end.spent
    );
    let _ = (api.kill(), api.wait());
    say!(
        told,
        "-- asked\n{}",
        fs::read_to_string(&log).unwrap_or_default()
    );
    let temp = stage.fake.temp.display();
    say!(
        told,
        "-- temp\n{}",
        sh(&format!(
            "cd '{temp}' && find . | head -40; ls -la '{folder}'"
        ))
    );
}

async fn terminal(told: &mut String, release: &str, at: &Path, rules: &str) {
    let mut stage = stage(release);
    if rules == "etc" {
        stage.runner.company = "/etc".into();
    }
    let steps = serde_json::json!([
        exec("touch one; echo TOUCHED"),
        words("FIRST DONE"),
        exec("echo SECOND; pwd; touch \"$TMPDIR/second\"; echo MADE"),
        words("SECOND DONE"),
        exec("echo THIRD; pwd; touch \"$TMPDIR/third\"; echo MADE"),
        words("THIRD DONE"),
    ]);
    let (port, log, mut api) = service(&stage, &steps, "-");
    let mut job = live::live_job();
    job.choice = choice();
    let opened = match stage.runner.open(&stage.place(), job).await {
        Ok(opened) => opened,
        Err(why) => {
            say!(told, "-- not opened: {why:?}");
            return;
        }
    };
    let Opened { mut launch, login } = opened;
    lead_to(&mut launch, Way::Plain, port, at);
    if rules == "folders" {
        let mut all: Vec<PathBuf> = launch.folder.ancestors().skip(1).map(Into::into).collect();
        all.extend(stage.fake.temp.ancestors().map(Into::into));
        all.extend(["/usr", "/usr/lib"].map(PathBuf::from));
        all.push(stage.fake.root.join("home"));
        all.sort();
        all.dedup();
        let all: Vec<_> = all
            .iter()
            .map(|at| {
                format!(
                    "{:?}={{trust_level=\"untrusted\"}}",
                    at.display().to_string()
                )
            })
            .collect();
        launch.args.splice(
            0..0,
            [
                "-c".into(),
                format!("projects={{{}}}", all.join(",")).into(),
            ],
        );
    }
    launch.size = pty::Size {
        rows: 50,
        columns: 150,
    };
    let start = Instant::now();
    let running = tokio::task::spawn_blocking(move || pty::start(launch)).await;
    let running = running.expect("no panic").expect("should start");
    let mut screen = vt100::Parser::new(
        50.try_into().expect("rows"),
        150.try_into().expect("columns"),
        200,
    );
    let (mut last, mut shown) = (Instant::now(), String::new());
    // What is typed once the screen has this. `\r` comes in a piece of its own.
    let mut plan = vec![
        ("Open restricted", "\r"),
        ("Would you like to run", "y"),
        ("FIRST DONE", "/cd ~"),
        ("", "\r"),
        ("", "/new"),
        ("", "\r"),
        ("", "do it"),
        ("", "\r"),
        ("", ""),
        ("", "y"),
        ("SECOND DONE", "/cd /usr/lib"),
        ("", "\r"),
        ("", "/new"),
        ("", "\r"),
        ("", "do it"),
        ("", "\r"),
        ("", ""),
        ("", "y"),
        ("THIRD DONE", "/permissions"),
        ("", "\r"),
        ("", "\u{1b}"),
        ("", "/quit"),
        ("", "\r"),
    ]
    .into_iter()
    .peekable();
    while start.elapsed() < Duration::from_secs(90) {
        match tokio::time::timeout(Duration::from_millis(500), running.read()).await {
            Ok(Some(piece)) => {
                let seen = String::from_utf8_lossy(&piece).into_owned();
                for (ask, answer) in [
                    ("\u{1b}[c", "\u{1b}[?62;22c"),
                    ("\u{1b}[6n", "\u{1b}[1;1R"),
                    ("\u{1b}]10;?", "\u{1b}]10;rgb:ffff/ffff/ffff\u{1b}\\"),
                    ("\u{1b}]11;?", "\u{1b}]11;rgb:0000/0000/0000\u{1b}\\"),
                ] {
                    if seen.contains(ask) {
                        let _ = running.write(answer.as_bytes());
                    }
                }
                screen.process(&piece);
                if last.elapsed() < Duration::from_secs(3) {
                    continue;
                }
            }
            Ok(None) => break,
            Err(_) => {}
        }
        if last.elapsed() < Duration::from_secs(3) {
            continue;
        }
        let text = screen.screen().contents();
        let asks = text.contains("Would you like to run");
        if !asks
            && plan
                .next_if(|(wanted, keys)| wanted.is_empty() && *keys == "y")
                .is_some()
        {
            say!(told, "-- NOTHING ASKED");
            continue;
        }
        let Some((_, keys)) = plan.next_if(|(wanted, _)| text.contains(wanted)) else {
            continue;
        };
        if text != shown {
            say!(
                told,
                "-- {:?} then {keys:?}\n{}",
                start.elapsed(),
                text.trim()
            );
            shown = text;
        }
        let _ = running.write(keys.as_bytes());
        last = Instant::now();
    }
    say!(
        told,
        "-- at the end, {:?}\n{}",
        start.elapsed(),
        screen.screen().contents().trim()
    );
    let _ = running.stop().await;
    say!(told, "-- ended: {:?}", running.wait().await);
    let _ = (api.kill(), api.wait());
    say!(
        told,
        "-- asked\n{}",
        fs::read_to_string(&log).unwrap_or_default()
    );
    let temp = stage.fake.temp.display();
    say!(
        told,
        "-- temp\n{}",
        sh(&format!(
            "cd '{temp}' && find . | head -30; ls -la '{}'",
            stage.fake.folder.display()
        ))
    );
    say!(told, "-- login: {:?}", login.finish().await);
}
