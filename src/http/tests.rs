//! What every service can rely on.

use std::io;
use std::net::{SocketAddr, ToSocketAddrs};
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{Method, Request, Url};
use tokio::time::timeout;

use super::address::address;
use super::fake::{Fake, Reply, Seen, Service};
use super::login::Login;
use super::outdated::Outdated;
use super::turns::{NoTurn, Turns};
use super::wait::{Next, asked, next};
use super::web::{Failure, Web};
use crate::secrets::Secret;

const HOST: &str = "api.example.com";
const TOKEN: &str = "made-up-token";

/// A service without any data.
struct Nobody;

impl Service for Nobody {
    fn answer(&mut self, _: &Seen) -> Option<Reply> {
        None
    }

    fn missing(route: &str) -> Reply {
        Reply::text(404, route)
    }
}

fn base() -> Url {
    format!("http://{HOST}").parse().expect("an address")
}

fn login() -> Login {
    Login::new(&base(), &format!("Bearer {TOKEN}")).expect("a login")
}

fn get(url: &str) -> Request {
    Request::new(Method::GET, url.parse().expect("an address"))
}

fn at(parts: &[&str]) -> Option<String> {
    address(&base(), parts, &[]).map(|url| url.path().to_string())
}

/// What a client says that it can unpack.
async fn unpacks(web: impl Fn(&Fake<Nobody>) -> Web) -> Option<String> {
    let fake = Fake::start();
    let sent = web(&fake).send(get(&format!("http://{HOST}/"))).await;
    assert!(sent.is_ok());
    fake.seen()[0].headers.get("accept-encoding").cloned()
}

/// Sends a request with a login to a server that has this answer.
async fn sent(reply: Reply) -> (super::web::Reply, Vec<Seen>) {
    let fake = Fake::<Nobody>::start();
    fake.on("GET", HOST, "/repos", reply);
    let url = address(&base(), &["repos"], &[]).expect("an address");
    let request = Request::new(Method::GET, url);
    let reply = Web::to_fake(&fake).send_as(&login(), request).await;
    let Ok(reply) = reply else {
        panic!("should get an answer");
    };
    (reply, fake.seen())
}

#[test]
fn a_part_with_a_slash_stays_one_part() {
    let branch = at(&["repos", "shop", "pay", "branches", "feat/x"]);
    assert_eq!(branch.as_deref(), Some("/repos/shop/pay/branches/feat%2Fx"));
    // Neither can a part be mistaken for one that is already encoded.
    assert_eq!(at(&["feat%2Fx"]).as_deref(), Some("/feat%252Fx"));
    assert_eq!(at(&["a?b#c"]).as_deref(), Some("/a%3Fb%23c"));
}

#[test]
fn dots_are_no_part() {
    for odd in ["", ".", "..", "%2e", ".%2E", ".\t.", "a\\b", "a\nb"] {
        assert_eq!(at(&["repos", odd, "pay"]), None, "{odd:?}");
    }
    assert_eq!(at(&["repos", "..", ".."]), None);
    // These only contain dots.
    assert_eq!(at(&["v1.2", "..x"]).as_deref(), Some("/v1.2/..x"));
    assert_eq!(at(&["../x"]).as_deref(), Some("/..%2Fx"));
}

#[test]
fn a_longest_pause_is_up_to_the_service() {
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("7200"));
    let minutes = |count: u64| Duration::from_secs(count * 60);

    for longest in [minutes(5), minutes(60)] {
        assert_eq!(asked(&headers, longest), Some(longest));
    }
    assert_eq!(asked(&headers, minutes(180)), Some(minutes(120)));
}

#[tokio::test(start_paused = true)]
async fn a_redirect_is_an_answer_and_not_followed() {
    let there = "http://elsewhere.example.com/";

    let (reply, seen) = sent(Reply::text(302, "").header("Location", there)).await;

    assert_eq!(reply.status, 302);
    assert_eq!(reply.headers["location"], there);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].url.host_str(), Some(HOST));
}

