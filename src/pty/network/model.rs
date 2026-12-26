//! The way to one model of a server on this computer, and to nothing else of it.
//!
//! Such a server can do much more than answer: load, send and delete models, search the
//! web, and hand on texts to models on the internet. So a program in the sandbox never
//! talks to the server itself. We read its question, check it, and write a new one with
//! what we have understood. Whatever isn't sure to be a question to this model is
//! refused, and nothing of it reaches the server.

use std::net::Ipv4Addr;
use std::str;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy, sink};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::proxy::{Last, Rules, one_way, read_head, refuse};
use super::request::{Refusal, is_plain};
use super::{LocalModel, Refusals};

const PATH: &str = "/v1/chat/completions";
/// In bytes. A conversation of 256,000 tokens takes one or two million.
const MOST_BODY: usize = 8 * 1024 * 1024;
/// A short text can have a million objects, and each takes a lot of memory once it is
/// read.
const MOST_OBJECTS: usize = 20_000;
/// How many questions of one step are read at once. Each can be as long as allowed.
const MOST_READ: usize = 2;
/// Why a question is refused, or its answer cut off.
const MORE: &str = "something came after it";
/// How long the rest of a refused question is still taken. If the connection was closed
/// at once, the program could lose the reason.
const LINGER: Duration = Duration::from_secs(1);
/// What a question can have in it. The server ignores most of what it doesn't know, but a
/// newer one could know more.
const KNOWN: [&str; 18] = [
    "frequency_penalty",
    "max_completion_tokens",
    "max_tokens",
    "messages",
    "model",
    "parallel_tool_calls",
    "presence_penalty",
    "reasoning",
    "reasoning_effort",
    "response_format",
    "seed",
    "stop",
    "stream",
    "stream_options",
    "temperature",
    "tool_choice",
    "tools",
    "top_p",
];

/// What the connections of one step to its model share.
pub(super) struct WayToModel {
    model: LocalModel,
    refusals: Refusals,
    patience: Duration,
    reading: Semaphore,
}

impl WayToModel {
    pub fn new(model: LocalModel, rules: &Rules) -> Self {
        Self {
            model,
            refusals: rules.refusals.clone(),
            patience: rules.patience,
            reading: Semaphore::new(MOST_READ),
        }
    }

    /// Takes one question. A connection never has a second one.
    pub async fn answer(self: Arc<Self>, mut here: TcpStream) {
        match self.ask(&mut here).await {
            Ok(Some(mut there)) => {
                let sent_more = hand_back(&mut here, &mut there).await;
                if sent_more {
                    self.refusals.add(&self.refused(MORE).to_string());
                }
            }
            Ok(None) => {}
            Err(refusal) => {
                refuse(&mut here, &refusal, &self.refusals).await;
                let mut rest = here.take(MOST_BODY as u64);
                let _ = timeout(LINGER, copy(&mut rest, &mut sink())).await;
            }
        }
    }

    /// The server, once it has the question. `None` if the program ends without a whole
    /// one or takes too long.
    async fn ask(&self, here: &mut TcpStream) -> Result<Option<TcpStream>, Refusal> {
        let Some((head, mut body)) = read_head(here, self.patience).await else {
            return Ok(None);
        };
        let length = self.length(&head)?;
        let Ok(_reading) = self.reading.acquire().await else {
            return Ok(None);
        };
        if let Some(missing) = length.checked_sub(body.len()) {
            let mut rest = here.take(missing as u64);
            let read = timeout(self.patience, rest.read_to_end(&mut body)).await;
            if !read.is_ok_and(|read| read.is_ok()) || body.len() < length {
                return Ok(None);
            }
        } else {
            return Err(self.refused(MORE));
        }
        let question = self.checked(&body)?;
        drop(body);

        let port = self.model.port;
        // The way for IPv6 could lead to another server than the one that was checked.
        let connecting = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
        let Ok(Ok(mut there)) = timeout(self.patience, connecting).await else {
            return Err(Refusal::NoLocalPort(port));
        };
        let head = format!(
            "POST {PATH} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            question.len()
        );
        let sending = async {
            there.write_all(head.as_bytes()).await?;
            there.write_all(&question).await
        };
        match timeout(self.patience, sending).await {
            Ok(Ok(())) => Ok(Some(there)),
            _ => Err(Refusal::NoLocalPort(port)),
        }
    }

