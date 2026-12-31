//! The way out of a sandbox that shares the network of the computer, as on macOS.
//!
//! There the proxy listens on the computer itself. Every program on it can reach that, so
//! the proxy only answers those who know a password, which each step gets anew.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::outside::Outside;
use super::proxy::{self, Listeners, Rules};
use super::way_out::Open;
use super::{Network, Refusals, places, variables};
use crate::secrets::Secret;

/// Programs want a name beside the password.
const NAME: &str = "cruisectl";

pub(in crate::pty) struct Direct {
    /// The only port that the sandbox may let through.
    pub port: u16,
    pub open: Open,
    password: Secret,
}

impl Direct {
    /// Opens the way to the hosts. `None` if none may be reached.
    pub fn new(hosts: Vec<String>, outside: Arc<dyn Outside>) -> io::Result<Option<Self>> {
        if hosts.is_empty() {
            return Ok(None);
        }
        let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = proxy.local_addr()?.port();
        let password = Secret::from(Uuid::new_v4().simple().to_string());
        let login = format!("{NAME}:{}", password.expose());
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
            login: Some(login.into()),
        };
        let listeners = Listeners {
            proxy,
            local: None,
            model: None,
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
        let password = self.password.expose();
        variables(&format!("http://{NAME}:{password}@127.0.0.1:{}", self.port))
    }
}
