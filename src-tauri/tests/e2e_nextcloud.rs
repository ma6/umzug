//! End to end against the local test Nextcloud (docs/testumgebung.md):
//! the tricky fixtures go from a folder on this Mac to Nextcloud through
//! the real sidecar, the account code and the allowlist. Ignored by a
//! plain `cargo test`; run with scripts/test-e2e.sh.

mod common;

use common::{Nextcloud, TempDir, TEST_SERVICE};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;
use umzug_lib::accounts::{Account, Accounts, Kind};
use umzug_lib::rclone::Rclone;
use umzug_lib::secrets::{Keychain, Secret, SecretStore, Secrets};

/// Removes the test's keychain entries and its folder in Nextcloud, also
/// when the test fails.
struct Cleanup<'a> {
    store: Arc<Keychain>,
    ids: Vec<String>,
    nextcloud: &'a Nextcloud,
    folder: String,
}

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        for id in &self.ids {
            let _ = self.store.delete(id);
        }
        self.nextcloud.delete(&self.folder);
    }
}

/// A local account for `dir` and a Nextcloud account, both active in a
/// fresh rclone; the local one is the source.
struct Setup {
    rclone: Rclone,
    src_fs: String,
    dst_id: String,
}

fn set_up(tmp: &TempDir, nextcloud: &Nextcloud, cleanup: &mut Cleanup) -> Setup {
    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), cleanup.store.clone()).unwrap();
    let local = accounts.add_folder(&tmp.0.join("quelle")).unwrap();
    let remote = Account::new(
        Kind::Nextcloud,
        "Test-Nextcloud",
        BTreeMap::from([("url".to_owned(), nextcloud.url.clone()), ("user".to_owned(), nextcloud.user.clone())]),
    );
    cleanup.ids.push(local.id.clone());
    cleanup.ids.push(remote.id.clone());
    accounts.add(remote.clone(), Secrets::from([("pass".to_owned(), Secret::new(&nextcloud.pass))])).unwrap();

    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap();
    accounts.activate(&rclone, &local.id).unwrap();
    accounts.activate(&rclone, &remote.id).unwrap();
    rclone.mark_source(&local.id);
    let src_fs = accounts.fs(&local.id, "").unwrap();
    Setup { rclone, src_fs, dst_id: remote.id }
}

/// Copies and returns the job's error, if any. One retry: Nextcloud may
/// answer 423 Locked when two uploads create the same folder at once.
fn copy(rclone: &Rclone, src_fs: &str, dst_fs: &str) -> Option<String> {
    let job = rclone
        .call_async(
            "sync/copy",
            json!({"srcFs": src_fs, "dstFs": dst_fs, "createEmptySrcDirs": true, "_config": {"IgnoreExisting": true, "Retries": 2, "LowLevelRetries": 1}}),
        )
        .unwrap();
    rclone.wait_job(job, Duration::from_millis(200)).err().map(|e| e.to_string())
}

/// Path → (size, modification time in seconds) of every file, and the set
/// of folders, below `fs`.
fn listing(rclone: &Rclone, fs: &str) -> (BTreeMap<String, (u64, i64)>, BTreeSet<String>) {
    let list = rclone.call("operations/list", json!({"fs": fs, "remote": "", "opt": {"recurse": true}})).unwrap();
    let mut files = BTreeMap::new();
    let mut dirs = BTreeSet::new();
    for item in list["list"].as_array().unwrap() {
        let path = item["Path"].as_str().unwrap().to_owned();
        if item["IsDir"] == Value::Bool(true) {
            dirs.insert(path);
        } else {
            let mtime = epoch_secs(item["ModTime"].as_str().unwrap());
            files.insert(path, (item["Size"].as_u64().unwrap(), mtime));
        }
    }
    (files, dirs)
}

/// Seconds since 1970 of an RFC 3339 time as rclone writes it.
fn epoch_secs(text: &str) -> i64 {
    let out = std::process::Command::new("/bin/date")
        .args(["-j", "-u", "-f", "%Y-%m-%dT%H:%M:%S", &text[..19], "+%s"])
        .output()
        .unwrap();
    let secs: i64 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
    let offset = &text[text.len() - 6..];
    if text.ends_with('Z') || !offset.starts_with(['+', '-']) {
        return secs;
    }
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let (h, m): (i64, i64) = (offset[1..3].parse().unwrap(), offset[4..6].parse().unwrap());
    secs - sign * (h * 3600 + m * 60)
}

