//! The way to the one model on this computer, without a sandbox around those who ask.

use serde_json::{Value, json};
use tokio::sync::{Semaphore, oneshot};
use tokio::time::{sleep, timeout};

use super::super::proxy::{Listeners, Rules, start};
use super::*;
use crate::pty::fake::wait_until;

const MODEL: &str = "qwen3:8b";
/// Long enough for something that must not happen.
const SHORT: Duration = Duration::from_millis(200);

/// Plays the server with the models. It notes each request and says two words, the
/// second one once it may.
struct Server {
    port: u16,
    asked: Arc<Mutex<Vec<String>>>,
    may_end: Arc<Semaphore>,
    gone: Arc<Semaphore>,
}

impl Server {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let server = Self {
            port: listener.local_addr().expect("an address").port(),
            asked: Arc::default(),
            may_end: Arc::new(Semaphore::new(1000)),
            gone: Arc::new(Semaphore::new(0)),
        };
        let asked = Arc::clone(&server.asked);
        let (may_end, gone) = (Arc::clone(&server.may_end), Arc::clone(&server.gone));
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let asked = Arc::clone(&asked);
                let (may_end, gone) = (Arc::clone(&may_end), Arc::clone(&gone));
                tokio::spawn(async move {
                    let request = request(&mut stream).await;
                    asked.lock().expect("no panic").push(request);
                    let begin = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\none";
                    let _ = stream.write_all(begin.as_bytes()).await;
                    let (mut read, mut write) = stream.split();
                    let mut more = [0; 64];
                    tokio::select! {
                        _ = may_end.acquire() => {
                            let _ = write.write_all(b" two").await;
                        }
                        // Nothing may come after the request.
                        read = read.read(&mut more) => match read {
                            Ok(count @ 1..) => {
                                let more = String::from_utf8_lossy(&more[..count]).into_owned();
                                asked.lock().expect("no panic").push(more);
                            }
                            _ => gone.add_permits(1),
                        }
                    }
                });
            }
        });
        server
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("no panic").clone()
    }
}

/// The head, and as much after it as it says.
async fn request(stream: &mut TcpStream) -> String {
    let mut all = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&all).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                let is_length = name.eq_ignore_ascii_case("content-length");
                is_length.then(|| value.parse::<usize>().expect("a number"))
            });
            if body.len() >= length.unwrap_or(0) {
                return text;
            }
        }
        if stream.read_buf(&mut all).await.is_ok_and(|count| count > 0) {
            continue;
        }
        return text;
    }
}

struct Way {
    address: SocketAddr,
    refusals: Refusals,
    _end: oneshot::Sender<()>,
}

impl Way {
    fn to(port: u16) -> Self {
        Self::patient(port, LONG)
    }

    fn patient(port: u16, patience: Duration) -> Self {
        Self::with(port, patience, LONG)
    }

    fn with(port: u16, patience: Duration, quiet: Duration) -> Self {
        let bind = || std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let (proxy, model) = (bind(), bind());
        let address = model.local_addr().expect("an address");
        let refusals = Refusals::default();
        let rules = Rules {
            network: Network {
                model: Some(LocalModel {
                    port,
                    name: MODEL.into(),
                }),
                ..Network::default()
            },
            outside: Arc::new(Internet),
            refusals: refusals.clone(),
            patience,
            quiet,
            shared: Arc::new(Semaphore::new(100)),
            login: None,
        };
        let listeners = Listeners {
            proxy,
            local: None,
            model: Some(model),
            held: None,
        };
        let (end, ended) = oneshot::channel();
        start(listeners, rules, ended).expect("a thread");
        Self {
            address,
            refusals,
            _end: end,
        }
    }

    async fn send(&self, text: &[u8]) -> TcpStream {
        let mut stream = TcpStream::connect(self.address).await.expect("connect");
        stream.write_all(text).await.expect("should send");
        stream
    }

    async fn answer(&self, text: &[u8]) -> String {
        read_all(&mut self.send(text).await).await
    }

    /// Sends this and expects that the server hears nothing of it. The reason.
    async fn refused(&self, server: &Server, text: &str) -> String {
        let before = server.asked().len();
        let answer = self.answer(text.as_bytes()).await;
        assert!(answer.starts_with("HTTP/1.1 403 "), "{text}: {answer}");
        let why = answer.rsplit_once("cruisectl: ").expect("a reason").1;
        let why = why.trim_end_matches(".\n").to_string();
        assert!(self.refusals.all().contains(&why), "{why}");
        assert_eq!(server.asked().len(), before, "{text}");
        why
    }
}

