pub mod accounts;
pub mod copy;
pub mod http;
mod menu;
pub mod nextcloud;
pub mod onedrive;
pub mod preview;
pub mod rclone;
pub mod report;
pub mod run;
pub mod secrets;
mod share;
mod update;
pub mod verify;

use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};

const SETTINGS_WINDOW: &str = "settings";
const ABOUT_WINDOW: &str = "about";

/// Sections of the settings window, see routes/settings/+page.svelte.
const SETTINGS_SECTIONS: [&str; 2] = ["appearance", "updates"];

/// Opens the settings window, or focuses it if it is already open; with
/// `section`, at that section. The frontend passes the translated title.
#[tauri::command]
fn open_settings(app: AppHandle, title: Option<String>, section: Option<String>) -> Result<(), String> {
    show_settings(&app, title.as_deref(), section.as_deref()).map_err(|e| e.to_string())
}

fn show_settings(app: &AppHandle, title: Option<&str>, section: Option<&str>) -> tauri::Result<()> {
    use tauri::Emitter;
    let section = section.filter(|s| SETTINGS_SECTIONS.contains(s));
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW) {
        if let Some(section) = section {
            window.emit_to(SETTINGS_WINDOW, "settings://section", section)?;
        }
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }
    let url = match section {
        Some(section) => format!("settings?section={section}"),
        None => "settings".into(),
    };
    let window = WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App(url.into()))
        .title(title.unwrap_or("Settings"))
        .inner_size(720.0, 500.0)
        .min_inner_size(600.0, 400.0)
        .resizable(true)
        .minimizable(false)
        .maximizable(false);
    // The page says what it is; the title stays set for the Window menu
    // and VoiceOver.
    #[cfg(target_os = "macos")]
    let window = window.hidden_title(true);
    window.build()?;
    Ok(())
}

/// Opens the About window with version and licences, or focuses it.
#[tauri::command]
fn open_about(app: AppHandle, title: Option<String>) -> Result<(), String> {
    show_about(&app, title.as_deref()).map_err(|e| e.to_string())
}

fn show_about(app: &AppHandle, title: Option<&str>) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(ABOUT_WINDOW) {
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }
    let fallback = format!("About {}", menu::APP_NAME);
    let window = WebviewWindowBuilder::new(app, ABOUT_WINDOW, WebviewUrl::App("about".into()))
        .title(title.unwrap_or(&fallback))
        // Compact at first; the page fits the height to its content and
        // grows the window while a licence text is shown.
        .inner_size(520.0, 400.0)
        .min_inner_size(420.0, 300.0)
        .resizable(true)
        .minimizable(false)
        .maximizable(false);
    // The page says what it is; the title stays set for the Window menu
    // and VoiceOver.
    #[cfg(target_os = "macos")]
    let window = window.hidden_title(true);
    window.build()?;
    Ok(())
}

/// Rebuilds the native menu in the chosen UI language.
#[tauri::command]
fn set_menu_language(app: AppHandle, lang: String) -> Result<(), String> {
    let menu = menu::build(&app, menu::Lang::parse(&lang)).map_err(|e| e.to_string())?;
    app.set_menu(menu).map_err(|e| e.to_string())?;
    Ok(())
}

/// The app's own licence ("license") or the third-party notices ("notices"),
/// read from the bundle; during development from the repository.
#[tauri::command]
async fn licence_text(app: AppHandle, kind: String) -> Result<String, String> {
    let name = match kind.as_str() {
        "license" => "LICENSE",
        "notices" => "THIRD_PARTY_NOTICES.md",
        _ => return Err("unknown licence text".into()),
    };
    let bundled = app
        .path()
        .resolve(name, tauri::path::BaseDirectory::Resource)
        .ok()
        .filter(|p| p.is_file());
    let path = bundled.unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name));
    blocking(move || std::fs::read_to_string(&path).map_err(|e| e.to_string())).await
}

/// The language of the operating system. The webview's navigator.language
/// follows the app bundle instead, so the frontend asks here.
#[tauri::command]
fn system_locale() -> String {
    sys_locale_lang()
}

fn sys_locale_lang() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en".into())
}

/// The rclone sidecar, started in the background when the app starts.
enum RcloneStatus {
    Starting,
    Ready(Arc<rclone::Rclone>),
    Failed(String),
}

struct RcloneState(Mutex<RcloneStatus>);

/// Connected accounts; `None` if `accounts.json` could not be read.
struct AccountsState(Option<Arc<accounts::Accounts>>);

/// How often renewed OAuth tokens are written back while rclone runs
/// (also after each job and when quitting).
const TOKEN_SYNC_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10 * 60);

