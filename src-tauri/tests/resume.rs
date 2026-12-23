//! Going on after a run was cut off: rclone killed in the middle of the
//! copy (what a crash of the app looks like), and a check stopped half way.
//! Folder to folder on the Mac, so it runs with every `cargo test`.

mod common;

use common::TempDir;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use umzug_lib::accounts::Accounts;
use umzug_lib::copy::{CopyError, Options, Phase};
use umzug_lib::preview::{self, Decisions};
use umzug_lib::rclone::Rclone;
use umzug_lib::run::{self, Ended, GoError, Runs, Side, Stage};
use umzug_lib::secrets::MemoryStore;
use umzug_lib::verify::Level;

const MB: usize = 1024 * 1024;

struct App {
    accounts: Accounts,
    rclone: Rclone,
    runs: Runs,
}

/// What the app has after a start: accounts, rclone, the run journal.
fn start(tmp: &TempDir, store: &Arc<MemoryStore>) -> App {
    App {
        accounts: Accounts::load(tmp.0.join("data/accounts.json"), store.clone()).unwrap(),
        rclone: Rclone::start(&common::sidecar(), &tmp.0.join("app")).unwrap(),
        runs: Runs::new(tmp.0.join("data/runs")),
    }
}

/// A confirmed run from `quelle` to `ziel`.
fn confirmed(app: &App, tmp: &TempDir, level: Level) -> String {
    let src = app.accounts.add_folder(&tmp.0.join("quelle")).unwrap();
    let dst = app.accounts.add_folder(&tmp.0.join("ziel")).unwrap();
    let plan = app
        .runs
        .create(&app.accounts, Side { account: src.id, folder: String::new() }, Side { account: dst.id, folder: String::new() })
        .unwrap();
    let built = preview::build(&app.rclone, &app.accounts, &plan).unwrap();
    let decisions = Decisions { verify: level, ..Decisions::default() };
    app.runs.write(&plan.id, "decisions.json", &decisions).unwrap();
    app.runs.write(&plan.id, "job.json", &preview::job(&built, &decisions)).unwrap();
    app.runs.confirm(&plan.id).unwrap();
    plan.id
}

fn options() -> Options {
    Options { tick: Duration::from_millis(100), retry_wait: Duration::from_millis(200), ..Options::default() }
}

/// Files in `ziel` that are complete (no `.partial`, full size).
/// Read while rclone renames files, so a file may go away in between.
fn complete(tmp: &TempDir, size: u64) -> BTreeSet<String> {
    std::fs::read_dir(tmp.0.join("ziel"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() == size))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".partial"))
        .collect()
}

