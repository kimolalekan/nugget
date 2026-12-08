//! API keys in the OS credential store (the Keychain on macOS).

use crate::{SecretError, SecretStore};

const SERVICE: &str = "com.nugget.app";

/// Secrets stored under the Nugget service name in the system keychain.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeychainStore;

impl KeychainStore {
    fn entry(name: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, name).map_err(|e| SecretError::Unavailable(e.to_string()))
    }
}

impl SecretStore for KeychainStore {
    fn get(&self, name: &str) -> Result<String, SecretError> {
        Self::entry(name)?.get_password().map_err(|e| match e {
            keyring::Error::NoEntry => SecretError::NotFound(name.to_string()),
            other => SecretError::Unavailable(other.to_string()),
        })
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        Self::entry(name)?
            .set_password(value)
            .map_err(|e| SecretError::Unavailable(e.to_string()))
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(other) => Err(SecretError::Unavailable(other.to_string())),
        }
    }
}