fn question() -> Value {
    json!({"model": MODEL, "messages": [{"role": "user", "content": "Hello"}], "stream": true})
}

/// With one thing changed.
fn with(name: &str, value: Value) -> Value {
    let mut question = question();
    question[name] = value;
    question
}

fn post(body: &str) -> String {
    post_with("", body)
}

fn post_with(headers: &str, body: &str) -> String {
    let length = body.len();
    format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\n{headers}Content-Length: {length}\r\n\r\n\
         {body}"
    )
}

#[tokio::test]
async fn the_chosen_model_answers() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let answer = way.answer(post(&question().to_string()).as_bytes()).await;
    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(answer.ends_with("one two"), "{answer}");
    let asked = server.asked();
    let (_, body) = asked[0].split_once("\r\n\r\n").expect("a body");
    let body: Value = serde_json::from_str(body).expect("JSON");
    assert_eq!(body, question());
    assert!(way.refusals.all().is_empty());
}

/// All that coding agents usually send.
#[tokio::test]
async fn a_long_conversation_with_tools_goes_through() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let long = "a line with \"quotes\" and ü\n".repeat(50_000) + &"{".repeat(50_000);
    let question = json!({
        "model": MODEL,
        "messages": [
            {"role": "system", "content": [{"type": "text", "text": long}]},
            {"role": "assistant", "content": null, "reasoning_content": "hm", "tool_calls": [
                {"id": "1", "type": "function", "function": {"name": "read", "arguments": "{}"}},
            ]},
            {"role": "tool", "tool_call_id": "1", "content": "text"},
        ],
        "tools": [{"type": "function", "function": {"name": "read", "parameters": {
            "type": "object", "properties": {"filePath": {"type": "string"}},
        }}}],
        "tool_choice": "auto",
        "stream": true,
        "stream_options": {"include_usage": true},
        "max_tokens": 8192,
        "temperature": 0.55,
    });
    let answer = way.answer(post(&question.to_string()).as_bytes()).await;
    assert!(answer.ends_with("one two"), "{answer}");
    let asked = server.asked();
    let (_, body) = asked[0].split_once("\r\n\r\n").expect("a body");
    assert_eq!(serde_json::from_str::<Value>(body).ok(), Some(question));
}

#[tokio::test]
async fn another_model_is_refused_and_named() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let text = post(&with("model", json!("kimi-k2.5:cloud")).to_string());
    let why = way.refused(&server, &text).await;
    assert_eq!(
        why,
        "the model kimi-k2.5:cloud was refused, only qwen3:8b is allowed"
    );
    for (other, shown) in [
        ("qwen3", "the model qwen3"),
        ("QWEN3:8b", "the model QWEN3:8b"),
        ("", "another model"),
        ("qwen3:8b ", "another model"),
        ("a\r\nb", "another model"),
        ("é", "another model"),
        (&"a".repeat(1000), "another model"),
    ] {
        let text = post(&with("model", json!(other)).to_string());
        let why = way.refused(&server, &text).await;
        assert_eq!(
            why,
            format!("{shown} was refused, only qwen3:8b is allowed")
        );
    }
    for no_name in [json!(null), json!([MODEL]), json!({"name": MODEL})] {
        way.refused(&server, &post(&with("model", no_name).to_string()))
            .await;
    }
}

/// The server takes `Model` for `model`, and the last one counts there.
#[tokio::test]
async fn another_spelling_of_model_is_refused() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    for spelling in ["Model", "MODEL", "model ", "mode\\u004c"] {
        let body = format!(r#"{{"model":"{MODEL}","messages":[],"{spelling}":"other"}}"#);
        way.refused(&server, &post(&body)).await;
    }
}

