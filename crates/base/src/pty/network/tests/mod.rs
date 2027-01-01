mod direct;
mod model;
mod proxy;
mod sandbox;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub(crate) use super::made_up::{HOST, KeptPort, MadeUp, PUBLIC, ask, echo};

use super::hello::made_up::hello;
use super::*;

const LONG: Duration = Duration::from_secs(30);

/// Whether a proxy still runs in this process.
fn is_a_proxy_there() -> bool {
    let threads = std::fs::read_dir("/proc/self/task").expect("Linux");
    let name = |thread: std::fs::DirEntry| std::fs::read_to_string(thread.path().join("comm"));
    let mut names = threads.flatten().filter_map(|thread| name(thread).ok());
    names.any(|name| name.trim() == super::proxy::THREAD)
}

async fn read_all(stream: &mut (impl tokio::io::AsyncRead + Unpin)) -> String {
    let mut text = Vec::new();
    let reading = tokio::time::timeout(LONG, stream.read_to_end(&mut text));
    // A connection can also be cut off.
    let _ = reading.await.expect("should end");
    String::from_utf8_lossy(&text).into_owned()
}

#[test]
fn only_names_on_the_internet_are_hosts() {
    let long = format!("{}.example", "a".repeat(64));
    for good in ["example.com", "a-b.c1.example", "xn--bcher-kva.example"] {
        assert!(is_host(good), "{good}");
    }
    for bad in [
        "",
        "localhost",
        "example.com.",
        ".example.com",
        "a..b",
        "*.example.com",
        "127.0.0.1",
        "0x7f.1",
        "::1",
        "Example.com",
        "a b.com",
        "-a.com",
        "a-.com",
        "a_b.com",
        "bücher.example",
        "example.com:443",
        "https://example.com",
        &long,
    ] {
        assert!(!is_host(bad), "{bad}");
    }
}

#[test]
fn many_refusals_do_not_fill_the_memory() {
    let refusals = Refusals::default();
    for number in 0..1000 {
        refusals.add(&format!("host {}", number / 2));
    }
    let all = refusals.all();
    assert_eq!((all.len(), all[1].as_str()), (MOST_REFUSALS, "host 1"));
}