/// Nextcloud stores names composed (NFC); the fixtures have one name
/// decomposed (NFD) on purpose.
fn composed(path: &str) -> String {
    path.replace("u\u{308}", "\u{fc}")
}

/// Fixtures the strict test Nextcloud (nc-a) refuses, with the reason it
/// gives. Recorded from Nextcloud 32 and rclone 1.76: rclone does not
/// rename them, each one fails on its own and the rest is copied.
const REFUSED: [(&str, &str); 14] = [
    ("Verboten/\"Zitat\".txt", "is not allowed inside a file or folder name"),
    ("Verboten/<spitz>.txt", "is not allowed inside a file or folder name"),
    ("Verboten/Doppel:punkt.txt", "is not allowed inside a file or folder name"),
    ("Verboten/Frage?.txt", "is not allowed inside a file or folder name"),
    ("Verboten/Pipe|Strich.txt", "is not allowed inside a file or folder name"),
    ("Verboten/Stern*.txt", "is not allowed inside a file or folder name"),
    ("Namen/back\\slash.txt", "is not allowed inside a file or folder name"),
    ("Verboten/Leerzeichen am Ende ", "must not end with"),
    ("Verboten/Punkt am Ende.", "is a forbidden file type"),
    ("Verboten/Teil.part", "is a forbidden file type"),
    ("Verboten/CON", "is a forbidden prefix"),
    ("Verboten/aux.txt", "is a forbidden prefix"),
    ("Verboten/.htaccess", "is a reserved word"),
    ("Namen/", "Filename is too long"),
];

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn copies_the_fixtures_to_the_test_nextcloud() {
    let nextcloud = Nextcloud::new(8081, "lucja");
    let tmp = TempDir::new("e2e");
    let src = tmp.0.join("quelle");
    common::make_fixtures(&src);
    // Larger than one upload chunk of rclone's Nextcloud uploads (10 MiB).
    common::write_random(&src.join("Gross/30 MB zufällig.bin"), 30 * 1024 * 1024, 1_600_000_000);
    let before = common::snapshot(&src);

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e") };
    let setup = set_up(&tmp, &nextcloud, &mut cleanup);
    let dst_fs = format!("{}:{}", setup.dst_id, cleanup.folder);

    let error = copy(&setup.rclone, &setup.src_fs, &dst_fs);
    let log = setup.rclone.log_tail(200);
    let (files, dirs) = listing(&setup.rclone, &dst_fs);

    // The refused names fail one by one, with Nextcloud's reason.
    assert!(error.is_some(), "the refused names should fail the job");
    let refused = |path: &str| {
        REFUSED.iter().any(|(p, _)| if p.ends_with('/') { path.starts_with(p) && path.len() > 250 } else { path == *p })
    };
    for (path, reason) in REFUSED {
        assert!(
            log.lines().any(|l| l.contains(&format!(": {path}")) && l.contains("Failed to copy") && l.contains(reason)),
            "no failure for {path} ({reason}) in the log:\n{log}"
        );
    }

    // Everything else arrives with name, size and modification time.
    let mut expected = 0;
    for entry in before.iter().filter(|e| e.kind == 'f' && !refused(&e.path)) {
        expected += 1;
        let name = composed(&entry.path);
        let Some((size, mtime)) = files.get(&name) else {
            panic!("{name:?} missing in Nextcloud; there: {:?}", files.keys().collect::<Vec<_>>());
        };
        assert_eq!(*size, entry.len, "size of {name}");
        assert_eq!(*mtime, entry.mtime as i64, "modification time of {name}");
    }
    assert_eq!(files.len(), expected, "unexpected files in Nextcloud: {:?}", files.keys().collect::<Vec<_>>());
    assert!(before.iter().filter(|e| e.kind == 'f' && refused(&e.path)).all(|e| !files.contains_key(&e.path)));

    // Empty folders come along; links are not followed.
    assert!(dirs.contains("Leerer Ordner"), "{dirs:?}");
    assert!(!files.contains_key("Verknüpfung"));
    assert!(log.contains("Verknüpfung: Can't follow symlink"), "{log}");

    // The source is untouched.
    assert_eq!(common::snapshot(&src), before, "the source changed");
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn a_provider_upload_limit_fails_the_file() {
    // nc-a behind the proxy that takes at most 1 MB per request.
    let nextcloud = Nextcloud::new(8083, "lucja");
    let tmp = TempDir::new("e2e-grenzen");
    common::write_random(&tmp.0.join("quelle/2 MB.bin"), 2 * 1024 * 1024, 1_600_000_000);

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-grenzen") };
    let setup = set_up(&tmp, &nextcloud, &mut cleanup);
    let dst_fs = format!("{}:{}", setup.dst_id, cleanup.folder);

    // Only the large file: after a 413 from the proxy, Nextcloud sometimes
    // keeps the folder locked (423) for other uploads (noted for #11).
    let error = copy(&setup.rclone, &setup.src_fs, &dst_fs).expect("the large file should fail");
    assert!(error.contains("413"), "{error}");
    let (files, _) = listing(&setup.rclone, &dst_fs);
    assert!(files.is_empty(), "{files:?}");
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn a_full_destination_fails_the_file() {
    // soeren has a quota of 50 MB.
    let nextcloud = Nextcloud::new(8081, "soeren");
    let tmp = TempDir::new("e2e-voll");
    common::write_random(&tmp.0.join("quelle/60 MB.bin"), 60 * 1024 * 1024, 1_600_000_000);

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-voll") };
    let setup = set_up(&tmp, &nextcloud, &mut cleanup);
    let dst_fs = format!("{}:{}", setup.dst_id, cleanup.folder);

    let error = copy(&setup.rclone, &setup.src_fs, &dst_fs).expect("the file should not fit");
    assert!(error.contains("507"), "{error}");
    let (files, _) = listing(&setup.rclone, &dst_fs);
    assert!(files.is_empty(), "{files:?}");
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh --zwei"]
fn finds_the_test_nextcloud_and_adds_an_account_from_a_login() {
    use umzug_lib::nextcloud::{self, Credentials};

    let address = nextcloud::normalize("http://127.0.0.1:8081/index.php/apps/files").unwrap();
    common::guard_nextcloud(&format!("{}/", address.base));
    assert_eq!(address.base, "http://127.0.0.1:8081");
    assert!(!address.encrypted);
    assert!(nextcloud::probe(&address).unwrap().version.starts_with("32."));

    // The browser part cannot be automated; the start must hand out a
    // login page on the same server and a poll token.
    let login = nextcloud::start(&address).unwrap();
    assert!(login.page.starts_with("http://127.0.0.1:8081/"), "{}", login.page);
    assert!(login.token.expose().len() >= 32);

    // What the login hands over, taken from the test keychain.
    let nextcloud = Nextcloud::new(8081, "soeren");
    let credentials = Credentials {
        server: address.clone(),
        login_name: "soeren".into(),
        app_password: umzug_lib::secrets::Secret::new(&nextcloud.pass),
    };
    let info = nextcloud::describe(&credentials).unwrap();
    assert_eq!((info.user_id.as_str(), info.display_name.as_str()), ("soeren", "Søren Kühn"));
    assert_eq!(info.quota_total, Some(50 * 1024 * 1024));
    assert!(info.forbidden.characters.iter().any(|c| c == ":"), "nc-a enforces Windows names: {:?}", info.forbidden);
    assert_eq!(info.webdav(), nextcloud.url);

    let wrong = Credentials { app_password: umzug_lib::secrets::Secret::new("falsch-falsch-falsch"), ..credentials };
    assert_eq!(nextcloud::describe(&wrong).err(), Some(nextcloud::NcError::Denied));

    // nc-b keeps Nextcloud's default rules.
    let other = Nextcloud::new(8082, "lucja");
    let info_b = nextcloud::describe(&Credentials {
        server: nextcloud::normalize("http://127.0.0.1:8082").unwrap(),
        login_name: "lucja".into(),
        app_password: umzug_lib::secrets::Secret::new(&other.pass),
    })
    .unwrap();
    assert!(!info_b.forbidden.characters.iter().any(|c| c == ":"), "{:?}", info_b.forbidden);
    assert_eq!(info_b.quota_total, None);

    // The account from the login copies a file.
    let tmp = TempDir::new("e2e-login");
    common::write_random(&tmp.0.join("quelle/Brief.txt"), 1000, 1_600_000_000);
    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store: store.clone(), ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-login") };
    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), store).unwrap();
    let account = accounts.add_nextcloud(&info, &umzug_lib::secrets::Secret::new(&nextcloud.pass), None).unwrap();
    let local = accounts.add_folder(&tmp.0.join("quelle")).unwrap();
    cleanup.ids.push(account.id.clone());
    cleanup.ids.push(local.id.clone());
    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap();
    accounts.activate(&rclone, &local.id).unwrap();
    accounts.activate(&rclone, &account.id).unwrap();
    rclone.mark_source(&local.id);
    let dst_fs = accounts.fs(&account.id, &cleanup.folder).unwrap();
    assert_eq!(copy(&rclone, &accounts.fs(&local.id, "").unwrap(), &dst_fs), None);
    let (files, _) = listing(&rclone, &dst_fs);
    assert_eq!(files.get("Brief.txt"), Some(&(1000, 1_600_000_000)));

    // Choosing a folder (#8): the new folder is listed at the top level,
    // and a plan with the destination inside the source is refused.
    let top = umzug_lib::run::folders(&rclone, &accounts, &account.id, "").unwrap();
    assert!(top.contains(&cleanup.folder), "{top:?}");
    assert_eq!(umzug_lib::run::folders(&rclone, &accounts, &account.id, &cleanup.folder).unwrap(), Vec::<String>::new());
    let side = |folder: &str| umzug_lib::run::Side { account: account.id.clone(), folder: folder.into() };
    assert_eq!(
        umzug_lib::run::check(&accounts, &side(""), &side(&cleanup.folder)),
        Err(umzug_lib::run::PlanProblem::DestInsideSource)
    );
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn the_preview_predicts_what_nextcloud_refuses_and_renaming_gets_it_all_there() {
    use umzug_lib::preview::{self, Decisions, Fix, Group};
    use umzug_lib::run::{Runs, Side};
    let nextcloud = Nextcloud::new(8081, "lucja");
    let tmp = TempDir::new("e2e-vorschau");
    let src = tmp.0.join("quelle");
    common::make_fixtures(&src);
    let before = common::snapshot(&src);

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store: store.clone(), ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-vorschau") };
    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), store).unwrap();
    let local = accounts.add_folder(&src).unwrap();
    let remote = Account::new(
        Kind::Nextcloud,
        "Test-Nextcloud",
        BTreeMap::from([("url".to_owned(), nextcloud.url.clone()), ("user".to_owned(), nextcloud.user.clone())]),
    );
    cleanup.ids.push(local.id.clone());
    cleanup.ids.push(remote.id.clone());
    accounts.add(remote.clone(), Secrets::from([("pass".to_owned(), Secret::new(&nextcloud.pass))])).unwrap();
    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap();
    let runs = Runs::new(tmp.0.join("data/runs"));
    let plan = runs
        .create(&accounts, Side { account: local.id.clone(), folder: String::new() }, Side { account: remote.id.clone(), folder: cleanup.folder.clone() })
        .unwrap();

    // The preview names exactly what nc-a refused in #4.
    let built = preview::build(&rclone, &accounts, &plan).unwrap();
    assert!(rclone.call("sync/copy", json!({"srcFs": format!("{}:", remote.id), "dstFs": format!("{}:x", local.id)})).is_err(), "the source is marked");
    let mut predicted: Vec<&str> = built.affected.iter().map(|a| a.path.as_str()).collect();
    predicted.sort();
    let mut refused: Vec<String> = before
        .iter()
        .filter(|e| e.kind == 'f')
        .filter(|e| REFUSED.iter().any(|(p, _)| if p.ends_with('/') { e.path.starts_with(p) && e.path.len() > 250 } else { e.path == *p }))
        .map(|e| e.path.clone())
        .collect();
    refused.sort();
    assert_eq!(predicted, refused);
    let group = |g: Group| built.groups.iter().find(|s| s.group == g).map(|s| s.files).unwrap_or_default();
    assert_eq!(group(Group::TooLong), 1);
    assert_eq!(group(Group::Forbidden) + group(Group::Reserved), 13);
    assert_eq!(built.groups.iter().find(|s| s.group == Group::Symlink).unwrap().items[0].path, "Verknüpfung");
    assert_eq!(built.done_files, 0);

    // With "_" for everything, all but the over-long name arrive.
    let job = preview::job(&built, &Decisions { overwrite: false, forbidden: Fix::Underscore, reserved: Fix::Underscore, ..Decisions::default() });
    assert_eq!(job.skipped, [(refused.iter().find(|p| p.len() > 250).unwrap().clone(), Group::TooLong)]);
    let src_fs = accounts.fs(&local.id, "").unwrap();
    let dst_fs = accounts.fs(&remote.id, &cleanup.folder).unwrap();
    let bulk = rclone
        .call_async(
            "sync/copy",
            json!({"srcFs": src_fs, "dstFs": dst_fs, "createEmptySrcDirs": true,
                   "_config": {"IgnoreExisting": true, "Retries": 2, "LowLevelRetries": 1},
                   "_filter": {"FilterRule": job.exclude}}),
        )
        .unwrap();
    rclone.wait_job(bulk, Duration::from_millis(200)).unwrap();
    for (from, to) in &job.renamed {
        rclone
            .call("operations/copyfile", json!({"srcFs": src_fs, "srcRemote": from, "dstFs": dst_fs, "dstRemote": to, "_config": {"IgnoreExisting": true}}))
            .unwrap();
    }
    let (files, _) = listing(&rclone, &dst_fs);
    let copied = before.iter().filter(|e| e.kind == 'f').count() - 1;
    assert_eq!(files.len(), copied, "{:?}", files.keys().collect::<Vec<_>>());
    for name in ["Verboten/Doppel_punkt.txt", "Verboten/CON_", "Verboten/aux_.txt", "Verboten/.htaccess_", "Verboten/Teil.part_", "Verboten/Punkt am Ende_"] {
        assert!(files.contains_key(name), "{name} missing");
    }

    // A second preview finds everything done.
    let again = preview::build(&rclone, &accounts, &plan).unwrap();
    assert_eq!(again.done_files as usize, copied, "{:?}", again.groups);
    assert_eq!(again.new_files, 0);
    assert_eq!(common::snapshot(&src), before, "the source changed");
}

