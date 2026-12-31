//! In place of the keyring on systems whose own one we don't know. It can't be reached,
//! so a token has to come from the environment.

use std::collections::HashMap;
use std::sync::Arc;

use keyring_core::{Entry, Error, Result};

/// There is never one.
pub enum Store {}

impl Store {
    pub fn new() -> Result<Arc<Self>> {
        Err(Error::NoStorageAccess(
            "there is no keyring for this system".into(),
        ))
    }

    pub fn build(&self, _: &str, _: &str, _: Option<&HashMap<&str, &str>>) -> Result<Entry> {
        match *self {}
    }
}
