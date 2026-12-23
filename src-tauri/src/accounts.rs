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
use std::path::{Component, Path, PathBuf};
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

    /// Options kept for Umzug only, never handed to rclone: a folder on the
    /// Mac is part of the fs string, not an rclone option.
    fn own_params(self) -> &'static [&'static str] {
        match self {
            Kind::Local => &["path"],
            Kind::OneDrive | Kind::Nextcloud => &[],
        }
    }

    /// Options that are always set for this kind.
    fn fixed_params(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Nextcloud => &[("vendor", "nextcloud")],
            // Personal accounts only, and rclone may renew the token only
            // for reading (see onedrive.rs). OneNote notebooks show up in
            // listings, so the preview can name them (preview.rs).
            Kind::OneDrive => &[("access_scopes", crate::onedrive::RCLONE_SCOPES), ("tenant", "consumers"), ("expose_onenote_files", "true")],
            Kind::Local => &[],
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
    /// A folder on the Mac that cannot be used.
    Folder(FolderProblem),
}

/// Why a folder on the Mac cannot be used. The interface turns each into
/// a text that says what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderProblem {
    /// Not an absolute path.
    NotAbsolute,
    Missing,
    NotAFolder,
    /// `/`, or Umzug's own data folder or a folder inside it.
    NotAllowed,
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountError::Secret(e) => write!(f, "{e}"),
            AccountError::Rclone(e) => write!(f, "{e}"),
            AccountError::Io(e) => write!(f, "account list: {e}"),
            AccountError::Invalid(m) => write!(f, "invalid account: {m}"),
            AccountError::NotFound(id) => write!(f, "no account {id}"),
            AccountError::Folder(p) => write!(f, "folder cannot be used: {p:?}"),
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
    /// The rclone process `active` belongs to: a new one has no accounts.
    active_in: Mutex<Option<u32>>,
}

impl Accounts {
    /// Reads `file` (missing means no accounts yet).
    pub fn load(file: PathBuf, store: Arc<dyn SecretStore>) -> Result<Accounts, AccountError> {
        let list = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| AccountError::Invalid("accounts.json is damaged".into()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(AccountError::Io(e)),
        };
        Ok(Accounts { file, store, list: Mutex::new(list), active: Mutex::new(BTreeSet::new()), active_in: Mutex::new(None) })
    }

    pub fn list(&self) -> Vec<Account> {
        self.list.lock().expect("accounts lock").clone()
    }

    pub fn get(&self, id: &str) -> Option<Account> {
        self.list.lock().expect("accounts lock").iter().find(|a| a.id == id).cloned()
    }

    /// Umzug's data folder: the one `accounts.json` lives in.
    fn data_dir(&self) -> Option<&Path> {
        self.file.parent()
    }

