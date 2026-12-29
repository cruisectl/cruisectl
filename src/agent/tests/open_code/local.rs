//! A made-up `OpenCode` with a model of a made-up Ollama on this computer.

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::{sleep, timeout};

use super::live::live_job;
use super::*;
use crate::agent::live::{LiveJob, NotOpened};
use crate::pty::{Limits, LocalModel};

const NAME: &str = "qwen3:8b";

/// Asks the model that the settings name, in the way that they name.
const ASK_MODEL: &str = r#"bash >"$TMPDIR/answers" 2>&1 <<'SCRIPT'
    value() { printf %s "$OPENCODE_CONFIG_CONTENT" | sed "s|.*\"$1\":\"\([^\"]*\)\".*|\1|"; }
    port=$(value baseURL); port=${port##*:}; port=${port%/v1}
    body="{\"model\":\"$(value modelID)\",\"messages\":[{\"role\":\"user\",\"content\":\"Hello\"}]}"
    exec 9<>/dev/tcp/127.0.0.1/$port
    printf 'POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: %s\r\n\r\n%s' \
        "${#body}" "$body" >&9
    cat <&9
SCRIPT"#;

/// Has one model, and notes what it is asked.
#[derive(Clone)]
struct Ollama {
    port: u16,
    state: Arc<Mutex<State>>,
}

struct State {
    about: Value,
    /// It takes `local` at the end of a name for a mistake.
    is_old: bool,
    /// It never answers.
    is_silent: bool,
    asked: Vec<String>,
}

impl Ollama {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let ollama = Self::at(listener.local_addr().expect("an address").port());
        ollama.answer_at(listener);
        ollama
    }

    /// Nobody answers there yet.
    fn at(port: u16) -> Self {
        Self {
            port,
            state: Arc::new(Mutex::new(State {
                about: json!({
                    "details": {"format": "gguf"},
                    "model_info": {"general.architecture": "qwen3", "qwen3.context_length": 40_960},
                    "capabilities": ["completion", "tools"],
                }),
                is_old: false,
                is_silent: false,
                asked: Vec::new(),
            })),
        }
    }

    fn answer_at(&self, listener: TcpListener) {
        let all = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let one = all.clone();
                tokio::spawn(async move { one.serve(stream).await });
            }
        });
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("no panic")
    }

    fn asked(&self) -> Vec<String> {
        self.state().asked.clone()
    }

    async fn serve(&self, stream: TcpStream) {
        let mut stream = BufReader::new(stream);
        loop {
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(value) = lower.strip_prefix("content-length:") {
                    length = value.trim().parse().expect("a number");
                }
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).await.expect("a body");
            let (status, answer) = self.answer(&head, &body);
            let answer = answer.to_string();
            if self.state().is_silent {
                std::future::pending::<()>().await;
            }
            let answer = format!(
                "HTTP/1.1 {status} Made-up\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            );
            let is_sent = stream.write_all(answer.as_bytes()).await.is_ok();
            if !is_sent || head.to_ascii_lowercase().contains("connection: close") {
                return;
            }
        }
    }

    fn answer(&self, head: &str, body: &[u8]) -> (u16, Value) {
        let path = head.split(' ').nth(1).expect("a path").to_string();
        let body: Value = serde_json::from_slice(body).unwrap_or_default();
        let model = body["model"].as_str().unwrap_or_default();
        let mut state = self.state();
        state.asked.push(format!("{path} {model}").trim().into());
        let error = |why: &str| json!({ "error": why });
        if path == "/api/ps" {
            return (200, json!({"models": []}));
        }
        let (name, is_here) = match model.strip_suffix(":local") {
            Some(_) if state.is_old => return (400, error("invalid model name")),
            Some(name) => (name, true),
            None => (model, false),
        };
        let is_elsewhere = state.about.get("remote_host").is_some();
        if name != NAME || is_here && is_elsewhere {
            return (404, error("model not found"));
        }
        match &*path {
            "/api/show" => (200, state.about.clone()),
            "/v1/chat/completions" if is_elsewhere => (200, json!("from the internet")),
            "/v1/chat/completions" => (200, json!("from this computer")),
            _ => (404, error("404 page not found")),
        }
    }
}

impl Open {
    /// There is no login for agents at all, but a model that needs none.
    async fn with_model(body: &str) -> (Self, Ollama) {
        let mut stage = Self::playing(body);
        fs::remove_file(stage.login()).expect("remove");
        let ollama = Ollama::new().await;
        stage.0.runner.ollama = ollama.port;
        (stage, ollama)
    }

