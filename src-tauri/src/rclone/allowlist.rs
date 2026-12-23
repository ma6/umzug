//! What Umzug may ask rclone to do. Every rc call goes through [`check`]
//! before it reaches the socket; anything not listed here is refused.
//!
//! This file enforces the core principle in CLAUDE.md: rclone may copy and
//! check, never sync, move or delete, and the source is only ever read.
//! Extending it needs a test and Martin's approval.

use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fmt;

/// Prefix of every account Umzug creates in rclone's in-memory config.
pub const REMOTE_PREFIX: &str = "umzug_";

/// Backends an account may use; the sidecar contains no others that Umzug
/// wants (crypt is linked in by rclone itself, but never allowed here).
const BACKENDS: [&str; 3] = ["local", "onedrive", "webdav"];

/// Parameters common to calls that may run as a job.
const JOB: [&str; 2] = ["_async", "_group"];

/// Allowed rc paths and the parameters each one accepts. `fs`-like
/// parameters are checked separately in [`check_fs`].
const PATHS: &[(&str, &[&str])] = &[
    // Copying.
    ("sync/copy", &["srcFs", "dstFs", "createEmptySrcDirs", "_config", "_filter"]),
    ("operations/copyfile", &["srcFs", "srcRemote", "dstFs", "dstRemote", "_config"]),
    // Checking.
    (
        "operations/check",
        &["srcFs", "dstFs", "download", "oneWay", "combined", "missingOnSrc", "missingOnDst", "match", "differ", "error", "_config", "_filter"],
    ),
    ("operations/hashsum", &["fs", "hashType", "download", "base64", "_config", "_filter"]),
    // Reading.
    ("operations/list", &["fs", "remote", "opt", "_config", "_filter"]),
    ("operations/stat", &["fs", "remote", "opt"]),
    ("operations/size", &["fs", "_config", "_filter"]),
    ("operations/about", &["fs"]),
    ("operations/fsinfo", &["fs"]),
    // Accounts in rclone's in-memory config.
    ("config/create", &["name", "type", "parameters", "opt"]),
    ("config/update", &["name", "parameters", "opt"]),
    ("config/get", &["name"]),
    ("config/delete", &["name"]),
    ("config/listremotes", &[]),
    // A login through rclone's own app registration (rclone/login.rs):
    // whether it waits for the browser, and cancelling it.
    ("config/oauthstatus", &[]),
    ("config/oauthstop", &[]),
    // Jobs.
    ("job/status", &["jobid"]),
    ("job/list", &[]),
    ("job/stop", &["jobid"]),
    ("job/stopgroup", &["group"]),
    // State.
    ("core/stats", &["group", "short"]),
    ("core/stats-reset", &["group"]),
    ("core/transferred", &["group"]),
    ("core/bwlimit", &["rate"]),
    ("core/version", &[]),
    ("core/quit", &["exitCode"]),
    ("rc/noop", &[]),
];

/// Keys allowed in `_config` (rclone's global options for one call). No
/// BackupDir, Suffix, delete or overwrite options.
const CONFIG_KEYS: [&str; 10] = [
    "Transfers",
    "Checkers",
    "IgnoreExisting",
    "SizeOnly",
    "CheckSum",
    "Retries",
    "LowLevelRetries",
    "RetriesInterval",
    "TPSLimit",
    "BwLimit",
];

/// Calls that write into their destination: they must not replace what is
/// there (`IgnoreExisting`) unless the person chose to for this run.
const WRITING: [&str; 2] = ["sync/copy", "operations/copyfile"];

/// Keys allowed in `_filter`. No DeleteExcluded, no rules read from files.
const FILTER_KEYS: [&str; 7] = ["ExcludeRule", "IncludeRule", "FilterRule", "MinSize", "MaxSize", "MinAge", "MaxAge"];

/// rclone options an account may have, per backend. Nothing that changes
/// how files are named, linked or deleted.
const BACKEND_PARAMS: [(&str, &[&str]); 3] = [
    ("local", &[]),
    // `config_template` (the page after the login) and
    // `config_auth_no_browser` only live for the login call.
    // `expose_onenote_files` only lets OneNote notebooks show up in
    // listings, so the preview can name them (#10).
    ("onedrive", &["token", "drive_id", "drive_type", "access_scopes", "tenant", "expose_onenote_files", "config_template", "config_auth_no_browser"]),
    ("webdav", &["url", "vendor", "user", "pass"]),
];

