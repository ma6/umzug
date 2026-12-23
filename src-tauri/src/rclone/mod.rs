//! Umzug's control of its rclone sidecar: [`Rclone`] starts `rclone rcd`
//! (see `daemon`) and sends rc calls over its unix socket (see `client`),
//! each one checked by the [`allowlist`] first.

pub mod allowlist;
pub mod login;
mod client;
mod daemon;
pub mod redact;

pub use allowlist::{Denied, Roles};
pub use client::CallError;
pub use daemon::StartError;
pub use redact::Redactor;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

#[derive(Debug)]
pub enum RcError {
    /// The allowlist refused the call; nothing was sent to rclone.
    Denied(Denied),
    Call(CallError),
    /// A job ended with an error.
    Job(String),
}

impl std::fmt::Display for RcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RcError::Denied(d) => write!(f, "{d}"),
            RcError::Call(c) => write!(f, "{c}"),
            RcError::Job(e) => write!(f, "rclone job failed: {e}"),
        }
    }
}

impl std::error::Error for RcError {}

/// The running rclone sidecar. Ends rclone when dropped.
pub struct Rclone {
    daemon: Mutex<daemon::Daemon>,
    socket: PathBuf,
    roles: RwLock<Roles>,
    redactor: Arc<Redactor>,
    binary: PathBuf,
    base: PathBuf,
}

impl Rclone {
    /// Starts `binary` (the sidecar next to the app's executable) with its
    /// files under `base` (the app data folder) and waits until it answers.
    pub fn start(binary: &Path, base: &Path) -> Result<Rclone, StartError> {
        Rclone::start_with(binary, base, Arc::new(Redactor::default()))
    }

    fn start_with(binary: &Path, base: &Path, redactor: Arc<Redactor>) -> Result<Rclone, StartError> {
        let daemon = daemon::Daemon::start(binary, base, Arc::clone(&redactor), |socket| {
            client::post(socket, "core/version", &json!({})).is_ok()
        })?;
        let socket = daemon.socket.clone();
        Ok(Rclone {
            daemon: Mutex::new(daemon),
            socket,
            roles: RwLock::new(Roles::default()),
            redactor,
            binary: binary.to_path_buf(),
            base: base.to_path_buf(),
        })
    }

    /// A new rclone in place of this one after it ended (crash): same
    /// files, same redactor, no accounts and no roles yet. Ends this one
    /// first.
    pub fn start_again(&self) -> Result<Rclone, StartError> {
        self.stop();
        Rclone::start_with(&self.binary, &self.base, Arc::clone(&self.redactor))
    }

    /// The sidecar's path for the running app: next to its executable
    /// (`Contents/MacOS/rclone` in the bundle, `target/<profile>/rclone` in
    /// development, where Tauri copies it).
    pub fn sidecar_path() -> std::io::Result<PathBuf> {
        let exe = std::env::current_exe()?;
        Ok(exe.with_file_name("rclone"))
    }

    /// Sends one rc call after the allowlist approved it. Error texts are
    /// redacted: they may be shown or written to a report.
    pub fn call(&self, path: &str, params: Value) -> Result<Value, RcError> {
        allowlist::check(path, &params, &self.roles.read().expect("roles lock")).map_err(RcError::Denied)?;
        client::post(&self.socket, path, &params).map_err(|e| RcError::Call(self.redact_call_error(e)))
    }

    /// Registers secret values that must never appear in output.
    pub fn redactor(&self) -> &Redactor {
        &self.redactor
    }

    fn redact_call_error(&self, e: CallError) -> CallError {
        match e {
            CallError::Rclone { status, message } => CallError::Rclone { status, message: self.redactor.apply(&message) },
            CallError::Protocol(m) => CallError::Protocol(self.redactor.apply(&m)),
            other => other,
        }
    }

    /// Starts a call as a job and returns its ID.
    pub fn call_async(&self, path: &str, mut params: Value) -> Result<u64, RcError> {
        if let Value::Object(map) = &mut params {
            map.insert("_async".into(), Value::Bool(true));
        }
        let answer = self.call(path, params)?;
        answer
            .get("jobid")
            .and_then(Value::as_u64)
            .ok_or_else(|| RcError::Call(CallError::Protocol("no jobid".into())))
    }

    /// Waits until job `id` has finished and returns its status; an error
    /// if the job failed.
    pub fn wait_job(&self, id: u64, poll: Duration) -> Result<Value, RcError> {
        loop {
            let status = self.call("job/status", json!({ "jobid": id }))?;
            if status.get("finished").and_then(Value::as_bool) == Some(true) {
                return if status.get("success").and_then(Value::as_bool) == Some(true) {
                    Ok(status)
                } else {
                    let error = status.get("error").and_then(Value::as_str).unwrap_or("unknown error");
                    Err(RcError::Job(self.redactor.apply(error)))
                };
            }
            std::thread::sleep(poll);
        }
    }

    /// Marks an account as a source: from now on it may only be read.
    pub fn mark_source(&self, remote: &str) {
        self.roles.write().expect("roles lock").mark_source(remote);
    }

    pub fn unmark_source(&self, remote: &str) {
        self.roles.write().expect("roles lock").unmark_source(remote);
    }

    /// Lets copies replace differing files in `remote`: only after the
    /// person chose "overwrite" in the preview, and only for that run.
    pub fn allow_overwrite(&self, remote: &str) {
        self.roles.write().expect("roles lock").allow_overwrite(remote);
    }

    pub fn forbid_overwrite(&self, remote: &str) {
        self.roles.write().expect("roles lock").forbid_overwrite(remote);
    }

    /// The error lines rclone wrote since the last call (`ERROR : …`),
    /// redacted. A run reads them to know which files failed and why.
    pub fn take_errors(&self) -> Vec<String> {
        self.daemon.lock().expect("daemon lock").take_errors()
    }

    /// Whether rclone still runs. After a crash the app starts a new one.
    pub fn alive(&self) -> bool {
        self.daemon.lock().expect("daemon lock").alive()
    }

    /// rclone's process ID while it runs.
    pub fn pid(&self) -> Option<u32> {
        self.daemon.lock().expect("daemon lock").pid()
    }

    /// The last lines rclone wrote to stderr, for error messages.
    pub fn log_tail(&self, lines: usize) -> String {
        self.daemon.lock().expect("daemon lock").log_tail(lines)
    }

    /// Ends rclone: `core/quit`, then the process if it does not go.
    pub fn stop(&self) {
        self.daemon.lock().expect("daemon lock").stop(|socket| {
            let _ = client::post(socket, "core/quit", &json!({}));
        });
    }
}

impl Drop for Rclone {
    fn drop(&mut self) {
        self.stop();
    }
}
