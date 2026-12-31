//! Takes the connections of one sandbox and decides which ones go on.
//!
//! Each step has a proxy of its own, on a thread of its own, so none holds up the
//! engine or another step. It ends with its step.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Semaphore, oneshot};
use tokio::time::{Instant, sleep, sleep_until, timeout, timeout_at};
use zeroize::Zeroizing;

use super::hello::{self, Hello};
use super::model::WayToModel;
use super::outside::{Outside, connect};
use super::places::Places;
use super::request::{Refusal, target};
use super::{Network, Refusals};

pub(super) const THREAD: &str = "way out";
/// How long a request may be, in bytes.
const MOST_HEAD: usize = 8 * 1024;
/// How long a program may take for its request, and then for its first message.
pub(super) const PATIENCE: Duration = Duration::from_secs(10);
/// How long a connection may say nothing. An answer of an AI can take its time.
pub(super) const QUIET: Duration = Duration::from_secs(15 * 60);
/// Before the next try if the system has no room for another connection.
const PAUSE: Duration = Duration::from_millis(100);
const PIECE: usize = 16 * 1024;

/// What a proxy works with.
#[derive(Clone)]
pub(super) struct Rules {
    pub network: Network,
    pub outside: Arc<dyn Outside>,
    pub refusals: Refusals,
    pub patience: Duration,
    /// How long a connection may say nothing.
    pub quiet: Duration,
    /// The places for connections that all steps share.
    pub shared: Arc<Semaphore>,
    /// What a request has to have as `Proxy-Authorization`, if others can reach the
    /// proxy too.
    pub login: Option<ProxySecret>,
}

/// What only the programs of one step know. It has no `Debug`, so that it can't be printed by
/// accident, and its memory is wiped in the end.
#[derive(Clone)]
pub(super) struct ProxySecret(pub Zeroizing<String>);

impl ProxySecret {
    pub fn text(&self) -> &str {
        &self.0
    }
}

/// The sockets that listen in the sandbox.
pub(super) struct Listeners {
    pub proxy: TcpListener,
    /// For the port of this computer.
    pub local: Option<TcpListener>,
    /// For the port of the local model.
    pub model: Option<TcpListener>,
    /// Only taken as long as the proxy runs, so that nobody else listens there.
    pub held: Option<TcpListener>,
}

/// Runs a proxy until the other side of `ended` is gone.
pub(super) fn start(
    listeners: Listeners,
    rules: Rules,
    ended: oneshot::Receiver<()>,
) -> io::Result<()> {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_io().enable_time().build()?;
    let Listeners {
        proxy,
        local,
        model,
        held,
    } = listeners;
    let context = runtime.enter();
    let proxy = listener(proxy)?;
    let local = local.map(listener).transpose()?;
    let model = model.map(listener).transpose()?;
    drop(context);
    thread::Builder::new().name(THREAD.into()).spawn(move || {
        let _held = held;
        runtime.block_on(async {
            let places = Places::new(&rules.shared);
            if let (Some(local), Some(port)) = (local, rules.network.local_port) {
                let rules = rules.clone();
                tokio::spawn(serve(local, places.clone(), move |stream| {
                    to_port(stream, port, rules.clone())
                }));
            }
            if let (Some(listener), Some(model)) = (model, rules.network.model.clone()) {
                let way = Arc::new(WayToModel::new(model, &rules));
                tokio::spawn(serve(listener, places.clone(), move |stream| {
                    Arc::clone(&way).answer(stream)
                }));
            }
            let answer = move |stream| to_host(stream, rules.clone());
            tokio::spawn(serve(proxy, places, answer));
            let _ = ended.await;
        });
        // Drops all that goes on.
        runtime.shutdown_background();
    })?;
    Ok(())
}

fn listener(listener: TcpListener) -> io::Result<tokio::net::TcpListener> {
    listener.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(listener)
}

async fn serve<F: Future<Output = ()> + Send + 'static>(
    listener: tokio::net::TcpListener,
    places: Places,
    answer: impl Fn(TcpStream) -> F,
) {
    while let Some(place) = places.next().await {
        match listener.accept().await {
            Ok((stream, _)) => {
                let answered = answer(stream);
                tokio::spawn(async move {
                    answered.await;
                    drop(place);
                });
            }
            Err(_) => sleep(PAUSE).await,
        }
    }
}

async fn to_host(mut stream: TcpStream, rules: Rules) {
    let Ok((head, rest)) = read_head(&mut stream, rules.patience).await else {
        return;
    };
    if !rules.login.as_ref().is_none_or(|login| knows(&head, login)) {
        // Whoever that is, it says nothing about the agent, so nothing is noted.
        return ask_for_login(&mut stream).await;
    }
    let host = target(&head, &rules.network.hosts);
    let connected = match host {
        Ok(host) => connect(&rules.outside, &host)
            .await
            .map(|there| (host, there)),
        Err(refusal) => Err(refusal),
    };
    match connected {
        Ok((host, mut there)) => {
            let done = go_on(&mut stream, &mut there, rest, host, &rules).await;
            // Before the connections are closed. The program can end right after that,
            // and then nobody would ask for the reason any more.
            if let Err(refusal) = done {
                rules.refusals.add(&refusal.to_string());
            }
        }
        Err(refusal) => refuse(&mut stream, &refusal, &rules.refusals).await,
    }
}

