//! Copying a run: the job the person confirmed in the preview
//! (`runs/<id>/job.json`) goes to rclone as one `sync/copy` that leaves the
//! renamed files out, then each renamed file with `copyfile`. Only copy
//! calls, through the allowlist; files in the destination are kept unless
//! the person chose to overwrite them.
//!
//! While a run copies, the Mac does not fall asleep on its own
//! (`caffeinate`). Pausing stops rclone's jobs; going on starts them again,
//! and rclone skips what is done. When the connection drops, the run waits
//! and starts again by itself. Files that failed are tried again one by one
//! before the run counts them as failed.

use crate::accounts::{Accounts, Kind};
use crate::preview::Job;
use crate::rclone::Rclone;
use crate::run::{Reach, Runs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How often files that failed are tried again after the copy.
const RETRIES: usize = 2;

/// Where a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Copying everything that keeps its name.
    Copying,
    /// Copying the renamed files one by one.
    Renaming,
    /// No connection; tries again by itself.
    Waiting,
    Paused,
    Done,
    /// Checking the copied files (see [`crate::verify`]).
    Verifying,
}

/// What the interface shows while a run copies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub bytes: u64,
    /// Bytes of files copied in full: what `state.json` keeps. A file cut
    /// off in the middle starts again from the beginning, so its bytes
    /// would count twice after going on.
    #[serde(skip)]
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub total_files: u64,
    /// Bytes per second, averaged by rclone.
    pub speed: f64,
    /// Seconds left at this speed, if it can be said.
    pub eta: Option<u64>,
    /// Files that failed so far.
    pub failed: u64,
    /// Nothing moved for a while: the provider may be slowing Umzug down,
    /// or the connection is poor. rclone waits and goes on by itself.
    pub slow: bool,
    /// Seconds until the next try, while waiting for a connection.
    pub retry_in: Option<u64>,
}

/// A file that could not be copied, with rclone's (redacted) reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub path: String,
    pub reason: String,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub paused: bool,
    pub failures: Vec<Failure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyError {
    /// No confirmed job for this run.
    MissingJob,
    /// An account of the run is gone or cannot be handed to rclone.
    Account,
    /// rclone ended in the middle (crash); the run goes on after it is
    /// started again.
    Interrupted,
    Failed,
}

impl std::fmt::Display for CopyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "copy: {self:?}")
    }
}

impl std::error::Error for CopyError {}

/// Knobs of a run. Defaults for the app; tests slow it down.
#[derive(Debug, Clone)]
pub struct Options {
    /// rclone's bandwidth limit, e.g. `"2M"`; none by default (#18).
    pub bwlimit: Option<String>,
    /// How often progress is read.
    pub tick: Duration,
    /// How long nothing may move before the run counts as slow.
    pub slow_after: Duration,
    /// First wait without a connection; doubles up to `max_wait`.
    pub first_wait: Duration,
    pub max_wait: Duration,
    /// Wait before each new try of files that failed (#39).
    pub retry_wait: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            bwlimit: None,
            tick: Duration::from_secs(1),
            slow_after: Duration::from_secs(30),
            first_wait: Duration::from_secs(30),
            max_wait: Duration::from_secs(5 * 60),
            retry_wait: Duration::from_secs(10),
        }
    }
}

/// Reads `path: Failed to copy: reason` from an rclone error line.
pub fn parse_failure(line: &str) -> Option<Failure> {
    let rest = &line[line.find(" ERROR : ")? + " ERROR : ".len()..];
    for marker in [": Failed to copy: ", ": Failed to set modification time: ", ": corrupted on transfer"] {
        if let Some(at) = rest.find(marker) {
            let reason = plain(&rest[at + 2..]);
            return Some(Failure { path: rest[..at].to_owned(), reason });
        }
    }
    None
}

