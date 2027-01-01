//! Brings the listening sockets out of the sandbox, before anything else starts in
//! there.
//!
//! Only somebody inside can make them, since the sandbox has a network of its own.
//! So this program starts itself in there for a moment. It gets one socket, sends
//! the listening ones through it, and ends. What starts afterwards gets nothing of
//! this.

use std::ffi::OsString;
use std::io::{self, ErrorKind, PipeReader, PipeWriter, pipe};
use std::net::{Ipv4Addr, TcpListener};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;

use rustix::net::RecvFlags;
use tokio::sync::oneshot;

use super::outside::Outside;
use super::proxy::{self, Listeners, Rules};
use super::{Network, PROXY_PORT, Refusals, places};
use crate::pty::hand_over::{receive, send};

/// How the sandbox starts this program. It is open there as file 7.
const HELPER: [&str; 2] = ["/proc/self/fd/7", "open-network"];

/// Everything that is needed until the program starts.
pub(in crate::pty) struct WayOut {
    rules: Rules,
    ours: UnixStream,
    theirs: Option<OwnedFd>,
    /// The end from which the program reads, unless it has a terminal. The sandbox
    /// opens it by its path, so it has to stay open until then.
    input: Option<PipeReader>,
    writer: Option<PipeWriter>,
    ended: oneshot::Receiver<()>,
}

/// The way is open as long as this is there.
pub(in crate::pty) struct Open {
    pub(super) _end: oneshot::Sender<()>,
    pub(super) refusals: Refusals,
}

impl Open {
    pub fn refusals(&self) -> Refusals {
        self.refusals.clone()
    }
}

impl WayOut {
    /// `None` if nothing may be reached.
    pub fn new(
        network: Network,
        outside: Arc<dyn Outside>,
        has_terminal: bool,
    ) -> io::Result<Option<(Self, Open)>> {
        if network.is_closed() {
            return Ok(None);
        }
        if !network.is_clear() {
            let why = "the way to the local model isn't clear";
            return Err(io::Error::new(ErrorKind::InvalidInput, why));
        }
        let (ours, theirs) = UnixStream::pair()?;
        let (input, writer) = if has_terminal {
            (None, None)
        } else {
            let (reader, writer) = pipe()?;
            (Some(reader), Some(writer))
        };
        let (end, ended) = oneshot::channel();
        let refusals = Refusals::default();
        let open = Open {
            _end: end,
            refusals: refusals.clone(),
        };
        let rules = Rules {
            network,
            outside,
            refusals,
            patience: proxy::PATIENCE,
            quiet: proxy::QUIET,
            shared: places::shared(),
            // Nobody outside the sandbox can reach the proxy.
            login: None,
        };
        let way = Self {
            rules,
            ours,
            theirs: Some(theirs.into()),
            input,
            writer,
            ended,
        };
        Ok(Some((way, open)))
    }

    /// What the program has to get as its standard input. A socket can't be opened
    /// by its path, so it takes this way into the sandbox.
    pub fn socket(&mut self) -> io::Result<OwnedFd> {
        let is_gone = || io::Error::other("the socket is gone");
        self.theirs.take().ok_or_else(is_gone)
    }

    /// Leads to the real standard input of the program, unless it has a terminal.
    pub fn writer(&mut self) -> Option<PipeWriter> {
        self.writer.take()
    }

    /// Where the sandbox opens the real standard input. `-` is the terminal.
    pub fn input(&self) -> PathBuf {
        let path = |input: &PipeReader| {
            format!("/proc/{}/fd/{}", std::process::id(), input.as_raw_fd()).into()
        };
        self.input.as_ref().map_or_else(|| "-".into(), path)
    }

    /// The command that makes the sockets.
    pub fn command(&self) -> Vec<OsString> {
        let ports = self.ports().map(|port| port.to_string().into());
        let mut command = HELPER.map(OsString::from).to_vec();
        #[cfg(any(test, feature = "testing"))]
        if crate::pty::played_helper::is_needed() {
            command = crate::pty::played_helper::network();
        }
        command.extend(ports);
        command
    }

    fn ports(&self) -> impl Iterator<Item = u16> {
        let Network {
            local_port, model, ..
        } = &self.rules.network;
        let model = model.as_ref().map(|model| model.port);
        [PROXY_PORT].into_iter().chain(*local_port).chain(model)
    }

    /// Takes the sockets once the sandbox says that it is ready, and lets the proxy
    /// listen.
    pub fn open(self) -> io::Result<()> {
        // They are there already, so this doesn't wait.
        let sockets = receive(&self.ours, RecvFlags::DONTWAIT)?;
        let sockets = sockets.map(|(_, sockets)| sockets).unwrap_or_default();
        let mut sockets = sockets.into_iter().map(TcpListener::from);
        let missing = || io::Error::from(ErrorKind::InvalidData);
        let proxy = sockets.next().ok_or_else(missing)?;
        // In the order of `ports`.
        let Network {
            local_port, model, ..
        } = &self.rules.network;
        let local = local_port.map(|_| sockets.next().ok_or_else(missing));
        let model = model.as_ref().map(|_| sockets.next().ok_or_else(missing));
        let listeners = Listeners {
            proxy,
            local: local.transpose()?,
            model: model.transpose()?,
            held: None,
        };
        if sockets.next().is_some() {
            return Err(missing());
        }
        proxy::start(listeners, self.rules, self.ended)
    }
}

/// What this program does in the sandbox: it listens at each of these ports, and
/// sends the sockets through its standard input.
pub fn open_network(ports: &[u16]) -> io::Result<()> {
    let sockets = ports.iter();
    let sockets = sockets.map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, *port)));
    let sockets = sockets.collect::<io::Result<Vec<_>>>()?;
    let sockets: Vec<_> = sockets.iter().map(AsFd::as_fd).collect();
    send(&io::stdin(), b'\n', &sockets)
}