impl RcloneState {
    /// The running rclone. One that ended (crash) is started again first;
    /// accounts are handed to it anew when needed.
    fn get(&self) -> Result<Arc<rclone::Rclone>, String> {
        let mut status = self.0.lock().expect("rclone state lock");
        if let RcloneStatus::Ready(rclone) = &*status
            && !rclone.alive()
        {
            eprintln!("rclone ended; starting it again");
            *status = match rclone.start_again() {
                Ok(again) => RcloneStatus::Ready(Arc::new(again)),
                Err(error) => RcloneStatus::Failed(error.to_string()),
            };
        }
        match &*status {
            RcloneStatus::Ready(rclone) => Ok(Arc::clone(rclone)),
            RcloneStatus::Starting => Err("rclone is still starting".into()),
            RcloneStatus::Failed(error) => Err(error.clone()),
        }
    }
}

/// Starts rclone off the main thread and records the result.
fn start_rclone(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let base = app.path().app_data_dir();
        let status = blocking(move || {
            let base = base.map_err(|e| e.to_string())?;
            let binary = rclone::Rclone::sidecar_path().map_err(|e| e.to_string())?;
            rclone::Rclone::start(&binary, &base).map_err(|e| e.to_string())
        })
        .await;
        let status = match status {
            Ok(rclone) => RcloneStatus::Ready(Arc::new(rclone)),
            Err(error) => {
                eprintln!("{error}");
                RcloneStatus::Failed(error)
            }
        };
        *app.state::<RcloneState>().0.lock().expect("rclone state lock") = status;
    });
}

/// Loads the account list; secrets stay in the keychain until an account
/// is handed to rclone.
fn load_accounts(app: &AppHandle) -> AccountsState {
    let loaded = app.path().app_data_dir().map_err(|e| e.to_string()).and_then(|dir| {
        let store = Arc::new(secrets::Keychain::new(secrets::SERVICE));
        accounts::Accounts::load(dir.join("accounts.json"), store).map_err(|e| e.to_string())
    });
    match loaded {
        Ok(accounts) => AccountsState(Some(Arc::new(accounts))),
        Err(error) => {
            eprintln!("{error}");
            AccountsState(None)
        }
    }
}

/// Writes renewed tokens back every [`TOKEN_SYNC_INTERVAL`].
fn start_token_sync(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TOKEN_SYNC_INTERVAL);
            sync_tokens(&app);
        }
    });
}

fn sync_tokens(app: &AppHandle) {
    let Some(accounts) = app.state::<AccountsState>().0.clone() else { return };
    let Ok(rclone) = app.state::<RcloneState>().get() else { return };
    if let Err(error) = accounts.sync_tokens(&rclone) {
        eprintln!("{error}");
    }
}

/// The version of the bundled rclone, e.g. "v1.76.1-umzug".
#[tauri::command]
async fn rclone_version(state: State<'_, RcloneState>) -> Result<String, String> {
    let rclone = state.get()?;
    blocking(move || {
        let answer = rclone.call("core/version", serde_json::json!({})).map_err(|e| e.to_string())?;
        Ok(answer["version"].as_str().unwrap_or_default().to_owned())
    })
    .await
}

/// A place (account or folder on the Mac) as the interface sees it: no
/// secrets, no rclone options.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    id: String,
    kind: accounts::Kind,
    label: String,
    /// The folder, for a folder on the Mac.
    path: Option<String>,
    /// False if the folder is gone (moved, renamed, drive not attached).
    available: bool,
    /// The server, for a cloud account.
    host: Option<String>,
    /// A known provider whose limits cannot be changed (`nextcloud::provider`).
    provider: Option<&'static str>,
}

impl From<accounts::Account> for Place {
    fn from(account: accounts::Account) -> Place {
        let path = account.params.get("path").filter(|_| account.kind == accounts::Kind::Local).cloned();
        let available = path.as_deref().is_none_or(|p| std::path::Path::new(p).is_dir());
        let host = account
            .params
            .get("url")
            .and_then(|u| url::Url::parse(u).ok())
            .and_then(|u| u.host_str().map(str::to_owned));
        let provider = host.as_deref().and_then(nextcloud::provider);
        Place { id: account.id, kind: account.kind, label: account.label, path, available, host, provider }
    }
}

/// Errors for the interface are keys of texts (`places.error.*`), never
/// raw messages; the details go to the log.
fn place_error(error: accounts::AccountError) -> String {
    use accounts::{AccountError, FolderProblem};
    match error {
        AccountError::Folder(FolderProblem::NotAbsolute | FolderProblem::Missing) => "missing".into(),
        AccountError::Folder(FolderProblem::NotAFolder) => "notAFolder".into(),
        AccountError::Folder(FolderProblem::NotAllowed) => "notAllowed".into(),
        other => {
            eprintln!("{other}");
            "failed".into()
        }
    }
}

fn accounts_of(state: &AccountsState) -> Result<Arc<accounts::Accounts>, String> {
    state.0.clone().ok_or_else(|| "unavailable".to_owned())
}

#[tauri::command]
async fn accounts_list(state: State<'_, AccountsState>) -> Result<Vec<Place>, String> {
    let accounts = accounts_of(&state)?;
    blocking(move || Ok(accounts.list().into_iter().map(Place::from).collect())).await
}