/// A local folder, a Nextcloud account and a run between them, with the
/// preview made and the job confirmed as the app does it.
struct CopyRun {
    accounts: Accounts,
    rclone: Rclone,
    runs: umzug_lib::run::Runs,
    id: String,
    dst_fs: String,
}

fn copy_run(tmp: &TempDir, nextcloud: &Nextcloud, cleanup: &mut Cleanup) -> CopyRun {
    use umzug_lib::preview::{self, Decisions};
    use umzug_lib::run::{Runs, Side};
    let accounts = Accounts::load(tmp.0.join("data/accounts.json"), cleanup.store.clone()).unwrap();
    let local = accounts.add_folder(&tmp.0.join("quelle")).unwrap();
    let remote = Account::new(
        Kind::Nextcloud,
        "Test-Nextcloud",
        BTreeMap::from([("url".to_owned(), nextcloud.url.clone()), ("user".to_owned(), nextcloud.user.clone())]),
    );
    cleanup.ids.push(local.id.clone());
    cleanup.ids.push(remote.id.clone());
    accounts.add(remote.clone(), Secrets::from([("pass".to_owned(), Secret::new(&nextcloud.pass))])).unwrap();
    let rclone = Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap();
    let runs = Runs::new(tmp.0.join("data/runs"));
    let plan = runs
        .create(&accounts, Side { account: local.id.clone(), folder: String::new() }, Side { account: remote.id.clone(), folder: cleanup.folder.clone() })
        .unwrap();
    let built = preview::build(&rclone, &accounts, &plan).unwrap();
    runs.write(&plan.id, "job.json", &preview::job(&built, &Decisions::default())).unwrap();
    let dst_fs = accounts.fs(&remote.id, &cleanup.folder).unwrap();
    CopyRun { accounts, rclone, runs, id: plan.id, dst_fs }
}

