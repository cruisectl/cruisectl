//! What a made-up Ollama says about its models.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::ai::local::{
    LocalError, LocalModel, OLLAMA_PORT, Warning, Weakness, look_for_agent, look_for_agent_with,
    look_with, runs_here,
};
use crate::http::fake::{Fake, Reply, Seen, Service};
use crate::http::web::Web;

const NAME: &str = "qwen3:8b";

struct Ollama;

impl Service for Ollama {
    fn answer(&mut self, _: &Seen) -> Option<Reply> {
        None
    }

    fn missing(_: &str) -> Reply {
        Reply::text(404, "404 page not found")
    }
}

/// What it says about a model whose file is on this computer.
fn local() -> Value {
    json!({
        "modelfile": "FROM /models/abc",
        "details": {"format": "gguf", "family": "qwen3"},
        "model_info": {"general.architecture": "qwen3", "qwen3.context_length": 262_144},
        "capabilities": ["completion", "tools"],
    })
}

fn with(name: &str, value: Value) -> Value {
    let mut about = local();
    about[name] = value;
    about
}

fn without(name: &str) -> Value {
    let mut about = local();
    about.as_object_mut().expect("an object").remove(name);
    about
}

fn server(shown: Reply) -> Fake<Ollama> {
    let fake = Fake::start();
    fake.on("POST", "127.0.0.1", "/api/show", shown);
    fake
}

async fn ask(fake: &Fake<Ollama>, name: &str) -> Result<LocalModel, LocalError> {
    look_with(&Web::to_fake(fake), OLLAMA_PORT, name).await
}

async fn look(about: &Value) -> Result<LocalModel, LocalError> {
    ask(&server(Reply::json(200, about)), NAME).await
}

fn unclear() -> LocalError {
    LocalError::Unclear(NAME.into())
}

#[tokio::test]
async fn a_model_on_this_computer_is_known_with_what_it_can_do() {
    let fake = server(Reply::json(200, &local()));
    let model = ask(&fake, NAME).await.expect("it is local");
    let expected = LocalModel {
        name: NAME.into(),
        has_tools: true,
        most_tokens: Some(262_144),
        tokens: None,
        own_tokens: None,
        tokens_now: None,
        parameters: None,
    };
    assert_eq!(model, expected);
    let seen = fake.seen();
    let asked: Vec<_> = seen.iter().map(|seen| seen.url.as_str()).collect();
    let base = "http://127.0.0.1:11434/api";
    assert_eq!(asked, [format!("{base}/show"), format!("{base}/ps")]);
    assert_eq!(seen[0].body, json!({"model": NAME}).to_string().as_bytes());
}

#[tokio::test]
async fn a_model_in_the_cloud_is_not_local() {
    let mut about = with("remote_host", json!("https://ollama.com:443"));
    about["remote_model"] = json!("kimi-k2.5");
    let error = look(&about).await.expect_err("it runs elsewhere");
    assert_eq!(
        error.to_string(),
        "qwen3:8b runs at https://ollama.com:443 and not on this computer. Choose a model that \
         runs here."
    );
    // Half of it is enough.
    for about in [
        with("remote_model", json!("kimi-k2.5")),
        with("remote_host", json!("ollama.com")),
        with("remote_host", json!({"url": "ollama.com"})),
        with("remote_host", json!(false)),
        with("remote_host", json!(["ollama.com"])),
        with("remote_host", json!(-1)),
        with("remote_host", json!(0.5)),
        with("remote_host", json!(" ")),
    ] {
        let error = look(&about).await.expect_err("it runs elsewhere");
        assert!(matches!(error, LocalError::Elsewhere { .. }), "{error}");
    }
    let error = look(&with("remote_model", json!("kimi-k2.5"))).await;
    let error = error.expect_err("it runs elsewhere").to_string();
    assert!(error.contains("runs at another place"), "{error}");
    let mut empty = with("remote_host", json!(""));
    empty["remote_model"] = json!(null);
    assert!(look(&empty).await.is_ok());
}