    /// How long the body of a question is, by its head. Everything in the head has to be
    /// clear, though nothing of it is handed on.
    fn length(&self, head: &[u8]) -> Result<usize, Refusal> {
        let unclear = || self.refused("its head isn't clear");
        let is_text = |c: char| !c.is_control() || matches!(c, '\r' | '\n' | '\t');
        let head = str::from_utf8(head).ok();
        let head = head.and_then(|head| head.strip_suffix("\r\n\r\n"));
        let head = head.filter(|head| head.chars().all(is_text));
        let mut lines = head.ok_or_else(unclear)?.split("\r\n");

        let line: Vec<_> = lines.next().unwrap_or_default().split(' ').collect();
        let [method, path, "HTTP/1.1"] = line[..] else {
            return Err(unclear());
        };
        if (method, path) != ("POST", PATH) {
            return Err(Refusal::NoQuestion {
                path: is_plain(path).then(|| path.into()),
                model: self.model.name.clone(),
            });
        }
        let mut length = None;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or_else(unclear)?;
            let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            if name.is_empty() || !name.chars().all(is_part) || line.contains(['\r', '\n']) {
                return Err(unclear());
            }
            if name.eq_ignore_ascii_case("transfer-encoding") {
                return Err(self.refused("it didn't say how long it is"));
            }
            if name.eq_ignore_ascii_case("content-length")
                && length.replace(value.trim_matches([' ', '\t'])).is_some()
            {
                return Err(unclear());
            }
        }
        let length = length.ok_or_else(|| self.refused("it didn't say how long it is"))?;
        if length.is_empty() || !length.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(unclear());
        }
        // One that is no number any more is too long as well.
        let length = length.parse().ok().filter(|length| *length <= MOST_BODY);
        length.ok_or_else(|| {
            let most = MOST_BODY / 1024 / 1024;
            self.refused(&format!("it was longer than {most} MiB"))
        })
    }

    /// The same question in our own writing, if it is one for this model.
    fn checked(&self, body: &[u8]) -> Result<Vec<u8>, Refusal> {
        if objects(body) > MOST_OBJECTS {
            return Err(self.refused("it had too many parts"));
        }
        let Ok(Value::Object(question)) = serde_json::from_slice(body) else {
            return Err(self.refused("it isn't valid JSON"));
        };
        // Also another spelling of a name that is known. Servers can take both for the
        // same.
        if let Some(name) = question.keys().find(|name| !KNOWN.contains(&name.as_str())) {
            let name = if is_plain(name) {
                name
            } else {
                "a strange name"
            };
            return Err(self.refused(&format!("it had {name} in it")));
        }
        let model = question.get("model").and_then(Value::as_str);
        let model = model.ok_or_else(|| self.refused("it named no model"))?;
        if model != self.model.name {
            return Err(Refusal::OtherModel {
                other: is_plain(model).then(|| model.into()),
                model: self.model.name.clone(),
            });
        }
        let messages = question.get("messages").and_then(Value::as_array);
        if !messages.is_some_and(|all| all.iter().all(is_message)) {
            // A server could load a picture from an address.
            return Err(self.refused("its messages weren't only text"));
        }
        let is_right = match question.get("tools") {
            None | Some(Value::Null) => true,
            Some(Value::Array(tools)) => tools.iter().all(is_tool),
            Some(_) => false,
        };
        if !is_right {
            return Err(self.refused("it had a tool that the agent doesn't run itself"));
        }
        Ok(Value::Object(question).to_string().into_bytes())
    }

    fn refused(&self, why: &str) -> Refusal {
        Refusal::Question {
            model: self.model.name.clone(),
            why: why.into(),
        }
    }
}

/// How many objects are in this JSON. Reading it stops at the first mistake, so what is
/// counted after that doesn't matter.
fn objects(json: &[u8]) -> usize {
    let (mut count, mut is_in_text, mut is_escaped) = (0, false, false);
    for byte in json {
        match byte {
            _ if is_escaped => is_escaped = false,
            b'\\' => is_escaped = is_in_text,
            b'"' => is_in_text = !is_in_text,
            b'{' if !is_in_text => count += 1,
            _ => {}
        }
    }
    count
}

/// One whose names nobody can take for others. In Go, `Type` and `type` are the same.
fn object(value: &Value) -> Option<&Map<String, Value>> {
    let is_clear = |name: &String| name.bytes().all(|c| c.is_ascii_lowercase() || c == b'_');
    let object = value.as_object()?;
    object.keys().all(is_clear).then_some(object)
}

fn is_message(message: &Value) -> bool {
    let is_text =
        |part: &Value| object(part).is_some_and(|part| part.get("type") == Some(&"text".into()));
    object(message).is_some_and(|message| match message.get("content") {
        None | Some(Value::Null | Value::String(_)) => true,
        Some(Value::Array(parts)) => parts.iter().all(is_text),
        Some(_) => false,
    })
}

/// Whether it is one that the program runs itself, in the sandbox.
fn is_tool(tool: &Value) -> bool {
    object(tool).is_some_and(|tool| tool.get("type") == Some(&"function".into()))
}

/// Until the server has said everything, says nothing for long, or the program goes away.
/// If the program sends something more, that is the end as well, and `true`.
async fn hand_back(here: &mut TcpStream, there: &mut TcpStream) -> bool {
    let _ = here.set_nodelay(true);
    let last = Last::new();
    let (mut from_here, mut to_here) = here.split();
    let mut more = [0];
    tokio::select! {
        () = one_way(there, &mut to_here, &last) => false,
        read = from_here.read(&mut more) => read.is_ok_and(|count| count > 0),
        () = last.quiet() => false,
    }
}
