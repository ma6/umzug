//! Account secrets (OAuth tokens, app passwords) live only in the macOS
//! keychain: one generic password per account, holding a JSON object with
//! that account's secret fields. Nothing here writes a secret anywhere else.
//! [`Secret`] never prints its value, so it cannot slip into a log line or
//! an error by accident.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

/// Keychain service of the app's accounts. Tests use their own service.
pub const SERVICE: &str = "com.martin-gude.umzug.account";

/// A secret value. `Debug` and `Display` show `***`; use [`Secret::expose`]
/// only where the value must leave the process (rclone's socket).
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// The secret fields of one account, by rclone option name.
pub type Secrets = BTreeMap<String, Secret>;

#[derive(Debug)]
pub enum SecretError {
    Keychain(String),
    /// The stored entry is not what Umzug wrote.
    Damaged,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::Keychain(e) => write!(f, "keychain: {e}"),
            SecretError::Damaged => write!(f, "keychain entry is damaged"),
        }
    }
}

impl std::error::Error for SecretError {}

pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<Secrets>, SecretError>;
    fn set(&self, account: &str, secrets: &Secrets) -> Result<(), SecretError>;
    fn delete(&self, account: &str) -> Result<(), SecretError>;
}

fn encode(secrets: &Secrets) -> Vec<u8> {
    let map: serde_json::Map<String, serde_json::Value> =
        secrets.iter().map(|(k, v)| (k.clone(), serde_json::Value::String(v.expose().to_owned()))).collect();
    serde_json::to_vec(&map).expect("a map of strings serialises")
}

fn decode(bytes: &[u8]) -> Result<Secrets, SecretError> {
    let map: BTreeMap<String, String> = serde_json::from_slice(bytes).map_err(|_| SecretError::Damaged)?;
    Ok(map.into_iter().map(|(k, v)| (k, Secret(v))).collect())
}

/// The login keychain of the user. Entries are generic passwords, not
/// synchronised with iCloud.
pub struct Keychain {
    service: String,
}

impl Keychain {
    pub fn new(service: impl Into<String>) -> Keychain {
        Keychain { service: service.into() }
    }
}

/// errSecItemNotFound.
#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
impl SecretStore for Keychain {
    fn get(&self, account: &str) -> Result<Option<Secrets>, SecretError> {
        use security_framework::passwords::get_generic_password;
        match get_generic_password(&self.service, account) {
            Ok(bytes) => decode(&bytes).map(Some),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(SecretError::Keychain(e.to_string())),
        }
    }

    fn set(&self, account: &str, secrets: &Secrets) -> Result<(), SecretError> {
        use security_framework::passwords::set_generic_password;
        set_generic_password(&self.service, account, &encode(secrets)).map_err(|e| SecretError::Keychain(e.to_string()))
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        use security_framework::passwords::delete_generic_password;
        match delete_generic_password(&self.service, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(e) => Err(SecretError::Keychain(e.to_string())),
        }
    }
}

/// Secrets in memory, for tests only.
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Result<Option<Secrets>, SecretError> {
        self.entries.lock().expect("store lock").get(account).map(|b| decode(b)).transpose()
    }

    fn set(&self, account: &str, secrets: &Secrets) -> Result<(), SecretError> {
        self.entries.lock().expect("store lock").insert(account.to_owned(), encode(secrets));
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.entries.lock().expect("store lock").remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_prints_its_value() {
        let secret = Secret::new("GEHEIM-1234");
        assert_eq!(format!("{secret}"), "***");
        assert_eq!(format!("{secret:?}"), "***");
        let mut secrets = Secrets::new();
        secrets.insert("pass".into(), secret);
        assert_eq!(format!("{secrets:?}"), r#"{"pass": ***}"#);
    }

    #[test]
    fn memory_store_round_trips() {
        let store = MemoryStore::default();
        assert!(store.get("umzug_a").unwrap().is_none());
        let mut secrets = Secrets::new();
        secrets.insert("token".into(), Secret::new(r#"{"access_token":"x"}"#));
        store.set("umzug_a", &secrets).unwrap();
        assert_eq!(store.get("umzug_a").unwrap(), Some(secrets));
        store.delete("umzug_a").unwrap();
        assert!(store.get("umzug_a").unwrap().is_none());
    }

    #[test]
    fn damaged_entries_are_reported_without_content() {
        let err = decode(b"not json GEHEIM").unwrap_err();
        assert!(!err.to_string().contains("GEHEIM"));
    }
}