/// Keys allowed in `opt` of config/create and config/update.
/// `continue`, `state` and `result` answer rclone's configuration
/// questions during a login.
const CONFIG_OPT_KEYS: [&str; 6] = ["obscure", "noObscure", "nonInteractive", "continue", "state", "result"];

/// `config/*` calls that name no account.
const CONFIG_WITHOUT_NAME: [&str; 3] = ["config/listremotes", "config/oauthstatus", "config/oauthstop"];

/// Which accounts are sources, and which destinations may have files
/// replaced. A source is only ever read: it may never be the destination
/// of a call, even of a harmless one. A destination keeps what it has
/// unless the person chose "overwrite" in the preview for this run.
#[derive(Debug, Default, Clone)]
pub struct Roles {
    sources: HashSet<String>,
    overwrite: HashSet<String>,
}

impl Roles {
    /// Lets copies replace differing files in `remote`; only after the
    /// person chose so in the preview, and only for that run.
    pub fn allow_overwrite(&mut self, remote: &str) {
        self.overwrite.insert(remote.to_owned());
    }

    pub fn forbid_overwrite(&mut self, remote: &str) {
        self.overwrite.remove(remote);
    }

    pub fn mark_source(&mut self, remote: &str) {
        self.sources.insert(remote.to_owned());
    }

    pub fn unmark_source(&mut self, remote: &str) {
        self.sources.remove(remote);
    }

    pub fn is_source(&self, remote: &str) -> bool {
        self.sources.contains(remote)
    }
}

/// Why a call was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    UnknownPath(String),
    NotAnObject,
    UnknownParam(String),
    ConfigKey(String),
    FilterKey(String),
    ConfigOpt(String),
    /// A copy that could replace files in the destination without the
    /// person having chosen so.
    WouldOverwrite(String),
    /// An `fs` value that does not name one of Umzug's accounts.
    NotAnAccount(String),
    BadRemoteName(String),
    BadBackend(String),
    /// An account option not in [`BACKEND_PARAMS`].
    BackendParam(String),
    SourceAsDestination(String),
}

impl fmt::Display for Denied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Denied::UnknownPath(p) => write!(f, "rc call not allowed: {p}"),
            Denied::NotAnObject => write!(f, "rc parameters must be an object"),
            Denied::UnknownParam(p) => write!(f, "rc parameter not allowed: {p}"),
            Denied::ConfigKey(k) => write!(f, "option not allowed in _config: {k}"),
            Denied::FilterKey(k) => write!(f, "option not allowed in _filter: {k}"),
            Denied::ConfigOpt(k) => write!(f, "config option not allowed: {k}"),
            Denied::WouldOverwrite(r) => write!(f, "{r} keeps its files: copy with IgnoreExisting"),
            Denied::NotAnAccount(_) => write!(f, "location is not one of Umzug's accounts"),
            Denied::BadRemoteName(_) => write!(f, "account name must start with {REMOTE_PREFIX}"),
            Denied::BadBackend(b) => write!(f, "storage type not allowed: {b}"),
            Denied::BackendParam(k) => write!(f, "account option not allowed: {k}"),
            Denied::SourceAsDestination(r) => write!(f, "{r} is a source and is only read"),
        }
    }
}

impl std::error::Error for Denied {}