    /// Adds a folder on the Mac as a place, or returns the one that is
    /// already there for the same folder. The folder is resolved to its
    /// real path (links followed), so two ways to the same folder are one
    /// place.
    pub fn add_folder(&self, path: &Path) -> Result<Account, AccountError> {
        if !path.is_absolute() {
            return Err(AccountError::Folder(FolderProblem::NotAbsolute));
        }
        let real = match std::fs::canonicalize(path) {
            Ok(real) => real,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(AccountError::Folder(FolderProblem::Missing)),
            Err(e) => return Err(AccountError::Io(e)),
        };
        if !real.is_dir() {
            return Err(AccountError::Folder(FolderProblem::NotAFolder));
        }
        let own = self.data_dir().and_then(|d| std::fs::canonicalize(d).ok());
        if real.parent().is_none() || own.is_some_and(|own| real.starts_with(own)) {
            return Err(AccountError::Folder(FolderProblem::NotAllowed));
        }
        let text = real.to_str().ok_or(AccountError::Folder(FolderProblem::NotAllowed))?.to_owned();
        if let Some(existing) =
            self.list().into_iter().find(|a| a.kind == Kind::Local && a.params.get("path") == Some(&text))
        {
            return Ok(existing);
        }
        let label = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| text.clone());
        let account = Account::new(Kind::Local, label, BTreeMap::from([("path".to_owned(), text)]));
        self.add(account.clone(), Secrets::new())?;
        Ok(account)
    }

    /// Adds the Nextcloud account a login handed over, with its app
    /// password in the keychain. If the same account on the same server is
    /// there already, only its password is replaced (a renewed login); the
    /// running rclone forgets the old one and gets the new one at the next
    /// activation.
    pub fn add_nextcloud(
        &self,
        info: &crate::nextcloud::Info,
        app_password: &Secret,
        rclone: Option<&Rclone>,
    ) -> Result<Account, AccountError> {
        let url = info.webdav();
        let secrets = Secrets::from([("pass".to_owned(), app_password.clone())]);
        let existing = self.list().into_iter().find(|a| a.kind == Kind::Nextcloud && a.params.get("url") == Some(&url));
        if let Some(account) = existing {
            self.store.set(&account.id, &secrets)?;
            if self.active.lock().expect("active lock").remove(&account.id)
                && let Some(rclone) = rclone
            {
                rclone.call("config/delete", json!({ "name": account.id }))?;
            }
            return Ok(account);
        }
        let label = format!("Nextcloud ({} · {})", info.display_name, info.server.host);
        let params = BTreeMap::from([("url".to_owned(), url), ("user".to_owned(), info.login_name.clone())]);
        let account = Account::new(Kind::Nextcloud, label, params);
        self.add(account.clone(), secrets)?;
        Ok(account)
    }

    /// Adds a personal OneDrive after a login and puts its token in the
    /// keychain. If the same drive is there already, only its token is
    /// replaced (a renewed login); the running rclone forgets the old one
    /// and gets the new one at the next activation.
    pub fn add_onedrive(
        &self,
        info: &crate::onedrive::Info,
        token: &Secret,
        rclone: Option<&Rclone>,
    ) -> Result<Account, AccountError> {
        let secrets = Secrets::from([("token".to_owned(), token.clone())]);
        let existing =
            self.list().into_iter().find(|a| a.kind == Kind::OneDrive && a.params.get("drive_id") == Some(&info.drive_id));
        if let Some(account) = existing {
            self.store.set(&account.id, &secrets)?;
            if self.active.lock().expect("active lock").remove(&account.id)
                && let Some(rclone) = rclone
            {
                rclone.call("config/delete", json!({ "name": account.id }))?;
            }
            return Ok(account);
        }
        let label = if info.email.is_empty() || info.email == info.display_name {
            format!("OneDrive ({})", info.display_name)
        } else {
            format!("OneDrive ({} · {})", info.display_name, info.email)
        };
        let params = BTreeMap::from([
            ("drive_id".to_owned(), info.drive_id.clone()),
            ("drive_type".to_owned(), info.drive_type.clone()),
        ]);
        let account = Account::new(Kind::OneDrive, label, params);
        self.add(account.clone(), secrets)?;
        Ok(account)
    }

    /// rclone's fs string for `sub` (a relative path, may be empty) in
    /// account `id`: below the folder for a folder on the Mac, below the
    /// account's root otherwise.
    pub fn fs(&self, id: &str, sub: &str) -> Result<String, AccountError> {
        let account = self.get(id).ok_or_else(|| AccountError::NotFound(id.to_owned()))?;
        let sub_path = Path::new(sub);
        if !sub_path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(AccountError::Invalid("folder inside the account".into()));
        }
        match account.kind {
            Kind::Local => {
                let root = account.params.get("path").ok_or_else(|| AccountError::Invalid("folder".into()))?;
                if sub.is_empty() {
                    return Ok(format!("{id}:{root}"));
                }
                Ok(format!("{id}:{}", Path::new(root).join(sub_path).display()))
            }
            Kind::OneDrive | Kind::Nextcloud => Ok(format!("{id}:{sub}")),
        }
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
            register(rclone, value.expose());
        }
        let mut params = Map::new();
        for (k, v) in account.kind.fixed_params() {
            params.insert((*k).into(), Value::String((*v).into()));
        }
        for (k, v) in account.params.iter().filter(|(k, _)| !account.kind.own_params().contains(&k.as_str())) {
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

    /// A Nextcloud account's login, to ask the Nextcloud itself (its name
    /// rules, see preview.rs). The app password comes from the keychain.
    pub fn nextcloud_credentials(&self, id: &str) -> Result<crate::nextcloud::Credentials, AccountError> {
        let account = self.get(id).filter(|a| a.kind == Kind::Nextcloud).ok_or_else(|| AccountError::NotFound(id.to_owned()))?;
        let url = account.params.get("url").ok_or_else(|| AccountError::Invalid("url".into()))?;
        let base = url.split("/remote.php/").next().unwrap_or(url);
        let server = crate::nextcloud::normalize(base).map_err(|_| AccountError::Invalid("url".into()))?;
        let login_name = account.params.get("user").cloned().ok_or_else(|| AccountError::Invalid("user".into()))?;
        let app_password = self.store.get(id)?.and_then(|s| s.get("pass").cloned()).ok_or_else(|| AccountError::Invalid("pass".into()))?;
        Ok(crate::nextcloud::Credentials { server, login_name, app_password })
    }

    /// Hands an account to rclone unless it has it already.
    /// After rclone was started again (a crash), all accounts are handed
    /// over anew.
    pub fn ensure_active(&self, rclone: &Rclone, id: &str) -> Result<(), AccountError> {
        {
            let mut active_in = self.active_in.lock().expect("active lock");
            if *active_in != rclone.pid() {
                self.active.lock().expect("active lock").clear();
                *active_in = rclone.pid();
            }
        }
        if self.active.lock().expect("active lock").contains(id) {
            return Ok(());
        }
        self.activate(rclone, id)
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
            register(rclone, current);
            secrets.insert(key.to_owned(), Secret::new(current));
            self.store.set(&id, &secrets)?;
            changed += 1;
        }
        Ok(changed)
    }
}