#[tokio::test(start_paused = true)]
async fn a_note_about_an_old_address_hides_the_login_of_any_service() {
    let old = Reply::text(200, "")
        .header("Deprecation", &format!("Bearer {TOKEN}"))
        .header("Sunset", &TOKEN.replace("up", "u\u{200b}p"));
    let (reply, _) = sent(old).await;
    let secrets = [Secret::new(TOKEN)];
    let outdated = Outdated::default();
    let note = || outdated.note("GitHub", &Method::GET, "/repos", &reply, &secrets);

    let text = note().expect("a note");

    assert_eq!(
        text,
        "GitHub will remove GET /repos: deprecated Bearer ***, end ***"
    );
    assert_eq!(note(), None, "once is enough");
}

#[test]
fn a_login_is_only_for_its_own_scheme_host_and_port() {
    let carries = |url: &str| {
        let mut request = get(url);
        Login::put(Some(&login()), &mut request);
        request.headers().contains_key(AUTHORIZATION)
    };

    for own in ["http://api.example.com/x", "http://API.example.com:80"] {
        assert!(carries(own), "{own}");
    }
    for foreign in [
        "https://api.example.com/x",
        "http://api.example.com:8080/x",
        "http://example.com/x",
        "http://logs.api.example.com/x",
        "http://api.example.com.example.net/x",
        "http://api.example.com@example.net/x",
    ] {
        assert!(!carries(foreign), "{foreign}");
    }
}

#[tokio::test(start_paused = true)]
async fn another_host_or_port_never_sees_a_login() {
    let fake = Fake::<Nobody>::start();
    let web = Web::to_fake(&fake);
    let by_hand = |url: &str| {
        let mut request = get(url);
        let value = HeaderValue::from_static("Bearer made-up-token");
        request.headers_mut().insert(AUTHORIZATION, value);
        request
    };
    let [home, port, host] = ["", ":8080", ".example.net"].map(|x| format!("http://{HOST}{x}/"));

    for url in [&port, &host] {
        let sent = web.send_as(&login(), by_hand(url)).await;
        assert!(sent.is_ok(), "{url}");
    }
    // Only a `Login` can say where it may go.
    assert!(web.send(by_hand(&home)).await.is_ok());
    assert!(web.send_as(&login(), get(&home)).await.is_ok());

    let seen = fake.seen();
    let logins = seen.iter().map(|x| x.headers.get("authorization"));
    let expected = format!("Bearer {TOKEN}");
    assert_eq!(
        logins.collect::<Vec<_>>(),
        [None, None, None, Some(&expected)]
    );
}

#[test]
fn a_request_does_not_show_its_login() {
    let mut request = get("http://api.example.com/x");

    Login::put(Some(&login()), &mut request);

    let shown = format!("{request:?} {request:#?}");
    assert!(shown.contains("authorization"), "{shown}");
    assert!(!shown.contains(TOKEN), "{shown}");
}

#[test]
fn a_pause_that_nobody_asked_for_is_up_to_the_service() {
    let minute = Duration::from_secs(60);
    let second = Duration::from_secs(1);

    assert_eq!(next(1, None, minute), Next::GiveUpFor(minute));
    assert!(matches!(next(1, None, second), Next::TryAfter(_)));
    assert_eq!(next(1, Some(minute), second), Next::GiveUpFor(minute));
}