#[tauri::command]
async fn account_add_folder(state: State<'_, AccountsState>, path: String) -> Result<Place, String> {
    let accounts = accounts_of(&state)?;
    blocking(move || accounts.add_folder(std::path::Path::new(&path)).map(Place::from).map_err(place_error)).await
}

/// Removes a place from Umzug. A folder on the Mac and its files stay
/// where they are; only Umzug's entry (and any keychain item) goes.
#[tauri::command]
async fn account_remove(
    state: State<'_, AccountsState>,
    rclone: State<'_, RcloneState>,
    id: String,
) -> Result<(), String> {
    let accounts = accounts_of(&state)?;
    let rclone = rclone.get().ok();
    blocking(move || accounts.remove(rclone.as_deref(), &id).map_err(place_error)).await
}

/// The login running in the browser, if any: its page (to open again) and
/// the flag that cancels it. The poll token stays in the login thread.
#[derive(Default)]
struct NextcloudLogin(Mutex<Option<(String, Arc<std::sync::atomic::AtomicBool>)>>);

/// Sent as `nextcloud://login` when a login ends.
#[derive(Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum LoginEnd {
    Done { place: Place },
    Failed { error: String },
}

const LOGIN_EVENT: &str = "nextcloud://login";

fn nc_error(error: nextcloud::NcError) -> String {
    serde_json::to_value(error).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "failed".into())
}

/// Normalises the address and checks that a Nextcloud answers there.
/// `encrypted: false` means http in the home network: the interface warns
/// before it starts the login.
#[tauri::command]
async fn nextcloud_check(address: String) -> Result<nextcloud::Address, String> {
    blocking(move || {
        let address = nextcloud::normalize(&address).map_err(nc_error)?;
        nextcloud::probe(&address).map_err(nc_error)?;
        Ok(address)
    })
    .await
}

/// Starts Login Flow v2: opens the Nextcloud's login page in the browser
/// and waits in the background until the person has allowed access. The
/// end comes as a `nextcloud://login` event.
#[tauri::command]
async fn nextcloud_login_start(app: AppHandle, address: String) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri::Emitter;
    use tauri_plugin_opener::OpenerExt;
    let accounts = accounts_of(&app.state::<AccountsState>())?;
    let rclone = app.state::<RcloneState>().get().ok();
    let login = blocking(move || {
        let address = nextcloud::normalize(&address).map_err(nc_error)?;
        nextcloud::start(&address).map_err(nc_error)
    })
    .await?;
    if let Some(rclone) = &rclone {
        rclone.redactor().add(login.token.expose());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let previous = app.state::<NextcloudLogin>().0.lock().expect("login lock").replace((login.page.clone(), Arc::clone(&cancel)));
    if let Some((_, flag)) = previous {
        flag.store(true, Ordering::Relaxed);
    }
    app.opener().open_url(&login.page, None::<&str>).map_err(|_| "failed".to_owned())?;

    let handle = app.clone();
    std::thread::spawn(move || {
        let end = nextcloud::poll(&login, &cancel, nextcloud::LOGIN_DEADLINE, nextcloud::POLL_INTERVAL)
            .and_then(|credentials| {
                if let Some(rclone) = &rclone {
                    rclone.redactor().add(credentials.app_password.expose());
                }
                nextcloud::describe(&credentials).map(|info| (info, credentials))
            })
            .map_err(nc_error)
            .and_then(|(info, credentials)| {
                accounts.add_nextcloud(&info, &credentials.app_password, rclone.as_deref()).map_err(place_error)
            });
        {
            let state = handle.state::<NextcloudLogin>();
            let mut current = state.0.lock().expect("login lock");
            if current.as_ref().is_some_and(|(_, flag)| Arc::ptr_eq(flag, &cancel)) {
                *current = None;
            }
        }
        let payload = match end {
            Ok(account) => LoginEnd::Done { place: Place::from(account) },
            Err(error) if error == "cancelled" => return,
            Err(error) => LoginEnd::Failed { error },
        };
        come_forward(&handle);
        let _ = handle.emit(LOGIN_EVENT, payload);
    });
    Ok(())
}

