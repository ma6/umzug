//! Updates that install themselves: the main window finds a new version,
//! this downloads it in the background and keeps it in memory, and
//! `install_prepared` replaces the app when it quits. Nothing here ever
//! asks for a password: where the app may not replace itself, the notice
//! with "Install" stays. macOS only so far.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{AppHandle, Manager, ResourceId, Webview};
use tauri_plugin_updater::Update;

/// Holds the version that could not be installed while quitting. It is
/// offered by hand from then on, not downloaded again at every launch.
const FAILED_FILE: &str = "update-failed.txt";

#[derive(Default)]
pub struct Prepared(Mutex<Slot>);

#[derive(Default)]
struct Slot {
    /// Goes up with every start and every discard, so a download that is
    /// no longer wanted does not end up in `ready`.
    run: u64,
    ready: Option<(Update, Vec<u8>)>,
}

/// Downloads the update the main window found (`rid` from the updater
/// plugin). True: it is installed on quit. False: only by hand.
#[tauri::command]
pub async fn update_prepare(webview: Webview, rid: ResourceId) -> Result<bool, String> {
    let app = webview.app_handle().clone();
    let update = webview.resources_table().get::<Update>(rid).map_err(|e| e.to_string())?;
    let update = Update::clone(&update);
    let run = {
        let prepared = app.state::<Prepared>();
        let mut slot = prepared.0.lock().expect("update lock");
        // Found again by a main window that was closed and opened.
        if slot.ready.as_ref().is_some_and(|(ready, _)| ready.version == update.version) {
            return Ok(true);
        }
        slot.run += 1;
        slot.run
    };
    let version = update.version.clone();
    let handle = app.clone();
    if !crate::blocking(move || may_install(&handle, &version)).await {
        return Ok(false);
    }
    // Checks the signature as well.
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    let prepared = app.state::<Prepared>();
    let mut slot = prepared.0.lock().expect("update lock");
    if slot.run != run {
        return Ok(false);
    }
    slot.ready = Some((update, bytes));
    Ok(true)
}

/// The switch was turned off: nothing is installed on quit.
#[tauri::command]
pub fn update_discard(app: AppHandle) {
    let prepared = app.state::<Prepared>();
    let mut slot = prepared.0.lock().expect("update lock");
    slot.run += 1;
    slot.ready = None;
}

/// Replaces the app if an update is ready. Call at `RunEvent::Exit`, after
/// the app's own clean-up; a restart then starts the new version.
pub fn install_prepared(app: &AppHandle) {
    let Some(prepared) = app.try_state::<Prepared>() else { return };
    let ready = prepared.0.lock().expect("update lock").ready.take();
    let Some((update, bytes)) = ready else { return };
    // Rights may have changed since the download.
    let result = if replaceable() {
        update.install(bytes).map_err(|e| e.to_string())
    } else {
        Err("the app may not be replaced".into())
    };
    if let Err(error) = result {
        eprintln!("update to {} failed: {error}", update.version);
        if let Some(file) = failed_file(app) {
            remember_failed(&file, &update.version);
        }
    }
}

fn may_install(app: &AppHandle, version: &str) -> bool {
    replaceable() && !failed_file(app).is_some_and(|file| failed_before(&file, version))
}

fn failed_file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join(FAILED_FILE))
}

fn failed_before(file: &Path, version: &str) -> bool {
    std::fs::read_to_string(file).is_ok_and(|v| v.trim() == version)
}

fn remember_failed(file: &Path, version: &str) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, version);
}

/// Whether the app can be replaced without a password. Not when it runs
/// from the .dmg or belongs to someone else.
#[cfg(target_os = "macos")]
fn replaceable() -> bool {
    std::env::current_exe().ok().as_deref().and_then(bundle_of).is_some_and(|bundle| bundle_replaceable(&bundle))
}

#[cfg(not(target_os = "macos"))]
fn replaceable() -> bool {
    false
}

/// `X.app` of `X.app/Contents/MacOS/x`; None for a development build.
#[cfg(target_os = "macos")]
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

/// Moving a folder needs the right to write to it and to its parent.
#[cfg(target_os = "macos")]
fn bundle_replaceable(bundle: &Path) -> bool {
    bundle.parent().is_some_and(writable) && writable(bundle)
}

#[cfg(target_os = "macos")]
fn writable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: a valid C string that outlives the call.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("umzug-update-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn remembers_only_the_version_that_failed() {
        let dir = temp("failed");
        let file = dir.join("new").join(FAILED_FILE);
        assert!(!failed_before(&file, "1.2.0"));
        remember_failed(&file, "1.2.0");
        assert!(failed_before(&file, "1.2.0"));
        assert!(!failed_before(&file, "1.2.1"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finds_the_bundle_only_in_an_app() {
        assert_eq!(bundle_of(Path::new("/Applications/X.app/Contents/MacOS/x")), Some("/Applications/X.app".into()));
        assert_eq!(bundle_of(Path::new("/src/target/debug/x")), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn needs_the_right_to_write_to_app_and_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("rights");
        let app = dir.join("X.app");
        std::fs::create_dir_all(&app).unwrap();
        let chmod = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        assert!(bundle_replaceable(&app));
        chmod(&app, 0o555);
        assert!(!bundle_replaceable(&app));
        chmod(&app, 0o755);
        chmod(&dir, 0o555);
        assert!(!bundle_replaceable(&app));
        chmod(&dir, 0o755);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