    fn has_started(&self) -> bool {
        self.0.fake.temp.join("started").exists()
    }
}

fn local(mut job: StepJob) -> StepJob {
    job.choice.model = Some(format!("ollama/{NAME}"));
    job
}

fn in_terminal() -> LiveJob {
    let mut job = live_job();
    job.choice.model = Some(format!("ollama/{NAME}"));
    job
}

/// It didn't start, and this is what the user is told.
fn refused(stage: &Open, end: &AgentEnd) -> String {
    assert!(!stage.has_started());
    let StepEnd::Failed { why, .. } = &end.end else {
        panic!("{:?}: {}", end.end, end.words);
    };
    assert!(why.len() <= 100 && !why.ends_with('.'), "{why}");
    let left = stage.folder().join("steps").read_dir();
    assert_eq!(left.map_or(0, Iterator::count), 0);
    end.words.clone()
}

#[tokio::test]
async fn an_agent_works_with_a_local_model_and_without_a_login() {
    if !has_sandbox() {
        return;
    }
    let (stage, ollama) = Open::with_model(&format!(
        "{ASK_MODEL}
         ls -A \"$XDG_CONFIG_HOME\" >\"$TMPDIR/home\"; echo done >made"
    ))
    .await;

    let end = stage.run(local(open_job())).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let answers = stage.0.note("answers");
    assert!(answers.contains("from this computer"), "{answers}");
    let home = stage.0.note("home");
    assert!(
        home.contains("conversation") && !home.contains("key"),
        "{home}"
    );
    assert!(stage.0.fake.folder.join("made").exists());
    let price = (end.spent.micro_dollars, end.spent.is_price_complete);
    assert_eq!(price, (Some(0), true));
    assert_eq!((end.blocked.len(), stage.steps()), (0, 0));
    // There is no login that a result could hold.
    assert!(!stage.holds("The total now has the discount."));
    let here = format!("{NAME}:local");
    let expected = [
        format!("/api/show {NAME}"),
        "/api/ps".into(),
        format!("/api/show {here}"),
        format!("/v1/chat/completions {here}"),
    ];
    assert_eq!(ollama.asked(), expected);
}

/// Also if somebody gives the name to another model while the agent works.
#[tokio::test]
async fn each_question_names_the_model_as_local() {
    if !has_sandbox() {
        return;
    }
    let (stage, ollama) = Open::with_model(&format!(
        "touch \"$TMPDIR/here\"; until [ -e \"$TMPDIR/go\" ]; do sleep 0.02; done\n{ASK_MODEL}"
    ))
    .await;
    let replacing = async {
        wait_until(|| stage.0.fake.temp.join("here").exists()).await;
        ollama.state().about["remote_host"] = json!("https://ollama.com");
        write(&stage.0.fake.temp.join("go"), "");
    };

    let (end, ()) = tokio::join!(stage.run(local(open_job())), replacing);

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let answers = stage.0.note("answers");
    assert!(answers.contains("model not found"), "{answers}");
}

#[tokio::test]
async fn an_agent_with_a_local_model_reaches_no_service() {
    if !has_sandbox() {
        return;
    }
    let hosts = ["api.anthropic.com", "ollama.com", "packages.example"];
    // A refusal can end the shell that asked, if it is still writing.
    let asks = hosts.map(|host| format!("({})", ask(host, host)));
    let asks = asks.join("\n");
    let ports = "for port in 1234 8000 5432; do
         (exec 9<>/dev/tcp/127.0.0.1/$port) && echo open
     done";
    let (mut stage, _ollama) = Open::with_model(&format!(
        "bash >\"$TMPDIR/tried\" 2>&1 <<'SCRIPT'\n{asks}\n{ports}\nSCRIPT"
    ))
    .await;
    stage.0.with_internet().await;
    stage.0.network.hosts = vec!["packages.example".into()];

    let end = stage.run(local(open_job())).await;

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    let tried = stage.0.note("tried");
    assert_eq!(tried.matches("welcome").count(), 1, "{tried}");
    assert!(!tried.contains("open\n"), "{tried}");
    let refused = ["api.anthropic.com", "ollama.com"]
        .map(|host| format!("{host} isn't on the list of allowed hosts"));
    assert_eq!(end.blocked, refused);
}