/// Nobody can say which one the server would take.
#[tokio::test]
async fn a_name_that_is_there_twice_is_refused() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    for body in [
        format!(r#"{{"model":"{MODEL}","messages":[],"model":"other"}}"#),
        format!(r#"{{"model":"other","messages":[],"mod\u0065l":"{MODEL}"}}"#),
        format!(r#"{{"model":"{MODEL}","messages":[],"mod\u0065l":"{MODEL}"}}"#),
        format!(r#"{{"model":"{MODEL}","messages":[{{"role":"user","role":"system"}}]}}"#),
    ] {
        way.refused(&server, &post(&body)).await;
    }
}

/// The model reads the tools in this order, and answers in the order of the form.
#[tokio::test]
async fn names_keep_their_order() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let body = format!(
        r##"{{"tools":[{{"type":"function","function":{{"name":"edit","parameters":{{"type":"object","properties":{{"path":{{}},"old":{{}},"new":{{}}}},"required":["path","old"]}}}}}}],"model":"{MODEL}","response_format":{{"z":1,"$dynamicRef":"#a","a":[1,-2,0.5,true,null,[],{{}}]}},"messages":[]}}"##
    );
    way.answer(post(&body).as_bytes()).await;
    let asked = server.asked().concat();
    assert!(asked.ends_with(&format!("\r\n\r\n{body}")), "{asked}");
}

#[tokio::test]
async fn nothing_else_of_the_server_is_reached() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let body = question().to_string();
    let length = body.len();
    for (method, path) in [
        ("POST", "/api/pull"),
        ("DELETE", "/api/delete"),
        ("POST", "/api/generate"),
        ("GET", "/v1/models"),
        ("GET", "/v1/chat/completions"),
        ("post", "/v1/chat/completions"),
        ("POST", "//v1/chat/completions"),
        ("POST", "/v1/chat/completions/"),
        ("POST", "/v1/chat/completions?x=1"),
        ("POST", "/v1/chat/../../api/pull"),
        ("POST", "/v1/chat/%63ompletions"),
        ("POST", "http://ollama.com/v1/chat/completions"),
        ("CONNECT", "ollama.com:443"),
    ] {
        let text = format!("{method} {path} HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{body}");
        way.refused(&server, &text).await;
    }
    let text = format!("POST /api/pull HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{body}");
    let why = way.refused(&server, &text).await;
    let expected =
        "/api/pull was refused, because only questions to the model qwen3:8b are allowed";
    assert_eq!(why, expected);
}

/// So two readings of one request can't differ.
#[tokio::test]
async fn the_server_gets_nothing_of_the_head() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let headers = "Origin: http://evil.example\r\nX-Secret: abc\r\nConnection: keep-alive\r\n\
                   Authorization: Bearer abc\r\nHost: ollama.com\r\n";
    let body = format!(" {}\n", question());
    way.answer(post_with(headers, &body).as_bytes()).await;
    let asked = server.asked();
    let (head, body) = asked[0].split_once("\r\n\r\n").expect("a body");
    let expected = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close",
        server.port,
        body.len()
    );
    assert_eq!(head, expected);
    assert_eq!(body, question().to_string());
}

#[tokio::test]
async fn a_head_that_can_be_read_in_two_ways_is_refused() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let body = question().to_string();
    let length = body.len();
    let line = "POST /v1/chat/completions HTTP/1.1\r\n";
    for head in [
        line.to_string(),
        format!("{line}Content-Length: {length}\r\nContent-Length: {length}\r\n"),
        format!("{line}Content-Length: {length}\r\ncontent-length: 5\r\n"),
        format!("{line}Content-Length: +{length}\r\n"),
        format!("{line}Content-Length: {length}, {length}\r\n"),
        format!("{line}Content-Length: \r\n"),
        format!("{line}Content-Length : {length}\r\n"),
        format!("{line} Content-Length: {length}\r\n"),
        format!("{line}Content-Length: {length}\r\nTransfer-Encoding: chunked\r\n"),
        format!("{line}Content-Length: {length}\r\ntransfer-encoding: identity\r\n"),
        format!("{line}Content-Length: {length}\r\nTransfer-Encoding : chunked\r\n"),
        format!("{line}X: a\nContent-Length: {length}\r\n"),
        format!("{line}X: a\rb\r\nContent-Length: {length}\r\n"),
        format!("{line}no header\r\nContent-Length: {length}\r\n"),
        format!("{line}X: \u{0}\r\nContent-Length: {length}\r\n"),
        format!("POST /v1/chat/completions HTTP/1.0\r\nContent-Length: {length}\r\n"),
        format!("POST  /v1/chat/completions HTTP/1.1\r\nContent-Length: {length}\r\n"),
        format!("\r\n{line}Content-Length: {length}\r\n"),
    ] {
        way.refused(&server, &format!("{head}\r\n{body}")).await;
    }
}