/// Ollama would ask the internet about them, and could give an answer like that for a
/// local one.
#[tokio::test]
async fn a_name_of_the_cloud_is_refused_without_a_question() {
    let fake = server(Reply::json(200, &local()));
    for name in [
        "kimi-k2.5:cloud",
        "gpt-oss:120b-cloud",
        "a/b:CLOUD",
        "x:1-Cloud",
    ] {
        let error = ask(&fake, name).await.expect_err("it runs elsewhere");
        let expected = format!("{name} runs at ollama.com and not on this computer.");
        assert!(error.to_string().starts_with(&expected), "{error}");
    }
    assert!(fake.seen().is_empty());
    // For Ollama, these are ordinary names.
    for name in [
        "cloudy:8b",
        "cloud/coder:7b",
        "cloud",
        "my-cloud",
        "a/my-cloud",
        "a:5000/my-cloud",
        "a:5000/cloud",
    ] {
        assert!(ask(&fake, name).await.is_ok(), "{name}");
    }
}

#[tokio::test]
async fn what_is_no_name_is_not_asked_for() {
    let fake = server(Reply::json(200, &local()));
    let long = "a".repeat(201);
    let far_too_long = "a".repeat(10_000);
    for name in [
        "",
        " ",
        "-x",
        "a b",
        "a;b",
        "a\nb",
        "$(a)",
        "ä",
        "a:cloud ",
        &long,
        &far_too_long,
    ] {
        let error = ask(&fake, name).await.expect_err("no name");
        assert!(matches!(error, LocalError::BadName(_)), "{error}");
        let error = error.to_string();
        assert!(!error.contains('\n') && error.len() < 400, "{error}");
    }
    assert!(fake.seen().is_empty());
}

/// Never taken for a local one.
#[tokio::test]
async fn an_answer_without_the_expected_parts_is_not_clear() {
    for about in [
        json!({}),
        json!([]),
        json!(null),
        json!({"error": "something"}),
        without("details"),
        with("details", json!({"format": ""})),
        with("details", json!({"format": 1})),
        with("details", json!("gguf")),
        without("capabilities"),
        with("capabilities", json!("tools")),
        with("details", json!(["gguf"])),
        json!([null, null, null, {"format": "gguf"}, ["completion"]]),
        with("model_info", json!([])),
    ] {
        assert_eq!(look(&about).await, Err(unclear()), "{about}");
    }
    for reply in [
        Reply::text(200, ""),
        Reply::text(200, "<html>"),
        Reply::json(200, &local()).cut(),
        Reply::json(200, &local()).lost(),
        Reply::text(404, "404 page not found"),
        Reply::json(404, &json!({"message": "not here"})),
        Reply::json(201, &local()),
        Reply::json(204, &json!({})),
    ] {
        assert_eq!(ask(&server(reply), NAME).await, Err(unclear()));
    }
}

#[tokio::test]
async fn a_missing_model_says_how_to_get_it() {
    let gone = json!({"error": "model 'qwen3:8b' not found"});
    let error = ask(&server(Reply::json(404, &gone)), NAME).await;
    let expected = "Ollama doesn't have the model qwen3:8b. Get it with \"ollama pull qwen3:8b\".";
    assert_eq!(error.expect_err("missing").to_string(), expected);
}

/// Its own words could hold anything, so they aren't shown.
#[tokio::test]
async fn an_error_of_ollama_says_where_to_look() {
    let error = json!({"error": "bad \u{1b}[2J file"});
    for status in [400, 403, 500] {
        let error = ask(&server(Reply::json(status, &error)), NAME).await;
        let error = error.expect_err("it failed").to_string();
        assert!(
            error.ends_with("run \"ollama show qwen3:8b\" in a terminal."),
            "{error}"
        );
        assert!(!error.contains("file"), "{error}");
    }
}