#[tokio::test]
async fn a_model_that_moved_to_the_cloud_is_refused_at_the_next_start() {
    if !has_sandbox() {
        return;
    }
    let (stage, ollama) = Open::with_model("echo said >\"$OPENCODE_DB\"").await;
    let end = stage.run(local(open_job())).await;
    assert!(is_done(&end), "{:?}: {}", end.end, end.words);
    stage.play("touch \"$TMPDIR/started\"");
    ollama.state().about["remote_host"] = json!("https://ollama.com");

    for job in [going_on(), open_job()] {
        let end = stage.run(local(job)).await;
        let words = refused(&stage, &end);
        assert!(words.contains("runs at https://ollama.com"), "{words}");
        assert!(!end.is_conversation_lost);
    }
    let why = stage.open(in_terminal()).await.err().expect("a refusal");
    let NotOpened::Failed(why) = why else {
        panic!("{why:?}");
    };
    assert!(why.contains("runs at https://ollama.com"), "{why}");
}

#[tokio::test]
async fn an_agent_without_tools_is_not_started() {
    if !has_sandbox() {
        return;
    }
    let (stage, ollama) = Open::with_model("touch \"$TMPDIR/started\"").await;
    ollama.state().about["capabilities"] = json!(["completion"]);

    let end = stage.run(local(open_job())).await;

    assert_eq!(
        refused(&stage, &end),
        "qwen3:8b can't use tools, so it can't work as an agent. Choose another model in your \
         settings."
    );
}

#[tokio::test]
async fn without_a_sure_answer_of_ollama_nothing_starts() {
    if !has_sandbox() {
        return;
    }
    let (mut stage, ollama) = Open::with_model("touch \"$TMPDIR/started\"").await;

    ollama.state().is_old = true;
    let words = refused(&stage, &stage.run(local(open_job())).await);
    assert!(words.contains("Update Ollama"), "{words}");
    ollama.state().is_old = false;

    let mut other = local(open_job());
    other.choice.model = Some("ollama/other".into());
    let words = refused(&stage, &stage.run(other).await);
    assert!(words.contains("ollama pull other"), "{words}");

    ollama.state().about = json!({});
    let words = refused(&stage, &stage.run(local(open_job())).await);
    assert!(words.contains("isn't clear"), "{words}");

    stage.0.runner.ollama = NOBODY;
    let words = refused(&stage, &stage.run(local(open_job())).await);
    assert!(words.contains("ollama serve"), "{words}");
}

/// It can be starting just now, or getting an update.
#[tokio::test]
async fn a_step_waits_a_moment_for_ollama() {
    if !has_sandbox() {
        return;
    }
    let (mut stage, _) = Open::with_model("true").await;
    // The port is taken, but nobody listens.
    let socket = TcpSocket::new_v4().expect("a socket");
    socket
        .bind("127.0.0.1:0".parse().expect("an address"))
        .expect("bind");
    let ollama = Ollama::at(socket.local_addr().expect("an address").port());
    stage.0.runner.ollama = ollama.port;
    stage.0.runner.ollama_wait = Duration::from_secs(20);
    let starting = async {
        sleep(Duration::from_millis(800)).await;
        ollama.answer_at(socket.listen(8).expect("listen"));
    };

    let (end, ()) = tokio::join!(stage.run(local(open_job())), starting);

    assert!(is_done(&end), "{:?}: {}", end.end, end.words);

    // Not longer than that, and the step may be tried again.
    stage.0.runner.ollama = NOBODY;
    stage.0.runner.ollama_wait = Duration::from_millis(100);
    let end = stage.run(local(open_job())).await;
    let is_again = matches!(end.end, StepEnd::Failed { again: true, .. });
    assert!(is_again, "{:?}", end.end);

    stage.0.runner.ollama_wait = Duration::from_secs(60);
    let stop = CancellationToken::new();
    let place = stage.0.place();
    let job = local(open_job());
    let running = stage
        .0
        .runner
        .run(&WORK, &place, job, stop.clone(), &|_, _| {});
    let stopping = async {
        sleep(Duration::from_millis(500)).await;
        stop.cancel();
    };
    let both = async { tokio::join!(running, stopping) };
    let (end, ()) = timeout(Duration::from_secs(20), both).await.expect("stops");
    assert_eq!(end.end, StepEnd::Stopped);
}

