//! The way out of a sandbox that shares the network of the computer, as on macOS.
//!
//! There the proxy listens on the computer itself. Every program on it can reach that, so
//! the proxy only answers those who know a password, which each step gets anew.

use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rustix::io::Errno;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::outside::Outside;
use super::proxy::{self, Listeners, ProxySecret, Rules};
use super::way_out::Open;
use super::{Network, Refusals, places, variables};

/// Programs want a name beside the password.
const NAME: &str = "cruisectl";
/// How many ports are tried.
const MOST_TRIES: usize = 20;

pub(in crate::pty) struct Direct {
    /// The only port that the sandbox may let through.
    pub port: u16,
    pub open: Open,
    password: ProxySecret,
}

impl Direct {
    /// Opens the way to the hosts. `None` if none may be reached.
    pub fn new(hosts: Vec<String>, outside: Arc<dyn Outside>) -> io::Result<Option<Self>> {
        if hosts.is_empty() {
            return Ok(None);
        }
        let (proxy, held) = take_both(|| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))?;
        let port = proxy.local_addr()?.port();
        let password = ProxySecret(Uuid::new_v4().simple().to_string().into());
        let login = format!("{NAME}:{}", password.text());
        let login = format!("Basic {}", BASE64_STANDARD.encode(login));
        let refusals = Refusals::default();
        let rules = Rules {
            network: Network {
                hosts,
                ..Network::default()
            },
            outside,
            refusals: refusals.clone(),
            patience: proxy::PATIENCE,
            quiet: proxy::QUIET,
            shared: places::shared(),
            login: Some(ProxySecret(login.into())),
        };
        let listeners = Listeners {
            proxy,
            local: None,
            model: None,
            held,
        };
        let (end, ended) = oneshot::channel();
        proxy::start(listeners, rules, ended)?;
        let open = Open {
            _end: end,
            refusals,
        };
        Ok(Some(Self {
            port,
            open,
            password,
        }))
    }

    /// The variables that show programs the way to the proxy, with the password.
    pub fn variables(&self) -> Vec<(String, String)> {
        let password = self.password.text();
        variables(&format!("http://{NAME}:{password}@127.0.0.1:{}", self.port))
    }
}

/// Takes the port at both addresses of the computer. The sandbox can only open it for both,
/// so another program could listen at the second one, and be reached without the proxy.
pub(super) fn take_both(
    mut listen: impl FnMut() -> io::Result<TcpListener>,
) -> io::Result<(TcpListener, Option<TcpListener>)> {
    for _ in 0..MOST_TRIES {
        let proxy = listen()?;
        let port = proxy.local_addr()?.port();
        match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
            Ok(held) => return Ok((proxy, Some(held))),
            Err(error) if error.kind() == ErrorKind::AddrInUse => {}
            // Without IPv6, nobody can listen there.
            Err(error)
                if error.kind() == ErrorKind::AddrNotAvailable
                    || error.raw_os_error() == Some(Errno::AFNOSUPPORT.raw_os_error()) =>
            {
                return Ok((proxy, None));
            }
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AddrInUse.into())
}