/// Checks one rc call. `params` is the JSON object that would be sent.
pub fn check(path: &str, params: &Value, roles: &Roles) -> Result<(), Denied> {
    let allowed = PATHS
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, keys)| *keys)
        .ok_or_else(|| Denied::UnknownPath(path.to_owned()))?;
    let params = match params {
        Value::Object(map) => map,
        Value::Null => &Map::new(),
        _ => return Err(Denied::NotAnObject),
    };

    // Calls on a location may run as a job; config, job and state calls
    // not, except config/update: the answer that starts a login waits for
    // the browser.
    let takes_jobs = allowed.contains(&"srcFs") || allowed.contains(&"fs") || path == "config/update";
    for key in params.keys().map(String::as_str) {
        let job_param = takes_jobs && JOB.contains(&key);
        if !allowed.contains(&key) && !job_param {
            return Err(Denied::UnknownParam(key.to_owned()));
        }
    }

    check_keys(params.get("_config"), &CONFIG_KEYS, Denied::ConfigKey)?;
    check_keys(params.get("_filter"), &FILTER_KEYS, Denied::FilterKey)?;

    for key in ["fs", "srcFs"] {
        if let Some(value) = params.get(key) {
            check_fs(value)?;
        }
    }
    if let Some(value) = params.get("dstFs") {
        let remote = check_fs(value)?;
        if roles.is_source(remote) {
            return Err(Denied::SourceAsDestination(remote.to_owned()));
        }
        let keeps = params.get("_config").and_then(|c| c.get("IgnoreExisting")).and_then(Value::as_bool) == Some(true);
        if WRITING.contains(&path) && !keeps && !roles.overwrite.contains(remote) {
            return Err(Denied::WouldOverwrite(remote.to_owned()));
        }
    }

    if path.starts_with("config/") {
        if let Some(name) = params.get("name") {
            let name = name.as_str().unwrap_or_default();
            if !is_account_name(name) {
                return Err(Denied::BadRemoteName(name.to_owned()));
            }
        } else if !CONFIG_WITHOUT_NAME.contains(&path) {
            return Err(Denied::BadRemoteName(String::new()));
        }
        if let Some(kind) = params.get("type") {
            let kind = kind.as_str().unwrap_or_default();
            if !BACKENDS.contains(&kind) {
                return Err(Denied::BadBackend(kind.to_owned()));
            }
            let allowed = BACKEND_PARAMS.iter().find(|(b, _)| *b == kind).map(|(_, keys)| *keys).unwrap_or_default();
            check_keys(params.get("parameters"), allowed, Denied::BackendParam)?;
        } else if path == "config/create" {
            return Err(Denied::BadBackend(String::new()));
        } else {
            // config/update does not name the backend: any account option
            // of any backend.
            let all: Vec<&str> = BACKEND_PARAMS.iter().flat_map(|(_, keys)| keys.iter().copied()).collect();
            check_keys(params.get("parameters"), &all, Denied::BackendParam)?;
        }
        check_keys(params.get("opt"), &CONFIG_OPT_KEYS, Denied::ConfigOpt)?;
    }
    Ok(())
}

fn check_keys(value: Option<&Value>, allowed: &[&str], err: fn(String) -> Denied) -> Result<(), Denied> {
    match value {
        None => Ok(()),
        Some(Value::Object(map)) => match map.keys().find(|k| !allowed.contains(&k.as_str())) {
            Some(key) => Err(err(key.clone())),
            None => Ok(()),
        },
        Some(_) => Err(err("(not an object)".into())),
    }
}

/// An `fs` value must be `umzug_<name>:` or `umzug_<name>:<path>`: one of
/// Umzug's accounts, never a bare local path or an on-the-fly backend with
/// options inline. Returns the account name.
fn check_fs(value: &Value) -> Result<&str, Denied> {
    let text = value.as_str().ok_or_else(|| Denied::NotAnAccount(value.to_string()))?;
    let (remote, _) = text.split_once(':').ok_or_else(|| Denied::NotAnAccount(text.to_owned()))?;
    if !is_account_name(remote) {
        return Err(Denied::NotAnAccount(text.to_owned()));
    }
    Ok(remote)
}

