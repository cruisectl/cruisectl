//! Made-up keyrings, for tests.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};

use super::{Secret, SecretError, SecretStore, variable};
use crate::service::Service;

/// A keyring that lives in memory, or one that cannot be reached.
#[derive(Default)]
pub struct MemoryStore {
    pub tokens: Mutex<HashMap<&'static str, String>>,
    pub broken: AtomicBool,
}

impl MemoryStore {
    pub fn broken() -> Self {
        Self {
            broken: true.into(),
            ..Self::default()
        }
    }

    /// From now on, it can't be reached.
    pub fn break_down(&self) {
        self.broken.store(true, Ordering::Relaxed);
    }

    pub fn tokens(&self) -> std::sync::MutexGuard<'_, HashMap<&'static str, String>> {
        self.tokens.lock().expect("lock")
    }

    pub fn check(&self) -> Result<(), SecretError> {
        if self.broken.load(Ordering::Relaxed) {
            return Err(SecretError::Unreachable);
        }
        Ok(())
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, service: Service) -> Result<Option<Secret>, SecretError> {
        self.check()?;
        let found = self.tokens().get(variable(service)).cloned();
        Ok(found.map(|token| Secret::new(&token)))
    }

    fn set(&self, service: Service, secret: &Secret) -> Result<(), SecretError> {
        self.check()?;
        let token = secret.expose().to_string();
        self.tokens().insert(variable(service), token);
        Ok(())
    }

    fn delete(&self, service: Service) -> Result<bool, SecretError> {
        self.check()?;
        Ok(self.tokens().remove(variable(service)).is_some())
    }
}

/// A keyring that waits until its owner is back, and notes who asks.
pub struct Locked {
    pub asked: mpsc::Sender<Service>,
    pub unlocked: Mutex<mpsc::Receiver<&'static str>>,
}

impl Locked {
    /// The second one hears of each question, the third one unlocks.
    pub fn new() -> (Self, mpsc::Receiver<Service>, mpsc::Sender<&'static str>) {
        let (asked, questions) = mpsc::channel();
        let (unlock, unlocked) = mpsc::channel();
        let unlocked = Mutex::new(unlocked);
        (Self { asked, unlocked }, questions, unlock)
    }

    pub fn wait(&self, service: Service) -> Result<&'static str, mpsc::RecvError> {
        // The test may have ended.
        let _ = self.asked.send(service);
        self.unlocked.lock().expect("lock").recv()
    }
}

impl SecretStore for Locked {
    fn get(&self, service: Service) -> Result<Option<Secret>, SecretError> {
        let token = self.wait(service);
        token
            .map(|token| Some(Secret::new(token)))
            .map_err(|_| SecretError::Unreachable)
    }

    fn set(&self, service: Service, _: &Secret) -> Result<(), SecretError> {
        let answer = self.wait(service);
        answer.map(|_| ()).map_err(|_| SecretError::Unreachable)
    }

    fn delete(&self, service: Service) -> Result<bool, SecretError> {
        let answer = self.wait(service);
        answer.map(|_| true).map_err(|_| SecretError::Unreachable)
    }
}
