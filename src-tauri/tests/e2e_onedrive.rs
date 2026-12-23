//! End to end against the OneDrive test account (docs/testumgebung.md):
//! the token from scripts/onedrive-test-login.sh connects the account
//! through the account code and the real sidecar, reads it, and cannot
//! write with it. Ignored by a plain `cargo test`; scripts/test-e2e.sh runs
//! it once the token is in the test keychain.

mod common;

use common::{test_secret, TempDir, TEST_SERVICE};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use umzug_lib::accounts::Accounts;
use umzug_lib::onedrive::{self, Graph, Token};
use umzug_lib::rclone::Rclone;
use umzug_lib::secrets::{Keychain, SecretStore};

/// Removes the test's keychain entries, also when the test fails.
struct Cleanup {
    store: Arc<Keychain>,
    ids: Vec<String>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for id in &self.ids {
            let _ = self.store.delete(id);
        }
    }
}

/// The test account's token, renewed by rclone if it is about to expire
/// (rclone renews with its own app registration); a renewed one goes back
/// to the test keychain.
fn token(rclone: &Rclone) -> String {
    let stored = test_secret("onedrive-token");
    let token = Token::from_rclone(&stored).expect("onedrive-token is not a token");
    if token.fresh() {
        return stored;
    }
    let probe = "umzug_probe";
    rclone
        .call(
            "config/create",
            json!({"name": probe, "type": "onedrive", "parameters": {"token": stored, "tenant": "consumers", "access_scopes": onedrive::RCLONE_SCOPES}, "opt": {"nonInteractive": true}}),
        )
        .expect("probe account");
    rclone.call("operations/about", json!({"fs": format!("{probe}:")})).expect("renewing the test token");
    let renewed = rclone.call("config/get", json!({"name": probe})).unwrap()["token"].as_str().unwrap().to_owned();
    let _ = rclone.call("config/delete", json!({"name": probe}));
    // Through the keychain API, as the login script does: never in argv.
    security_framework::passwords::set_generic_password(TEST_SERVICE, "onedrive-token", renewed.as_bytes()).expect("storing the renewed test token");
    renewed
}

#[test]
#[ignore = "needs the OneDrive test account: scripts/onedrive-test-login.sh, then scripts/test-e2e.sh"]
fn connects_reads_and_cannot_write_the_onedrive_test_account() {
    let tmp = TempDir::new("onedrive");
    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap();
    let token = umzug_lib::secrets::Secret::new(token(&rclone));
    let access = Token::from_rclone(token.expose()).unwrap().access;
    let info = onedrive::describe(&Graph::new(onedrive::GRAPH, &access).unwrap()).unwrap();
    common::guard_onedrive(&info.email);
    assert_eq!(info.drive_type, "personal");

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store: Arc::clone(&store), ids: Vec::new() };
    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), store.clone()).unwrap();
    let account = accounts.add_onedrive(&info, &token, None).unwrap();
    cleanup.ids.push(account.id.clone());
    std::fs::create_dir_all(tmp.0.join("quelle")).unwrap();
    let folder = accounts.add_folder(&tmp.0.join("quelle")).unwrap();
    cleanup.ids.push(folder.id.clone());
    std::fs::write(tmp.0.join("quelle/Schreibversuch.txt"), "darf nicht ankommen").unwrap();

    accounts.activate(&rclone, &account.id).unwrap();
    accounts.activate(&rclone, &folder.id).unwrap();

    // Reading works: the test files are there.
    let list = rclone.call("operations/list", json!({"fs": format!("{}:", account.id), "remote": ""})).unwrap();
    assert!(!list["list"].as_array().unwrap().is_empty(), "the test account holds the test files");

    // Writing does not: the token may only read. (The allowlist would also
    // refuse once the account is marked as a source; here it is not, so
    // that Microsoft's answer is what is tested.)
    let dst = format!("{}:umzug-schreibversuch-{}", account.id, std::process::id());
    let job = rclone
        .call_async("sync/copy", json!({"srcFs": accounts.fs(&folder.id, "").unwrap(), "dstFs": dst, "_config": {"IgnoreExisting": true, "Retries": 1, "LowLevelRetries": 1}}))
        .unwrap();
    assert!(rclone.wait_job(job, Duration::from_millis(200)).is_err(), "a read-only token must not write");

    // A token rclone renewed goes back to the keychain, never elsewhere.
    accounts.sync_tokens(&rclone).unwrap();
    rclone.stop();
}
