//! Logs the OneDrive test account in once and keeps its token for the
//! end-to-end tests (docs/testumgebung.md). Run through
//! `scripts/onedrive-test-login.sh`.
//!
//! Refuses any account but the one entered as `onedrive-allowed-user`:
//! the token is stored only if the login was the test account. It goes to
//! the test service of the keychain, nowhere else.

use security_framework::passwords::{get_generic_password, set_generic_password};
use std::sync::atomic::AtomicBool;
use umzug_lib::onedrive;

const TEST_SERVICE: &str = "com.martin-gude.umzug.test";

fn main() {
    if let Err(message) = run() {
        eprintln!("onedrive-test-login: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let allowed = get_generic_password(TEST_SERVICE, "onedrive-allowed-user")
        .map_err(|_| "onedrive-allowed-user fehlt im Test-Schlüsselbund (docs/testumgebung.md)".to_owned())?;
    let allowed = String::from_utf8(allowed).map_err(|_| "onedrive-allowed-user ist kein Text")?;
    let endpoints = onedrive::Endpoints::microsoft()
        .ok_or("onedrive::CLIENT_ID ist leer: erst die App-Registrierung eintragen (docs/testumgebung.md)")?;

    let login = onedrive::start(&endpoints).map_err(|e| e.to_string())?;
    println!("Der Browser öffnet sich. Melde dich mit {allowed} an.");
    let status = std::process::Command::new("/usr/bin/open").arg(&login.page).status().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Browser ließ sich nicht öffnen".into());
    }
    let code = onedrive::wait(&login, &AtomicBool::new(false), onedrive::LOGIN_DEADLINE, "de").map_err(|e| e.to_string())?;
    let token = onedrive::exchange(&endpoints, &login, &code).map_err(|e| e.to_string())?;
    let graph = onedrive::Graph::new(&endpoints, &token.access).map_err(|e| e.to_string())?;
    let info = onedrive::describe(&graph).map_err(|e| e.to_string())?;
    if !info.email.eq_ignore_ascii_case(allowed.trim()) {
        return Err(format!("angemeldet als {}, erlaubt ist nur {allowed}: Token verworfen", info.email));
    }
    set_generic_password(TEST_SERVICE, "onedrive-token", token.to_rclone().expose().as_bytes())
        .map_err(|_| "Token ließ sich nicht im Schlüsselbund ablegen".to_owned())?;
    println!("Token für {} liegt im Test-Schlüsselbund (onedrive-token).", info.email);
    Ok(())
}
