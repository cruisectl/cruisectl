//! Sends requests to any service.

use std::error::Error;
use std::time::Duration;

use tokio::time::timeout;

use reqwest::header::HeaderMap;
use reqwest::{ClientBuilder, Request, redirect, retry};

use super::login::Login;
use crate::host_names::{self, Lookup, NOT_PUBLIC, Names, PublicNames};
use crate::ports::PortError;

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
/// For one request, from connecting to the last byte of the answer.
pub(crate) const REQUEST_LIMIT: Duration = Duration::from_secs(20);
const LARGEST_ANSWER: usize = 32 * 1024 * 1024;
/// For an answer that goes on while the service works.
const LONG_REQUEST_LIMIT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// In bytes, for one line of such an answer.
const LARGEST_LINE: usize = 64 * 1024;

#[derive(Clone)]
pub(crate) struct Web {
    http: reqwest::Client,
    scheme: &'static str,
}

pub(crate) struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

impl AsRef<Self> for Reply {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// Why there is no usable answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Offline,
    UnknownSite,
    Proxy,
    Certificate,
    TooLate,
    Lost,
    TooLarge,
    /// The name leads into a network that isn't public.
    NotPublic,
}

impl Web {
    pub fn new() -> Result<Self, PortError> {
        Self::of(only_https(host_names::system))
    }

    /// For a service whose answers are long enough to be packed on their way.
    /// Their limit counts for the unpacked size.
    pub fn unpacking() -> Result<Self, PortError> {
        Self::of(only_https(host_names::system).gzip(true))
    }

    /// For addresses that somebody else chose. They can't lead into the network of
    /// the user, unless a proxy looks up the names.
    pub fn to_strangers() -> Result<Self, PortError> {
        Self::of(for_strangers(host_names::system).gzip(true))
    }

    /// Only for addresses of this computer, which have no encryption. No proxy hears of
    /// what is asked there.
    pub fn to_this_computer() -> Result<Self, PortError> {
        let web = Self::of(for_this_computer(limited(host_names::system)))?;
        Ok(Self {
            scheme: "http",
            ..web
        })
    }

    fn of(http: ClientBuilder) -> Result<Self, PortError> {
        // With rustls, only missing root certificates can make this fail.
        let http = http.build().map_err(|_| {
            PortError::Refused(
                "Could not find the root certificates of this computer. \
                 Install the package ca-certificates and try again."
                    .into(),
            )
        })?;
        Ok(Self {
            http,
            scheme: "https",
        })
    }

    /// The real client, but with names and a proxy from the test.
    #[cfg(test)]
    pub fn real(names: Lookup, proxy: Option<reqwest::Proxy>) -> Self {
        let http = only_https(names).no_proxy();
        let http = proxy.into_iter().fold(http, ClientBuilder::proxy);
        Self {
            http: http.build().expect("should build"),
            scheme: "https",
        }
    }

    /// The same as [`Web::to_strangers`], with names from the test.
    #[cfg(test)]
    pub fn real_to_strangers(names: Lookup) -> Self {
        let http = for_strangers(names).no_proxy();
        Self {
            http: http.build().expect("should build"),
            scheme: "https",
        }
    }

    /// The same as [`Web::to_this_computer`], although there is a proxy.
    #[cfg(test)]
    pub fn real_to_this_computer(proxy: reqwest::Proxy) -> Self {
        let http = for_this_computer(limited(host_names::system).proxy(proxy));
        Self {
            http: http.build().expect("should build"),
            scheme: "http",
        }
    }

    /// Sends everything to the fake server, whatever the host is.
    #[cfg(test)]
    pub fn to_fake<S: super::fake::Service>(fake: &super::fake::Fake<S>) -> Self {
        Self::over_socket(limited(host_names::system), fake)
    }

    /// The same as [`Web::unpacking`].
    #[cfg(test)]
    pub fn unpacking_to_fake<S: super::fake::Service>(fake: &super::fake::Fake<S>) -> Self {
        Self::over_socket(limited(host_names::system).gzip(true), fake)
    }

    #[cfg(test)]
    fn over_socket<S: super::fake::Service>(
        http: ClientBuilder,
        fake: &super::fake::Fake<S>,
    ) -> Self {
        let http = http.unix_socket(fake.socket()).build();
        Self {
            http: http.expect("should build"),
            scheme: "http",
        }
    }