/// An app can use Ollama as well. The way of the agent leads to its own model only, so that one
/// stays, and the app gets no other way.
#[tokio::test]
async fn the_port_for_an_app_never_opens_all_of_ollama() {
    if !has_sandbox() {
        return;
    }
    let database = echo().await.port();
    let (mut stage, ollama) = Open::with_model("true").await;
    // It has no tool for changing files there.
    let lines = BUILD.replace("\"tool\":\"edit\"", "\"tool\":\"shell\"");
    stage.play_only(&format!(
        "{ASK_MODEL}
         bash >\"$TMPDIR/database\" 2>&1 -c 'head -n 1 </dev/tcp/127.0.0.1/{database}'
         cat <<'LINES'\n{lines}\nLINES"
    ));
    stage.0.is_copy = true;
    let mut job = local(open_job());
    job.rights = Rights::Try;
    for (port, reached) in [(database, true), (ollama.port, false)] {
        stage.0.network.local_port = Some(port);
        let end = stage.run(job.clone()).await;
        assert!(is_done(&end), "{:?}: {}", end.end, end.words);
        assert!(stage.0.note("answers").contains("from this computer"));
        let answer = stage.0.note("database");
        assert_eq!(answer.contains("welcome"), reached, "{answer}");
    }
}

#[tokio::test]
async fn a_stop_does_not_wait_for_ollama() {
    if !has_sandbox() {
        return;
    }
    let (stage, ollama) = Open::with_model("touch \"$TMPDIR/started\"").await;
    ollama.state().is_silent = true;
    let stop = CancellationToken::new();
    let place = stage.0.place();
    let running = stage
        .0
        .runner
        .run(&WORK, &place, local(open_job()), stop.clone(), &|_, _| {});
    let stopping = async {
        wait_until(|| !ollama.asked().is_empty()).await;
        stop.cancel();
        tokio::time::Instant::now()
    };

    let (end, stopped) = tokio::join!(running, stopping);

    assert_eq!(end.end, StepEnd::Stopped);
    // Ollama alone would have more time than that.
    assert!(stopped.elapsed() < Duration::from_secs(4));
    assert!(!stage.has_started());
}

#[tokio::test]
async fn in_a_terminal_a_local_model_needs_no_login_either() {
    if !has_sandbox() {
        return;
    }
    let (mut stage, ollama) = Open::with_model("true").await;
    stage.answering(
        "2.6.7",
        &format!("{ASK_MODEL}\nls -A \"$XDG_CONFIG_HOME\" >\"$TMPDIR/home\""),
    );
    stage.0.network.hosts = vec!["packages.example".into()];

    let opened = stage.open(in_terminal()).await.expect("opens");
    let Limits::Agent { network, .. } = &opened.launch.limits else {
        panic!("it has to be in the sandbox");
    };
    let here = LocalModel {
        port: ollama.port,
        name: format!("{NAME}:local"),
    };
    assert_eq!(network.model, Some(here));
    assert_eq!(network.hosts, ["packages.example"]);
    opened.login.finish().await;
    fs::remove_file(stage.0.fake.temp.join("cruisectl-task.md")).expect("a task");

    stage.see(in_terminal()).await;
    assert!(stage.0.note("answers").contains("from this computer"));
    assert!(!stage.0.note("home").contains("key"));
}

/// A model on this computer is no reason to trust the agent more.
#[tokio::test]
async fn the_questions_before_each_start_stay_the_same() {
    if !has_sandbox() {
        return;
    }
    let (stage, _ollama) = Open::with_model("true").await;
    stage.has_agents(
        r#"[{"id":"build","permissions":[MORE,{"action":"*","resource":"*","effect":"allow"}]}]"#,
    );
    let why = stage.open(in_terminal()).await.err().expect("a refusal");
    assert!(
        format!("{why:?}").contains("doesn't say that it would ask you"),
        "{why:?}"
    );
    assert!(stage.is_clean());

    // A step looks at the login and the rights that the conversation has.
    stage.play("cd \"${OPENCODE_DB%/*}\"; echo said >opencode.db; echo '[{\"id\":\"x\"}]' >logins");
    assert!(is_done(&stage.run(local(open_job())).await));
    let end = stage.run(local(going_on())).await;
    assert!(end.is_conversation_lost, "{end:?}");

    stage.answering("3.0.0", "touch \"$TMPDIR/started\"");
    let words = refused(&stage, &stage.run(local(open_job())).await);
    assert!(words.contains("OpenCode 2, from 2.2.6 on"), "{words}");
}
