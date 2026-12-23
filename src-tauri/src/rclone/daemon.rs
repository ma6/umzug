//! Starting and stopping `rclone rcd` on a private unix socket.
//!
//! - No config file (`--config ""`): accounts live in rclone's memory only.
//! - The socket sits in a folder only this user can open (`0700`); unix
//!   sockets skip rclone's rc login, so no password ever shows up in the
//!   process list. `--rc-no-auth` is still needed for `config/*`.
//! - The environment is cleared: no `RCLONE_*` value from outside reaches
//!   the sidecar.
//! - Files are named after the app's own process ID, so the dev build and
//!   the installed app never touch each other's rclone. A pidfile lets the
//!   next start end an rclone left behind by a crash, but only if it really
//!   is our sidecar.
//! - A watcher ends rclone as soon as the app is gone, even after
//!   `kill -9`: a tiny shell that waits on a pipe whose other end only the
//!   app holds. When the app dies, the system closes the pipe, and the
//!   watcher ends rclone (only if that PID still runs our binary).

use std::collections::VecDeque;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// macOS limits unix socket paths to 104 bytes including the final NUL.
const SOCKET_PATH_MAX: usize = 103;
const READY_TIMEOUT: Duration = Duration::from_secs(5);
const QUIT_TIMEOUT: Duration = Duration::from_secs(2);
/// Lines of rclone's stderr kept in memory for error messages.
const LOG_LINES: usize = 200;
/// Error lines kept until someone takes them (a run reads them every
/// second); beyond this, the oldest go.
const ERROR_LINES: usize = 100_000;
/// Longest error kept, with its continuation lines.
const ERROR_LENGTH: usize = 4000;

pub struct Daemon {
    child: Option<Child>,
    /// Ends rclone when the app dies; see [`watch`].
    watcher: Option<Child>,
    pub(super) socket: PathBuf,
    pidfile: PathBuf,
    log: Arc<Mutex<VecDeque<String>>>,
    errors: Arc<Mutex<VecDeque<String>>>,
}

#[derive(Debug)]
pub enum StartError {
    Io(std::io::Error),
    /// rclone ended or did not answer in time; with its last output.
    NotReady(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Io(e) => write!(f, "rclone could not be started: {e}"),
            StartError::NotReady(log) => write!(f, "rclone did not start: {log}"),
        }
    }
}

impl std::error::Error for StartError {}

impl From<std::io::Error> for StartError {
    fn from(e: std::io::Error) -> Self {
        StartError::Io(e)
    }
}

impl Daemon {
    /// Starts `binary rcd` with its socket, cache and home under `base`
    /// (the app data folder), after ending what a crash left behind.
    /// `ready` is asked until it succeeds or the time is up.
    /// Every stderr line passes `redactor` before it is kept.
    pub fn start(
        binary: &Path,
        base: &Path,
        redactor: Arc<super::Redactor>,
        ready: impl Fn(&Path) -> bool,
    ) -> Result<Daemon, StartError> {
        let run = private_dir(&base.join("run"))?;
        let cache = private_dir(&base.join("cache"))?;
        clean_up_after_crash(&run, binary);

        let me = std::process::id();
        let mut socket = run.join(format!("rc-{me}.sock"));
        if socket.as_os_str().len() > SOCKET_PATH_MAX {
            // Shared by every base with a long path: the base's hash keeps
            // two daemons of one process (tests) apart.
            let short = private_dir(&std::env::temp_dir().join("umzug-rc"))?;
            let mut hasher = DefaultHasher::new();
            base.hash(&mut hasher);
            socket = short.join(format!("rc-{me}-{:016x}.sock", hasher.finish()));
        }
        let _ = fs::remove_file(&socket);

        let mut child = Command::new(binary)
            .arg("rcd")
            .args(["--config", ""])
            .arg("--rc-addr")
            .arg(format!("unix://{}", socket.display()))
            // Over a unix socket rclone skips its login anyway, but still
            // refuses config/* unless told there is no login; the 0700
            // folder is what protects the socket.
            .arg("--rc-no-auth")
            .arg("--cache-dir")
            .arg(&cache)
            .args(["--log-level", "NOTICE"])
            .env_clear()
            .env("HOME", base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        let log = Arc::new(Mutex::new(VecDeque::with_capacity(LOG_LINES)));
        let errors = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(stderr) = child.stderr.take() {
            let (log, errors) = (Arc::clone(&log), Arc::clone(&errors));
            std::thread::spawn(move || {
                // An error message may span lines (a server's HTML page):
                // lines without a timestamp belong to the error before.
                let mut in_error = false;
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let line = redactor.apply(&line);
                    let starts_entry = line.as_bytes().get(4) == Some(&b'/') && line.as_bytes()[..4].iter().all(u8::is_ascii_digit);
                    if line.contains(" ERROR : ") {
                        let mut errors = errors.lock().expect("errors lock");
                        if errors.len() == ERROR_LINES {
                            errors.pop_front();
                        }
                        errors.push_back(line.clone());
                        in_error = true;
                    } else if starts_entry {
                        in_error = false;
                    } else if in_error {
                        let mut errors = errors.lock().expect("errors lock");
                        if let Some(last) = errors.back_mut().filter(|last| last.len() < ERROR_LENGTH) {
                            last.push(' ');
                            last.push_str(line.trim());
                        }
                    }
                    let mut log = log.lock().expect("log lock");
                    if log.len() == LOG_LINES {
                        log.pop_front();
                    }
                    log.push_back(line);
                }
            });
        }

        let watcher = match watch(child.id(), binary) {
            Ok(watcher) => watcher,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.into());
            }
        };
        let pidfile = run.join(format!("rclone-{me}.pid"));
        fs::write(&pidfile, format!("{} {}\n", child.id(), socket.display()))?;
        let mut daemon = Daemon { child: Some(child), watcher: Some(watcher), socket, pidfile, log, errors };

        let deadline = Instant::now() + READY_TIMEOUT;
        loop {
            if daemon.socket.exists() && ready(&daemon.socket) {
                return Ok(daemon);
            }
            let exited = daemon.child.as_mut().and_then(|c| c.try_wait().ok().flatten()).is_some();
            if exited || Instant::now() > deadline {
                let log = daemon.log_tail(5);
                daemon.stop(|_| ());
                return Err(StartError::NotReady(if log.is_empty() { "no output".into() } else { log }));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Whether rclone still runs (it may have crashed or been killed).
    pub fn alive(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_none())
    }

    /// The process ID of rclone, while it runs.
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// The last `n` lines rclone wrote to stderr.
    pub fn log_tail(&self, n: usize) -> String {
        let log = self.log.lock().expect("log lock");
        log.iter().skip(log.len().saturating_sub(n)).cloned().collect::<Vec<_>>().join("\n")
    }

    /// The error lines rclone wrote since the last call, redacted.
    pub fn take_errors(&self) -> Vec<String> {
        self.errors.lock().expect("errors lock").drain(..).collect()
    }

    /// Asks rclone to quit via `quit`, waits briefly, then ends it; removes
    /// socket and pidfile. Safe to call more than once: only the first call
    /// removes the files, which an rclone started again in their place
    /// uses.
    pub fn stop(&mut self, quit: impl FnOnce(&Path)) {
        // The watcher goes first: once rclone is gone, its PID may be
        // someone else's.
        if let Some(mut watcher) = self.watcher.take() {
            let _ = watcher.kill();
            let _ = watcher.wait();
        }
        let Some(mut child) = self.child.take() else { return };
        {
            if child.try_wait().ok().flatten().is_none() {
                quit(&self.socket);
                let deadline = Instant::now() + QUIT_TIMEOUT;
                while child.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                }
                if child.try_wait().ok().flatten().is_none() {
                    let _ = child.kill();
                }
            }
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.socket);
        let _ = fs::remove_file(&self.pidfile);
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.stop(|_| ());
    }
}