fn is_account_name(name: &str) -> bool {
    name.strip_prefix(REMOTE_PREFIX)
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok(path: &str, params: Value) {
        assert_eq!(check(path, &params, &Roles::default()), Ok(()), "{path} {params}");
    }

    fn denied(path: &str, params: Value) -> Denied {
        check(path, &params, &Roles::default()).expect_err(&format!("{path} {params} should be refused"))
    }

    #[test]
    fn allows_copy_check_and_reading() {
        ok("sync/copy", json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:Umzug", "_async": true, "_config": {"IgnoreExisting": true}}));
        ok(
            "sync/copy",
            json!({"srcFs": "umzug_od:Fotos", "dstFs": "umzug_nc:", "_config": {"Transfers": 4, "IgnoreExisting": true}, "_filter": {"ExcludeRule": ["Temp/**"]}}),
        );
        ok("operations/copyfile", json!({"srcFs": "umzug_od:", "srcRemote": "a.txt", "dstFs": "umzug_nc:", "dstRemote": "a.txt", "_config": {"IgnoreExisting": true}}));
        ok("operations/check", json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:", "combined": true, "_async": true}));
        ok("operations/hashsum", json!({"fs": "umzug_nc:", "hashType": "quickxor", "download": true}));
        ok("operations/list", json!({"fs": "umzug_od:", "remote": "", "opt": {"recurse": true}}));
        ok("operations/stat", json!({"fs": "umzug_od:", "remote": "a.txt"}));
        ok("operations/size", json!({"fs": "umzug_od:"}));
        ok("operations/about", json!({"fs": "umzug_nc:"}));
        ok("operations/fsinfo", json!({"fs": "umzug_nc:"}));
    }

    #[test]
    fn allows_accounts_jobs_and_state() {
        ok("config/create", json!({"name": "umzug_nc", "type": "webdav", "parameters": {"url": "https://cloud.example"}, "opt": {"obscure": true, "nonInteractive": true}}));
        ok("config/update", json!({"name": "umzug_nc", "parameters": {"vendor": "nextcloud"}}));
        ok("config/get", json!({"name": "umzug_od"}));
        ok("config/delete", json!({"name": "umzug_od"}));
        ok("config/listremotes", json!({}));
        ok("job/status", json!({"jobid": 1}));
        ok("job/list", Value::Null);
        ok("job/stop", json!({"jobid": 1}));
        ok("job/stopgroup", json!({"group": "run-1"}));
        ok("core/stats", json!({"group": "run-1"}));
        ok("core/stats-reset", json!({}));
        ok("core/transferred", json!({}));
        ok("core/bwlimit", json!({"rate": "1M"}));
        ok("core/version", json!({}));
        ok("core/quit", json!({}));
        ok("rc/noop", json!({}));
    }

    #[test]
    fn refuses_everything_that_deletes_moves_or_runs_commands() {
        let params = json!({"srcFs": "umzug_a:", "dstFs": "umzug_b:", "fs": "umzug_a:", "remote": "x"});
        for path in [
            "sync/sync",
            "sync/move",
            "sync/bisync",
            "operations/delete",
            "operations/deletefile",
            "operations/purge",
            "operations/rmdir",
            "operations/rmdirs",
            "operations/movefile",
            "operations/cleanup",
            "operations/settier",
            "operations/settierfile",
            "operations/mkdir",
            "operations/uploadfile",
            "operations/publiclink",
            "core/command",
            "backend/command",
            "options/set",
            "config/password",
            "config/setpath",
            "config/dump",
            "mount/mount",
            "serve/start",
            "something/new",
        ] {
            assert_eq!(denied(path, params.clone()), Denied::UnknownPath(path.into()), "{path}");
        }
    }

    #[test]
    fn refuses_dangerous_options() {
        for key in ["BackupDir", "Suffix", "MaxDelete", "DeleteMode", "IgnoreTimes", "Inplace"] {
            let params = json!({"srcFs": "umzug_a:", "dstFs": "umzug_b:", "_config": {key: "x"}});
            assert_eq!(denied("sync/copy", params), Denied::ConfigKey(key.into()));
        }
        let params = json!({"srcFs": "umzug_a:", "dstFs": "umzug_b:", "_filter": {"DeleteExcluded": true}});
        assert_eq!(denied("sync/copy", params), Denied::FilterKey("DeleteExcluded".into()));
        let params = json!({"srcFs": "umzug_a:", "dstFs": "umzug_b:", "_config": "BackupDir=x"});
        assert!(matches!(denied("sync/copy", params), Denied::ConfigKey(_)));
    }

    #[test]
    fn refuses_unknown_parameters() {
        let params = json!({"srcFs": "umzug_a:", "dstFs": "umzug_b:", "deleteEmptySrcDirs": true});
        assert_eq!(denied("sync/copy", params), Denied::UnknownParam("deleteEmptySrcDirs".into()));
        assert_eq!(denied("core/version", json!({"x": 1})), Denied::UnknownParam("x".into()));
        assert_eq!(denied("core/version", json!(["x"])), Denied::NotAnObject);
    }

    #[test]
    fn refuses_locations_that_are_not_accounts() {
        for fs in ["/Users/x", "~/x", ":local:/x", ":onedrive,token='x':", "onedrive:", "umzug_:x", "umzug_a,token='x':", 42.to_string().as_str()] {
            let params = json!({"srcFs": fs, "dstFs": "umzug_b:"});
            assert!(matches!(denied("sync/copy", params), Denied::NotAnAccount(_)), "{fs}");
        }
        assert!(matches!(denied("operations/size", json!({"fs": 1})), Denied::NotAnAccount(_)));
    }

    #[test]
    fn a_source_is_never_a_destination() {
        let mut roles = Roles::default();
        roles.mark_source("umzug_od");
        let copy = json!({"srcFs": "umzug_nc:", "dstFs": "umzug_od:Ordner"});
        assert_eq!(check("sync/copy", &copy, &roles), Err(Denied::SourceAsDestination("umzug_od".into())));
        let file = json!({"srcFs": "umzug_nc:", "srcRemote": "a", "dstFs": "umzug_od:", "dstRemote": "a"});
        assert_eq!(check("operations/copyfile", &file, &roles), Err(Denied::SourceAsDestination("umzug_od".into())));
        let forward = json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:", "_config": {"IgnoreExisting": true}});
        assert_eq!(check("sync/copy", &forward, &roles), Ok(()));
        roles.unmark_source("umzug_od");
        let copy = json!({"srcFs": "umzug_nc:", "dstFs": "umzug_od:Ordner", "_config": {"IgnoreExisting": true}});
        assert_eq!(check("sync/copy", &copy, &Roles::default()), Ok(()));
    }

    #[test]
    fn accounts_are_umzug_accounts_of_known_types() {
        assert!(matches!(denied("config/create", json!({"name": "onedrive", "type": "onedrive"})), Denied::BadRemoteName(_)));
        assert!(matches!(denied("config/get", json!({"name": "umzug_../x"})), Denied::BadRemoteName(_)));
        assert!(matches!(denied("config/delete", json!({})), Denied::BadRemoteName(_)));
        assert_eq!(denied("config/create", json!({"name": "umzug_x", "type": "crypt"})), Denied::BadBackend("crypt".into()));
        assert_eq!(denied("config/create", json!({"name": "umzug_x"})), Denied::BadBackend(String::new()));
        assert_eq!(
            denied("config/create", json!({"name": "umzug_x", "type": "local", "opt": {"all": true}})),
            Denied::ConfigOpt("all".into())
        );
        assert_eq!(denied("config/update", json!({"name": "umzug_x", "opt": {"edit": true}})), Denied::ConfigOpt("edit".into()));
    }

    #[test]
    fn the_report_goes_to_the_destination_like_a_file() {
        // report::put_in_dest: a local account for the run's folder, read
        // only, and copyfile without replacing.
        ok("config/create", json!({"name": "umzug_report", "type": "local", "parameters": {}, "opt": {"nonInteractive": true}}));
        let mut roles = Roles::default();
        roles.mark_source("umzug_report");
        let put = json!({"srcFs": "umzug_report:/Users/x/Library/Application Support/com.martin-gude.umzug/runs/run-1", "srcRemote": "bericht.md",
                         "dstFs": "umzug_nc:Aus OneDrive", "dstRemote": "Umzug-Bericht 2026-12-23 10-58.md", "_config": {"IgnoreExisting": true}});
        assert_eq!(check("operations/copyfile", &put, &roles), Ok(()));
        let mut replacing = put.clone();
        replacing["_config"]["IgnoreExisting"] = json!(false);
        assert!(check("operations/copyfile", &replacing, &roles).is_err(), "never replaces a file in the destination");
        let back = json!({"srcFs": "umzug_nc:", "srcRemote": "a", "dstFs": "umzug_report:/x", "dstRemote": "a", "_config": {"IgnoreExisting": true}});
        assert!(check("operations/copyfile", &back, &roles).is_err(), "the run's folder is never written by rclone");
    }

    #[test]
    fn a_login_runs_through_rclones_questions() {
        ok("config/oauthstatus", json!({}));
        ok("config/oauthstop", json!({}));
        assert_eq!(denied("config/oauthstatus", json!({"name": "umzug_x"})), Denied::UnknownParam("name".into()));
        ok(
            "config/create",
            json!({"name": "umzug_login", "type": "onedrive", "parameters": {"tenant": "consumers", "access_scopes": "Files.Read.All"}, "opt": {"nonInteractive": true, "obscure": true}}),
        );
        ok(
            "config/update",
            json!({"name": "umzug_login", "parameters": {"config_template": "<p>ok</p>", "config_auth_no_browser": "true"},
                   "opt": {"nonInteractive": true, "continue": true, "state": "*oauth-islocal,choose_type,,", "result": "true"}, "_async": true}),
        );
        // rclone's own app is used: no client ID or secret of anyone else.
        assert_eq!(
            denied("config/create", json!({"name": "umzug_x", "type": "onedrive", "parameters": {"client_secret": "s"}})),
            Denied::BackendParam("client_secret".into())
        );
    }

    #[test]
    fn copies_keep_what_the_destination_has_unless_chosen() {
        let mut roles = Roles::default();
        let bare = json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:Umzug"});
        let replacing = json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:Umzug", "_config": {"IgnoreExisting": false}});
        let file = json!({"srcFs": "umzug_od:", "srcRemote": "a", "dstFs": "umzug_nc:", "dstRemote": "a"});
        for (path, params) in [("sync/copy", &bare), ("sync/copy", &replacing), ("operations/copyfile", &file)] {
            assert_eq!(check(path, params, &roles), Err(Denied::WouldOverwrite("umzug_nc".into())), "{path} {params}");
        }
        // Checking and reading never replace anything.
        assert_eq!(check("operations/check", &json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:"}), &roles), Ok(()));
        // After "overwrite" in the preview, for this destination only.
        roles.allow_overwrite("umzug_nc");
        assert_eq!(check("sync/copy", &replacing, &roles), Ok(()));
        assert_eq!(check("operations/copyfile", &file, &roles), Ok(()));
        let elsewhere = json!({"srcFs": "umzug_od:", "dstFs": "umzug_l:", "_config": {"IgnoreExisting": false}});
        assert_eq!(check("sync/copy", &elsewhere, &roles), Err(Denied::WouldOverwrite("umzug_l".into())));
        roles.forbid_overwrite("umzug_nc");
        assert_eq!(check("sync/copy", &replacing, &roles), Err(Denied::WouldOverwrite("umzug_nc".into())));
        // A source stays a source, overwrite or not.
        roles.allow_overwrite("umzug_od");
        roles.mark_source("umzug_od");
        let back = json!({"srcFs": "umzug_nc:", "dstFs": "umzug_od:", "_config": {"IgnoreExisting": true}});
        assert_eq!(check("sync/copy", &back, &roles), Err(Denied::SourceAsDestination("umzug_od".into())));
        ok("sync/copy", json!({"srcFs": "umzug_od:", "dstFs": "umzug_nc:", "_config": {"RetriesInterval": "10s", "IgnoreExisting": true}}));
    }

    #[test]
    fn accounts_have_only_known_options() {
        let onedrive = json!({"token": "{}", "drive_id": "d", "drive_type": "personal", "access_scopes": "Files.Read.All offline_access", "tenant": "consumers", "expose_onenote_files": "true"});
        ok("config/create", json!({"name": "umzug_od", "type": "onedrive", "parameters": onedrive}));
        ok("config/create", json!({"name": "umzug_nc", "type": "webdav", "parameters": {"url": "u", "vendor": "nextcloud", "user": "s", "pass": "p"}}));
        ok("config/create", json!({"name": "umzug_l", "type": "local", "parameters": {}}));
        ok("config/update", json!({"name": "umzug_od", "parameters": {"token": "{}"}}));
        for (kind, key) in [
            ("local", "links"),
            ("local", "copy_links"),
            ("webdav", "encoding"),
            ("webdav", "token"),
            ("onedrive", "pass"),
            ("onedrive", "server_side_across_configs"),
        ] {
            let params = json!({"name": "umzug_x", "type": kind, "parameters": {key: "1"}});
            assert_eq!(denied("config/create", params), Denied::BackendParam(key.into()), "{kind} {key}");
        }
        assert_eq!(
            denied("config/update", json!({"name": "umzug_x", "parameters": {"encoding": "None"}})),
            Denied::BackendParam("encoding".into())
        );
    }

    #[test]
    fn job_parameters_only_where_jobs_make_sense() {
        assert_eq!(denied("config/get", json!({"name": "umzug_a", "_async": true})), Denied::UnknownParam("_async".into()));
        ok("operations/size", json!({"fs": "umzug_a:", "_async": true, "_group": "g"}));
    }
}