/// Brings the main window to the front once a login in the browser has
/// ended: what counts is what Umzug says, not the browser's page.
fn come_forward(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Opens the running login's page in the browser again.
#[tauri::command]
fn nextcloud_login_reopen(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let page = app.state::<NextcloudLogin>().0.lock().expect("login lock").as_ref().map(|(page, _)| page.clone());
    let page = page.ok_or_else(|| "expired".to_owned())?;
    app.opener().open_url(&page, None::<&str>).map_err(|_| "failed".to_owned())
}

/// Stops waiting for the running login.
#[tauri::command]
fn nextcloud_login_cancel(state: State<'_, NextcloudLogin>) {
    if let Some((_, flag)) = state.0.lock().expect("login lock").take() {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Runs: their plans and, later, journals; `None` without an app data
/// folder.
struct RunsState(Option<Arc<run::Runs>>);

fn runs_of(state: &RunsState) -> Result<Arc<run::Runs>, String> {
    state.0.clone().ok_or_else(|| "unavailable".to_owned())
}

fn key<T: serde::Serialize>(value: T) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "failed".into())
}

/// The folders directly in `folder` of an account, for choosing what to
/// copy and where to. Only reads. Errors are `run::Reach` keys.
#[tauri::command]
async fn folders_list(
    state: State<'_, AccountsState>,
    rclone: State<'_, RcloneState>,
    account: String,
    folder: String,
) -> Result<Vec<String>, String> {
    let accounts = accounts_of(&state)?;
    let rclone = rclone.get().map_err(|_| "unavailable".to_owned())?;
    blocking(move || run::folders(&rclone, &accounts, &account, &folder).map_err(key)).await
}

/// Checks and keeps the choice of source and destination. Errors are
/// `run::PlanProblem` keys.
#[tauri::command]
async fn run_create(
    state: State<'_, AccountsState>,
    runs: State<'_, RunsState>,
    source: run::Side,
    dest: run::Side,
) -> Result<run::RunPlan, String> {
    let accounts = accounts_of(&state)?;
    let runs = runs_of(&runs)?;
    blocking(move || {
        runs.create(&accounts, source, dest).map_err(|e| match e {
            run::RunError::Plan(problem) => key(problem),
            run::RunError::Io(error) => {
                eprintln!("{error}");
                "failed".into()
            }
        })
    })
    .await
}

/// The newest plan, to show the last choice again.
#[tauri::command]
async fn run_latest(runs: State<'_, RunsState>) -> Result<Option<run::RunPlan>, String> {
    let runs = runs_of(&runs)?;
    blocking(move || Ok(runs.latest())).await
}

/// The preview as the interface sees it: counts, and per group the first
/// items. The full preview stays in `runs/<id>/preview.json`.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewView {
    files: u64,
    bytes: u64,
    done_files: u64,
    done_bytes: u64,
    new_files: u64,
    new_bytes: u64,
    free: Option<u64>,
    groups: Vec<preview::GroupSummary>,
    /// The source is a OneDrive: say what OneDrive keeps back.
    onedrive: bool,
}

/// How many items of a group the interface lists; the rest is counted.
const PREVIEW_ITEMS: usize = 200;

fn preview_error(error: preview::PreviewError) -> String {
    match error {
        preview::PreviewError::Source(reach) => format!("source.{}", key(reach)),
        preview::PreviewError::Dest(reach) => format!("dest.{}", key(reach)),
        other => key(other),
    }
}

/// Lists both sides of a run and says what will happen. Only reads.
/// Errors: `missingRun`, `failed`, or `source.<reach>` / `dest.<reach>`.
#[tauri::command]
async fn preview_build(
    state: State<'_, AccountsState>,
    rclone: State<'_, RcloneState>,
    runs: State<'_, RunsState>,
    run: String,
) -> Result<PreviewView, String> {
    let accounts = accounts_of(&state)?;
    let runs = runs_of(&runs)?;
    let rclone = rclone.get().map_err(|_| "unavailable".to_owned())?;
    blocking(move || {
        let plan = runs.plan(&run).map_err(|_| "missingRun".to_owned())?;
        let preview = preview::build(&rclone, &accounts, &plan).map_err(preview_error)?;
        runs.write(&run, "preview.json", &preview).map_err(|e| {
            eprintln!("{e}");
            "failed".to_owned()
        })?;
        let groups = preview
            .groups
            .iter()
            .map(|g| preview::GroupSummary { items: g.items.iter().take(PREVIEW_ITEMS).cloned().collect(), ..g.clone() })
            .collect();
        Ok(PreviewView {
            files: preview.files,
            bytes: preview.bytes,
            done_files: preview.done_files,
            done_bytes: preview.done_bytes,
            new_files: preview.new_files,
            new_bytes: preview.new_bytes,
            free: preview.free,
            groups,
            onedrive: preview.onedrive,
        })
    })
    .await
}

/// What the decisions mean: bytes to copy, files skipped, and whether it
/// fits.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct JobView {
    bytes: u64,
    renamed: usize,
    skipped: usize,
    fits: bool,
}

/// Applies the person's decisions to the preview, without keeping them.
#[tauri::command]
async fn preview_decide(runs: State<'_, RunsState>, run: String, decisions: preview::Decisions) -> Result<JobView, String> {
    let runs = runs_of(&runs)?;
    blocking(move || {
        let preview: preview::Preview = runs.read(&run, "preview.json").map_err(|_| "missingRun".to_owned())?;
        let job = preview::job(&preview, &decisions);
        let fits = preview.free.is_none_or(|free| job.bytes <= free);
        Ok(JobView { bytes: job.bytes, renamed: job.renamed.len(), skipped: job.skipped.len(), fits })
    })
    .await
}

