//! End to end from one folder on the Mac to another: the tricky fixtures
//! through the real sidecar, the places code and the allowlist. Needs no
//! server, so it runs with every `cargo test`.

mod common;

use common::TempDir;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use umzug_lib::accounts::Accounts;
use umzug_lib::rclone::{RcError, Rclone};
use umzug_lib::secrets::MemoryStore;

/// Copies as a job; returns the job's number of transfers.
fn copy(rclone: &Rclone, src_fs: &str, dst_fs: &str) -> u64 {
    let job = rclone
        .call_async("sync/copy", json!({"srcFs": src_fs, "dstFs": dst_fs, "createEmptySrcDirs": true, "_config": {"IgnoreExisting": true}}))
        .unwrap();
    rclone.wait_job(job, Duration::from_millis(50)).unwrap();
    let stats = rclone.call("core/stats", json!({"group": format!("job/{job}")})).unwrap();
    stats["transfers"].as_u64().unwrap()
}

/// Path, size, modification time and content of every file.
fn files_of(list: &[common::Entry]) -> Vec<(&str, u64, u64, u64)> {
    list.iter().filter(|e| e.kind == 'f').map(|e| (e.path.as_str(), e.len, e.mtime, e.content)).collect()
}

#[test]
fn copies_a_folder_on_the_mac_to_another_one_by_one() {
    let tmp = TempDir::new("e2e-local");
    let src = tmp.0.join("Alter Mac");
    let dst = tmp.0.join("Neuer Ordner");
    common::make_fixtures(&src);
    common::write_random(&src.join("Gross/30 MB zufällig.bin"), 30 * 1024 * 1024, 1_600_000_000);
    std::fs::create_dir_all(&dst).unwrap();
    let before = common::snapshot(&src);

    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), Arc::new(MemoryStore::default())).unwrap();
    let a = accounts.add_folder(&src).unwrap();
    let b = accounts.add_folder(&dst).unwrap();
    assert_eq!((a.label.as_str(), b.label.as_str()), ("Alter Mac", "Neuer Ordner"));

    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("data")).unwrap();
    accounts.activate(&rclone, &a.id).unwrap();
    accounts.activate(&rclone, &b.id).unwrap();
    rclone.mark_source(&a.id);
    let (src_fs, dst_fs) = (accounts.fs(&a.id, "").unwrap(), accounts.fs(&b.id, "").unwrap());

    let files = before.iter().filter(|e| e.kind == 'f').count() as u64;
    assert_eq!(copy(&rclone, &src_fs, &dst_fs), files);

    // Every file 1:1, also names other providers refuse; folders, also
    // empty ones; links are not followed.
    let after = common::snapshot(&dst);
    assert_eq!(files_of(&after), files_of(&before));
    let dirs = |list: &[common::Entry]| list.iter().filter(|e| e.kind == 'd').map(|e| e.path.clone()).collect::<BTreeSet<_>>();
    assert_eq!(dirs(&after), dirs(&before));
    assert!(dirs(&after).contains("Leerer Ordner"));
    assert!(after.iter().all(|e| e.kind != 'l'), "a link was copied");

    // The source is untouched; a second run copies nothing again.
    assert_eq!(common::snapshot(&src), before, "the source changed");
    assert_eq!(copy(&rclone, &src_fs, &dst_fs), 0, "the second run transferred files again");

    // The source is never a destination.
    let back = rclone.call("sync/copy", json!({"srcFs": dst_fs, "dstFs": src_fs})).unwrap_err();
    assert!(matches!(back, RcError::Denied(_)), "{back}");
    assert_eq!(common::snapshot(&src), before, "the source changed");

    // Choosing a folder (#8) lists the folders, nothing else, and only reads.
    let mut expected: Vec<String> = dirs(&before).into_iter().filter(|d| !d.contains('/')).collect();
    expected.sort_by_key(|n| n.to_lowercase());
    assert_eq!(umzug_lib::run::folders(&rclone, &accounts, &a.id, "").unwrap(), expected);
    assert_eq!(umzug_lib::run::folders(&rclone, &accounts, &a.id, "fehlt"), Err(umzug_lib::run::Reach::NotFound));
    assert_eq!(common::snapshot(&src), before, "listing changed the source");
    rclone.stop();
}
