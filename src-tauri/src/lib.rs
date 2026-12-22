pub mod accounts;
mod menu;
pub mod nextcloud;
pub mod rclone;
pub mod secrets;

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
    WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App(url.into()))
        .title(title.unwrap_or("Settings"))
        .inner_size(720.0, 500.0)
        .min_inner_size(600.0, 400.0)
        .resizable(true)
        .minimizable(false)
        .maximizable(false)
        .build()?;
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
    WebviewWindowBuilder::new(app, ABOUT_WINDOW, WebviewUrl::App("about".into()))
        .title(title.unwrap_or(&fallback))
        // Compact at first; the page fits the height to its content and
        // grows the window while a licence text is shown.
        .inner_size(520.0, 400.0)
        .min_inner_size(420.0, 300.0)
        .resizable(true)
        .minimizable(false)
        .maximizable(false)
        .build()?;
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
    fn get(&self) -> Result<Arc<rclone::Rclone>, String> {
        match &*self.0.lock().expect("rclone state lock") {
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
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    id: String,
    kind: accounts::Kind,
    label: String,
    /// The folder, for a folder on the Mac.
    path: Option<String>,
    /// False if the folder is gone (moved, renamed, drive not attached).
    available: bool,
}

impl From<accounts::Account> for Place {
    fn from(account: accounts::Account) -> Place {
        let path = account.params.get("path").filter(|_| account.kind == accounts::Kind::Local).cloned();
        let available = path.as_deref().is_none_or(|p| std::path::Path::new(p).is_dir());
        Place { id: account.id, kind: account.kind, label: account.label, path, available }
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
        .setup(|app| {
            app.manage(load_accounts(app.handle()));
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
            account_remove
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                sync_tokens(app);
                let status = std::mem::replace(
                    &mut *app.state::<RcloneState>().0.lock().expect("rclone state lock"),
                    RcloneStatus::Failed("Umzug is quitting".into()),
                );
                if let RcloneStatus::Ready(rclone) = status {
                    rclone.stop();
                }
            }
        });
}