#[tokio::test]
async fn a_server_that_is_off_says_how_to_start_it() {
    let fake = server(Reply::json(200, &local()));
    fake.disappear();
    let error = ask(&fake, NAME).await.expect_err("nobody is there");
    let expected =
        "Ollama doesn't answer at port 11434 of this computer. Start it with \"ollama serve\".";
    assert_eq!(error.to_string(), expected);
}

#[tokio::test(start_paused = true)]
async fn a_server_that_says_nothing_is_not_waited_for() {
    let slow = Reply::json(200, &local()).after(Duration::from_secs(60));
    assert_eq!(ask(&server(slow), NAME).await, Err(LocalError::Slow));
}

#[tokio::test]
async fn text_from_the_server_is_cleaned() {
    let host = format!("evil\u{1b}[2J\u{202e}\n{}", "x".repeat(10_000));
    let error = look(&with("remote_host", json!(host))).await;
    let error = error.expect_err("it runs elsewhere").to_string();
    assert!(!error.contains(['\u{1b}', '\u{202e}', '\n']), "{error}");
    assert!(error.len() < 400, "{error}");
}

#[tokio::test]
async fn what_a_running_model_has_is_found() {
    let running = |name: &str, tokens: Value| {
        let other = json!({"model": "other:8b", "context_length": 1});
        json!({"models": [other, {"model": name, "name": name, "context_length": tokens}]})
    };
    for (name, running, tokens) in [
        (NAME, running(NAME, json!(4096)), Some(4096)),
        ("Qwen3", running("qwen3:latest", json!(4096)), Some(4096)),
        (
            "a:1/qwen3",
            running("a:1/qwen3:latest", json!(4096)),
            Some(4096),
        ),
        ("qwen3", running(NAME, json!(4096)), None),
        (NAME, running(NAME, json!(0)), None),
        (NAME, running(NAME, json!("many")), None),
        (NAME, json!({"models": []}), None),
        (NAME, json!({"error": "no"}), None),
    ] {
        let fake = server(Reply::json(200, &local()));
        fake.on("GET", "127.0.0.1", "/api/ps", Reply::json(200, &running));
        let model = ask(&fake, name).await.expect("it is local");
        assert_eq!(model.tokens_now, tokens, "{name} {running}");
        assert_eq!(model.tokens, None, "{name} {running}");
    }
    // What the settings say is sure, so nobody has to ask further.
    let fake = server(Reply::json(
        200,
        &with("serving_context_length", json!(8192)),
    ));
    let more = running(NAME, json!(100_000));
    fake.on("GET", "127.0.0.1", "/api/ps", Reply::json(200, &more));
    let model = ask(&fake, NAME).await.expect("it is local");
    assert_eq!((model.tokens, model.tokens_now), (Some(8192), None));
    assert_eq!(fake.seen().len(), 1);
}

/// Ollama takes it before its own settings. An older one only tells it here.
#[tokio::test]
async fn what_the_model_sets_itself_is_known() {
    let sets = |line: &str| format!("stop                           \"num_ctx 9\"\n{line}");
    let num_ctx = sets("num_ctx                        4096");
    for (parameters, expected) in [
        (json!(num_ctx), Some(4096)),
        (json!("num_ctx 64000\ntemperature 0.6"), Some(64_000)),
        (json!(sets("num_ctx                        0")), None),
        (json!(sets("num_ctx                        many")), None),
        (json!(sets("num_ctx")), None),
        (json!("my_num_ctx 4096"), None),
        (json!(["num_ctx 4096"]), None),
    ] {
        let model = look(&with("parameters", parameters.clone())).await;
        let model = model.expect("it is local");
        assert_eq!(model.own_tokens, expected, "{parameters}");
        assert_eq!(model.tokens, expected, "{parameters}");
    }

    // What Ollama itself says counts more.
    let mut about = with("parameters", json!(num_ctx));
    about["serving_context_length"] = json!(8192);
    let model = look(&about).await.expect("it is local");
    assert_eq!((model.tokens, model.own_tokens), (Some(8192), Some(4096)));
}