fn quick() -> umzug_lib::copy::Options {
    umzug_lib::copy::Options { tick: Duration::from_millis(200), retry_wait: Duration::from_millis(200), ..Default::default() }
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn copies_with_progress_pauses_and_goes_on_without_copying_twice() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use umzug_lib::copy::{self, Phase};
    let nextcloud = Nextcloud::new(8081, "lucja");
    let tmp = TempDir::new("e2e-kopieren");
    for n in 0..8 {
        common::write_random(&tmp.0.join(format!("quelle/Teil {n}.bin")), 3 * 1024 * 1024, 1_600_000_000 + n);
    }
    common::write_random(&tmp.0.join("quelle/Doppel: punkt.txt"), 1000, 1_600_000_000);
    let before = common::snapshot(&tmp.0.join("quelle"));

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-kopieren") };
    let run = copy_run(&tmp, &nextcloud, &mut cleanup);
    // Slow enough to pause in the middle.
    run.rclone.call("core/bwlimit", json!({"rate": "6M"})).unwrap();

    let stop = AtomicBool::new(false);
    let mut seen = Vec::new();
    let first = std::thread::scope(|s| {
        let worker = s.spawn(|| {
            copy::run(&run.rclone, &run.accounts, &run.runs, &run.id, &stop, &quick(), &mut |p| seen.push(p.clone()))
        });
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(100));
            let done = run.rclone.call("core/transferred", json!({"group": run.id})).unwrap();
            if done["transferred"].as_array().is_some_and(|t| t.iter().filter(|t| t["error"] == "" && t["checked"] != true).count() >= 2) {
                break;
            }
        }
        stop.store(true, Ordering::Relaxed);
        worker.join().unwrap().unwrap()
    });
    assert!(first.paused);
    assert_eq!(seen.last().unwrap().phase, Phase::Paused);
    assert!(seen.iter().any(|p| p.phase == Phase::Copying && p.bytes > 0), "progress should come in");
    assert_eq!(seen[0].total_files, 9);
    let completed = |rclone: &Rclone, id: &str| -> Vec<String> {
        let done = rclone.call("core/transferred", json!({"group": id})).unwrap();
        done["transferred"].as_array().unwrap().iter().filter(|t| t["error"] == "" && t["checked"] != true).map(|t| t["name"].as_str().unwrap().to_owned()).collect()
    };
    let before_pause = completed(&run.rclone, &run.id);
    let (partial, _) = listing(&run.rclone, &run.dst_fs);
    assert!(partial.len() < 9, "the pause came too late: {partial:?}");

    run.rclone.call("core/bwlimit", json!({"rate": "off"})).unwrap();
    stop.store(false, Ordering::Relaxed);
    let mut last = None;
    let second = copy::run(&run.rclone, &run.accounts, &run.runs, &run.id, &stop, &quick(), &mut |p| last = Some(p.clone())).unwrap();
    assert!(!second.paused);
    assert_eq!(second.failures, []);
    assert_eq!(last.unwrap().phase, Phase::Done);

    // Each file completed once: what arrived before the pause was skipped.
    // (Going on starts the numbers afresh: core/stats-reset.)
    let after_pause = completed(&run.rclone, &run.id);
    let mut all = [before_pause.clone(), after_pause.clone()].concat();
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count, "copied twice: {before_pause:?} then {after_pause:?}");
    let (files, _) = listing(&run.rclone, &run.dst_fs);
    assert_eq!(files.len(), 9, "{:?}", files.keys().collect::<Vec<_>>());
    assert!(files.contains_key("Doppel\u{FF1A} punkt.txt"), "renamed as the preview showed");
    assert_eq!(common::snapshot(&tmp.0.join("quelle")), before, "the source changed");
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn a_copy_names_each_file_that_failed() {
    use std::sync::atomic::AtomicBool;
    // nc-a behind the proxy that takes at most 1 MB per request.
    let nextcloud = Nextcloud::new(8083, "lucja");
    let tmp = TempDir::new("e2e-fehler");
    common::write_random(&tmp.0.join("quelle/2 MB.bin"), 2 * 1024 * 1024, 1_600_000_000);
    common::write_random(&tmp.0.join("quelle/klein.txt"), 1000, 1_600_000_000);

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-fehler") };
    let run = copy_run(&tmp, &nextcloud, &mut cleanup);
    let ended = umzug_lib::run::go(&run.rclone, &run.accounts, &run.runs, &run.id, &AtomicBool::new(false), &quick(), &mut |_| {}).unwrap();
    let umzug_lib::run::Ended::Done { failures, .. } = ended else { panic!("not done") };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].path, "2 MB.bin");
    assert!(failures[0].reason.contains("413"), "{failures:?}");
    let (files, _) = listing(&run.rclone, &run.dst_fs);
    assert_eq!(files.keys().collect::<Vec<_>>(), ["klein.txt"]);

    // The report names the file and says what to do.
    use umzug_lib::report::{self, Lang, Status};
    let written = report::write(&run.runs, &run.accounts, run.rclone.redactor(), &run.id, Lang::De).unwrap();
    let failed: Vec<_> = written.lines.iter().filter(|l| l.status == Status::Failed).collect();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].source, "2 MB.bin");
    assert!(failed[0].advice.contains("größer, als dein Anbieter erlaubt"), "{}", failed[0].advice);
    assert_eq!(written.count(Status::Copied), 1);
    let md = std::fs::read_to_string(run.runs.file(&run.id, report::MARKDOWN).unwrap()).unwrap();
    assert!(md.contains("## Nicht kopiert (1)") && md.contains("`2 MB.bin`"), "{md}");

    // The report goes into the destination folder too.
    let name = report::dest_name(1_798_019_889);
    report::put_in_dest(&run.rclone, &run.accounts, &run.runs, &run.id, &name).unwrap();
    let (files, _) = listing(&run.rclone, &run.dst_fs);
    assert!(files.contains_key(&format!("{name}.md")) && files.contains_key(&format!("{name}.csv")), "{:?}", files.keys().collect::<Vec<_>>());
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn copying_one_file_keeps_what_the_destination_has() {
    let nextcloud = Nextcloud::new(8081, "lucja");
    let tmp = TempDir::new("e2e-behalten");
    common::write_random(&tmp.0.join("quelle/neu.txt"), 1000, 1_600_000_000);
    common::write_random(&tmp.0.join("quelle/alt.txt"), 500, 1_500_000_000);

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-behalten") };
    let setup = set_up(&tmp, &nextcloud, &mut cleanup);
    let dst_fs = format!("{}:{}", setup.dst_id, cleanup.folder);
    // Put a different file there first.
    setup
        .rclone
        .call("operations/copyfile", json!({"srcFs": setup.src_fs, "srcRemote": "alt.txt", "dstFs": dst_fs, "dstRemote": "da.txt", "_config": {"IgnoreExisting": true}}))
        .unwrap();
    setup
        .rclone
        .call("operations/copyfile", json!({"srcFs": setup.src_fs, "srcRemote": "neu.txt", "dstFs": dst_fs, "dstRemote": "da.txt", "_config": {"IgnoreExisting": true}}))
        .unwrap();
    let (files, _) = listing(&setup.rclone, &dst_fs);
    assert_eq!(files["da.txt"].0, 500, "copyfile replaced the file in the destination");
}