/// Starts the watcher for rclone `pid`: it waits until its stdin closes,
/// which happens when this process ends in any way, then ends `pid` if
/// that still runs `binary`. Only the PID and the binary's path are
/// arguments; nothing secret.
fn watch(pid: u32, binary: &Path) -> std::io::Result<Child> {
    Command::new("/bin/sh")
        .args(["-c", r#"read _; [ "$(/bin/ps -o comm= -p "$1")" = "$2" ] && /bin/kill "$1""#, "umzug-watch"])
        .arg(pid.to_string())
        .arg(binary)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// Creates `dir` (and parents) and makes it readable only by this user.
fn private_dir(dir: &Path) -> std::io::Result<PathBuf> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir.to_path_buf())
}

/// Ends an rclone whose app is gone (crash, force quit) and removes its
/// files. Only a process running exactly `binary` is ended; a pidfile whose
/// app still runs is left alone.
fn clean_up_after_crash(run: &Path, binary: &Path) {
    let Ok(entries) = fs::read_dir(run) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(app_pid) = name.strip_prefix("rclone-").and_then(|n| n.strip_suffix(".pid")) else { continue };
        let Ok(app_pid) = app_pid.parse::<u32>() else { continue };
        if app_pid == std::process::id() || is_alive(app_pid) {
            continue;
        }
        let content = fs::read_to_string(entry.path()).unwrap_or_default();
        let mut parts = content.trim().splitn(2, ' ');
        let rclone_pid = parts.next().and_then(|p| p.parse::<u32>().ok());
        let socket = parts.next().map(PathBuf::from);
        if let Some(pid) = rclone_pid
            && executable_of(pid).is_some_and(|exe| same_file(&exe, binary))
        {
            let _ = Command::new("/bin/kill").arg(pid.to_string()).status();
        }
        // Only a socket named after the dead app, so a damaged pidfile
        // cannot make us delete another file.
        if let Some(socket) = socket
            && socket.file_name().is_some_and(|n| is_socket_of(&n.to_string_lossy(), app_pid))
        {
            let _ = fs::remove_file(socket);
        }
        let _ = fs::remove_file(entry.path());
    }
}

/// `rc-<pid>.sock` or, in the short fallback folder, `rc-<pid>-<hash>.sock`.
fn is_socket_of(name: &str, app_pid: u32) -> bool {
    let Some(rest) = name.strip_prefix(&format!("rc-{app_pid}")).and_then(|r| r.strip_suffix(".sock")) else {
        return false;
    };
    rest.is_empty() || rest.strip_prefix('-').is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn is_alive(pid: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The executable of a process, as `ps` reports it (a full path on macOS).
fn executable_of(pid: u32) -> Option<PathBuf> {
    let out = Command::new("/bin/ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_socket_of;

    #[test]
    fn only_sockets_named_after_the_app_are_its_own() {
        assert!(is_socket_of("rc-42.sock", 42));
        assert!(is_socket_of("rc-42-0123456789abcdef.sock", 42));
        assert!(!is_socket_of("rc-421.sock", 42));
        assert!(!is_socket_of("rc-42-0123.sock", 42));
        assert!(!is_socket_of("rc-42-../../etc/x.sock", 42));
        assert!(!is_socket_of("rc-42.sock.bak", 42));
    }
}