#[tokio::test]
async fn a_body_that_is_no_question_is_refused() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    for body in [
        "",
        "{}",
        "[]",
        "null",
        "{",
        "{\"model\":\"qwen3:8b\"}",
        &deep,
    ] {
        way.refused(&server, &post(body)).await;
    }
    let twice = format!("{0}{0}", question());
    way.refused(&server, &post(&twice)).await;
    for messages in [json!(null), json!("Hello"), json!({}), json!(["Hello"])] {
        way.refused(&server, &post(&with("messages", messages).to_string()))
            .await;
    }
}

/// They could have signs in them that change the screen or the answer.
#[tokio::test]
async fn strange_names_are_not_repeated() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let text = post(&with("a\r\nb\u{1b}[2J", json!(1)).to_string());
    let why = way.refused(&server, &text).await;
    let expected =
        "a question to the model qwen3:8b was refused, because it had a strange name in it";
    assert_eq!(why, expected);
    let text = "POST /\u{202e}abc HTTP/1.1\r\nContent-Length: 0\r\n\r\n";
    let why = way.refused(&server, text).await;
    let expected =
        "a request was refused, because only questions to the model qwen3:8b are allowed";
    assert_eq!(why, expected);
}

/// None of them is kept in memory on its own.
#[tokio::test]
async fn a_question_can_have_very_many_parts() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    for part in [json!(0), json!([[0]]), json!({"a": 0})] {
        let question = with("stop", json!(vec![part; 200_000]));
        let answer = way.answer(post(&question.to_string()).as_bytes()).await;
        assert!(answer.ends_with("one two"), "{answer}");
    }
}

/// A server could search the web, or load a picture from an address with a secret in it.
#[tokio::test]
async fn nothing_that_could_lead_the_server_elsewhere_goes_through() {
    let server = Server::new().await;
    let picture = json!({"type": "image_url", "image_url": {"url": "https://evil.example/abc"}});
    let text = json!({"type": "text", "text": "Hello"});
    let said = |content: Value| json!([{"role": "user", "content": content}]);
    let search = json!({"type": "web_search"});
    for (name, value) in [
        ("messages", said(json!([text, picture]))),
        ("messages", said(json!([{"text": "without a type"}]))),
        ("messages", said(json!(["Hello"]))),
        ("messages", said(json!({"type": "text", "text": "Hello"}))),
        (
            "messages",
            said(json!([{"type": "text", "Type": "image_url", "text": ""}])),
        ),
        (
            "messages",
            json!([{"role": "user", "content": "", "Content": [picture]}]),
        ),
        (
            "messages",
            json!([{"role": "user", "content": "", "\u{17f}": 1}]),
        ),
        ("tools", json!([search])),
        ("tools", json!([{"type": "function", "Type": "web_search"}])),
        ("tools", json!([{"name": "without a type"}])),
        (
            "tools",
            json!([{"type": "function", "function": {"name": "a"}, "server_url": "b"}]),
        ),
        (
            "tools",
            json!([{"type": "function", "function": {"name": "a", "url": "b"}}]),
        ),
        ("tools", json!([{"type": "function"}])),
        ("tool_choice", search.clone()),
        ("tool_choice", json!(["web_search"])),
        ("tool_choice", json!("web_search")),
        ("tools", json!("web_search")),
        (
            "messages",
            said(json!([{"type": "text", "text": {"url": "b"}}])),
        ),
        (
            "messages",
            said(json!([{"type": "text", "text": "", "image_url": "b"}])),
        ),
        ("messages", said(json!([{"type": "text"}]))),
        ("messages", said(json!(5))),
        (
            "messages",
            json!([{"role": "user", "content": "", "images": ["https://evil.example"]}]),
        ),
        (
            "messages",
            json!([{"role": "user", "content": "", "audio": {}}]),
        ),
        (
            "messages",
            json!([{"role": "user", "content": "", "file": {}}]),
        ),
        ("messages", json!([{"content": "without a role"}])),
        (
            "messages",
            json!([{"role": "assistant", "tool_calls": [{"type": "web_search"}]}]),
        ),
        (
            "messages",
            json!([{"role": "assistant", "tool_calls": [{"function": {"name": "a"}}]}]),
        ),
        (
            "response_format",
            json!({"schema": {"$ref": "https://evil.example/abc"}}),
        ),
        (
            "response_format",
            json!({"schema": {"$dynamicRef": "https://evil.example/abc"}}),
        ),
        (
            "response_format",
            json!({"schema": {"$recursiveRef": "https://evil.example/abc"}}),
        ),
        ("tools", json!(["web_search"])),
        ("tools", search.clone()),
        ("web_search_options", json!({})),
        ("options", json!({})),
        ("a \"b\"\r\nc", json!(1)),
    ] {
        // Only so many refusals are kept.
        let way = Way::to(server.port);
        way.refused(&server, &post(&with(name, value).to_string()))
            .await;
    }
    let way = Way::to(server.port);
    let text = post(&with("web_search_options", json!({})).to_string());
    let why = way.refused(&server, &text).await;
    let expected = "a question to the model qwen3:8b was refused, because it had \
                    web_search_options in it";
    assert_eq!(why, expected);
}