#[test]
fn goes_on_after_rclone_was_killed_without_copying_twice() {
    let tmp = TempDir::new("weitermachen");
    for n in 0..8 {
        common::write_random(&tmp.0.join(format!("quelle/Teil {n}.bin")), 4 * MB, 1_600_000_000 + n);
    }
    std::fs::create_dir_all(tmp.0.join("ziel")).unwrap();
    let before = common::snapshot(&tmp.0.join("quelle"));
    let store = Arc::new(MemoryStore::default());

    // First start: copy until two files are done, then rclone dies.
    let app = start(&tmp, &store);
    let id = confirmed(&app, &tmp, Level::Thorough);
    app.rclone.call("core/bwlimit", json!({ "rate": "4M" })).unwrap();
    let stop = AtomicBool::new(false);
    let (done_before, result) = std::thread::scope(|s| {
        let worker = s.spawn(|| run::go(&app.rclone, &app.accounts, &app.runs, &id, &stop, &options(), &mut |_| {}));
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut done = BTreeSet::new();
        let kept = || app.runs.state(&id).map(|s| s.copied_bytes).unwrap_or_default();
        while (done.len() < 2 || kept() == 0) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            done = complete(&tmp, 4 * MB as u64);
        }
        assert!(done.len() >= 2 && done.len() < 8, "the copy should be half way: {done:?}");
        let pid = app.rclone.pid().unwrap();
        assert!(std::process::Command::new("/bin/kill").args(["-9", &pid.to_string()]).status().unwrap().success());
        let done = complete(&tmp, 4 * MB as u64);
        (done, worker.join().unwrap())
    });
    assert_eq!(result, Err(GoError::Copy(CopyError::Interrupted)));
    assert!(!app.rclone.alive());
    let state = app.runs.state(&id).unwrap();
    assert_eq!(state.stage, Stage::Copying);
    // Only files copied in full count, so nothing counts twice later.
    assert!(state.copied_bytes <= done_before.len() as u64 * 4 * MB as u64, "{} bytes kept for {done_before:?}", state.copied_bytes);
    drop(app);

    // The app starts again and offers the run.
    let app = start(&tmp, &store);
    let (plan, _) = app.runs.unfinished().expect("the run is offered again");
    assert_eq!(plan.id, id);
    let mut first = None;
    let ended = run::go(&app.rclone, &app.accounts, &app.runs, &id, &stop, &options(), &mut |p| {
        if p.phase == Phase::Copying && first.is_none() {
            first = Some(p.bytes);
        }
    })
    .unwrap();
    let Ended::Done { failures, verified } = ended else { panic!("not done") };
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(verified.summary.same, 8, "{:?}", verified.summary);
    assert!(first.unwrap() > 0, "the progress goes on where it was");

    // Nothing that was complete went over again.
    let transferred = app.rclone.call("core/transferred", json!({ "group": id })).unwrap();
    let again: Vec<(String, u64)> = transferred["transferred"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["checked"].as_bool() != Some(true))
        .map(|t| (t["name"].as_str().unwrap().to_owned(), t["bytes"].as_u64().unwrap_or_default()))
        .collect();
    for (name, _) in &again {
        assert!(!done_before.contains(name), "{name} was copied twice");
    }
    let bytes: u64 = again.iter().map(|(_, b)| b).sum();
    assert!(bytes <= (8 - done_before.len() as u64) * 4 * MB as u64, "{bytes} bytes the second time");

    // Complete, nothing left over, the source untouched.
    let after = common::snapshot(&tmp.0.join("ziel"));
    assert!(after.iter().all(|e| !e.path.ends_with(".partial")), "{after:?}");
    let files = |list: &[common::Entry]| list.iter().map(|e| (e.path.clone(), e.len, e.mtime, e.content)).collect::<Vec<_>>();
    assert_eq!(files(&after), files(&before));
    assert_eq!(common::snapshot(&tmp.0.join("quelle")), before);
    assert_eq!(app.runs.state(&id).unwrap().stage, Stage::Done);
    assert!(app.runs.unfinished().is_none());

    // The report names every file as copied and checked.
    use umzug_lib::report::{self, Lang, Status};
    let written = report::write(&app.runs, &app.accounts, app.rclone.redactor(), &id, Lang::De).unwrap();
    assert_eq!(written.count(Status::Copied), 8);
    let csv = std::fs::read_to_string(app.runs.file(&id, report::CSV).unwrap()).unwrap();
    assert_eq!(csv.matches(",copied,").count(), 8, "{csv}");
    assert!(app.runs.file(&id, report::MARKDOWN).unwrap().exists());

    // And it goes into the destination folder, never replacing a file.
    let name = report::dest_name(1_798_019_889);
    report::put_in_dest(&app.rclone, &app.accounts, &app.runs, &id, &name).unwrap();
    let in_dest = tmp.0.join("ziel").join(format!("{name}.md"));
    assert_eq!(std::fs::read(&in_dest).unwrap(), std::fs::read(app.runs.file(&id, report::MARKDOWN).unwrap()).unwrap());
    assert!(tmp.0.join("ziel").join(format!("{name}.csv")).exists());
    std::fs::write(&in_dest, "meins").unwrap();
    report::put_in_dest(&app.rclone, &app.accounts, &app.runs, &id, &name).unwrap();
    assert_eq!(std::fs::read_to_string(&in_dest).unwrap(), "meins", "a file in the destination is kept");
    let remotes = app.rclone.call("config/listremotes", json!({})).unwrap();
    assert!(!remotes.to_string().contains("umzug_report"), "{remotes}");
    assert_eq!(common::snapshot(&tmp.0.join("quelle")), before);
}

