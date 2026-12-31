//! Tokens: kept in the keyring or the environment, and never shown.

mod ending;
pub mod github;
mod hidden;
pub mod jira;
#[cfg(target_os = "macos")]
mod keychain;

use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::prelude::{BASE64_STANDARD_NO_PAD, BASE64_URL_SAFE_NO_PAD};
#[cfg(target_os = "linux")]
use keyring_core::api::CredentialStoreApi;
use keyring_core::{Entry, Error};
use serde::Serialize;
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};
#[cfg(target_os = "linux")]
use zbus_secret_service_keyring_store::Store;
use zeroize::Zeroizing;

use crate::blocking;
use crate::service::Service;
use ending::{Ended, unless_it_ends};
pub use hidden::Hidden;
#[cfg(target_os = "macos")]
use keychain::Store;

const KEYRING_NAME: &str = "cruisectl";
/// A part of something shorter could be a part of any word.
const SHORTEST_PART: usize = 8;
/// A locked keyring waits for its owner, who may not be there.
pub const KEYRING_LIMIT: Duration = Duration::from_secs(10);

/// A token. It cannot be printed or saved by accident, and its memory is wiped
/// in the end.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(token: &str) -> Self {
        Self::from(token.to_string())
    }

    /// The token itself, only for handing it to the service it belongs to.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(token: String) -> Self {
        Self(Zeroizing::new(token))
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// Why the keyring gave no answer. The cause is left out, since keyring errors
/// can carry stored data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    /// It is missing, locked or failing.
    #[error("Could not reach your keyring. Start or unlock your keyring and try again.")]
    Unreachable,
    #[error("Your keyring didn't answer in {} seconds. Unlock it and try again.", KEYRING_LIMIT.as_secs())]
    TooSlow,
}

pub trait SecretStore: Send + Sync {
    fn get(&self, service: Service) -> Result<Option<Secret>, SecretError>;
    fn set(&self, service: Service, secret: &Secret) -> Result<(), SecretError>;
    /// Returns whether there was a token to delete.
    fn delete(&self, service: Service) -> Result<bool, SecretError>;
}

/// The connection to the keyring, as long as it works: some keyrings remember for it
/// what their owner has allowed. Locked while somebody asks, so that a locked keyring
/// doesn't put several questions to its owner at once.
static KEPT: Mutex<Option<Arc<Store>>> = Mutex::new(None);

/// The system keyring, with separate entries for each profile.
pub struct Keyring {
    profile: String,
}

impl Keyring {
    pub fn new(profile: &str) -> Self {
        Self {
            profile: profile.to_string(),
        }
    }

    fn ask<T: Send + 'static>(
        &self,
        service: Service,
        repeat: Repeat,
        question: impl Fn(&Entry) -> keyring_core::Result<T> + Clone + Send + 'static,
    ) -> Result<Option<T>, SecretError> {
        let kind = match service {
            Service::Jira => "jira",
            Service::Github => "github",
        };
        let user = format!("{}/{kind}", self.profile);
        let answer = ask_over(&KEPT, Store::new, repeat, |store| {
            let (store, user, question) = (store.clone(), user.clone(), question.clone());
            unless_it_ends(move || question(&store.build(KEYRING_NAME, &user, None)?))
        });
        match answer {
            Ok(Ok(answer)) => Ok(Some(answer)),
            Ok(Err(Error::NoEntry)) => Ok(None),
            Ok(Err(_)) | Err(Ended) => Err(SecretError::Unreachable),
        }
    }
}

impl SecretStore for Keyring {
    fn get(&self, service: Service) -> Result<Option<Secret>, SecretError> {
        let token = self.ask(service, FOR_READING, Entry::get_password)?;
        Ok(token.map(Secret::from))
    }

    fn set(&self, service: Service, secret: &Secret) -> Result<(), SecretError> {
        let secret = secret.clone();
        let save = move |entry: &Entry| entry.set_password(secret.expose());
        let saved = self.ask(service, Repeat::Never, save)?;
        saved.ok_or(SecretError::Unreachable)
    }

    fn delete(&self, service: Service) -> Result<bool, SecretError> {
        let deleted = self.ask(service, Repeat::Never, Entry::delete_credential)?;
        Ok(deleted.is_some())
    }
}

/// Whether to ask again if the kept connection turns out to be dead.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Repeat {
    Once,
    /// For changes: the first try may have changed something, and a "no" to saving
    /// looks like a dead connection.
    Never,
}