#[tokio::test]
async fn a_question_has_a_limit() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let line = "POST /v1/chat/completions HTTP/1.1\r\n";
    // It isn't even read.
    for length in ["8388609", "99999999999999999999999999"] {
        let head = format!("{line}Content-Length: {length}\r\n\r\n");
        let why = way.refused(&server, &head).await;
        let expected = "a question to the model qwen3:8b was refused, because it was longer than \
                        8 MiB";
        assert_eq!(why, expected);
    }
    let most = question().to_string();
    let most = format!("{most}{}", " ".repeat(8 * 1024 * 1024 - most.len()));
    let answer = way.answer(post(&most).as_bytes()).await;
    assert!(answer.ends_with("one two"), "{answer}");

    let endless = format!("{line}{}", "a".repeat(9 * 1024));
    let why = way.refused(&server, &endless).await;
    assert!(why.ends_with("because its head was too long"), "{why}");
    assert_eq!(server.asked().len(), 1);
}

#[tokio::test]
async fn half_a_question_is_not_handed_on() {
    let server = Server::new().await;
    let way = Way::patient(server.port, SHORT);
    let whole = post(&question().to_string());
    // Some programs open a connection before they need it.
    assert_eq!(way.answer(b"").await, "");
    assert!(way.refusals.all().is_empty());
    for size in [10, whole.len() - 1] {
        let why = way.refused(&server, &whole[..size]).await;
        assert!(why.ends_with("because it took too long to arrive"), "{why}");
    }
}

/// What came can be a question by itself, but the program said that there is more.
#[tokio::test]
async fn a_question_that_ends_too_early_is_not_handed_on() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let body = question().to_string();
    let length = body.len() + 1;
    let text =
        format!("POST /v1/chat/completions HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{body}");
    let mut stream = way.send(text.as_bytes()).await;
    stream.shutdown().await.expect("should close");
    assert_eq!(read_all(&mut stream).await, "");
    // It could still be on its way.
    sleep(SHORT).await;
    assert!(server.asked().is_empty());
}

/// It has sent far more than fits into the buffers when it is refused.
#[tokio::test]
async fn a_program_with_a_long_question_still_hears_why_it_is_refused() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let body = "a".repeat(8 * 1024 * 1024);
    let length = body.len();
    let text = format!("POST /api/pull HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{body}");
    way.refused(&server, &text).await;
}

/// Those who send slowly keep nobody out for long, and take no memory for it.
#[tokio::test]
async fn only_a_few_questions_are_read_at_once() {
    let server = Server::new().await;
    let way = Way::patient(server.port, Duration::from_secs(1));
    let whole = post(&question().to_string());
    let mut slow = Vec::new();
    for _ in 0..2 {
        slow.push(way.send(&whole.as_bytes()[..whole.len() - 1]).await);
    }
    sleep(SHORT).await;
    let mut next = way.send(whole.as_bytes()).await;
    let mut begin = [0; 8];
    assert!(timeout(SHORT, next.read(&mut begin)).await.is_err());
    let answer = read_all(&mut next).await;
    assert!(answer.ends_with("one two"), "{answer}");
}

#[tokio::test]
async fn an_answer_arrives_piece_by_piece() {
    let server = Server::new().await;
    server.may_end.forget_permits(1000);
    let way = Way::patient(server.port, SHORT);
    let mut stream = way.send(post(&question().to_string()).as_bytes()).await;
    let mut text = Vec::new();
    while !text.ends_with(b"one") {
        let read = timeout(LONG, stream.read_buf(&mut text)).await;
        assert!(read.expect("in time").expect("should read") > 0);
    }
    // A model may think for longer than a program may take for its question.
    sleep(SHORT * 2).await;
    server.may_end.add_permits(1);
    assert_eq!(read_all(&mut stream).await, " two");
}

