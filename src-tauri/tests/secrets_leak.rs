//! Secrets must stay in the keychain and rclone's memory: never in its
//! arguments, environment, output, error messages or any file. Uses the
//! real keychain under a test service whose entries are removed again,
//! the real rclone sidecar, and made-up secrets only. The servers are
//! unreachable addresses: nothing leaves this Mac.

use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use umzug_lib::accounts::{Account, Accounts, Kind};
use umzug_lib::rclone::Rclone;
use umzug_lib::secrets::{Keychain, Secret, SecretStore, Secrets};

const TEST_SERVICE: &str = "com.martin-gude.umzug.test";

fn sidecar() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/rclone-aarch64-apple-darwin");
    assert!(path.is_file(), "run scripts/build-rclone.sh first: {}", path.display());
    path
}

/// Removes the test's keychain entries and folder, also when it fails.
struct Cleanup {
    store: Arc<Keychain>,
    ids: Vec<String>,
    dir: PathBuf,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for id in &self.ids {
            let _ = self.store.delete(id);
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn unique(label: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("GEHEIM-{label}-{nanos:x}")
}

fn ps(pid: u32, args: &[&str]) -> String {
    let out = Command::new("/bin/ps").args(args).arg("-p").arg(pid.to_string()).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Paths of files below `dir` that contain `needle`.
fn files_containing(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let out = Command::new("/usr/bin/grep").args(["-rlF", needle]).arg(dir).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().map(PathBuf::from).collect()
}

#[test]
fn secrets_stay_in_the_keychain_and_rclones_memory() {
    let dir = std::env::temp_dir().join(format!("umzug-leak-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store: Arc::clone(&store), ids: Vec::new(), dir: dir.clone() };

    let app_password = unique("pass");
    let access = unique("access");
    let refresh = unique("refresh");
    let renewed = unique("renewed");
    let token = |a: &str| format!(r#"{{"access_token":"{a}","token_type":"Bearer","refresh_token":"{refresh}","expiry":"2030-01-01T00:00:00Z"}}"#);

    let accounts = Accounts::load(dir.join("accounts.json"), store.clone()).unwrap();
    let nextcloud = Account::new(
        Kind::Nextcloud,
        "Nextcloud (Søren Kühn)",
        BTreeMap::from([
            ("url".to_owned(), "http://127.0.0.1:1/remote.php/dav/files/soeren".to_owned()),
            ("user".to_owned(), "soeren".to_owned()),
        ]),
    );
    let onedrive = Account::new(
        Kind::OneDrive,
        "OneDrive (Łucja Wiśniewska)",
        BTreeMap::from([("drive_id".to_owned(), "0123abcd".to_owned()), ("drive_type".to_owned(), "personal".to_owned())]),
    );
    cleanup.ids.push(nextcloud.id.clone());
    cleanup.ids.push(onedrive.id.clone());
    accounts.add(nextcloud.clone(), Secrets::from([("pass".to_owned(), Secret::new(&app_password))])).unwrap();
    accounts.add(onedrive.clone(), Secrets::from([("token".to_owned(), Secret::new(token(&access)))])).unwrap();

    let rclone = Rclone::start(&sidecar(), &dir.join("app")).unwrap();
    accounts.activate(&rclone, &nextcloud.id).unwrap();
    accounts.activate(&rclone, &onedrive.id).unwrap();

    // A call that fails and makes rclone repeat what it was given: the
    // secret shows up in the requested path, the error and rclone's log.
    let err = rclone
        .call("operations/list", json!({"fs": format!("{}:", nextcloud.id), "remote": app_password}))
        .unwrap_err()
        .to_string();
    assert!(!err.contains(&app_password), "secret in error: {err}");

    // The poll token of a Nextcloud login is registered the same way
    // (lib.rs, nextcloud_login_start).
    let poll_token = unique("poll");
    rclone.redactor().add(&poll_token);
    let err = rclone
        .call("operations/list", json!({"fs": format!("{}:", nextcloud.id), "remote": poll_token}))
        .unwrap_err()
        .to_string();
    assert!(!err.contains(&poll_token), "poll token in error: {err}");

    // rclone renews the token in its memory (simulated); it goes back to
    // the keychain.
    let _ = rclone.call("config/update", json!({"name": onedrive.id, "parameters": {"token": token(&renewed)}, "opt": {"nonInteractive": true}}));
    assert_eq!(accounts.sync_tokens(&rclone).unwrap(), 1);
    let stored = store.get(&onedrive.id).unwrap().unwrap();
    assert!(stored["token"].expose().contains(&renewed));
    assert_eq!(accounts.sync_tokens(&rclone).unwrap(), 0, "unchanged token is not rewritten");

    let obscured = rclone.call("config/get", json!({"name": nextcloud.id})).unwrap()["pass"].as_str().unwrap().to_owned();
    let pid = rclone.pid().unwrap();
    let args = ps(pid, &["-ww", "-o", "args="]);
    let env = ps(pid, &["eww", "-o", "command="]);
    let log = rclone.log_tail(200);
    assert!(log.contains("***"), "the failing call should have been logged, masked: {log}");

    for secret in [&app_password, &access, &refresh, &renewed, &obscured, &poll_token] {
        assert!(!args.contains(secret.as_str()), "secret in rclone's arguments");
        assert!(!env.contains(secret.as_str()), "secret in rclone's environment");
        assert!(!log.contains(secret.as_str()), "secret in rclone's output: {log}");
        let files = files_containing(&dir, secret);
        assert!(files.is_empty(), "secret in files: {files:?}");
    }

    rclone.stop();
    for secret in [&app_password, &refresh, &renewed] {
        assert!(files_containing(&dir, secret).is_empty(), "secret in files after quitting");
    }

    accounts.remove(None, &nextcloud.id).unwrap();
    assert!(store.get(&nextcloud.id).unwrap().is_none(), "removed account left its keychain entry");
}