/// Confirms the decisions: keeps them and the job the copy will run.
/// Refuses when the copy does not fit.
#[tauri::command]
async fn preview_confirm(runs: State<'_, RunsState>, run: String, decisions: preview::Decisions) -> Result<(), String> {
    let runs = runs_of(&runs)?;
    blocking(move || {
        let preview: preview::Preview = runs.read(&run, "preview.json").map_err(|_| "missingRun".to_owned())?;
        let job = preview::job(&preview, &decisions);
        if preview.free.is_some_and(|free| job.bytes > free) {
            return Err("noSpace".to_owned());
        }
        let keep = |name: &str, result: std::io::Result<()>| {
            result.map_err(|e| {
                eprintln!("{name}: {e}");
                "failed".to_owned()
            })
        };
        keep("decisions", runs.write(&run, "decisions.json", &decisions))?;
        keep("job", runs.write(&run, "job.json", &job))?;
        keep("state", runs.confirm(&run))
    })
    .await
}

/// The last move, for the start screen: to go on with it, or to look at
/// its report.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LastView {
    plan: run::RunPlan,
    stage: run::Stage,
    copied_bytes: u64,
    total_bytes: u64,
    /// Files with a problem (not copied, different, missing), when done.
    problems: u64,
}

/// The newest move that was started, with where it stands.
#[tauri::command]
async fn run_last(runs: State<'_, RunsState>) -> Result<Option<LastView>, String> {
    let runs = runs_of(&runs)?;
    blocking(move || {
        Ok(runs.last().map(|(plan, state)| {
            let total_bytes = runs.read::<preview::Job>(&plan.id, "job.json").map(|j| j.bytes).unwrap_or_default();
            let problems = match runs.read::<verify::Verified>(&plan.id, run::VERIFIED) {
                Ok(v) => v.summary.differs + v.summary.missing + v.summary.failed,
                Err(_) => runs.read::<copy::Outcome>(&plan.id, run::COPIED).map(|o| o.failures.len() as u64).unwrap_or_default(),
            };
            LastView { plan, stage: state.stage, copied_bytes: state.copied_bytes.min(total_bytes), total_bytes, problems }
        }))
    })
    .await
}

/// The run that is copying, if any: its id, the flag that pauses it and
/// the last progress (for a window that opens again).
#[derive(Default)]
struct CopyState(Mutex<Option<Copying>>);

type Copying = (String, Arc<std::sync::atomic::AtomicBool>, Option<copy::Progress>);

const COPY_PROGRESS: &str = "copy://progress";
const COPY_END: &str = "copy://end";

/// How a copy ended, for the interface: paused, done (with the files that
/// failed), or not started (an error key).
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyEnd {
    run: String,
    paused: bool,
    failures: Vec<copy::Failure>,
    /// What the check found, when it ran to the end.
    verified: Option<verify::Summary>,
    error: Option<String>,
    /// The report's name in the destination folder (`.md` and `.csv`).
    report_in_dest: Option<String>,
    /// The report could not be put in the destination.
    report_in_dest_failed: bool,
}

/// How often a run goes on by itself after rclone ended in the middle.
const RESTARTS: u32 = 3;

/// Starts (or goes on with) the confirmed run where it stands: copying, or
/// checking when the copy is done. Progress comes as `copy://progress`,
/// the end as `copy://end`. Errors: `busy` when another run copies,
/// `unavailable`. If rclone ends in the middle, it is started again and the
/// run goes on, up to [`RESTARTS`] times; then the end says `interrupted`.
#[tauri::command]
async fn copy_start(
    app: AppHandle,
    state: State<'_, AccountsState>,
    rclone: State<'_, RcloneState>,
    runs: State<'_, RunsState>,
    copying: State<'_, CopyState>,
    run: String,
    lang: Option<String>,
) -> Result<(), String> {
    use tauri::Emitter;
    let accounts = accounts_of(&state)?;
    let runs = runs_of(&runs)?;
    let rclone = rclone.get().map_err(|_| "unavailable".to_owned())?;
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut active = copying.0.lock().expect("copy lock");
        match &*active {
            Some((id, _, _)) if *id == run => return Ok(()),
            Some(_) => return Err("busy".into()),
            None => *active = Some((run.clone(), Arc::clone(&stop), None)),
        }
    }
    std::thread::spawn(move || {
        let options = copy::Options::default();
        let mut progress = |progress: &copy::Progress| {
            if let Some(active) = app.state::<CopyState>().0.lock().expect("copy lock").as_mut() {
                active.2 = Some(progress.clone());
            }
            let _ = app.emit(COPY_PROGRESS, progress);
        };
        let mut rclone = rclone;
        let mut restarts = 0;
        let result = loop {
            let result = run::go(&rclone, &accounts, &runs, &run, &stop, &options, &mut progress);
            match result {
                Err(error) if error.interrupted() && restarts < RESTARTS && !stop.load(std::sync::atomic::Ordering::Relaxed) => {
                    restarts += 1;
                    eprintln!("rclone ended in the middle of the run; going on ({restarts}/{RESTARTS})");
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    match app.state::<RcloneState>().get() {
                        Ok(again) => rclone = again,
                        Err(_) => break result,
                    }
                }
                other => break other,
            }
        };
        let end = match result {
            Ok(run::Ended::Paused(failures)) => CopyEnd { run, paused: true, failures, verified: None, error: None, report_in_dest: None, report_in_dest_failed: false },
            Ok(run::Ended::Done { failures, verified }) => CopyEnd { run, paused: false, failures, verified: Some(verified.summary), error: None, report_in_dest: None, report_in_dest_failed: false },
            Err(error) => {
                let failures = runs.read::<copy::Outcome>(&run, run::COPIED).map(|o| o.failures).unwrap_or_default();
                let error = match error {
                    _ if error.interrupted() => "interrupted".to_owned(),
                    run::GoError::Copy(e) => key(e),
                    run::GoError::Verify(e) => format!("verify.{}", key(e)),
                    run::GoError::Journal => "failed".to_owned(),
                };
                CopyEnd { run, paused: false, failures, verified: None, error: Some(error), report_in_dest: None, report_in_dest_failed: false }
            }
        };
        if let Err(e) = accounts.sync_tokens(&rclone) {
            eprintln!("tokens: {e}");
        }
        // The report, also when the check did not run to the end; when the
        // move is done, also in the destination folder.
        let mut end = end;
        if !end.paused {
            match report::write(&runs, &accounts, rclone.redactor(), &end.run, menu::Lang::parse(lang.as_deref().unwrap_or("en"))) {
                Ok(_) if end.error.is_none() => {
                    let finished = runs.state(&end.run).and_then(|s| s.finished).unwrap_or_else(run::now);
                    let name = report::dest_name(finished);
                    match report::put_in_dest(&rclone, &accounts, &runs, &end.run, &name) {
                        Ok(()) => end.report_in_dest = Some(name),
                        Err(_) => end.report_in_dest_failed = true,
                    }
                }
                Ok(_) => {}
                Err(e) => eprintln!("{e}"),
            }
        }
        *app.state::<CopyState>().0.lock().expect("copy lock") = None;
        let _ = app.emit(COPY_END, end);
    });
    Ok(())
}