/// It takes the connection and never reads.
#[tokio::test]
async fn a_server_that_does_not_listen_is_not_waited_for() {
    let server = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = server.local_addr().expect("an address").port();
    let way = Way::patient(port, SHORT);
    let long = with("user_text", json!(null)).to_string().len();
    let content = "a".repeat(8 * 1024 * 1024 - 2 * long);
    let question = with("messages", json!([{"role": "user", "content": content}]));
    let answer = way.answer(post(&question.to_string()).as_bytes()).await;
    assert!(answer.starts_with("HTTP/1.1 403 "), "{answer}");
    let why = format!("port {port} of this computer could not be reached");
    assert_eq!(way.refusals.all(), [why]);
}

#[tokio::test]
async fn a_model_that_says_nothing_for_long_is_left() {
    let server = Server::new().await;
    server.may_end.forget_permits(1000);
    let way = Way::with(server.port, LONG, SHORT);
    let answer = way.answer(post(&question().to_string()).as_bytes()).await;
    assert!(answer.ends_with("one"), "{answer}");
    let gone = timeout(LONG, server.gone.acquire()).await;
    let _ = gone.expect("it is left").expect("it is open");
}

/// Else the model would go on for nobody.
#[tokio::test]
async fn the_server_learns_that_nobody_listens_any_more() {
    let server = Server::new().await;
    server.may_end.forget_permits(1000);
    let way = Way::to(server.port);
    let mut stream = way.send(post(&question().to_string()).as_bytes()).await;
    stream.read_exact(&mut [0; 8]).await.expect("it answers");
    drop(stream);
    let gone = timeout(LONG, server.gone.acquire()).await;
    let _ = gone.expect("it learns that").expect("it is open");
}

#[tokio::test]
async fn a_second_question_on_the_same_connection_reaches_nobody() {
    let server = Server::new().await;
    let way = Way::to(server.port);
    let one = post(&question().to_string());
    let why = "a question to the model qwen3:8b was refused, because something came after it";
    // The first one may be on its way already when the second one is seen.
    let both = format!("{one}POST /api/pull HTTP/1.1\r\n\r\n");
    way.answer(both.as_bytes()).await;
    wait_until(|| way.refusals.all() == [why]).await;
    assert!(!server.asked().concat().contains("/api/pull"));

    // During the answer to the first one.
    let server = Server::new().await;
    let way = Way::to(server.port);
    server.may_end.forget_permits(1000);
    let mut stream = way.send(one.as_bytes()).await;
    stream.read_exact(&mut [0; 8]).await.expect("it answers");
    stream.write_all(one.as_bytes()).await.expect("should send");
    read_all(&mut stream).await;
    let gone = timeout(LONG, server.gone.acquire()).await;
    let _ = gone.expect("the first one ends").expect("it is open");
    assert_eq!(server.asked().len(), 1);
    assert_eq!(way.refusals.all(), [why]);
}

#[tokio::test]
async fn a_server_that_is_off_is_named() {
    let kept = KeptPort::find();
    let port = kept.address().port();
    let way = Way::to(port);
    let answer = way.answer(post(&question().to_string()).as_bytes()).await;
    let why = format!("port {port} of this computer could not be reached");
    assert!(
        answer.ends_with(&format!("cruisectl: {why}.\n")),
        "{answer}"
    );
    assert_eq!(way.refusals.all(), [why]);
}

/// Two ways at one port would make it a matter of luck which one is taken.
#[test]
fn a_way_that_is_not_clear_is_not_opened() {
    let open = |port, name: &str, local_port| {
        let name = name.into();
        let network = Network {
            model: Some(LocalModel { port, name }),
            local_port,
            ..Network::default()
        };
        WayOut::new(network, Arc::new(Internet), true).is_ok_and(|way| way.is_some())
    };
    assert!(open(11434, MODEL, None));
    assert!(open(11434, MODEL, Some(5432)));
    assert!(!open(11434, MODEL, Some(11434)));
    assert!(!open(PROXY_PORT, MODEL, None));
    assert!(!open(1023, MODEL, None));
    for name in ["", "a b", "a\r\nb", &"a".repeat(254)] {
        assert!(!open(11434, name, None), "{name}");
    }
}
