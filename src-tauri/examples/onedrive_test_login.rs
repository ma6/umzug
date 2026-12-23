//! Logs the OneDrive test account in once and keeps its token for the
//! end-to-end tests (docs/testumgebung.md). Run through
//! `scripts/onedrive-test-login.sh`.
//!
//! The login runs as in the app: rclone's own login (rclone/login.rs)
//! with the sidecar. Refuses any account but the one entered as
//! `onedrive-allowed-user`: the token is stored only if the login was the
//! test account. It goes to the test service of the keychain, nowhere else.

use security_framework::passwords::{get_generic_password, set_generic_password};
use std::sync::atomic::AtomicBool;
use umzug_lib::onedrive;
use umzug_lib::rclone::{login, Rclone};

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

    let base = std::env::temp_dir().join(format!("umzug-onedrive-login-{}", std::process::id()));
    let sidecar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/rclone");
    let rclone = Rclone::start(&sidecar, &base).map_err(|e| format!("rclone startet nicht: {e}"))?;
    println!("Der Browser öffnet sich. Melde dich mit {allowed} an, nicht mit deinem eigenen Konto.");
    let mut open = |page: &str| {
        let _ = std::process::Command::new("/usr/bin/open").arg(page).status();
    };
    let token = login::run(&rclone, &onedrive::login_spec("de"), &AtomicBool::new(false), onedrive::LOGIN_DEADLINE, &mut open)
        .map_err(|e| e.to_string())?;
    rclone.stop();
    let _ = std::fs::remove_dir_all(&base);

    let access = onedrive::Token::from_rclone(token.expose()).ok_or("kein Token")?.access;
    let info = onedrive::describe(&onedrive::Graph::new(onedrive::GRAPH, &access).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if !info.email.eq_ignore_ascii_case(allowed.trim()) {
        return Err(format!("angemeldet als {}, erlaubt ist nur {allowed}: Token verworfen", info.email));
    }
    set_generic_password(TEST_SERVICE, "onedrive-token", token.expose().as_bytes())
        .map_err(|_| "Token ließ sich nicht im Schlüsselbund ablegen".to_owned())?;
    println!("Token für {} liegt im Test-Schlüsselbund (onedrive-token).", info.email);
    Ok(())
}
