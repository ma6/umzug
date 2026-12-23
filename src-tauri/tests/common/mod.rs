//! Shared helpers for integration tests, and the guard that keeps them on
//! test data: secrets come only from the test keychain service, servers
//! only from the local test Nextcloud (docs/testumgebung.md).
#![allow(dead_code)]

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// Keychain service of everything tests may read or write. The app's own
/// service is never touched by tests.
pub const TEST_SERVICE: &str = "com.martin-gude.umzug.test";

/// Ports of the local test Nextcloud (test/nextcloud/compose.yml) and the
/// instance behind each one.
const NEXTCLOUD: [(u16, &str); 3] = [(8081, "a"), (8082, "b"), (8083, "a")];

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

pub fn sidecar() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/rclone-aarch64-apple-darwin");
    assert!(path.is_file(), "run scripts/build-rclone.sh first: {}", path.display());
    path
}

pub fn unique(label: &str) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{label}-{nanos:x}")
}

/// A folder below the system temp folder, removed when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(label: &str) -> TempDir {
        let path = std::env::temp_dir().join(unique(&format!("umzug-{label}-{}", std::process::id())));
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A secret that a setup script stored for tests, read from the test
/// service only. Panics if it is missing.
pub fn test_secret(name: &str) -> String {
    assert!(
        name.starts_with("nextcloud-") || name.starts_with("onedrive-"),
        "test_secret reads only entries of the test setup, not {name}"
    );
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", TEST_SERVICE, "-a", name, "-w"])
        .output()
        .unwrap();
    assert!(out.status.success(), "no test secret {name} in {TEST_SERVICE}: see docs/testumgebung.md");
    String::from_utf8(out.stdout).unwrap().trim_end_matches('\n').to_owned()
}

/// Panics unless `url` points at the local test Nextcloud. Returns the
/// instance (`a` or `b`).
pub fn guard_nextcloud(url: &str) -> &'static str {
    for (port, instance) in NEXTCLOUD {
        let base = format!("http://127.0.0.1:{port}/");
        if url.starts_with(&base) && !url[base.len()..].contains('@') {
            return instance;
        }
    }
    panic!("refusing to test against {url}: only the local test Nextcloud (http://127.0.0.1:8081-8083) is allowed");
}

/// Panics unless `user` is the OneDrive test account entered as
/// `onedrive-allowed-user` in the test service.
pub fn guard_onedrive(user: &str) {
    let allowed = test_secret("onedrive-allowed-user");
    assert!(
        !allowed.is_empty() && allowed.eq_ignore_ascii_case(user.trim()),
        "refusing to test against OneDrive account {user}: only the test account in onedrive-allowed-user is allowed"
    );
}

/// A test Nextcloud account: WebDAV address and app password.
pub struct Nextcloud {
    pub url: String,
    pub user: String,
    pub pass: String,
}

impl Nextcloud {
    pub fn new(port: u16, user: &str) -> Nextcloud {
        let url = format!("http://127.0.0.1:{port}/remote.php/dav/files/{user}");
        let instance = guard_nextcloud(&url);
        let pass = test_secret(&format!("nextcloud-{instance}-{user}"));
        Nextcloud { url, user: user.to_owned(), pass }
    }

    /// Deletes `folder` in the account with plain WebDAV, past rclone and
    /// its allowlist: only for cleaning up after a test. The password goes
    /// to curl on stdin, not in its arguments.
    pub fn delete(&self, folder: &str) {
        assert!(!folder.is_empty() && !folder.contains(".."), "refusing to delete {folder:?}");
        let mut curl = Command::new("/usr/bin/curl")
            .args(["-s", "-o", "/dev/null", "-K", "-", "-X", "DELETE"])
            .arg(format!("{}/{folder}", self.url))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(curl.stdin.take().unwrap(), "user = \"{}:{}\"", self.user, self.pass).unwrap();
        let _ = curl.wait();
    }

    /// Replaces the file at `path` with `content` by plain WebDAV, past
    /// rclone: only to spoil a copy in a test folder. Test data only.
    pub fn spoil(&self, path: &str, content: &Path) {
        assert!(!path.is_empty() && !path.contains(".."), "refusing to write {path:?}");
        let mut curl = Command::new("/usr/bin/curl")
            .args(["-s", "-f", "-o", "/dev/null", "-K", "-", "-T"])
            .arg(content)
            .arg(format!("{}/{}", self.url, path.replace('%', "%25").replace(' ', "%20")))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(curl.stdin.take().unwrap(), "user = \"{}:{}\"", self.user, self.pass).unwrap();
        assert!(curl.wait().unwrap().success(), "spoiling {path} failed");
    }
}

/// Runs scripts/make-fixtures.sh into `dir`, which must not exist yet.
pub fn make_fixtures(dir: &Path) {
    let status = Command::new(repo().join("scripts/make-fixtures.sh")).arg(dir).stdout(Stdio::null()).status().unwrap();
    assert!(status.success(), "make-fixtures.sh failed");
}

/// One entry of [`snapshot`].
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub kind: char,
    pub len: u64,
    pub mtime: u64,
    pub content: u64,
}

/// Every file, folder and link below `dir` with size, modification time
/// in seconds and a hash of the content, sorted by path.
pub fn snapshot(dir: &Path) -> Vec<Entry> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<Entry>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            let mtime = meta.modified().unwrap().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let (kind, content) = if meta.is_symlink() {
                ('l', hash(fs::read_link(&path).unwrap().as_os_str().as_encoded_bytes()))
            } else if meta.is_dir() {
                ('d', 0)
            } else {
                ('f', hash(&fs::read(&path).unwrap()))
            };
            out.push(Entry { path: rel, kind, len: if kind == 'd' { 0 } else { meta.len() }, mtime, content });
            if kind == 'd' {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn hash(bytes: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Writes `len` bytes of fixed pseudo-random content (no compression
/// shortcut, same bytes every run).
pub fn write_random(path: &Path, len: usize, mtime: u64) {
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut data = Vec::with_capacity(len);
    while data.len() < len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        data.extend_from_slice(&state.to_le_bytes());
    }
    data.truncate(len);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
    let when = UNIX_EPOCH + std::time::Duration::from_secs(mtime);
    fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
}
