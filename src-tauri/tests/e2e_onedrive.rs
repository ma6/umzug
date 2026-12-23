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
use umzug_lib::onedrive::{self, Endpoints, Graph, Token};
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

/// The test account's token, renewed if it is about to expire; a renewed
/// one goes back to the test keychain.
fn token(endpoints: &Endpoints) -> Token {
    let token = Token::from_rclone(&test_secret("onedrive-token")).expect("onedrive-token is not a token");
    if token.fresh() {
        return token;
    }
    let renewed = onedrive::renew(endpoints, &token.refresh).expect("renewing the test token");
    // Through the keychain API, as the login script does: never in argv.
    security_framework::passwords::set_generic_password(TEST_SERVICE, "onedrive-token", renewed.to_rclone().expose().as_bytes())
        .expect("storing the renewed test token");
    renewed
}

#[test]
#[ignore = "needs the OneDrive test account: scripts/onedrive-test-login.sh, then scripts/test-e2e.sh"]
fn connects_reads_and_cannot_write_the_onedrive_test_account() {
    let endpoints = Endpoints::microsoft().expect("onedrive::CLIENT_ID is empty");
    let token = token(&endpoints);
    let info = onedrive::describe(&Graph::new(&endpoints, &token.access).unwrap()).unwrap();
    common::guard_onedrive(&info.email);
    assert_eq!(info.drive_type, "personal");

    let tmp = TempDir::new("onedrive");
    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store: Arc::clone(&store), ids: Vec::new() };
    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), store.clone()).unwrap();
    let account = accounts.add_onedrive(&info, &endpoints.client_id, &token.to_rclone(), None).unwrap();
    cleanup.ids.push(account.id.clone());
    std::fs::create_dir_all(tmp.0.join("quelle")).unwrap();
    let folder = accounts.add_folder(&tmp.0.join("quelle")).unwrap();
    cleanup.ids.push(folder.id.clone());
    std::fs::write(tmp.0.join("quelle/Schreibversuch.txt"), "darf nicht ankommen").unwrap();

    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap();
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