/// A reason as text: a server's HTML page loses its tags, whitespace is
/// folded, repeated parts (title and heading) are said once.
fn plain(reason: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in reason.chars() {
        match c {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    // "413 Request Entity Too Large 413 Request Entity Too Large nginx"
    for len in (2..=words.len() / 2).rev() {
        for start in 0..=words.len() - 2 * len {
            if words[start..start + len] == words[start + len..start + 2 * len] {
                let mut kept = words[..start + len].to_vec();
                kept.extend_from_slice(&words[start + 2 * len..]);
                return kept.join(" ");
            }
        }
    }
    words.join(" ")
}

/// Keeps the Mac from falling asleep on its own while it lives. With `-w`
/// caffeinate also ends when Umzug does, even after a crash.
struct Awake(Option<std::process::Child>);

impl Awake {
    fn new() -> Awake {
        let child = std::process::Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &std::process::id().to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
        Awake(child)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Lets the destination be overwritten for this run only.
struct Overwrite<'a>(&'a Rclone, String);

impl Drop for Overwrite<'_> {
    fn drop(&mut self) {
        self.0.forbid_overwrite(&self.1);
    }
}

/// What one rclone job did.
enum Ended {
    Ok,
    Paused,
    /// rclone is gone.
    Interrupted,
    /// Failed; the text is rclone's (redacted) error.
    Failed(String),
}

struct Runner<'a> {
    rclone: &'a Rclone,
    options: &'a Options,
    stop: &'a AtomicBool,
    group: String,
    progress: Progress,
    failures: BTreeMap<String, String>,
    /// Bytes and files copied before this attempt (see `state.json`).
    base: (u64, u64),
    last_bytes: u64,
    last_move: Instant,
}

impl Runner<'_> {
    /// Collects error lines, reads rclone's numbers, tells the interface.
    fn tick(&mut self, report: &mut dyn FnMut(&Progress)) {
        for line in self.rclone.take_errors() {
            if let Some(failure) = parse_failure(&line) {
                self.failures.insert(failure.path, failure.reason);
            }
        }
        if let Ok(stats) = self.rclone.call("core/stats", json!({ "group": self.group })) {
            let bytes = stats["bytes"].as_u64().unwrap_or_default();
            if bytes != self.last_bytes {
                self.last_bytes = bytes;
                self.last_move = Instant::now();
            }
            // After a restart the bytes of the file that was cut off count
            // twice, so the sum is held at the total.
            self.progress.bytes = (self.base.0 + bytes).min(self.progress.total_bytes.max(bytes));
            let started = stats["transferring"].as_array().map_or(0, |t| t.iter().filter_map(|f| f["bytes"].as_u64()).sum::<u64>());
            self.progress.done_bytes = done_bytes(self.base.0, bytes, started, self.progress.total_bytes);
            let files = self.base.1 + stats["transfers"].as_u64().unwrap_or_default();
            self.progress.files = if self.progress.total_files > 0 { files.min(self.progress.total_files) } else { files };
            self.progress.speed = stats["speed"].as_f64().unwrap_or_default();
        }
        let left = self.progress.total_bytes.saturating_sub(self.progress.bytes);
        self.progress.eta = (self.progress.speed > 1.0).then(|| (left as f64 / self.progress.speed) as u64);
        self.progress.slow = self.last_move.elapsed() >= self.options.slow_after;
        self.progress.failed = self.failures.len() as u64;
        report(&self.progress);
    }

    /// Runs one rc call as a job and follows it until it ends or the
    /// person pauses.
    fn follow(&mut self, path: &str, params: Value, report: &mut dyn FnMut(&Progress)) -> Ended {
        let job = match self.rclone.call_async(path, params) {
            Ok(job) => job,
            Err(_) if !self.rclone.alive() => return Ended::Interrupted,
            Err(e) => return Ended::Failed(e.to_string()),
        };
        self.last_move = Instant::now();
        loop {
            if self.stop.load(Ordering::Relaxed) {
                let _ = self.rclone.call("job/stopgroup", json!({ "group": self.group }));
                let _ = self.rclone.wait_job(job, Duration::from_millis(100));
                self.rclone.take_errors();
                return Ended::Paused;
            }
            let status = match self.rclone.call("job/status", json!({ "jobid": job })) {
                Ok(status) => status,
                Err(_) if !self.rclone.alive() => return Ended::Interrupted,
                Err(e) => return Ended::Failed(e.to_string()),
            };
            self.tick(report);
            if status["finished"].as_bool() == Some(true) {
                return if status["success"].as_bool() == Some(true) {
                    Ended::Ok
                } else {
                    Ended::Failed(self.rclone.redactor().apply(status["error"].as_str().unwrap_or("unknown error")))
                };
            }
            sleep_unless(self.stop, self.options.tick);
        }
    }

    /// After a failed job: if a side cannot be reached, waits (longer each
    /// time) and returns true to try again; false if the failure was the
    /// files' own (they are in `failures`).
    fn wait_for_connection(&mut self, fses: &[String], attempt: &mut u32, report: &mut dyn FnMut(&Progress)) -> bool {
        let unreachable = fses.iter().any(|fs| match self.rclone.call("operations/about", json!({ "fs": fs })) {
            Ok(_) => false,
            Err(e) => crate::run::reach(&e.to_string()) == Reach::Unreachable,
        });
        if !unreachable {
            return false;
        }
        let wait = self.options.first_wait.saturating_mul(2u32.saturating_pow(*attempt)).min(self.options.max_wait);
        *attempt += 1;
        let until = Instant::now() + wait;
        let previous = self.progress.phase;
        self.progress.phase = Phase::Waiting;
        while Instant::now() < until && !self.stop.load(Ordering::Relaxed) {
            self.progress.retry_in = Some(until.saturating_duration_since(Instant::now()).as_secs());
            report(&self.progress);
            sleep_unless(self.stop, self.options.tick.min(until.saturating_duration_since(Instant::now())));
        }
        self.progress.retry_in = None;
        self.progress.phase = previous;
        self.rclone.take_errors();
        true
    }
}