#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn each_level_of_checking_finds_a_spoiled_copy() {
    use std::sync::atomic::AtomicBool;
    use umzug_lib::preview::Decisions;
    use umzug_lib::verify::{self, Level, Verdict};
    let nextcloud = Nextcloud::new(8081, "lucja");
    let tmp = TempDir::new("e2e-pruefen");
    for n in 0..5 {
        common::write_random(&tmp.0.join(format!("quelle/Ordner/Datei {n}.bin")), 20_000, 1_600_000_000);
    }
    common::write_random(&tmp.0.join("quelle/Doppel: punkt.txt"), 1000, 1_600_000_000);
    std::fs::write(tmp.0.join("falsch.bin"), vec![7u8; 20_000]).unwrap();

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-pruefen") };
    let run = copy_run(&tmp, &nextcloud, &mut cleanup);
    let stop = AtomicBool::new(false);
    let outcome = umzug_lib::copy::run(&run.rclone, &run.accounts, &run.runs, &run.id, &stop, &quick(), &mut |_| {}).unwrap();
    run.runs.write(&run.id, "copied.json", &outcome).unwrap();

    let check = |level: Level| {
        run.runs.write(&run.id, "decisions.json", &Decisions { verify: level, ..Decisions::default() }).unwrap();
        verify::run(&run.rclone, &run.accounts, &run.runs, &run.id, &stop, &mut |_| {}).unwrap().unwrap()
    };
    for level in [Level::Quick, Level::Thorough, Level::Bytes] {
        let verified = check(level);
        assert_eq!(verified.summary.same, 6, "{level:?}: {:?}", verified.files);
        assert_eq!(verified.summary.size_only, 0, "{level:?}");
        assert!(verified.files.iter().any(|f| f.dest == "Doppel\u{FF1A} punkt.txt" && f.verdict == Verdict::Same));
    }
    assert_eq!(check(Level::Thorough).summary.hash.as_deref(), Some("sha1"));

    // Same size, other content, written past rclone.
    nextcloud.spoil(&format!("{}/Ordner/Datei 3.bin", cleanup.folder), &tmp.0.join("falsch.bin"));
    for level in [Level::Quick, Level::Thorough, Level::Bytes] {
        let verified = check(level);
        let spoiled: Vec<&str> = verified.files.iter().filter(|f| f.verdict == Verdict::Differs).map(|f| f.source.as_str()).collect();
        assert_eq!(spoiled, ["Ordner/Datei 3.bin"], "{level:?}");
    }
}