/// The report as the interface shows it: the summary and per status the
/// first entries. The full report is in the files.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportView {
    from: String,
    to: String,
    started: Option<u64>,
    finished: Option<u64>,
    level: verify::Level,
    hash: Option<String>,
    checked: bool,
    groups: Vec<ReportGroup>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportGroup {
    status: report::Status,
    count: u64,
    items: Vec<report::Line>,
}

/// How many entries of a status the interface lists.
const REPORT_ITEMS: usize = 200;

/// Builds the report of a run in the language of the interface. Errors:
/// `missingRun`.
#[tauri::command]
async fn report_view(state: State<'_, AccountsState>, rclone: State<'_, RcloneState>, runs: State<'_, RunsState>, run: String, lang: String) -> Result<ReportView, String> {
    let accounts = accounts_of(&state)?;
    let runs = runs_of(&runs)?;
    let rclone = rclone.get().map_err(|_| "unavailable".to_owned())?;
    blocking(move || {
        let r = report::build(&runs, &accounts, rclone.redactor(), &run, menu::Lang::parse(&lang)).map_err(key)?;
        let groups = report::Status::ALL
            .iter()
            .map(|status| ReportGroup {
                status: *status,
                count: r.count(*status),
                items: r.lines.iter().filter(|l| l.status == *status).take(REPORT_ITEMS).cloned().collect(),
            })
            .filter(|g| g.count > 0)
            .collect();
        Ok(ReportView { from: r.from, to: r.to, started: r.started, finished: r.finished, level: r.level, hash: r.hash, checked: r.checked, groups })
    })
    .await
}

/// Where the report was saved.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    markdown: String,
    csv: String,
}

/// Saves the report at `path` (Markdown) and the CSV next to it. Errors:
/// `missingRun`, `csvExists` (ask, then call again with `replace`),
/// `failed`.
#[tauri::command]
async fn report_save(
    state: State<'_, AccountsState>,
    rclone: State<'_, RcloneState>,
    runs: State<'_, RunsState>,
    run: String,
    path: String,
    replace: bool,
    lang: String,
) -> Result<Saved, String> {
    let accounts = accounts_of(&state)?;
    let runs = runs_of(&runs)?;
    let rclone = rclone.get().map_err(|_| "unavailable".to_owned())?;
    blocking(move || {
        let lang = menu::Lang::parse(&lang);
        let r = report::build(&runs, &accounts, rclone.redactor(), &run, lang).map_err(key)?;
        let (md, csv) = report::save(&r, rclone.redactor(), std::path::Path::new(&path), replace, lang).map_err(key)?;
        Ok(Saved { markdown: md.display().to_string(), csv: csv.display().to_string() })
    })
    .await
}

