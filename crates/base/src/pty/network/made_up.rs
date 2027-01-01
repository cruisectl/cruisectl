//! What programs in the sandbox ask the network for, for tests.

mod kept_port;

use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

use super::Outside;
use super::hello::made_up::hello;
pub use kept_port::KeptPort;

/// The one listed host, and an address on the internet that nobody here uses.
pub const HOST: &str = "api.example.com";
pub const PUBLIC: &str = "192.88.98.1";

/// Asks the proxy for this host in bash, says hello to the other one, and shows what
/// comes back.
pub fn ask(host: &str, named: &str) -> String {
    let bytes = hello(named).into_iter();
    let bytes: String = bytes.map(|byte| format!("\\x{byte:02x}")).collect();
    format!(
        "exec 9<>/dev/tcp/127.0.0.1/${{HTTPS_PROXY##*:}}
         printf 'CONNECT {host}:443 HTTP/1.1\\r\\n\\r\\n{bytes}' >&9
         head -n 3 <&9 | tr -d '\\r'; exec 9<&-"
    )
}

/// Plays the internet: all names lead to these addresses, one list after the other,
/// and every address is the same server on this computer.
pub struct MadeUp {
    names: Mutex<Vec<Vec<IpAddr>>>,
    server: SocketAddr,
    pub connected: Mutex<Vec<SocketAddr>>,
    /// Those that this computer has itself.
    ours: Mutex<Vec<IpAddr>>,
}

impl MadeUp {
    /// The last list counts for all that come later.
    pub fn new(names: &[&[&str]], server: SocketAddr) -> Arc<Self> {
        let address = |text: &&str| text.parse().expect("an address");
        let names = names.iter().rev();
        let names = names.map(|list| list.iter().map(address).collect());
        Arc::new(Self {
            names: Mutex::new(names.collect()),
            server,
            connected: Mutex::default(),
            ours: Mutex::default(),
        })
    }

    /// Lets this computer have this address.
    pub fn has(&self, address: &str) {
        let address = address.parse().expect("an address");
        self.ours.lock().expect("no panic").push(address);
    }

    pub fn connected(&self) -> Vec<String> {
        let all = self.connected.lock().expect("no panic");
        all.iter().map(ToString::to_string).collect()
    }
}

#[async_trait]
impl Outside for MadeUp {
    async fn look_up(&self, _: &str) -> io::Result<Vec<IpAddr>> {
        let mut names = self.names.lock().expect("no panic");
        match names.len() {
            0 => Err(ErrorKind::NotFound.into()),
            1 => Ok(names[0].clone()),
            _ => Ok(names.pop().unwrap_or_default()),
        }
    }

    fn is_ours(&self, address: IpAddr) -> bool {
        self.ours.lock().expect("no panic").contains(&address)
    }

    async fn connect(&self, address: SocketAddr) -> io::Result<TcpStream> {
        self.connected.lock().expect("no panic").push(address);
        TcpStream::connect(self.server).await
    }
}

/// A server that sends back all that it gets, after a greeting.
pub async fn echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut read, mut write) = stream.split();
                let _ = write.write_all(b"welcome\n").await;
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    address
}
