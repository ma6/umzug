//! Runs the real rclone sidecar (from scripts/build-rclone.sh) against
//! temporary folders only: copy, check, refuse, and clean up.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};
use umzug_lib::rclone::{Denied, RcError, Rclone};

fn sidecar() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/rclone-aarch64-apple-darwin");
    assert!(path.is_file(), "run scripts/build-rclone.sh first: {}", path.display());
    path
}

/// A fresh folder under the system temp folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("umzug-it-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every file below `dir` with its content and modification time.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                out.push((rel, fs::read(&path).unwrap(), fs::metadata(&path).unwrap().modified().unwrap()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Whether `pid` runs. A process that ended but whose parent has not
/// collected it yet (a zombie, as rclone here, whose parent is this test)
/// counts as ended.
fn running(pid: u32) -> bool {
    let out = Command::new("/bin/ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    let stat = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    !stat.is_empty() && !stat.starts_with('Z')
}

fn fixtures(dir: &Path) {
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    for (name, content) in [
        ("Ärger mit Søren.txt", "Grüße von Łucja Wiśniewska\n".as_bytes()),
        ("Fotos/2019/Strand.jpg", &[0u8, 1, 2, 3, 255][..]),
        ("leer.txt", b""),
        ("Unterordner/Tief/noch tiefer/Notiz.md", b"# Notiz\n"),
    ] {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    }
}

fn account(rclone: &Rclone, name: &str) {
    rclone
        .call(
            "config/create",
            json!({"name": name, "type": "local", "parameters": {}, "opt": {"nonInteractive": true}}),
        )
        .unwrap();
}

fn fs_of(name: &str, dir: &Path) -> String {
    format!("{name}:{}", dir.display())
}

#[test]
fn copies_checks_and_refuses_against_a_real_rcd() {
    let base = TempDir::new("base");
    let src = TempDir::new("src");
    let dst = TempDir::new("dst");
    fixtures(&src.0);
    let before = snapshot(&src.0);

    let rclone = Rclone::start(&sidecar(), &base.0).unwrap();
    let version = rclone.call("core/version", json!({})).unwrap();
    assert!(version["version"].as_str().unwrap().ends_with("-umzug"), "{version}");

    account(&rclone, "umzug_test_src");
    account(&rclone, "umzug_test_dst");
    rclone.mark_source("umzug_test_src");
    let src_fs = fs_of("umzug_test_src", &src.0);
    let dst_fs = fs_of("umzug_test_dst", &dst.0);

    // Copy as a job.
    let job = rclone.call_async("sync/copy", json!({"srcFs": src_fs, "dstFs": dst_fs, "_config": {"IgnoreExisting": true}})).unwrap();
    rclone.wait_job(job, Duration::from_millis(50)).unwrap();
    let copied = snapshot(&dst.0);
    assert_eq!(copied.len(), before.len());
    for (a, b) in before.iter().zip(&copied) {
        assert_eq!(a.0, b.0);
        assert_eq!(a.1, b.1, "content of {}", a.0);
        assert_eq!(a.2, b.2, "modification time of {}", a.0);
    }

    // Check finds no difference.
    let check = rclone.call("operations/check", json!({"srcFs": src_fs, "dstFs": dst_fs, "combined": true})).unwrap();
    assert_eq!(check["success"], Value::Bool(true), "{check}");

    // A sync, a delete and a copy into the source never reach rclone.
    let sync = rclone.call("sync/sync", json!({"srcFs": dst_fs, "dstFs": src_fs})).unwrap_err();
    assert!(matches!(sync, RcError::Denied(Denied::UnknownPath(_))), "{sync}");
    let delete = rclone.call("operations/purge", json!({"fs": src_fs, "remote": ""})).unwrap_err();
    assert!(matches!(delete, RcError::Denied(Denied::UnknownPath(_))), "{delete}");
    let back = rclone.call("sync/copy", json!({"srcFs": dst_fs, "dstFs": src_fs})).unwrap_err();
    assert!(matches!(back, RcError::Denied(Denied::SourceAsDestination(_))), "{back}");
    assert_eq!(snapshot(&src.0), before, "the source must be unchanged");

    // No config file anywhere: accounts live in memory only.
    for dir in [&base.0, &src.0, &dst.0] {
        let found = Command::new("/usr/bin/find").arg(dir).args(["-name", "rclone.conf"]).output().unwrap();
        assert!(found.stdout.is_empty(), "rclone.conf in {}", dir.display());
    }

    // The socket folder is private.
    let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(base.0.join("run")).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o700);

    // Stopping ends the process and removes its files.
    let pid = rclone.pid().unwrap();
    rclone.stop();
    assert!(!running(pid), "rclone {pid} still runs");
    assert_eq!(fs::read_dir(base.0.join("run")).unwrap().count(), 0, "run folder not empty");
}

