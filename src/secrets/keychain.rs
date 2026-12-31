//! The keychain of macOS.

use std::collections::HashMap;
use std::env::var_os;
use std::path::Path;
use std::sync::Arc;

use apple_native_keyring_store::keychain;
use keyring_core::api::CredentialStoreApi;
use keyring_core::{Entry, Error, Result};

/// Where the system keeps the keychain of a user, in their home folder.
const FILE: &str = "Library/Keychains/login.keychain-db";

pub struct Store(Arc<keychain::Store>);

impl Store {
    /// The system finds the keychain of the user however this program was started. So
    /// tests, which have a home folder of their own, would change the real one.
    pub fn new() -> Result<Arc<Self>> {
        let home = var_os("HOME").unwrap_or_default();
        if cfg!(any(test, feature = "testing")) || !has_keychain(Path::new(&home)) {
            let error = "there is no keychain in this home folder";
            return Err(Error::NoStorageAccess(error.into()));
        }
        Ok(Arc::new(Self(keychain::Store::new()?)))
    }

    pub fn build(
        &self,
        service: &str,
        user: &str,
        more: Option<&HashMap<&str, &str>>,
    ) -> Result<Entry> {
        self.0.build(service, user, more)
    }
}

fn has_keychain(home: &Path) -> bool {
    home.is_absolute() && home.join(FILE).is_file()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_a_home_folder_with_a_keychain_counts() {
        let home = tempfile::tempdir().expect("a folder");
        assert!(!has_keychain(home.path()));
        assert!(!has_keychain(Path::new("")));

        let file = home.path().join(FILE);
        fs::create_dir_all(file.parent().expect("a folder")).expect("create");
        fs::write(&file, "").expect("write");
        assert!(has_keychain(home.path()));
    }

    #[test]
    fn no_test_reaches_the_real_one() {
        assert!(matches!(Store::new(), Err(Error::NoStorageAccess(_))));
    }
}