/// Opens the share menu of macOS for the report, below the button at
/// `anchor`: the two files with a readable name, written for this.
#[tauri::command]
async fn report_share(
    app: AppHandle,
    state: State<'_, AccountsState>,
    rclone: State<'_, RcloneState>,
    runs: State<'_, RunsState>,
    run: String,
    lang: String,
    anchor: share::Anchor,
) -> Result<(), String> {
    let accounts = accounts_of(&state)?;
    let runs = runs_of(&runs)?;
    let rclone = rclone.get().map_err(|_| "unavailable".to_owned())?;
    let files = blocking(move || {
        let lang = menu::Lang::parse(&lang);
        let r = report::build(&runs, &accounts, rclone.redactor(), &run, lang).map_err(key)?;
        let when = r.finished.unwrap_or_else(run::now);
        let dir = runs.file(&run, "teilen").map_err(|_| "missingRun".to_owned())?;
        std::fs::create_dir_all(&dir).map_err(|_| "failed".to_owned())?;
        let path = dir.join(format!("{}.md", report::dest_name(when)));
        let (md, csv) = report::save(&r, rclone.redactor(), &path, true, lang).map_err(key)?;
        Ok::<_, String>(vec![md, csv])
    })
    .await?;
    share::share(&app, files, anchor).map_err(|e| {
        eprintln!("share: {e}");
        "failed".to_owned()
    })
}

/// Set once the person agreed to quit while a move was copying.
#[derive(Default)]
struct QuitAllowed(std::sync::atomic::AtomicBool);

/// True while a move copies and the interface has not paused it yet.
fn must_ask(app: &AppHandle) -> bool {
    let copying = app.state::<CopyState>().0.lock().expect("copy lock").is_some();
    let allowed = app.state::<QuitAllowed>().0.load(std::sync::atomic::Ordering::Relaxed);
    copying && !allowed && app.get_webview_window("main").is_some()
}

/// The main window asks, then pauses and calls `app_quit`.
fn ask_to_quit(app: &AppHandle) {
    use tauri::Emitter;
    let _ = app.emit_to("main", "app://quit-requested", ());
}

/// ⌘Q and the menu's Quit: ask first while a move copies. The predefined
/// Quit item would end the app at once, without `ExitRequested`.
fn quit_or_ask(app: &AppHandle) {
    if must_ask(app) {
        ask_to_quit(app)
    } else {
        app.exit(0)
    }
}

/// Quits after the interface paused the move (see `app://quit-requested`).
#[tauri::command]
fn app_quit(app: AppHandle, allowed: State<'_, QuitAllowed>) {
    allowed.0.store(true, std::sync::atomic::Ordering::Relaxed);
    app.exit(0);
}

/// Pauses the copying run; `copy://end` follows with `paused`.
#[tauri::command]
fn copy_pause(copying: State<'_, CopyState>) {
    if let Some((_, stop, _)) = &*copying.0.lock().expect("copy lock") {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The run that copies and its last progress, if one does.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyStatus {
    run: String,
    progress: Option<copy::Progress>,
}

#[tauri::command]
fn copy_status(copying: State<'_, CopyState>) -> Option<CopyStatus> {
    copying.0.lock().expect("copy lock").as_ref().map(|(run, _, progress)| CopyStatus { run: run.clone(), progress: progress.clone() })
}

/// The OneDrive login running in the browser, if any: its page (once
/// rclone listens) and the flag that cancels it.
#[derive(Default)]
struct OneDriveLogin(Mutex<Option<(Option<String>, Arc<std::sync::atomic::AtomicBool>)>>);

const ONEDRIVE_EVENT: &str = "onedrive://login";

fn od_error(error: onedrive::OdError) -> String {
    serde_json::to_value(error).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "failed".into())
}

/// Starts the OneDrive login: rclone listens for the browser's return and
/// Umzug opens Microsoft's page in the browser. The end comes as an
/// `onedrive://login` event. `lang` is the language of the page the
/// browser shows at the end.
#[tauri::command]
async fn onedrive_login_start(app: AppHandle, lang: String) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri::Emitter;
    use tauri_plugin_opener::OpenerExt;
    let accounts = accounts_of(&app.state::<AccountsState>())?;
    let rclone = app.state::<RcloneState>().get().map_err(|_| "unavailable".to_owned())?;
    let cancel = Arc::new(AtomicBool::new(false));
    let previous = app.state::<OneDriveLogin>().0.lock().expect("login lock").replace((None, Arc::clone(&cancel)));
    if let Some((_, flag)) = previous {
        flag.store(true, Ordering::Relaxed);
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        let spec = onedrive::login_spec(&lang);
        let mut open = |page: &str| {
            if let Some(login) = handle.state::<OneDriveLogin>().0.lock().expect("login lock").as_mut()
                && Arc::ptr_eq(&login.1, &cancel)
            {
                login.0 = Some(page.to_owned());
            }
            let _ = handle.opener().open_url(page, None::<&str>);
        };
        let end = rclone::login::run(&rclone, &spec, &cancel, onedrive::LOGIN_DEADLINE, &mut open)
            .map_err(onedrive::OdError::from)
            .and_then(|token| {
                let access = onedrive::Token::from_rclone(token.expose()).ok_or(onedrive::OdError::Failed)?.access;
                let graph = onedrive::Graph::new(onedrive::GRAPH, &access)?;
                onedrive::describe(&graph).map(|info| (info, token))
            })
            .map_err(od_error)
            .and_then(|(info, token)| accounts.add_onedrive(&info, &token, Some(&rclone)).map_err(place_error));
        {
            let state = handle.state::<OneDriveLogin>();
            let mut current = state.0.lock().expect("login lock");
            if current.as_ref().is_some_and(|(_, flag)| Arc::ptr_eq(flag, &cancel)) {
                *current = None;
            }
        }
        let payload = match end {
            Ok(account) => LoginEnd::Done { place: Place::from(account) },
            Err(error) if error == "cancelled" => return,
            Err(error) => LoginEnd::Failed { error },
        };
        come_forward(&handle);
        let _ = handle.emit(ONEDRIVE_EVENT, payload);
    });
    Ok(())
}