fn sleep_unless(stop: &AtomicBool, total: Duration) {
    let end = Instant::now() + total;
    while Instant::now() < end && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50).min(end.saturating_duration_since(Instant::now())));
    }
}

/// Copies run `id` as confirmed. Calls `report` about once per
/// `options.tick`. Returns when done, or paused because `stop` was set;
/// [`CopyError::Interrupted`] if rclone ended meanwhile, since what it
/// said about the files may then be incomplete.
pub fn run(
    rclone: &Rclone,
    accounts: &Accounts,
    runs: &Runs,
    id: &str,
    stop: &AtomicBool,
    options: &Options,
    report: &mut dyn FnMut(&Progress),
) -> Result<Outcome, CopyError> {
    let result = copy(rclone, accounts, runs, id, stop, options, report);
    if rclone.alive() { result } else { Err(CopyError::Interrupted) }
}

fn copy(
    rclone: &Rclone,
    accounts: &Accounts,
    runs: &Runs,
    id: &str,
    stop: &AtomicBool,
    options: &Options,
    report: &mut dyn FnMut(&Progress),
) -> Result<Outcome, CopyError> {
    let plan = runs.plan(id).map_err(|_| CopyError::MissingJob)?;
    let job: Job = runs.read(id, "job.json").map_err(|_| CopyError::MissingJob)?;
    let source = accounts.get(&plan.source.account).ok_or(CopyError::Account)?;
    let dest = accounts.get(&plan.dest.account).ok_or(CopyError::Account)?;
    accounts.ensure_active(rclone, &source.id).map_err(|_| CopyError::Account)?;
    accounts.ensure_active(rclone, &dest.id).map_err(|_| CopyError::Account)?;
    rclone.mark_source(&source.id);
    let _overwrite = job.overwrite.then(|| {
        rclone.allow_overwrite(&dest.id);
        Overwrite(rclone, dest.id.clone())
    });
    let src_fs = accounts.fs(&source.id, &plan.source.folder).map_err(|_| CopyError::Account)?;
    let dst_fs = accounts.fs(&dest.id, &plan.dest.folder).map_err(|_| CopyError::Account)?;
    let roots = vec![accounts.fs(&source.id, "").map_err(|_| CopyError::Account)?, accounts.fs(&dest.id, "").map_err(|_| CopyError::Account)?];
    let _awake = Awake::new();

    let mut config = json!({
        "IgnoreExisting": !job.overwrite,
        "Transfers": 4,
        "Checkers": 8,
        "Retries": 3,
        "LowLevelRetries": 10,
        "RetriesInterval": "10s",
    });
    if source.kind == Kind::OneDrive || dest.kind == Kind::OneDrive {
        // Microsoft slows down clients that ask too often.
        config["TPSLimit"] = json!(8);
    }
    if let Some(limit) = &options.bwlimit {
        config["BwLimit"] = json!(limit);
    }

    rclone.take_errors();
    // Numbers of an earlier attempt in this rclone would count twice.
    let _ = rclone.call("core/stats-reset", json!({ "group": id }));
    let base = runs.state(id).map(|s| (s.copied_bytes, s.copied_files)).unwrap_or_default();
    let mut runner = Runner {
        rclone,
        options,
        stop,
        group: id.to_owned(),
        progress: Progress {
            phase: Phase::Copying,
            bytes: base.0.min(job.bytes),
            done_bytes: base.0.min(job.bytes),
            total_bytes: job.bytes,
            files: base.1,
            total_files: job.files,
            speed: 0.0,
            eta: None,
            failed: 0,
            slow: false,
            retry_in: None,
        },
        failures: BTreeMap::new(),
        base,
        last_bytes: 0,
        last_move: Instant::now(),
    };

    // Everything that keeps its name, in one job.
    let mut attempt = 0;
    loop {
        let params = json!({
            "srcFs": src_fs,
            "dstFs": dst_fs,
            "createEmptySrcDirs": true,
            "_group": id,
            "_config": config,
            "_filter": { "FilterRule": job.leave_out.iter().chain(&job.exclude).collect::<Vec<_>>() },
        });
        match runner.follow("sync/copy", params, report) {
            Ended::Ok => {
                // rclone's own retries succeeded: earlier failures are gone.
                runner.failures.clear();
                break;
            }
            Ended::Paused => return Ok(paused(&mut runner, report)),
            Ended::Interrupted => return Err(CopyError::Interrupted),
            Ended::Failed(_) => {
                if !runner.wait_for_connection(&roots, &mut attempt, report) {
                    break;
                }
                if stop.load(Ordering::Relaxed) {
                    return Ok(paused(&mut runner, report));
                }
            }
        }
    }

    // Files that failed once, one by one: a connection cut off in the
    // middle of an upload is often fine the next time. rclone's `Retries`
    // only work on its command line, not for `sync/copy` over rc (#39).
    for _ in 0..RETRIES {
        if runner.failures.is_empty() {
            break;
        }
        sleep_unless(stop, options.retry_wait);
        if stop.load(Ordering::Relaxed) {
            return Ok(paused(&mut runner, report));
        }
        let failed: Vec<String> = runner.failures.keys().cloned().collect();
        for path in failed {
            let params = json!({
                "srcFs": src_fs,
                "srcRemote": path,
                "dstFs": dst_fs,
                "dstRemote": path,
                "_group": id,
                "_config": { "IgnoreExisting": !job.overwrite, "LowLevelRetries": 10 },
            });
            match runner.follow("operations/copyfile", params, report) {
                Ended::Ok => {
                    runner.failures.remove(&path);
                }
                Ended::Paused => return Ok(paused(&mut runner, report)),
                Ended::Interrupted => return Err(CopyError::Interrupted),
                Ended::Failed(reason) => {
                    runner.failures.entry(path).or_insert(reason);
                }
            }
        }
        runner.progress.failed = runner.failures.len() as u64;
    }

    // The renamed files, one by one, with the names the preview showed.
    runner.progress.phase = Phase::Renaming;
    for (from, to) in &job.renamed {
        let mut attempt = 0;
        loop {
            let params = json!({
                "srcFs": src_fs,
                "srcRemote": from,
                "dstFs": dst_fs,
                "dstRemote": to,
                "_group": id,
                "_config": { "IgnoreExisting": !job.overwrite, "Retries": 3, "LowLevelRetries": 10 },
            });
            match runner.follow("operations/copyfile", params, report) {
                Ended::Ok => break,
                Ended::Paused => return Ok(paused(&mut runner, report)),
                Ended::Interrupted => return Err(CopyError::Interrupted),
                Ended::Failed(reason) => {
                    if runner.wait_for_connection(&roots, &mut attempt, report) && !stop.load(Ordering::Relaxed) {
                        continue;
                    }
                    if stop.load(Ordering::Relaxed) {
                        return Ok(paused(&mut runner, report));
                    }
                    runner.failures.insert(from.clone(), reason);
                    break;
                }
            }
        }
    }

    runner.progress.phase = Phase::Done;
    runner.tick(report);
    let failures = runner.failures.into_iter().map(|(path, reason)| Failure { path, reason }).collect();
    Ok(Outcome { paused: false, failures })
}