    /// How addresses begin that this can reach.
    pub fn scheme(&self) -> &'static str {
        self.scheme
    }

    /// Sends a request without a login, even if it has one.
    pub fn send(&self, mut request: Request) -> impl Future<Output = Result<Reply, Failure>> {
        Login::put(None, &mut request);
        self.exchange(request)
    }

    /// Sends a request with this login. If the address belongs to another
    /// scheme, host or port than the login, it goes there without one.
    pub fn send_as(
        &self,
        login: &Login,
        mut request: Request,
    ) -> impl Future<Output = Result<Reply, Failure>> {
        Login::put(Some(login), &mut request);
        self.exchange(request)
    }

    /// Hands on each line of an answer that can go on for hours, such as about a download.
    /// It fails if nothing comes for `quiet`. The status of the answer isn't looked at.
    pub async fn lines(
        &self,
        mut request: Request,
        quiet: Duration,
        mut each: impl FnMut(&[u8]),
    ) -> Result<(), Failure> {
        Login::put(None, &mut request);
        *request.timeout_mut() = Some(LONG_REQUEST_LIMIT);
        let too_late = |_| Failure::TooLate;
        let response = timeout(quiet, self.http.execute(request)).await;
        let mut response = response.map_err(too_late)?.map_err(|e| why(&e))?;
        let mut line = Vec::new();
        loop {
            let chunk = timeout(quiet, response.chunk()).await;
            let Some(chunk) = chunk.map_err(too_late)?.map_err(|e| why(&e))? else {
                break;
            };
            for part in chunk.split_inclusive(|byte| *byte == b'\n') {
                let (part, is_whole) = match part.strip_suffix(b"\n") {
                    Some(part) => (part, true),
                    None => (part, false),
                };
                if line.len() + part.len() > LARGEST_LINE {
                    return Err(Failure::TooLarge);
                }
                line.extend_from_slice(part);
                if is_whole {
                    each(&line);
                    line.clear();
                }
            }
        }
        // The last one may have no end.
        if !line.is_empty() {
            each(&line);
        }
        Ok(())
    }

    async fn exchange(&self, request: Request) -> Result<Reply, Failure> {
        let mut response = self.http.execute(request).await.map_err(|e| why(&e))?;
        let mut body = Vec::new();
        let announced = response.content_length().unwrap_or(0);
        if announced > LARGEST_ANSWER as u64 {
            return Err(Failure::TooLarge);
        }
        while let Some(chunk) = response.chunk().await.map_err(|e| why(&e))? {
            if body.len() + chunk.len() > LARGEST_ANSWER {
                return Err(Failure::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Reply {
            status: response.status().as_u16(),
            headers: std::mem::take(response.headers_mut()),
            body,
        })
    }
}

fn only_https(lookup: Lookup) -> ClientBuilder {
    limited(lookup).https_only(true)
}

fn for_strangers(lookup: Lookup) -> ClientBuilder {
    only_https(lookup).dns_resolver(PublicNames(lookup))
}

fn for_this_computer(http: ClientBuilder) -> ClientBuilder {
    // Also not one that the variables of the user name.
    http.no_proxy()
}

fn limited(lookup: Lookup) -> ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!("cruisectl/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT_LIMIT)
        .timeout(REQUEST_LIMIT)
        .dns_resolver(Names(lookup))
        // Otherwise every client unpacks once one of them can.
        .gzip(false)
        // A redirect could lead the login to another host.
        .redirect(redirect::Policy::none())
        // Only we know what may be sent twice.
        .retry(retry::never())
}

fn why(error: &reqwest::Error) -> Failure {
    if let Some(failure) = from_words(&causes(error)) {
        failure
    } else if error.is_connect() {
        Failure::Offline
    } else if error.is_timeout() {
        Failure::TooLate
    } else {
        Failure::Lost
    }
}

/// These errors have no public types, so only their words tell them apart. If
/// the words ever change, the user reads "You're offline." instead.
pub(crate) fn from_words(causes: &str) -> Option<Failure> {
    let mentions = |words: &str| causes.contains(words);
    if mentions("invalid peer certificate") {
        Some(Failure::Certificate)
    } else if mentions("tunnel error") || mentions("error connecting to socks proxy") {
        // Without a network, the proxy can't be reached either.
        let is_reached = !mentions("failed to create underlying connection");
        is_reached.then_some(Failure::Proxy)
    } else if mentions(NOT_PUBLIC) {
        Some(Failure::NotPublic)
    } else if mentions("dns error") || mentions("error resolving for socks proxy") {
        is_unknown_name(causes).then_some(Failure::UnknownSite)
    } else {
        None
    }
}

/// The words of glibc, for a name without a host and for one without an
/// address, and those of musl. Without a network it says something else.
fn is_unknown_name(causes: &str) -> bool {
    [
        "Name or service not known",
        "No address associated",
        "Name does not resolve",
    ]
    .iter()
    .any(|text| causes.contains(text))
}

pub(crate) fn causes(error: &(dyn Error + 'static)) -> String {
    let mut causes = error.to_string();
    let mut next = error.source();
    while let Some(cause) = next {
        causes = format!("{causes}\n{cause}");
        next = cause.source();
    }
    causes
}