#[test]
fn leaves_processes_alone_that_are_not_our_sidecar() {
    let base = TempDir::new("stale");
    let run = base.0.join("run");
    fs::create_dir_all(&run).unwrap();
    // A pidfile from a "crashed app" (PID that does not exist) pointing at
    // a process that is not rclone.
    let mut other = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    fs::write(run.join("rclone-999999.pid"), format!("{} {}\n", other.id(), run.join("rc-999999.sock").display())).unwrap();

    let rclone = Rclone::start(&sidecar(), &base.0).unwrap();
    assert!(other.try_wait().unwrap().is_none(), "a foreign process was ended");
    assert!(!run.join("rclone-999999.pid").exists(), "stale pidfile not removed");
    rclone.stop();
    other.kill().unwrap();
    other.wait().unwrap();
}

#[test]
fn ends_an_rclone_left_behind_by_a_crashed_app() {
    let base = TempDir::new("crash");
    let first = Rclone::start(&sidecar(), &base.0).unwrap();
    let pid = first.pid().unwrap();
    // Pretend the app that started it died: rename its pidfile to one of a
    // PID that does not exist, and forget the handle without stopping.
    let run = base.0.join("run");
    let own = run.join(format!("rclone-{}.pid", std::process::id()));
    fs::rename(&own, run.join("rclone-999998.pid")).unwrap();
    std::mem::forget(first);

    let second = Rclone::start(&sidecar(), &base.0).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(!running(pid), "orphaned rclone {pid} still runs");
    second.stop();
}

/// rclone's own login up to the point where it waits for the browser:
/// the page is handed out, cancelling ends it, the temporary account is
/// gone. No one signs in; Microsoft is not asked.
#[test]
fn a_login_waits_for_the_browser_and_can_be_cancelled() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use umzug_lib::rclone::login::{self, LoginError, LOGIN_REMOTE};
    let _port = PORT_53682.lock().unwrap_or_else(|e| e.into_inner());
    let base = TempDir::new("login");
    let rclone = Arc::new(Rclone::start(&sidecar(), &base.0).unwrap());
    let cancel = Arc::new(AtomicBool::new(false));
    let worker = {
        let (rclone, cancel) = (Arc::clone(&rclone), Arc::clone(&cancel));
        std::thread::spawn(move || {
            let mut pages = Vec::new();
            let result = login::run(&rclone, &umzug_lib::onedrive::login_spec("de"), &cancel, Duration::from_secs(30), &mut |p| {
                pages.push(p.to_owned());
                cancel.store(true, Ordering::Relaxed);
            });
            (result.err(), pages)
        })
    };
    let (error, pages) = worker.join().unwrap();
    assert_eq!(error, Some(LoginError::Cancelled));
    assert_eq!(pages.len(), 1);
    assert!(pages[0].starts_with("http://127.0.0.1:53682/auth?state="), "{pages:?}");
    assert_eq!(rclone.call("config/oauthstatus", json!({})).unwrap()["status"], "stopped");
    assert!(rclone.call("config/get", json!({"name": LOGIN_REMOTE})).map(|c| c.as_object().is_none_or(|o| o.is_empty())).unwrap_or(true));
    // A login that is never finished ends at the deadline.
    let never = AtomicBool::new(false);
    let late = login::run(&rclone, &umzug_lib::onedrive::login_spec("en"), &never, Duration::from_millis(600), &mut |_| {});
    assert_eq!(late.err(), Some(LoginError::Expired));
}

