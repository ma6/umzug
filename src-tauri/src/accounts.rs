//! Connected accounts. What is not secret (kind, label, server address,
//! user name, drive ID, folder) is kept in `accounts.json` in the app data
//! folder; secret fields (OAuth token, app password) only in a
//! [`SecretStore`], the keychain in the app. An account reaches rclone only
//! through [`Accounts::activate`], over the socket, never as a file.
//!
//! rclone renews OAuth tokens in its memory; [`Accounts::sync_tokens`]
//! writes a renewed token back to the keychain.

use crate::rclone::{RcError, Rclone};
use crate::secrets::{Secret, SecretError, SecretStore, Secrets};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "onedrive")]
    OneDrive,
    #[serde(rename = "webdav-nextcloud")]
    Nextcloud,
}

impl Kind {
    /// rclone's backend for this kind.
    fn backend(self) -> &'static str {
        match self {
            Kind::Local => "local",
            Kind::OneDrive => "onedrive",
            Kind::Nextcloud => "webdav",
        }
    }

    /// rclone options that are secret for this kind: kept only in the
    /// keychain, never in `accounts.json`.
    pub fn secret_keys(self) -> &'static [&'static str] {
        match self {
            Kind::Local => &[],
            Kind::OneDrive => &["token"],
            Kind::Nextcloud => &["pass"],
        }
    }

    /// The secret option that rclone may renew on its own.
    fn renewable_key(self) -> Option<&'static str> {
        match self {
            Kind::OneDrive => Some("token"),
            Kind::Local | Kind::Nextcloud => None,
        }
    }

    /// Options that are always set for this kind.
    fn fixed_params(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Nextcloud => &[("vendor", "nextcloud")],
            Kind::Local | Kind::OneDrive => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// rclone's name for it: `umzug_<id>`.
    pub id: String,
    pub kind: Kind,
    /// What the person sees, e.g. "OneDrive (søren@example.org)".
    pub label: String,
    /// Non-secret rclone options.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
}

impl Account {
    /// A new account with a fresh ID.
    pub fn new(kind: Kind, label: impl Into<String>, params: BTreeMap<String, String>) -> Account {
        Account { id: new_id(), kind, label: label.into(), params }
    }
}

/// A fresh account name: time and process ID, unique enough for one Mac.
fn new_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{}{:x}{:x}{n:x}", crate::rclone::allowlist::REMOTE_PREFIX, nanos, std::process::id())
}

#[derive(Debug)]
pub enum AccountError {
    Secret(SecretError),
    Rclone(RcError),
    Io(std::io::Error),
    /// Not valid as given; the text names the field, never a value.
    Invalid(String),
    NotFound(String),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountError::Secret(e) => write!(f, "{e}"),
            AccountError::Rclone(e) => write!(f, "{e}"),
            AccountError::Io(e) => write!(f, "account list: {e}"),
            AccountError::Invalid(m) => write!(f, "invalid account: {m}"),
            AccountError::NotFound(id) => write!(f, "no account {id}"),
        }
    }
}

impl std::error::Error for AccountError {}

impl From<SecretError> for AccountError {
    fn from(e: SecretError) -> Self {
        AccountError::Secret(e)
    }
}

impl From<RcError> for AccountError {
    fn from(e: RcError) -> Self {
        AccountError::Rclone(e)
    }
}

pub struct Accounts {
    file: PathBuf,
    store: Arc<dyn SecretStore>,
    list: Mutex<Vec<Account>>,
    /// Accounts handed to the running rclone.
    active: Mutex<BTreeSet<String>>,
}

impl Accounts {
    /// Reads `file` (missing means no accounts yet).
    pub fn load(file: PathBuf, store: Arc<dyn SecretStore>) -> Result<Accounts, AccountError> {
        let list = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| AccountError::Invalid("accounts.json is damaged".into()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(AccountError::Io(e)),
        };
        Ok(Accounts { file, store, list: Mutex::new(list), active: Mutex::new(BTreeSet::new()) })
    }

    pub fn list(&self) -> Vec<Account> {
        self.list.lock().expect("accounts lock").clone()
    }

    pub fn get(&self, id: &str) -> Option<Account> {
        self.list.lock().expect("accounts lock").iter().find(|a| a.id == id).cloned()
    }

    /// Saves a new account: `secrets` to the keychain, the rest to
    /// `accounts.json`. Refuses secret fields in `params` and unknown
    /// fields in `secrets`.
    pub fn add(&self, account: Account, secrets: Secrets) -> Result<(), AccountError> {
        validate(&account, &secrets)?;
        let mut list = self.list.lock().expect("accounts lock");
        if list.iter().any(|a| a.id == account.id) {
            return Err(AccountError::Invalid("an account with this name exists".into()));
        }
        if !secrets.is_empty() {
            self.store.set(&account.id, &secrets)?;
        }
        list.push(account);
        if let Err(e) = save(&self.file, &list) {
            let account = list.pop().expect("just pushed");
            let _ = self.store.delete(&account.id);
            return Err(e);
        }
        Ok(())
    }

    /// Removes an account everywhere: rclone's memory, keychain, list.
    pub fn remove(&self, rclone: Option<&Rclone>, id: &str) -> Result<(), AccountError> {
        if let Some(rclone) = rclone
            && self.active.lock().expect("active lock").remove(id)
        {
            rclone.call("config/delete", json!({ "name": id }))?;
        }
        self.store.delete(id)?;
        let mut list = self.list.lock().expect("accounts lock");
        list.retain(|a| a.id != id);
        save(&self.file, &list)
    }