/// Puts a folder's permissions back when dropped, even if the test fails.
struct Locked(std::path::PathBuf);

impl Locked {
    fn new(dir: std::path::PathBuf) -> Locked {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
        Locked(dir)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// A folder that cannot be listed (like the OneDrive vault) is named in
/// the preview and the report, and the copy and the check go on without
/// it.
#[test]
#[ignore = "braucht die Test-Nextcloud: test/nextcloud/setup.sh"]
fn a_folder_that_cannot_be_read_is_left_out() {
    use std::sync::atomic::AtomicBool;
    use umzug_lib::preview::Group;
    let nextcloud = Nextcloud::new(8081, "lucja");
    let tmp = TempDir::new("e2e-gesperrt");
    common::write_random(&tmp.0.join("quelle/b.txt"), 1000, 1_600_000_000);
    common::write_random(&tmp.0.join("quelle/Offen/a.txt"), 2000, 1_600_000_000);
    common::write_random(&tmp.0.join("quelle/Gesperrt/geheim.txt"), 3000, 1_600_000_000);
    let locked = Locked::new(tmp.0.join("quelle/Gesperrt"));

    let store = Arc::new(Keychain::new(TEST_SERVICE));
    let mut cleanup = Cleanup { store, ids: Vec::new(), nextcloud: &nextcloud, folder: common::unique("e2e-gesperrt") };
    let run = copy_run(&tmp, &nextcloud, &mut cleanup);
    let preview: umzug_lib::preview::Preview = run.runs.read(&run.id, "preview.json").unwrap_or_else(|_| {
        let plan = run.runs.read(&run.id, "plan.json").unwrap();
        umzug_lib::preview::build(&run.rclone, &run.accounts, &plan).unwrap()
    });
    let unreadable = preview.groups.iter().find(|g| g.group == Group::Unreadable).expect("the locked folder is named");
    assert_eq!(unreadable.items.iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["Gesperrt"]);
    assert_eq!(preview.files, 2);

    let ended = umzug_lib::run::go(&run.rclone, &run.accounts, &run.runs, &run.id, &AtomicBool::new(false), &quick(), &mut |_| {}).unwrap();
    let umzug_lib::run::Ended::Done { failures, verified } = ended else { panic!("not done") };
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!((verified.summary.same, verified.summary.missing), (2, 0), "{:?}", verified.summary);
    let (files, _) = listing(&run.rclone, &run.dst_fs);
    assert_eq!(files.keys().collect::<Vec<_>>(), ["Offen/a.txt", "b.txt"]);

    use umzug_lib::report::{self, Lang, Status};
    let written = report::write(&run.runs, &run.accounts, run.rclone.redactor(), &run.id, Lang::De).unwrap();
    let skipped: Vec<_> = written.lines.iter().filter(|l| l.status == Status::Skipped).collect();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].source, "Gesperrt");
    assert!(skipped[0].advice.contains("Quelle öffnen"), "{}", skipped[0].advice);

    drop(locked);
    assert_eq!(std::fs::read(tmp.0.join("quelle/Gesperrt/geheim.txt")).unwrap().len(), 3000, "the source is untouched");
}