#[tokio::test(start_paused = true)]
async fn how_long_a_turn_is_waited_for_is_up_to_the_service() {
    let seconds = Duration::from_secs;
    for (patience, is_enough) in [(15, false), (60, true)] {
        let turns = Turns::new(1, seconds(patience));
        let slow = async {
            let _turn = turns.next().await.expect("a turn");
            tokio::time::sleep(seconds(27)).await;
        };

        let ((), waited) = tokio::join!(slow, turns.next());

        assert_eq!(waited.is_ok(), is_enough, "{patience}");
        if let Err(error) = waited {
            assert_eq!(error, NoTurn::Line, "nobody asked for a pause");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_client_that_wants_it_gets_packed_answers() {
    assert_eq!(unpacks(Web::to_fake).await, None);
    let packed = unpacks(Web::unpacking_to_fake).await;
    assert_eq!(packed.as_deref(), Some("gzip"));
}

fn at_home(_: &str) -> io::Result<Vec<SocketAddr>> {
    // Nobody answers there, should this ever be asked.
    "127.9.9.9:0".to_socket_addrs().map(Iterator::collect)
}

/// Any name can lead to a computer in the user's own network.
#[tokio::test]
async fn an_address_from_outside_does_not_lead_into_the_own_network() {
    let web = Web::real_to_strangers(at_home);

    let sent = web.send(get("https://logs.example.com/")).await;

    assert_eq!(sent.err(), Some(Failure::NotPublic));
}

async fn lines_of(reply: Reply, quiet: Duration) -> (Result<(), Failure>, Vec<String>) {
    let fake = Fake::<Nobody>::start();
    fake.on("GET", HOST, "/", reply);
    let mut lines = Vec::new();
    let each = |line: &[u8]| lines.push(String::from_utf8_lossy(line).into_owned());
    let web = Web::to_fake(&fake);
    let result = web.lines(get(&format!("http://{HOST}/")), quiet, each);
    let result = result.await;
    (result, lines)
}

/// An answer to anything else has to be there within seconds.
#[tokio::test(start_paused = true)]
async fn an_answer_in_lines_may_take_hours_as_long_as_it_is_not_quiet_for_too_long() {
    let hours = |hours: u64| Duration::from_secs(hours * 60 * 60);
    let reply = || Reply::text(200, "one\ntwo\n\nthree").after(hours(2));

    let patient = lines_of(reply(), hours(3)).await;
    let hasty = lines_of(reply(), hours(1)).await;

    assert_eq!(patient.0, Ok(()));
    assert_eq!(patient.1, ["one", "two", "", "three"]);
    assert_eq!(hasty, (Err(Failure::TooLate), Vec::new()));
}

/// Such as an Ollama that hangs halfway through a download.
#[tokio::test(start_paused = true)]
async fn an_answer_that_falls_silent_in_the_middle_is_given_up() {
    let stuck = Reply::text(200, "one\ntwo\nthr").stuck();
    let patience = Duration::from_secs(3 * 60 * 60);

    let result = timeout(patience, lines_of(stuck, Duration::from_secs(60))).await;

    let (result, lines) = result.expect("it doesn't wait forever");
    assert_eq!(result, Err(Failure::TooLate));
    assert_eq!(lines, ["one"]);
}

#[tokio::test(start_paused = true)]
async fn a_line_that_never_ends_is_not_kept() {
    let quiet = Duration::from_secs(60);
    let long = |length: usize| "x".repeat(length);

    let (result, lines) = lines_of(Reply::text(200, long(100_000)), quiet).await;
    assert_eq!(result, Err(Failure::TooLarge));
    assert!(lines.is_empty());

    // Many short ones are fine.
    let many = format!("{}\n", long(1_000)).repeat(200);
    let (result, lines) = lines_of(Reply::text(200, many), quiet).await;
    assert_eq!(result, Ok(()));
    assert_eq!(lines.len(), 200);
}

/// What has come so far is known before the end.
#[tokio::test]
async fn lines_are_told_as_they_come() {
    let fake = Fake::<Nobody>::start();
    fake.on("GET", HOST, "/", Reply::text(200, "one\ntwo\nthr").cut());
    let mut lines = 0;

    let web = Web::to_fake(&fake);
    let result = web
        .lines(
            get(&format!("http://{HOST}/")),
            Duration::from_secs(60),
            |_| lines += 1,
        )
        .await;

    assert_eq!(result, Err(Failure::Lost));
    // The connection breaks off in the second line.
    assert_eq!(lines, 1);
}
