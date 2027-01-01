//! A server for tests that any service can fill. It listens on a socket in a
//! temp folder, and every host leads to it, so no test can reach a real one.

pub mod real;

use std::collections::{BTreeSet, HashMap, VecDeque};
#[cfg(test)]
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::Url;
use serde_json::Value;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep};
#[cfg(test)]
use tracing::{Level, instrument::WithSubscriber};

/// What the server says to one request.
#[derive(Clone)]
pub struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    delay: Duration,
    ending: Ending,
}

#[derive(Clone, Copy, PartialEq)]
enum Ending {
    Complete,
    /// The end of the connection marks the end of the body.
    WithoutLength,
    /// The connection drops in the middle of the body.
    Cut,
    /// The connection drops before the answer.
    Lost,
}

impl Seen {
    /// Where the login went, and what it was, such as `host alex@example.com:token`.
    pub fn login(&self) -> String {
        let header = self.headers.get("authorization").map_or("", |x| x);
        let login = header.strip_prefix("Basic ").unwrap_or_default();
        let login = BASE64_STANDARD.decode(login).expect("Base64");
        let host = self.url.host_str().unwrap_or_default();
        format!("{host} {}", String::from_utf8_lossy(&login))
    }

    /// The token that came with the request.
    pub fn bearer(&self) -> Option<&str> {
        self.headers.get("authorization")?.strip_prefix("Bearer ")
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("JSON")
    }

    /// The name of the question or change in GraphQL.
    pub fn operation(&self) -> Option<String> {
        let body = self.json();
        let name = body["query"].as_str()?.split_whitespace().nth(1)?;
        Some(name.split(['(', '{']).next()?.to_string())
    }
}

impl Reply {
    pub fn text(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            delay: Duration::ZERO,
            ending: Ending::Complete,
        }
    }

    pub fn json(status: u16, body: &Value) -> Self {
        Self::text(status, body.to_string()).header("Content-Type", "application/json")
    }

    /// With another body, if it has one in JSON.
    #[must_use]
    pub fn changed(mut self, change: impl Fn(&mut Value)) -> Self {
        if let Ok(mut body) = serde_json::from_slice(&self.body) {
            change(&mut body);
            self.body = body.to_string().into();
        }
        self
    }

    #[must_use]
    pub fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }

    /// The same if it has no header of this name yet.
    #[must_use]
    pub fn or_header(self, name: &'static str, value: &str) -> Self {
        if self.headers.iter().any(|(known, _)| *known == name) {
            return self;
        }
        self.header(name, value)
    }

    #[must_use]
    pub fn after(self, delay: Duration) -> Self {
        Self { delay, ..self }
    }

    #[must_use]
    pub fn without_length(self) -> Self {
        self.ending(Ending::WithoutLength)
    }

    #[must_use]
    pub fn cut(self) -> Self {
        self.ending(Ending::Cut)
    }

    #[must_use]
    pub fn lost(self) -> Self {
        self.ending(Ending::Lost)
    }

    fn ending(self, ending: Ending) -> Self {
        Self { ending, ..self }
    }

    fn head(&self) -> String {
        let mut lines = vec![format!("HTTP/1.1 {} Fake", self.status)];
        lines.extend(
            self.headers
                .iter()
                .map(|(name, value)| format!("{name}: {value}")),
        );
        // An answer without content has no length either.
        if self.ending != Ending::WithoutLength && self.status != 204 {
            lines.push(format!("Content-Length: {}", self.body.len()));
        }
        lines.join("\r\n") + "\r\n\r\n"
    }
}

/// A request that arrived.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub url: Url,
    /// By lowercase name.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub at: Instant,
}

/// What a service answers on its own.
pub trait Service: Send + 'static {
    /// Its answer if it doesn't even look at this request, such as without a
    /// login. This comes before all other answers.
    fn refuses(&mut self, _seen: &Seen) -> Option<Reply> {
        None
    }

    /// `None` if it has nothing for this request.
    fn answer(&mut self, seen: &Seen) -> Option<Reply>;

    /// What its last answer has that the real service doesn't send, see [`real`].
    fn unlike(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// How it says that there is no answer for this route.
    fn missing(route: &str) -> Reply;
}

struct State<S> {
    /// By method, host and path.
    replies: HashMap<String, VecDeque<Reply>>,
    /// Answers what `replies` leaves open.
    data: Option<S>,
    seen: Vec<Seen>,
    /// Where the answers of `data` are not like those of the real service.
    unlike: BTreeSet<String>,
    working: usize,
    most_at_once: usize,
}

impl<S: Service> State<S> {
    fn new() -> Self {
        Self {
            replies: HashMap::new(),
            data: None,
            seen: Vec::new(),
            unlike: BTreeSet::new(),
            working: 0,
            most_at_once: 0,
        }
    }

    /// The next answer for this request. The last one is given again and again.
    fn reply(&mut self, seen: &Seen) -> Reply {
        let refused = self.data.as_mut().and_then(|data| data.refuses(seen));
        if let Some(refused) = refused {
            return refused;
        }
        let host = seen.url.host_str().unwrap_or_default();
        let route = format!("{} {host}{}", seen.method, seen.url.path());
        match self.replies.get_mut(&route) {
            Some(replies) if replies.len() > 1 => replies.pop_front(),
            Some(replies) => replies.front().cloned(),
            None => {
                let data = self.data.as_mut();
                data.and_then(|data| {
                    let reply = data.answer(seen);
                    self.unlike.extend(data.unlike());
                    reply
                })
            }
        }
        .unwrap_or_else(|| S::missing(&route))
    }
}