#[tokio::test]
async fn a_model_without_tools_is_too_weak() {
    let model = look(&with("capabilities", json!(["completion", "toolsmith"]))).await;
    let model = model.expect("it is local");
    assert_eq!(model.weakness(), Some(Weakness::NoTools));
}

#[test]
fn a_model_that_forgets_too_soon_is_too_weak() {
    let forgets = |tokens| Some(Weakness::Forgets { tokens });
    let unknown = Some(Weakness::Unknown);
    for (tokens, tokens_now, most_tokens, expected) in [
        (Some(64_000), None, Some(262_144), None),
        (Some(64_000), None, None, None),
        (Some(63_999), None, Some(262_144), forgets(63_999)),
        (Some(262_144), None, Some(40_960), forgets(40_960)),
        // Whatever it gets, it can't be enough.
        (None, None, Some(40_960), forgets(40_960)),
        (None, None, Some(262_144), unknown),
        (None, None, None, unknown),
        // Another program can have asked for so many.
        (None, Some(131_072), Some(262_144), unknown),
        (None, Some(4096), Some(262_144), forgets(4096)),
    ] {
        let model = LocalModel {
            name: NAME.into(),
            has_tools: true,
            most_tokens,
            tokens,
            own_tokens: None,
            tokens_now,
            parameters: None,
        };
        let numbers = (tokens, tokens_now, most_tokens);
        assert_eq!(model.weakness(), expected, "{numbers:?}");
    }
}

/// Then nothing that is missing counts as there.
#[tokio::test]
async fn only_the_beginning_of_a_long_list_is_kept() {
    let after = |count: usize, last: Value| {
        let mut list = vec![json!(["other"]); count];
        list.push(last);
        json!(list)
    };
    for (before, has_tools) in [(999, true), (1000, false)] {
        let about = with("capabilities", after(before, json!("tools")));
        let model = look(&about).await.expect("it is local");
        assert_eq!(model.has_tools, has_tools, "{before}");
    }
    for (before, most_tokens) in [(999, Some(8192)), (1000, None)] {
        let mut info = json!({"general.architecture": "z", "z.context_length": 8192});
        for number in 0..before {
            info[format!("a{number}.context_length")] = json!(1);
        }
        let model = look(&with("model_info", info)).await.expect("it is local");
        assert_eq!(model.most_tokens, most_tokens, "{before}");
    }
}

/// A server on this computer that gives the same answer to everybody, and how many asked.
async fn listening(answer: String) -> (u16, tokio::sync::mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("an address").port();
    let (tell, asked) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut text = vec![0; 1024];
            let count = stream.read(&mut text).await.unwrap_or_default();
            let _ = tell.send(String::from_utf8_lossy(&text[..count]).into_owned());
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    (port, asked)
}

fn ok(about: &Value) -> String {
    let body = about.to_string();
    let length = body.len();
    format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
}

/// With the real client of both functions that say whether a model is here.
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let found = |port| async move { look_for_agent(port, NAME).await.map(|_| ()) };
    not_redirected(found).await;
    not_redirected(|port| runs_here(port, NAME, Duration::from_secs(20))).await;
}