/// The keychain of macOS is no connection that could be dead. Asked again after a "no",
/// it would only show its owner a second window.
const FOR_READING: Repeat = if cfg!(target_os = "macos") {
    Repeat::Never
} else {
    Repeat::Once
};

/// Asks over the kept connection, or over a new one. A connection ends with the
/// keyring, so one that failed is never kept. If the keyring ended while it was asked,
/// that is the answer: the next one could show another window.
fn ask_over<C, T>(
    kept: &Mutex<Option<C>>,
    connect: impl Fn() -> keyring_core::Result<C>,
    repeat: Repeat,
    question: impl Fn(&C) -> Result<keyring_core::Result<T>, Ended>,
) -> Result<keyring_core::Result<T>, Ended> {
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(connection) = kept.take() {
        let answer = question(&connection)?;
        if is_from_the_keyring(&answer) {
            *kept = Some(connection);
            return Ok(answer);
        }
        if repeat == Repeat::Never {
            return Ok(answer);
        }
    }
    let connection = match connect() {
        Ok(connection) => connection,
        Err(error) => return Ok(Err(error)),
    };
    let answer = question(&connection)?;
    if is_from_the_keyring(&answer) {
        *kept = Some(connection);
    }
    Ok(answer)
}

/// Such an answer is final. Asked again after a "no", the owner of a locked keyring
/// would get a second window.
fn is_from_the_keyring<T>(answer: &keyring_core::Result<T>) -> bool {
    matches!(
        answer,
        Ok(_) | Err(Error::NoEntry | Error::NoStorageAccess(_))
    )
}

/// Enough for an entry of the keyring with texts of so many bytes in all, however
/// they have to be written.
fn room(texts: usize) -> usize {
    // The longest form of a character is `\u0001`, for one byte.
    texts * 6 + 64
}

/// The buffer never grows, which would leave pieces of the token behind.
fn written(entry: &impl Serialize, room: usize) -> Zeroizing<Vec<u8>> {
    let mut text = Zeroizing::new(Vec::with_capacity(room));
    serde_json::to_writer(&mut *text, entry).expect("texts are valid JSON");
    text
}

/// One question to the keyring. It is asked only once, however many wait for the
/// answer, because a locked keyring bothers its owner each time.
pub struct Reading {
    answer: watch::Receiver<Option<Result<Option<Secret>, SecretError>>>,
    ends: Instant,
}

impl Reading {
    /// The keyring blocks, so it gets a thread of its own. Nothing waits for
    /// that at the end of the program.
    pub fn start(store: Arc<dyn SecretStore>, service: Service) -> Self {
        let (sender, answer) = watch::channel(None);
        thread::spawn(move || sender.send_replace(Some(store.get(service))));
        Self {
            answer,
            ends: Instant::now() + KEYRING_LIMIT,
        }
    }

    /// Waits for the answer, up to the limit. One that comes later still counts
    /// for those who ask then.
    pub async fn answer(&self) -> Result<Option<Secret>, SecretError> {
        let mut answer = self.answer.clone();
        let waiting = answer.wait_for(Option::is_some);
        let answer = timeout_at(self.ends, waiting).await;
        match answer.map_err(|_| SecretError::TooSlow)? {
            Ok(answer) => answer.clone().unwrap_or(Err(SecretError::Unreachable)),
            Err(_) => Err(SecretError::Unreachable),
        }
    }

    /// Whether asking again could help: this one ended without a token.
    pub fn found_nothing(&self) -> bool {
        matches!(*self.answer.borrow(), Some(Ok(None) | Err(_)))
    }
}

/// Lets the keyring save or delete something, but doesn't wait forever for it.
pub fn within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> Result<T, SecretError> + Send + 'static,
) -> Result<T, SecretError> {
    // Without an answer, nobody knows what the keyring did.
    let done = blocking::within(limit, work);
    done.unwrap_or(Err(SecretError::TooSlow))
}

/// The variable that is used when the keyring has no token.
pub fn variable(service: Service) -> &'static str {
    match service {
        Service::Jira => "CRUISECTL_JIRA_TOKEN",
        Service::Github => "CRUISECTL_GITHUB_TOKEN",
    }
}

/// The error with the other way to give a token.
pub fn or_variable(error: SecretError, service: Service) -> String {
    let variable = variable(service);
    format!("{error} Without a keyring, set {variable} instead.")
}