    /// Hands an account to rclone (in memory, over the socket) and registers
    /// its secrets with rclone's redactor, also in rclone's obscured form.
    pub fn activate(&self, rclone: &Rclone, id: &str) -> Result<(), AccountError> {
        let account = self.get(id).ok_or_else(|| AccountError::NotFound(id.to_owned()))?;
        let secrets = self.store.get(id)?.unwrap_or_default();
        for value in secrets.values() {
            rclone.redactor().add(value.expose());
        }
        let mut params = Map::new();
        for (k, v) in account.kind.fixed_params() {
            params.insert((*k).into(), Value::String((*v).into()));
        }
        for (k, v) in &account.params {
            params.insert(k.clone(), Value::String(v.clone()));
        }
        for (k, v) in &secrets {
            params.insert(k.clone(), Value::String(v.expose().to_owned()));
        }
        rclone.call(
            "config/create",
            json!({
                "name": id,
                "type": account.kind.backend(),
                "parameters": params,
                "opt": { "obscure": true, "nonInteractive": true },
            }),
        )?;
        // rclone keeps passwords obscured; their stored form is secret too.
        let stored = rclone.call("config/get", json!({ "name": id }))?;
        for key in account.kind.secret_keys() {
            if let Some(value) = stored.get(*key).and_then(Value::as_str) {
                rclone.redactor().add(value);
            }
        }
        self.active.lock().expect("active lock").insert(id.to_owned());
        Ok(())
    }

    /// Writes tokens that rclone renewed back to the keychain. Returns how
    /// many changed. rclone's answers are never logged or passed on.
    pub fn sync_tokens(&self, rclone: &Rclone) -> Result<usize, AccountError> {
        let active: Vec<String> = self.active.lock().expect("active lock").iter().cloned().collect();
        let mut changed = 0;
        for id in active {
            let Some(account) = self.get(&id) else { continue };
            let Some(key) = account.kind.renewable_key() else { continue };
            let stored = rclone.call("config/get", json!({ "name": id }))?;
            let Some(current) = stored.get(key).and_then(Value::as_str) else { continue };
            let mut secrets = self.store.get(&id)?.unwrap_or_default();
            if secrets.get(key).map(Secret::expose) == Some(current) {
                continue;
            }
            rclone.redactor().add(current);
            secrets.insert(key.to_owned(), Secret::new(current));
            self.store.set(&id, &secrets)?;
            changed += 1;
        }
        Ok(changed)
    }
}

fn validate(account: &Account, secrets: &Secrets) -> Result<(), AccountError> {
    let id_ok = account.id.strip_prefix(crate::rclone::allowlist::REMOTE_PREFIX).is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    });
    if !id_ok {
        return Err(AccountError::Invalid("account name".into()));
    }
    let secret_keys = account.kind.secret_keys();
    if let Some(key) = account.params.keys().find(|k| secret_keys.contains(&k.as_str())) {
        return Err(AccountError::Invalid(format!("{key} is secret and belongs in the keychain")));
    }
    if let Some(key) = secrets.keys().find(|k| !secret_keys.contains(&k.as_str())) {
        return Err(AccountError::Invalid(format!("{key} is not a secret field of this kind")));
    }
    Ok(())
}

/// Writes the list atomically: a temporary file next to it, then rename.
fn save(file: &std::path::Path, list: &[Account]) -> Result<(), AccountError> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(AccountError::Io)?;
    }
    let tmp = file.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(list).expect("accounts serialise");
    std::fs::write(&tmp, bytes).map_err(AccountError::Io)?;
    std::fs::rename(&tmp, file).map_err(AccountError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("umzug-accounts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("accounts.json")
    }

    fn nextcloud() -> Account {
        let params = BTreeMap::from([
            ("url".to_owned(), "https://cloud.example/remote.php/dav/files/soeren".to_owned()),
            ("user".to_owned(), "soeren".to_owned()),
        ]);
        Account::new(Kind::Nextcloud, "Nextcloud (Søren Kühn)", params)
    }

    #[test]
    fn keeps_secrets_out_of_the_account_file() {
        let file = temp_file("split");
        let store = Arc::new(MemoryStore::default());
        let accounts = Accounts::load(file.clone(), store.clone()).unwrap();
        let account = nextcloud();
        let secrets = Secrets::from([("pass".to_owned(), Secret::new("GEHEIM-app-passwort"))]);
        accounts.add(account.clone(), secrets.clone()).unwrap();

        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(!on_disk.contains("GEHEIM"), "{on_disk}");
        assert!(on_disk.contains("cloud.example"));
        assert_eq!(store.get(&account.id).unwrap(), Some(secrets));

        let again = Accounts::load(file.clone(), store.clone()).unwrap();
        assert_eq!(again.list(), vec![account.clone()]);

        again.remove(None, &account.id).unwrap();
        assert!(store.get(&account.id).unwrap().is_none());
        assert!(again.list().is_empty());
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    #[test]
    fn refuses_secrets_in_the_wrong_place() {
        let accounts = Accounts::load(temp_file("refuse"), Arc::new(MemoryStore::default())).unwrap();
        let mut account = nextcloud();
        account.params.insert("pass".into(), "GEHEIM".into());
        let err = accounts.add(account, Secrets::new()).unwrap_err();
        assert!(matches!(err, AccountError::Invalid(_)));
        assert!(!err.to_string().contains("GEHEIM"));

        let secrets = Secrets::from([("url".to_owned(), Secret::new("x"))]);
        assert!(matches!(accounts.add(nextcloud(), secrets), Err(AccountError::Invalid(_))));

        let mut bad = nextcloud();
        bad.id = "onedrive".into();
        assert!(matches!(accounts.add(bad, Secrets::new()), Err(AccountError::Invalid(_))));
    }

    #[test]
    fn ids_are_umzug_accounts_and_unique() {
        let a = new_id();
        let b = new_id();
        assert!(a.starts_with("umzug_"));
        assert_ne!(a, b);
    }
}