async fn not_redirected<F: Future<Output = Result<(), LocalError>>>(ask: impl FnOnce(u16) -> F) {
    let (elsewhere, mut asked_there) = listening(ok(&local())).await;
    let redirect = format!(
        "HTTP/1.1 307 Moved\r\nLocation: http://127.0.0.1:{elsewhere}/api/show\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let (port, mut asked) = listening(redirect).await;
    assert_eq!(ask(port).await, Err(unclear()));
    assert!(
        asked
            .try_recv()
            .is_ok_and(|text| text.starts_with("POST /api/show "))
    );
    assert!(asked_there.try_recv().is_err());
}

#[tokio::test]
async fn where_a_model_runs_is_a_single_question() {
    let most = Duration::from_secs(20);
    let (port, mut asked) = listening(ok(&with("serving_context_length", json!(null)))).await;
    assert_eq!(runs_here(port, NAME, most).await, Ok(()));
    let question = asked.try_recv().expect("a question");
    assert!(question.starts_with("POST /api/show "), "{question}");
    // Ollama would ask the internet itself.
    let error = runs_here(port, "a:cloud", most).await.expect_err("a cloud");
    assert!(matches!(error, LocalError::Elsewhere { .. }), "{error:?}");
    assert!(asked.try_recv().is_err());

    let (port, _asked) = listening(ok(&with("remote_host", json!("a.example")))).await;
    let error = runs_here(port, NAME, most).await.expect_err("elsewhere");
    assert!(matches!(error, LocalError::Elsewhere { .. }), "{error:?}");
}

#[tokio::test]
async fn an_ollama_that_says_nothing_is_not_waited_for() {
    let silent = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = silent.local_addr().expect("an address").port();
    let (most, start) = (Duration::from_millis(50), Instant::now());
    assert_eq!(runs_here(port, NAME, most).await, Err(LocalError::Slow));
    // The client itself waits for longer.
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn no_proxy_hears_of_the_question() {
    let (proxy, mut asked_proxy) = listening(ok(&local())).await;
    let (port, _asked) = listening(ok(&local())).await;
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{proxy}")).expect("a proxy");
    let web = Web::real_to_this_computer(proxy);
    assert!(look_with(&web, port, NAME).await.is_ok());
    assert!(asked_proxy.try_recv().is_err());
}

fn named(name: &str) -> LocalModel {
    LocalModel {
        name: name.into(),
        has_tools: true,
        most_tokens: None,
        tokens: None,
        own_tokens: None,
        tokens_now: None,
        parameters: None,
    }
}

/// An older Ollama takes `qwen3:local` for the tag `local` of `qwen3`, which can run
/// anywhere.
#[test]
fn a_name_without_a_tag_gets_latest_before_local() {
    for (name, here) in [
        ("qwen3:8b", "qwen3:8b:local"),
        ("Qwen3:8B", "Qwen3:8B:local"),
        ("qwen3", "qwen3:latest:local"),
        ("hf.co/some/model", "hf.co/some/model:latest:local"),
        ("host:5000/some/model", "host:5000/some/model:latest:local"),
        ("host:5000/some/model:q4", "host:5000/some/model:q4:local"),
        // As the user can write it as well.
        ("qwen3:8b:local", "qwen3:8b:local"),
        ("qwen3:8b:LOCAL", "qwen3:8b:local"),
        ("qwen3:local", "qwen3:latest:local"),
    ] {
        assert_eq!(named(name).name_here(), here, "{name}");
    }
}

#[tokio::test]
async fn an_ollama_that_does_not_know_the_name_for_agents_is_too_old() {
    let good = Reply::json(200, &with("serving_context_length", json!(8192)));
    let ask = async |second: Reply| {
        let fake = server(good.clone());
        fake.on("POST", "127.0.0.1", "/api/show", second);
        let found = look_for_agent_with(&Web::to_fake(&fake), OLLAMA_PORT, NAME).await;
        let asked = fake.seen().into_iter().map(|seen| {
            let body: Value = serde_json::from_slice(&seen.body).expect("JSON");
            body["model"].as_str().expect("a name").to_string()
        });
        (found, asked.collect::<Vec<_>>())
    };

    let (found, asked) = ask(good.clone()).await;
    assert_eq!(found.expect("it is local").name, NAME);
    assert_eq!(asked, [NAME, "qwen3:8b:local"]);

    let old = LocalError::Old("qwen3:8b:local".into());
    assert!(old.to_string().contains("Update Ollama"), "{old}");
    for status in [400, 404] {
        let refused = Reply::json(status, &json!({"error": "invalid model name"}));
        assert_eq!(ask(refused).await.0, Err(old.clone()), "{status}");
    }
    // Nobody knows what that means.
    let odd = ask(Reply::text(200, "hello")).await.0;
    assert_eq!(odd, Err(LocalError::Unclear("qwen3:8b:local".into())));
}

/// None of it is a reason to refuse the model, but nobody may take it for good.
#[test]
fn a_weak_model_says_what_the_user_can_do() {
    let with = |tokens, tokens_now, most_tokens| LocalModel {
        most_tokens,
        tokens,
        tokens_now,
        ..named(NAME)
    };
    let set = "Agents need about 64,000 tokens: start Ollama with OLLAMA_CONTEXT_LENGTH=64000.";
    let raise = "Agents need about 64,000 tokens: raise num_ctx in qwen3:8b.";
    let sets_itself = LocalModel {
        own_tokens: Some(4_096),
        ..with(Some(4_096), None, Some(131_072))
    };
    for (model, expected) in [
        (with(Some(64_000), None, Some(131_072)), None),
        (
            with(Some(4_096), None, Some(131_072)),
            Some(("qwen3:8b keeps only 4,096 tokens in mind.", Some(set))),
        ),
        // The setting of Ollama wouldn't help.
        (
            sets_itself,
            Some(("qwen3:8b keeps only 4,096 tokens in mind.", Some(raise))),
        ),
        // Neither would.
        (
            with(Some(4_096), None, Some(40_960)),
            Some((
                "qwen3:8b can keep at most 40,960 tokens in mind, and agents need about 64,000. \
                 Better choose another model.",
                None,
            )),
        ),
        // What it has now doesn't count for the next one who asks.
        (
            with(None, Some(1_048_576), None),
            Some((
                "Ollama can't say how much qwen3:8b keeps in mind.",
                Some(set),
            )),
        ),
        (
            with(None, Some(999), None),
            Some(("qwen3:8b keeps only 999 tokens in mind.", Some(set))),
        ),
    ] {
        let expected = expected.map(|(what, advice)| Warning {
            what: what.into(),
            advice: advice.map(Into::into),
        });
        assert_eq!(model.warning(), expected);
    }
    let only_talks = LocalModel {
        has_tools: false,
        ..with(Some(64_000), None, None)
    };
    let warning = only_talks.warning().expect("a warning");
    assert!(warning.what.contains("can't use tools"), "{warning:?}");
    assert_eq!(warning.advice, None);
}

/// The one with 9 billion parameters needed help with a story of a few lines.
#[tokio::test]
async fn a_small_model_is_known_to_need_help() {
    for (parameters, is_small) in [
        (json!(9_653_104_368_u64), true),
        (json!(19_999_999_999_u64), true),
        (json!(20_914_757_184_u64), false),
        // Then nobody knows it, and there is nothing to say.
        (json!(0), false),
        (json!("9.7B"), false),
        (json!(null), false),
    ] {
        let mut about = with("serving_context_length", json!(64_000));
        about["model_info"]["general.parameter_count"] = parameters.clone();

        let model = look(&about).await.expect("it is local");

        let warning = model
            .warning()
            .map(|warning| (warning.what, warning.advice));
        let small = "qwen3:8b is small, so agents with it often need your help, even in a small \
                     story.";
        let expected = is_small.then(|| (small.to_string(), None));
        assert_eq!(warning, expected, "{parameters}");
    }
}

/// One reason after the other, since a small window has no room for all of them.
#[test]
fn what_can_be_set_right_is_said_before_the_size_of_a_model() {
    let small = LocalModel {
        parameters: Some(9_653_104_368),
        tokens: Some(4_096),
        ..named(NAME)
    };
    assert_eq!(small.weakness(), Some(Weakness::Forgets { tokens: 4_096 }));

    let enough = LocalModel {
        tokens: Some(64_000),
        ..small
    };
    assert_eq!(enough.weakness(), Some(Weakness::Small));
}