/// Whether the request has this login and no other one.
fn knows(head: &[u8], login: &ProxySecret) -> bool {
    const NAME: &[u8] = b"proxy-authorization";
    let lines = head.split(|byte| *byte == b'\n');
    let mut given = lines.filter_map(|line| {
        let colon = line.iter().position(|byte| *byte == b':')?;
        let (name, value) = line.split_at(colon);
        let is_it = name.eq_ignore_ascii_case(NAME);
        is_it.then(|| value[1..].trim_ascii())
    });
    let right = login.text().as_bytes();
    given.next().is_some_and(|one| is_same(one, right)) && given.next().is_none()
}

/// Takes the same time wherever the first difference is, so that nobody can guess the
/// login piece by piece.
fn is_same(one: &[u8], other: &[u8]) -> bool {
    let differences = one.iter().zip(other).map(|(one, other)| one ^ other);
    one.len() == other.len() && differences.fold(0, |all, bits| all | bits) == 0
}

/// Some programs only send the login when they are asked for it.
async fn ask_for_login(stream: &mut TcpStream) {
    const ANSWER: &[u8] = b"HTTP/1.1 407 Proxy Authentication Required\r\n\
        Proxy-Authenticate: Basic realm=\"cruisectl\"\r\n\
        Content-Length: 0\r\nConnection: close\r\n\r\n";
    let _ = timeout(PATIENCE, async {
        stream.write_all(ANSWER).await?;
        stream.shutdown().await
    })
    .await;
}

/// Why there is no request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoHead {
    /// The program ended the connection, or said nothing at all.
    Nothing,
    TooLong,
    TooSlow,
}

/// The request, and what came after it already.
pub(super) async fn read_head(
    stream: &mut TcpStream,
    patience: Duration,
) -> Result<(Vec<u8>, Vec<u8>), NoHead> {
    const END: &[u8] = b"\r\n\r\n";
    let deadline = Instant::now() + patience;
    let mut head = Vec::new();
    loop {
        let end = head.windows(END.len()).position(|part| part == END);
        if let Some(end) = end {
            let rest = head.split_off(end + END.len());
            return Ok((head, rest));
        }
        if head.len() > MOST_HEAD {
            return Err(NoHead::TooLong);
        }
        match timeout_at(deadline, stream.read_buf(&mut head)).await {
            Ok(Ok(1..)) => {}
            Err(_) if !head.is_empty() => return Err(NoHead::TooSlow),
            _ => return Err(NoHead::Nothing),
        }
    }
}

/// Says why, since many programs show it.
pub(super) async fn refuse(stream: &mut TcpStream, refusal: &Refusal, refusals: &Refusals) {
    refusals.add(&refusal.to_string());
    let text = format!("cruisectl: {refusal}.\n");
    let answer = format!(
        "HTTP/1.1 403 {refusal}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = timeout(PATIENCE, async {
        stream.write_all(answer.as_bytes()).await?;
        stream.shutdown().await
    })
    .await;
}

/// Checks the first messages, and then hands on everything.
async fn go_on(
    here: &mut TcpStream,
    there: &mut TcpStream,
    mut first: Vec<u8>,
    host: String,
    rules: &Rules,
) -> Result<(), Refusal> {
    let patience = rules.patience;
    let deadline = Instant::now() + patience;
    let answer = here.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
    if !timeout_at(deadline, answer)
        .await
        .is_ok_and(|done| done.is_ok())
    {
        return Ok(());
    }
    let Some(size) = read_hello(here, &mut first, &host, deadline).await? else {
        return Ok(());
    };
    // What came too early has to wait until the server has said whether that counts.
    let rest = first.split_off(size);
    let begun = timeout(patience, async {
        there.write_all(&first).await?;
        let mut answer = Vec::new();
        let asks_again = loop {
            if there.read_buf(&mut answer).await? == 0 {
                break false;
            }
            if let Some(asks_again) = hello::asks_again(&answer) {
                break asks_again;
            }
        };
        here.write_all(&answer).await?;
        io::Result::Ok(asks_again)
    });
    let asks_again = match begun.await {
        Ok(Ok(asks_again)) => asks_again,
        Ok(Err(_)) => return Ok(()),
        Err(_) => return Err(Refusal::NoAnswer(host)),
    };
    let begin = Begin {
        rest,
        host: asks_again.then_some(host),
        patience,
    };
    both_ways(here, there, Some(begin), rules.quiet).await
}