/// Bytes of files copied in full: what came before, plus this time's bytes
/// without those of files still in transfer; never above the total.
fn done_bytes(base: u64, bytes: u64, in_transfer: u64, total: u64) -> u64 {
    let done = base + bytes.saturating_sub(in_transfer);
    if total > 0 { done.min(total) } else { done }
}

fn paused(runner: &mut Runner, report: &mut dyn FnMut(&Progress)) -> Outcome {
    runner.progress.phase = Phase::Paused;
    runner.progress.slow = false;
    runner.progress.speed = 0.0;
    runner.progress.eta = None;
    report(&runner.progress);
    Outcome { paused: true, failures: runner.failures.iter().map(|(p, r)| Failure { path: p.clone(), reason: r.clone() }).collect() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_only_bytes_of_files_copied_in_full() {
        use super::done_bytes;
        // 30 MB before; now 12 MB moved, 5 MB of them in a file not done.
        assert_eq!(done_bytes(30, 12, 5, 100), 37);
        assert_eq!(done_bytes(30, 4, 5, 100), 30, "never below what came before");
        assert_eq!(done_bytes(90, 20, 0, 100), 100, "never above the total");
        assert_eq!(done_bytes(10, 5, 0, 0), 15, "total not known yet");
    }

    use super::*;

    #[test]
    fn reads_failures_from_rclone_lines() {
        let line = "2026/12/23 10:00:00 ERROR : Verboten/Doppel: punkt.txt: Failed to copy: 413 Request Entity Too Large";
        assert_eq!(
            parse_failure(line),
            Some(Failure { path: "Verboten/Doppel: punkt.txt".into(), reason: "Failed to copy: 413 Request Entity Too Large".into() })
        );
        let quota = "2026/12/23 10:00:00 ERROR : Gross/60 MB.bin: Failed to copy: Insufficient Storage: 507";
        assert_eq!(parse_failure(quota).unwrap().path, "Gross/60 MB.bin");
        let html = "2026/12/23 10:00:00 ERROR : 2 MB.bin: Failed to copy: unchunked simple update failed: <html> <head><title>413 Request Entity Too Large</title></head> <body> <center><h1>413 Request Entity Too Large</h1></center> <hr><center>nginx</center> </body> </html>";
        assert_eq!(parse_failure(html).unwrap().reason, "Failed to copy: unchunked simple update failed: 413 Request Entity Too Large nginx");
        assert_eq!(parse_failure("2026/12/23 10:00:00 ERROR : Attempt 1/3 failed with 2 errors and: x"), None);
        assert_eq!(parse_failure("2026/12/23 10:00:00 NOTICE : Verknüpfung: Can't follow symlink"), None);
    }

    #[test]
    fn keeps_the_mac_awake_and_lets_go() {
        let awake = Awake::new();
        let pid = awake.0.as_ref().map(std::process::Child::id).expect("caffeinate runs");
        drop(awake);
        let alive = std::process::Command::new("/bin/kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().unwrap().success();
        assert!(!alive, "caffeinate should end with the run");
    }
}