/// Registers a secret with rclone's redactor; for an OAuth token also its
/// parts, which rclone may log on their own.
fn register(rclone: &Rclone, value: &str) {
    rclone.redactor().add(value);
    if let Some(token) = crate::onedrive::Token::from_rclone(value) {
        rclone.redactor().add(token.access.expose());
        rclone.redactor().add(token.refresh.expose());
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

    /// A temp folder with an app data folder and a place to pick from.
    fn folders(name: &str) -> (PathBuf, Accounts) {
        let base = std::env::temp_dir().join(format!("umzug-folders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data")).unwrap();
        std::fs::create_dir_all(base.join("Fotos 2019")).unwrap();
        let accounts = Accounts::load(base.join("data/accounts.json"), Arc::new(MemoryStore::default())).unwrap();
        (std::fs::canonicalize(&base).unwrap(), accounts)
    }

    #[test]
    fn adds_a_folder_once_by_its_real_path() {
        let (base, accounts) = folders("add");
        let account = accounts.add_folder(&base.join("Fotos 2019")).unwrap();
        assert_eq!(account.kind, Kind::Local);
        assert_eq!(account.label, "Fotos 2019");
        assert_eq!(account.params["path"], base.join("Fotos 2019").to_str().unwrap());

        // The same folder again, also through a link or with a trailing
        // "/.": no second place.
        std::os::unix::fs::symlink(base.join("Fotos 2019"), base.join("Verknüpfung")).unwrap();
        assert_eq!(accounts.add_folder(&base.join("Verknüpfung")).unwrap(), account);
        assert_eq!(accounts.add_folder(&base.join("Fotos 2019/.")).unwrap(), account);
        assert_eq!(accounts.list().len(), 1);

        let on_disk = std::fs::read_to_string(base.join("data/accounts.json")).unwrap();
        assert!(on_disk.contains("Fotos 2019"));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn refuses_folders_it_cannot_use() {
        let (base, accounts) = folders("refuse");
        std::fs::write(base.join("datei.txt"), b"x").unwrap();
        let problem = |p: &Path| match accounts.add_folder(p) {
            Err(AccountError::Folder(problem)) => problem,
            other => panic!("{p:?}: {other:?}"),
        };
        assert_eq!(problem(Path::new("Fotos 2019")), FolderProblem::NotAbsolute);
        assert_eq!(problem(&base.join("fehlt")), FolderProblem::Missing);
        assert_eq!(problem(&base.join("datei.txt")), FolderProblem::NotAFolder);
        assert_eq!(problem(Path::new("/")), FolderProblem::NotAllowed);
        assert_eq!(problem(&base.join("data")), FolderProblem::NotAllowed);
        std::fs::create_dir_all(base.join("data/innen")).unwrap();
        assert_eq!(problem(&base.join("data/innen")), FolderProblem::NotAllowed);
        assert!(accounts.list().is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn builds_fs_strings() {
        let (base, accounts) = folders("fs");
        let folder = accounts.add_folder(&base.join("Fotos 2019")).unwrap();
        let root = base.join("Fotos 2019");
        assert_eq!(accounts.fs(&folder.id, "").unwrap(), format!("{}:{}", folder.id, root.display()));
        assert_eq!(accounts.fs(&folder.id, "Strand/Mai").unwrap(), format!("{}:{}/Strand/Mai", folder.id, root.display()));
        for bad in ["../x", "/etc", "a/../../b"] {
            assert!(matches!(accounts.fs(&folder.id, bad), Err(AccountError::Invalid(_))), "{bad}");
        }
        let cloud = nextcloud();
        accounts.add(cloud.clone(), Secrets::from([("pass".to_owned(), Secret::new("x"))])).unwrap();
        assert_eq!(accounts.fs(&cloud.id, "Umzug").unwrap(), format!("{}:Umzug", cloud.id));
        assert!(matches!(accounts.fs("umzug_fehlt", ""), Err(AccountError::NotFound(_))));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_second_login_to_the_same_nextcloud_only_renews_the_password() {
        let store = Arc::new(MemoryStore::default());
        let accounts = Accounts::load(temp_file("nextcloud"), store.clone()).unwrap();
        let info = crate::nextcloud::Info {
            server: crate::nextcloud::normalize("cloud.example.org/nextcloud").unwrap(),
            user_id: "soeren".into(),
            login_name: "soeren@example.org".into(),
            display_name: "Søren Kühn".into(),
            version: "32.0.15".into(),
            quota_free: None,
            quota_total: None,
            forbidden: Default::default(),
            provider: None,
        };
        let first = accounts.add_nextcloud(&info, &Secret::new("GEHEIM-1"), None).unwrap();
        assert_eq!(first.label, "Nextcloud (Søren Kühn · cloud.example.org)");
        assert_eq!(first.params["url"], "https://cloud.example.org/nextcloud/remote.php/dav/files/soeren");
        assert_eq!(first.params["user"], "soeren@example.org");
        assert!(!first.params.contains_key("pass"));

        let again = accounts.add_nextcloud(&info, &Secret::new("GEHEIM-2"), None).unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(accounts.list().len(), 1);
        assert_eq!(store.get(&first.id).unwrap().unwrap()["pass"].expose(), "GEHEIM-2");
        let _ = std::fs::remove_dir_all(temp_file("nextcloud").parent().unwrap());
    }

    #[test]
    fn onedrive_accounts_are_one_per_drive() {
        let store = Arc::new(MemoryStore::default());
        let accounts = Accounts::load(temp_file("onedrive"), store.clone()).unwrap();
        let mut info = crate::onedrive::Info {
            drive_id: "0123abcd".into(),
            drive_type: "personal".into(),
            display_name: "Łucja Wiśniewska".into(),
            email: "lucja@example.org".into(),
            quota_free: None,
            quota_total: None,
        };
        let first = accounts.add_onedrive(&info, &Secret::new("TOKEN-1"), None).unwrap();
        assert_eq!(first.label, "OneDrive (Łucja Wiśniewska · lucja@example.org)");
        assert_eq!(first.params["drive_id"], "0123abcd");
        assert!(!first.params.contains_key("client_id"), "rclone's own app signs in");
        assert!(!first.params.contains_key("token"));
        let again = accounts.add_onedrive(&info, &Secret::new("TOKEN-2"), None).unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(store.get(&first.id).unwrap().unwrap()["token"].expose(), "TOKEN-2");
        info.drive_id = "4567ef".into();
        info.email = String::new();
        let second = accounts.add_onedrive(&info, &Secret::new("TOKEN-3"), None).unwrap();
        assert_eq!(second.label, "OneDrive (Łucja Wiśniewska)");
        assert_eq!(accounts.list().len(), 2, "several OneDrive accounts");
        let _ = std::fs::remove_dir_all(temp_file("onedrive").parent().unwrap());
    }

    #[test]
    fn ids_are_umzug_accounts_and_unique() {
        let a = new_id();
        let b = new_id();
        assert!(a.starts_with("umzug_"));
        assert_ne!(a, b);
    }
}
