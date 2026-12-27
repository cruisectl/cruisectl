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

use tokio::io::{AsyncReadExt, AsyncWriteExt, copy, sink};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::proxy::{Last, NoHead, Rules, one_way, read_head, refuse};
use super::question::{self, No};
use super::request::{Refusal, is_plain};
use super::{LocalModel, Refusals};

const PATH: &str = "/v1/chat/completions";
/// In bytes. A conversation of 256,000 tokens takes one or two million.
const MOST_BODY: usize = 8 * 1024 * 1024;
/// How many questions of one step are read at once. Each can be as long as allowed.
const MOST_READ: usize = 2;
/// Why a question is refused, or its answer cut off.
const MORE: &str = "something came after it";
const SLOW: &str = "it took too long to arrive";
/// How long the rest of a refused question is still taken. If the connection was closed
/// at once, the program could lose the reason.
const LINGER: Duration = Duration::from_secs(1);

/// What the connections of one step to its model share.
pub(super) struct WayToModel {
    model: LocalModel,
    refusals: Refusals,
    patience: Duration,
    quiet: Duration,
    reading: Semaphore,
}

impl WayToModel {
    pub fn new(model: LocalModel, rules: &Rules) -> Self {
        Self {
            model,
            refusals: rules.refusals.clone(),
            patience: rules.patience,
            quiet: rules.quiet,
            reading: Semaphore::new(MOST_READ),
        }
    }

    /// Takes one question. A connection never has a second one.
    pub async fn answer(self: Arc<Self>, mut here: TcpStream) {
        match self.ask(&mut here).await {
            Ok(Some(mut there)) => {
                let sent_more = hand_back(&mut here, &mut there, self.quiet).await;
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
    /// one.
    async fn ask(&self, here: &mut TcpStream) -> Result<Option<TcpStream>, Refusal> {
        let (head, mut body) = match read_head(here, self.patience).await {
            Ok(read) => read,
            Err(NoHead::Nothing) => return Ok(None),
            Err(NoHead::TooLong) => return Err(self.refused("its head was too long")),
            Err(NoHead::TooSlow) => return Err(self.refused(SLOW)),
        };
        let length = self.length(&head)?;
        let Ok(_reading) = self.reading.acquire().await else {
            return Ok(None);
        };
        if let Some(missing) = length.checked_sub(body.len()) {
            let mut rest = here.take(missing as u64);
            let read = timeout(self.patience, rest.read_to_end(&mut body)).await;
            let read = read.map_err(|_| self.refused(SLOW))?;
            if read.is_err() || body.len() < length {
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
        question::rewrite(body, &self.model.name).map_err(|no| match no {
            No::OtherModel(other) => Refusal::OtherModel {
                other: is_plain(&other).then_some(other),
                model: self.model.name.clone(),
            },
            No::Because(why) => self.refused(&why),
        })
    }

    fn refused(&self, why: &str) -> Refusal {
        Refusal::Question {
            model: self.model.name.clone(),
            why: why.into(),
        }
    }
}

/// Until the server has said everything, says nothing for long, or the program goes away.
/// If the program sends something more, that is the end as well, and `true`.
///
/// A program that only closes its sending side counts as gone, though HTTP allows that.
/// Ollama takes it the same way, and else a model could go on for nobody.
async fn hand_back(here: &mut TcpStream, there: &mut TcpStream, quiet: Duration) -> bool {
    let _ = here.set_nodelay(true);
    let last = Last::new();
    let (mut from_here, mut to_here) = here.split();
    let mut more = [0];
    tokio::select! {
        () = one_way(there, &mut to_here, &last) => false,
        read = from_here.read(&mut more) => read.is_ok_and(|count| count > 0),
        () = last.quiet(quiet) => false,
    }
}