/// rclone's sign-in page has one fixed port: one login test at a time.
static PORT_53682: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A GET to rclone's sign-in page on this Mac; the whole answer, or "" if
/// rclone closed the connection without one.
fn callback(path: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect("127.0.0.1:53682").unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost:53682\r\nConnection: close\r\n\r\n").unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

#[test]
fn a_browser_that_comes_back_more_than_once_gets_the_page_each_time() {
    // Brave sends Microsoft's way back twice at once. Unpatched, rclone
    // closes its page within milliseconds of the first and drops or
    // refuses the rest (#37). With a made-up code: no account, Microsoft
    // just refuses it.
    use std::sync::atomic::AtomicBool;
    use umzug_lib::rclone::login;
    let _port = PORT_53682.lock().unwrap_or_else(|e| e.into_inner());
    let base = TempDir::new("login-twice");
    let rclone = Rclone::start(&sidecar(), &base.0).unwrap();
    let never = AtomicBool::new(false);
    let mut answers = Vec::new();
    let result = login::run(&rclone, &umzug_lib::onedrive::login_spec("de"), &never, Duration::from_secs(30), &mut |page| {
        let state = page.split("state=").nth(1).unwrap().to_owned();
        let path = format!("/?code=made-up&state={state}");
        let all: Vec<_> = (0..3).map(|_| { let p = path.clone(); std::thread::spawn(move || callback(&p)) }).collect();
        answers = all.into_iter().map(|t| t.join().unwrap()).collect();
        // And one a moment later, when rclone already has the code.
        std::thread::sleep(Duration::from_millis(300));
        answers.push(callback(&path));
    });
    assert!(result.is_err(), "a made-up code cannot sign in");
    assert_eq!(answers.len(), 4);
    for answer in &answers {
        assert!(answer.starts_with("HTTP/1.1 200"), "no page: {answer:?}");
        assert!(answer.contains("Angemeldet"), "{answer}");
    }
    // Then rclone lets the port go again, for the next login.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while std::net::TcpStream::connect("127.0.0.1:53682").is_ok() {
        assert!(std::time::Instant::now() < until, "rclone keeps port 53682");
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn starts_again_after_rclone_was_killed() {
    let tmp = TempDir::new("again");
    let old = Rclone::start(&sidecar(), &tmp.0).unwrap();
    old.redactor().add("geheim-wert-123");
    let pid = old.pid().unwrap();
    assert!(Command::new("/bin/kill").args(["-9", &pid.to_string()]).status().unwrap().success());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while old.alive() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!old.alive());
    assert!(old.call("core/version", json!({})).is_err());

    let again = old.start_again().unwrap();
    assert!(again.alive());
    assert_ne!(again.pid(), Some(pid));
    // The old one going away must not take the new one's socket with it.
    drop(old);
    assert!(again.call("core/version", json!({})).is_ok());
    assert_eq!(again.redactor().apply("x geheim-wert-123 y"), "x *** y", "the redactor is kept");
}

/// Plays the app for `rclone_ends_when_the_app_is_killed`: starts rclone,
/// says its PID and waits to be killed. Runs only when asked by name.
#[test]
#[ignore = "helper: started by rclone_ends_when_the_app_is_killed"]
fn helper_app_that_starts_rclone() {
    let Ok(base) = std::env::var("UMZUG_TEST_BASE") else { return };
    let rclone = Rclone::start(&sidecar(), Path::new(&base)).unwrap();
    fs::write(Path::new(&base).join("rclone-pid.txt"), rclone.pid().unwrap().to_string()).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn rclone_ends_when_the_app_is_killed() {
    use std::process::Stdio;
    let base = TempDir::new("watch");
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "helper_app_that_starts_rclone", "--ignored", "--test-threads=1"])
        .env("UMZUG_TEST_BASE", &base.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let said = base.0.join("rclone-pid.txt");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let pid = loop {
        if let Some(pid) = fs::read_to_string(&said).ok().and_then(|p| p.trim().parse::<u32>().ok()) {
            break pid;
        }
        assert!(std::time::Instant::now() < deadline, "the helper did not start rclone");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(running(pid));

    assert!(Command::new("/bin/kill").args(["-9", &app.id().to_string()]).status().unwrap().success());
    app.wait().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while running(pid) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!running(pid), "rclone {pid} still runs after the app was killed");
}

#[test]
fn stopping_ends_the_watcher_too() {
    let base = TempDir::new("watch-stop");
    let rclone = Rclone::start(&sidecar(), &base.0).unwrap();
    let watchers = || {
        let out = Command::new("/usr/bin/pgrep").args(["-f", &format!("umzug-watch {} ", rclone.pid().unwrap())]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().count()
    };
    assert_eq!(watchers(), 1);
    let pid = rclone.pid().unwrap();
    rclone.stop();
    let out = Command::new("/usr/bin/pgrep").args(["-f", &format!("umzug-watch {pid} ")]).output().unwrap();
    assert!(out.stdout.is_empty(), "the watcher is gone");
}
