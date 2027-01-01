//! The proxy that other programs of the computer can reach too.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::process::Command;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;

use super::super::direct::{Direct, take_both};
use super::*;

const REFUSED: &str = "HTTP/1.1 407 ";

fn direct(outside: Arc<MadeUp>) -> Direct {
    let direct = Direct::new(vec![HOST.into()], outside).expect("should listen");
    direct.expect("there is a host")
}

/// Name and password, as the program finds them.
fn login(direct: &Direct) -> String {
    let all = direct.variables();
    let (_, proxy) = all
        .iter()
        .find(|(name, _)| name == "HTTPS_PROXY")
        .expect("set");
    let login = proxy
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('@'));
    login.expect("a login").0.into()
}

fn basic(login: &str) -> String {
    format!(
        "Proxy-Authorization: Basic {}\r\n",
        BASE64_STANDARD.encode(login)
    )
}

/// What comes back for a request with these lines.
async fn answer(direct: &Direct, lines: &str) -> String {
    let address = ("127.0.0.1", direct.port);
    let mut stream = TcpStream::connect(address).await.expect("connect");
    let ask = format!("CONNECT {HOST}:443 HTTP/1.1\r\n{lines}\r\n");
    let all = [ask.as_bytes(), &hello(HOST)].concat();
    stream.write_all(&all).await.expect("should send");
    let _ = stream.shutdown().await;
    read_all(&mut stream).await
}

#[tokio::test]
async fn whoever_knows_the_password_gets_through() {
    let outside = MadeUp::new(&[&[PUBLIC]], echo().await);
    let direct = direct(Arc::clone(&outside));
    let right = basic(&login(&direct));
    for lines in [
        right.clone(),
        format!("Host: a\r\n{}", right.replace("Proxy-A", "proxy-a")),
    ] {
        let answer = answer(&direct, &lines).await;
        assert!(answer.contains("welcome"), "{lines}: {answer}");
    }
    assert_eq!(outside.connected().len(), 2);
}

#[tokio::test]
async fn another_program_of_the_computer_gets_nothing() {
    let outside = MadeUp::new(&[&[PUBLIC]], echo().await);
    let direct = direct(Arc::clone(&outside));
    let right = login(&direct);
    let other = super::super::direct::Direct::new(vec![HOST.into()], outside.clone());
    let of_another = login(&other.expect("should listen").expect("there is a host"));
    assert_ne!(right, of_another);
    for lines in [
        String::new(),
        basic(&of_another),
        basic("cruisectl:"),
        basic(&right[..right.len() - 1]),
        basic(&format!("{right}0")),
        basic(&right).replace("Proxy-", ""),
        // Which one counts isn't clear.
        [basic(&of_another), basic(&right)].concat(),
        [basic(&right), basic(&of_another)].concat(),
    ] {
        let answer = answer(&direct, &lines).await;
        assert!(answer.starts_with(REFUSED), "{lines}: {answer}");
        assert!(
            answer.contains("\r\nProxy-Authenticate: Basic "),
            "{answer}"
        );
    }
    assert!(outside.connected().is_empty());
    // It isn't the agent that was refused.
    assert!(direct.open.refusals().all().is_empty());
}

/// Some programs only send the password when they are asked for it.
#[tokio::test]
async fn curl_finds_its_way_with_the_variables() {
    let outside = MadeUp::new(&[&[PUBLIC]], echo().await);
    let direct = direct(Arc::clone(&outside));
    for how in ["--proxy-basic", "--proxy-anyauth"] {
        let mut curl = Command::new("curl");
        curl.args([
            "--silent",
            "--max-time",
            "10",
            how,
            &format!("https://{HOST}/"),
        ]);
        curl.env_clear()
            .env("PATH", std::env::var_os("PATH").expect("set"));
        curl.envs(direct.variables());
        let before = outside.connected().len();
        tokio::task::spawn_blocking(move || curl.output().expect("should run"))
            .await
            .expect("no panic");
        assert_eq!(outside.connected().len(), before + 1, "{how}");
    }
}

#[test]
fn without_hosts_nobody_listens() {
    let outside = MadeUp::new(&[], ([127, 0, 0, 1], 9).into());
    assert!(Direct::new(Vec::new(), outside).expect("fine").is_none());
}

/// The sandbox opens the port for both addresses of the computer.
#[tokio::test]
async fn nobody_else_gets_the_same_port_at_the_other_address() {
    let outside = MadeUp::new(&[&[PUBLIC]], echo().await);
    let direct = direct(outside);
    let other = std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, direct.port));
    assert!(other.is_err(), "{other:?}");
}

#[test]
fn a_port_that_is_taken_at_the_other_address_is_not_used() {
    let bind = |port| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port));
    let proxies = [bind(0), bind(0)].map(|proxy| proxy.expect("a port"));
    let ports = proxies
        .each_ref()
        .map(|proxy| proxy.local_addr().expect("an address").port());
    let Ok(_other) = std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, ports[0])) else {
        // This computer has no such address.
        return;
    };
    let mut proxies = proxies.into_iter();
    let taken = take_both(|| Ok(proxies.next().expect("two are enough")));
    let (proxy, other) = taken.expect("should listen");
    assert_eq!(proxy.local_addr().expect("an address").port(), ports[1]);
    assert!(other.is_some());
}