/// Opens the running OneDrive login's page in the browser again.
#[tauri::command]
fn onedrive_login_reopen(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let page = app.state::<OneDriveLogin>().0.lock().expect("login lock").as_ref().and_then(|(page, _)| page.clone());
    let page = page.ok_or_else(|| "expired".to_owned())?;
    app.opener().open_url(&page, None::<&str>).map_err(|_| "failed".to_owned())
}

/// Stops waiting for the running OneDrive login.
#[tauri::command]
fn onedrive_login_cancel(state: State<'_, OneDriveLogin>) {
    if let Some((_, flag)) = state.0.lock().expect("login lock").take() {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Runs file, process or keychain work on the blocking pool, so the main
/// thread keeps drawing the window. A command without `async` runs on the
/// main thread; see docs/entwicklung.md, "Befehle und Hauptthread". With
/// `panic = "abort"` the task cannot fail to join.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .expect("blocking task ends unless the app aborts")
}

/// The main window, from the config, with the macOS sidebar material.
pub(crate) fn create_main_window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .expect("tauri.conf.json declares the main window")
        .clone();
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::{NSVisualEffectMaterial, apply_vibrancy};
        apply_vibrancy(&window, NSVisualEffectMaterial::Sidebar, None, None)
            .expect("vibrancy is supported on every macOS version Tauri runs on");
    }
    Ok(window)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(RcloneState(Mutex::new(RcloneStatus::Starting)))
        .manage(NextcloudLogin::default())
        .manage(OneDriveLogin::default())
        .manage(CopyState::default())
        .manage(QuitAllowed::default())
        .manage(update::Prepared::default())
        .setup(|app| {
            app.manage(load_accounts(app.handle()));
            app.manage(RunsState(app.path().app_data_dir().ok().map(|dir| Arc::new(run::Runs::new(dir.join("runs"))))));
            start_rclone(app.handle());
            start_token_sync(app.handle());
            create_main_window(app.handle())?;
            // The menu, like the UI, follows the system language; the main
            // window rebuilds it when the user picks another one.
            let lang = sys_locale_lang();
            app.set_menu(menu::build(app.handle(), menu::Lang::parse(&lang))?)?;
            Ok(())
        })
        .on_menu_event(|app, event| {
            use tauri::Emitter;
            if event.id() == menu::SETTINGS_ID {
                // The frontend owns the translated window title; ask it to
                // open the window so the title matches the UI language.
                if app.emit_to("main", "menu://open-settings", ()).is_err() {
                    let _ = show_settings(app, None, None);
                }
            } else if event.id() == menu::ABOUT_ID {
                if app.emit_to("main", "menu://open-about", ()).is_err() {
                    let _ = show_about(app, None);
                }
            } else if event.id() == menu::QUIT_ID {
                quit_or_ask(app);
            } else if event.id() == menu::CLOSE_WINDOW_ID {
                let windows = app.webview_windows();
                if let Some(window) = windows.values().find(|w| w.is_focused().unwrap_or(false)) {
                    let _ = window.close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            open_settings,
            open_about,
            set_menu_language,
            licence_text,
            system_locale,
            rclone_version,
            accounts_list,
            account_add_folder,
            account_remove,
            nextcloud_check,
            nextcloud_login_start,
            nextcloud_login_reopen,
            nextcloud_login_cancel,
            onedrive_login_start,
            onedrive_login_reopen,
            onedrive_login_cancel,
            folders_list,
            run_create,
            run_latest,
            run_last,
            preview_build,
            preview_decide,
            preview_confirm,
            copy_start,
            copy_pause,
            copy_status,
            report_view,
            report_save,
            report_share,
            app_quit,
            update::update_prepare,
            update::update_discard
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Quitting while a move copies asks first (the main window does).
            if let RunEvent::ExitRequested { api, .. } = &event
                && must_ask(app)
            {
                api.prevent_exit();
                ask_to_quit(app);
            }
            if let RunEvent::Exit = event {
                sync_tokens(app);
                let status = std::mem::replace(
                    &mut *app.state::<RcloneState>().0.lock().expect("rclone state lock"),
                    RcloneStatus::Failed("Umzug is quitting".into()),
                );
                if let RcloneStatus::Ready(rclone) = status {
                    rclone.stop();
                }
                // Last of all: rclone is part of the bundle.
                update::install_prepared(app);
            }
        });
}