/// The token in the environment, without the spaces and line ends around it.
/// A blank variable counts as not set.
pub fn from_env(service: Service, env: &dyn Fn(&str) -> Option<String>) -> Option<Secret> {
    let value = Zeroizing::new(env(variable(service))?);
    let token = value.trim();
    (!token.is_empty()).then(|| Secret::new(token))
}

/// The token to use: the one from the keyring, then the one in the environment.
pub fn choose(
    stored: Result<Option<Secret>, SecretError>,
    service: Service,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Secret>, SecretError> {
    if let Ok(Some(secret)) = stored {
        return Ok(Some(secret));
    }
    match from_env(service, env) {
        Some(secret) => Ok(Some(secret)),
        None => stored,
    }
}

/// The secret and the other forms it can have in a text, for [`redact`]. Those in
/// Base64 have no `=` at the end, so that they are found with and without it.
pub fn encoded_forms(secret: &Secret) -> Vec<Secret> {
    let plain = secret.expose();
    let mut forms = vec![
        plain.to_string(),
        BASE64_STANDARD_NO_PAD.encode(plain),
        BASE64_URL_SAFE_NO_PAD.encode(plain),
    ];
    if plain.len() >= SHORTEST_PART {
        forms.extend([1, 2].map(|before| inside_of_base64(plain, before)));
    }
    let escaped: Vec<_> = forms.iter().map(|form| percent_encoded(form)).collect();
    let small = escaped.iter().map(|form| lowercase_escapes(form));
    forms.extend(small.collect::<Vec<_>>());
    forms.extend(escaped);
    let mut known = HashSet::new();
    forms.retain(|form| known.insert(form.clone()));
    forms.into_iter().map(Secret::from).collect()
}

/// How the secret looks in the Base64 of a longer text, such as a login whose
/// email we don't know. That depends on the number of bytes before it, of which
/// each third one starts anew. Characters that it shares with them are left out.
fn inside_of_base64(plain: &str, before: usize) -> String {
    let filled = [&vec![0; before], plain.as_bytes()].concat();
    BASE64_STANDARD_NO_PAD.encode(filled).split_off(before + 1)
}

/// As in an address: everything but letters, digits and `-._~` is escaped.
fn percent_encoded(text: &str) -> String {
    let escape = |byte: u8| match byte {
        b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
        _ if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(escape).collect()
}

/// The same with `%2f` instead of `%2F`.
fn lowercase_escapes(escaped: &str) -> String {
    let mut parts = escaped.split('%');
    let first = parts.next().unwrap_or_default().to_string();
    // After each `%` there are two digits.
    let lower = |part: &str| format!("%{}{}", part[..2].to_lowercase(), &part[2..]);
    first + &parts.map(lower).collect::<String>()
}

/// Stands where a secret was.
const STARS: &str = "***";

/// Replaces every occurrence of every secret with `***`.
pub fn redact(text: &str, secrets: &[Secret]) -> String {
    hide(text, secrets, false, STARS)
}

/// The same for a text whose end was cut off, perhaps in the middle of a secret.
pub fn redact_cut(text: &str, secrets: &[Secret]) -> String {
    hide(text, secrets, true, STARS)
}

fn hide(text: &str, secrets: &[Secret], is_cut: bool, mark: &str) -> String {
    // Marking bytes first also covers secrets that overlap each other.
    let mut hidden = vec![false; text.len()];
    for secret in secrets.iter().filter(|secret| !secret.0.is_empty()) {
        for (start, _) in text.char_indices() {
            let rest = &text[start..];
            if rest.starts_with(secret.expose()) {
                hidden[start..start + secret.0.len()].fill(true);
            } else if is_cut && secret.0.starts_with(rest) {
                hidden[start..].fill(true);
            }
        }
    }
    marked(text, &hidden, mark)
}

/// The text with stars for each part whose bytes are `hidden`.
pub fn starred(text: &str, hidden: &[bool]) -> String {
    marked(text, hidden, STARS)
}

fn marked(text: &str, hidden: &[bool], mark: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut inside = false;
    for (start, character) in text.char_indices() {
        if !hidden[start] {
            clean.push(character);
        } else if !inside {
            clean.push_str(mark);
        }
        inside = hidden[start];
    }
    clean
}

#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod fake;
#[cfg(test)]
mod tests;