/// What the program sends after its first message.
struct Begin {
    /// What it has sent already.
    rest: Vec<u8>,
    /// If the server wants another first message, the host that it has to name.
    host: Option<String>,
    patience: Duration,
}

impl Begin {
    /// Hands it on, and checks a second first message. Whether all goes on.
    async fn pass(
        mut self,
        here: &mut (impl AsyncRead + Unpin),
        there: &mut (impl AsyncWrite + Unpin),
    ) -> Result<bool, Refusal> {
        let deadline = Instant::now() + self.patience;
        if let Some(host) = self.host {
            loop {
                while let Some(size) = hello::passes(&self.rest) {
                    let after = self.rest.split_off(size);
                    if !send(there, &self.rest, deadline).await {
                        return Ok(false);
                    }
                    self.rest = after;
                }
                if !self.rest.is_empty() && !hello::may_pass(&self.rest) {
                    break;
                }
                if !more(here, &mut self.rest, deadline).await {
                    return Ok(false);
                }
            }
            let second = read_hello(here, &mut self.rest, &host, deadline).await?;
            if second.is_none() {
                return Ok(false);
            }
        }
        Ok(send(there, &self.rest, deadline).await)
    }
}

/// Reads until the first message is complete, and says how long it is. `None` if the
/// program ends without a word or takes too long.
async fn read_hello(
    here: &mut (impl AsyncRead + Unpin),
    bytes: &mut Vec<u8>,
    host: &str,
    deadline: Instant,
) -> Result<Option<usize>, Refusal> {
    loop {
        match hello::read(bytes, host) {
            Hello::Right(size) => return Ok(Some(size)),
            Hello::More if bytes.len() < hello::MOST => {}
            _ => return Err(Refusal::OtherName(host.into())),
        }
        if !more(here, bytes, deadline).await {
            return Ok(None);
        }
    }
}

async fn more(here: &mut (impl AsyncRead + Unpin), bytes: &mut Vec<u8>, deadline: Instant) -> bool {
    let read = timeout_at(deadline, here.read_buf(bytes)).await;
    read.is_ok_and(|read| read.is_ok_and(|count| count > 0))
}

async fn send(there: &mut (impl AsyncWrite + Unpin), bytes: &[u8], deadline: Instant) -> bool {
    let sent = timeout_at(deadline, there.write_all(bytes)).await;
    sent.is_ok_and(|sent| sent.is_ok())
}

async fn to_port(mut here: TcpStream, port: u16, rules: Rules) {
    let places: [SocketAddr; 2] = [
        (Ipv4Addr::LOCALHOST, port).into(),
        (Ipv6Addr::LOCALHOST, port).into(),
    ];
    let there = timeout(PATIENCE, TcpStream::connect(&places[..])).await;
    match there {
        Ok(Ok(mut there)) => {
            // Without a beginning nothing is refused.
            let _ = both_ways(&mut here, &mut there, None, rules.quiet).await;
        }
        _ => rules.refusals.add(&Refusal::NoLocalPort(port).to_string()),
    }
}

/// Until both sides have said everything, or nobody has said something for long. What
/// the server says goes on while the beginning is checked, since both could wait for
/// each other otherwise.
async fn both_ways(
    here: &mut TcpStream,
    there: &mut TcpStream,
    begin: Option<Begin>,
    quiet: Duration,
) -> Result<(), Refusal> {
    let _ = (here.set_nodelay(true), there.set_nodelay(true));
    let (mut from_here, mut to_here) = here.split();
    let (mut from_there, mut to_there) = there.split();
    let last = Last::new();
    let up = async {
        let goes_on = match begin {
            Some(begin) => begin.pass(&mut from_here, &mut to_there).await?,
            None => true,
        };
        if goes_on {
            one_way(&mut from_here, &mut to_there, &last).await;
        } else {
            let _ = to_there.shutdown().await;
        }
        Ok(())
    };
    let down = async {
        one_way(&mut from_there, &mut to_here, &last).await;
        Ok(())
    };
    tokio::select! {
        done = async { tokio::try_join!(up, down) } => done.map(|_| ()),
        () = last.quiet(quiet) => Ok(()),
    }
}

/// When somebody said something last.
pub(super) struct Last(Mutex<Instant>);

impl Last {
    pub fn new() -> Self {
        Self(Instant::now().into())
    }

    fn is_now(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    /// Waits until nobody has said something for so long.
    pub async fn quiet(&self, quiet: Duration) {
        loop {
            let last = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if last.elapsed() >= quiet {
                return;
            }
            sleep_until(last + quiet).await;
        }
    }
}

pub(super) async fn one_way(
    from: &mut (impl AsyncRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
    last: &Last,
) {
    let mut piece = vec![0; PIECE];
    while let Ok(count @ 1..) = from.read(&mut piece).await {
        last.is_now();
        if to.write_all(&piece[..count]).await.is_err() {
            break;
        }
        last.is_now();
    }
    let _ = to.shutdown().await;
}