#[test]
fn a_check_goes_on_with_what_it_has_not_read() {
    let tmp = TempDir::new("weiterpruefen");
    for n in 0..6 {
        common::write_random(&tmp.0.join(format!("quelle/Ordner {n}/Datei.bin")), MB + n as usize, 1_600_000_000);
    }
    std::fs::create_dir_all(tmp.0.join("ziel")).unwrap();
    let store = Arc::new(MemoryStore::default());
    let app = start(&tmp, &store);
    let id = confirmed(&app, &tmp, Level::Bytes);
    let quick = Options { tick: Duration::from_millis(100), ..Options::default() };

    // Pause once the check has read a few files.
    let stop = AtomicBool::new(false);
    let mut read_before = 0;
    let ended = run::go(&app.rclone, &app.accounts, &app.runs, &id, &stop, &quick, &mut |p| {
        if p.phase == Phase::Verifying && p.files >= 3 {
            read_before = p.files;
            stop.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert!(matches!(ended, Ended::Paused(_)));
    assert_eq!(app.runs.state(&id).unwrap().stage, Stage::Paused);
    assert!(app.runs.read::<umzug_lib::copy::Outcome>(&id, run::COPIED).is_ok(), "the copy is done");
    assert!((3..12).contains(&read_before), "{read_before}");

    // Going on reads only the rest (6 files on each side).
    stop.store(false, Ordering::Relaxed);
    let mut total = None;
    let ended = run::go(&app.rclone, &app.accounts, &app.runs, &id, &stop, &quick, &mut |p| {
        if p.phase == Phase::Copying {
            panic!("the copy is not run again");
        }
        if p.phase == Phase::Verifying && p.total_files > 0 && total.is_none() {
            total = Some(p.total_files);
        }
    })
    .unwrap();
    let Ended::Done { verified, .. } = ended else { panic!("not done") };
    assert_eq!(total, Some(12 - read_before));
    assert_eq!(verified.summary.same, 6);
    assert_eq!(verified.files.iter().filter(|f| f.method.as_deref() == Some("md5")).count(), 6);
    assert!(!app.runs.file(&id, run::RESULTS).unwrap().exists(), "cleared at the end");
}

#[test]
fn a_file_that_failed_once_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new("nochmal");
    for n in 0..3 {
        common::write_random(&tmp.0.join(format!("quelle/Datei {n}.bin")), MB, 1_600_000_000 + n);
    }
    std::fs::create_dir_all(tmp.0.join("ziel")).unwrap();
    let before = common::snapshot(&tmp.0.join("quelle"));
    let store = Arc::new(MemoryStore::default());
    let app = start(&tmp, &store);
    let id = confirmed(&app, &tmp, Level::Thorough);

    // The first try cannot read one file; once it failed, it can again,
    // like an upload cut off by the server.
    let flaky = tmp.0.join("quelle/Datei 1.bin");
    std::fs::set_permissions(&flaky, std::fs::Permissions::from_mode(0o000)).unwrap();
    let stop = AtomicBool::new(false);
    let mut failed_once = false;
    let ended = run::go(&app.rclone, &app.accounts, &app.runs, &id, &stop, &options(), &mut |p| {
        if p.failed > 0 && !failed_once {
            failed_once = true;
            std::fs::set_permissions(&flaky, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
    })
    .unwrap();
    let _ = std::fs::set_permissions(&flaky, std::fs::Permissions::from_mode(0o644));
    assert!(failed_once, "the first try should fail");
    let Ended::Done { failures, verified } = ended else { panic!("not done") };
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(verified.summary.same, 3, "{:?}", verified.summary);
    let files = |list: &[common::Entry]| list.iter().map(|e| (e.path.clone(), e.len, e.content)).collect::<Vec<_>>();
    assert_eq!(files(&common::snapshot(&tmp.0.join("ziel"))), files(&before));
}

#[test]
fn a_file_that_keeps_failing_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new("immerwieder");
    common::write_random(&tmp.0.join("quelle/Gut.bin"), MB, 1_600_000_000);
    common::write_random(&tmp.0.join("quelle/Gesperrt.bin"), MB, 1_600_000_001);
    std::fs::create_dir_all(tmp.0.join("ziel")).unwrap();
    let store = Arc::new(MemoryStore::default());
    let app = start(&tmp, &store);
    let id = confirmed(&app, &tmp, Level::Quick);
    let locked = tmp.0.join("quelle/Gesperrt.bin");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let stop = AtomicBool::new(false);
    let ended = run::go(&app.rclone, &app.accounts, &app.runs, &id, &stop, &options(), &mut |_| {});
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    let Ended::Done { failures, .. } = ended.unwrap() else { panic!("not done") };
    assert_eq!(failures.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Gesperrt.bin"]);
    assert!(tmp.0.join("ziel/Gut.bin").exists());
    assert!(!tmp.0.join("ziel/Gesperrt.bin").exists());
}