pub struct Fake<S> {
    folder: TempDir,
    state: Arc<Mutex<State<S>>>,
    server: AbortHandle,
}

impl<S: Service> Fake<S> {
    /// Needs a Tokio runtime.
    pub fn start() -> Self {
        let folder = TempDir::new().expect("temp dir");
        let listener = UnixListener::bind(folder.path().join("server")).expect("should listen");
        let state = Arc::new(Mutex::new(State::new()));
        let shared = state.clone();
        let server = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, shared.clone()));
            }
        });
        Self {
            folder,
            state,
            server: server.abort_handle(),
        }
    }

    pub fn socket(&self) -> PathBuf {
        self.folder.path().join("server")
    }

    /// Adds an answer. Several for the same address are given one by one.
    pub fn on(&self, method: &str, host: &str, path: &str, reply: Reply) {
        let route = format!("{method} {host}{path}");
        let mut state = lock(&self.state);
        state.replies.entry(route).or_default().push_back(reply);
    }

    /// From now on, this service answers.
    pub fn hold(&self, data: S) {
        lock(&self.state).data = Some(data);
    }

    /// Changes what [`Fake::hold`] got, like someone else who uses the service.
    pub fn edit<T>(&self, change: impl FnOnce(&mut S) -> T) -> T {
        change(lock(&self.state).data.as_mut().expect("data"))
    }

    /// All requests so far, oldest first.
    pub fn seen(&self) -> Vec<Seen> {
        lock(&self.state).seen.clone()
    }

    /// The highest number of requests that were open at the same time.
    pub fn most_at_once(&self) -> usize {
        lock(&self.state).most_at_once
    }

    /// From now on, nobody can connect.
    pub fn disappear(&self) {
        self.server.abort();
        std::fs::remove_file(self.socket()).expect("should remove");
    }
}

impl<S> Drop for Fake<S> {
    fn drop(&mut self) {
        self.server.abort();
        // A test that fails already has another reason, and a second panic would hide it.
        if !std::thread::panicking() {
            let unlike = &lock(&self.state).unlike;
            assert!(unlike.is_empty(), "not like the real service: {unlike:#?}");
        }
    }
}

fn lock<S>(state: &Mutex<State<S>>) -> MutexGuard<'_, State<S>> {
    state.lock().expect("lock")
}

/// Answers the requests of one connection.
async fn serve<S: Service>(stream: UnixStream, state: Arc<Mutex<State<S>>>) {
    let mut stream = BufReader::new(stream);
    while let Some(seen) = read_request(&mut stream).await {
        let reply = {
            let mut state = lock(&state);
            let reply = state.reply(&seen);
            state.seen.push(seen);
            state.working += 1;
            state.most_at_once = state.most_at_once.max(state.working);
            reply
        };
        sleep(reply.delay).await;
        lock(&state).working -= 1;
        // The client may be gone, which is its own decision.
        if send(&mut stream, &reply).await.is_err() || reply.ending != Ending::Complete {
            return;
        }
    }
}

async fn send(stream: &mut BufReader<UnixStream>, reply: &Reply) -> std::io::Result<()> {
    let body = match reply.ending {
        Ending::Lost => return Ok(()),
        Ending::Cut => &reply.body[..reply.body.len() / 2],
        Ending::Complete | Ending::WithoutLength => &reply.body,
    };
    stream.write_all(reply.head().as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

/// `None` once the client has closed the connection.
async fn read_request(stream: &mut BufReader<UnixStream>) -> Option<Seen> {
    let first = read_line(stream).await?;
    let mut parts = first.split(' ');
    let (method, target) = (parts.next()?.to_string(), parts.next()?.to_string());
    let mut headers = HashMap::new();
    while let Some((name, value)) = read_line(stream).await?.split_once(':') {
        headers.insert(name.to_lowercase(), value.trim().to_string());
    }
    let length = headers.get("content-length");
    let mut body = vec![0; length.map_or(0, |length| length.parse().expect("a number"))];
    stream.read_exact(&mut body).await.ok()?;
    let url = format!("http://{}{target}", headers.get("host").expect("a host"));
    Some(Seen {
        method,
        url: url.parse().expect("an address"),
        headers,
        body,
        at: Instant::now(),
    })
}

async fn read_line(stream: &mut BufReader<UnixStream>) -> Option<String> {
    let mut line = String::new();
    let count = stream.read_line(&mut line).await.ok()?;
    (count > 0).then(|| line.trim_end().to_string())
}

#[cfg(test)]
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

#[cfg(test)]
impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Write::write(&mut *self.0.lock().expect("lock"), bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Everything that is logged during the work, before the engine blacks it out.
#[cfg(test)]
pub async fn log_of(work: impl Future<Output = ()>) -> String {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    work.with_subscriber(subscriber).await;
    let bytes = log.0.lock().expect("lock").clone();
    String::from_utf8(bytes).expect("text")
}
