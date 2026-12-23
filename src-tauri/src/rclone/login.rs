//! Signing in to a provider with rclone's own app registration: rclone runs
//! the OAuth login itself (its client ID and secret never pass through
//! Umzug), driven through its configuration questions over the rc API.
//!
//! 1. `config/create` with the provider's fixed options asks
//!    `config_is_local`.
//! 2. The answer `true` (`config/update` with `continue`, as a job) makes
//!    rclone listen on `127.0.0.1:53682` until the browser comes back.
//! 3. `config/oauthstatus` names the page to open in the browser.
//! 4. Once signed in, rclone asks its next question; Umzug stops there,
//!    reads the token (`config/get`) and removes the temporary account.
//!
//! The token is handed back as a [`Secret`] and registered with the
//! redactor at once; the caller puts it into the keychain.

use super::{RcError, Rclone};
use crate::secrets::Secret;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The temporary account a login runs in; removed afterwards.
pub const LOGIN_REMOTE: &str = "umzug_login";

/// What a provider's login needs.
#[derive(Debug, Clone)]
pub struct LoginSpec {
    /// rclone's backend, e.g. `onedrive`.
    pub backend: &'static str,
    /// Options kept for the login (scopes, tenant …).
    pub params: Vec<(&'static str, String)>,
    /// The page the browser shows when it is back (a Go template on one
    /// line: `{{ if .OK }}…{{ else }}…{{ end }}`).
    pub page: String,
}

/// Why a login did not end with a token: keys for the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoginError {
    /// Another login holds rclone's port (53682).
    Busy,
    /// The person refused, or the provider refused the login.
    Denied,
    /// The login in the browser was not finished in time.
    Expired,
    Cancelled,
    Failed,
}

impl std::fmt::Display for LoginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "login: {self:?}")
    }
}

impl std::error::Error for LoginError {}

/// What rclone's configuration says next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A question: its state and the option it asks for.
    Ask { state: String, option: String },
    /// No more questions.
    Done,
}

/// Reads rclone's answer to a configuration call.
pub fn step(answer: &Value) -> Step {
    let state = answer["State"].as_str().unwrap_or_default();
    let option = answer["Option"]["Name"].as_str().unwrap_or_default();
    if state.is_empty() || option.is_empty() {
        Step::Done
    } else {
        Step::Ask { state: state.to_owned(), option: option.to_owned() }
    }
}

/// Turns rclone's error after the login into a key. Never shows the text.
pub fn classify(error: &str) -> LoginError {
    let error = error.to_ascii_lowercase();
    if error.contains("address already in use") || error.contains("failed to start auth webserver") {
        LoginError::Busy
    } else if error.contains("cancelled") {
        LoginError::Cancelled
    } else if error.contains("access_denied") || error.contains("consent") || error.contains("invalid_grant") {
        LoginError::Denied
    } else {
        LoginError::Failed
    }
}

fn failed(_: RcError) -> LoginError {
    LoginError::Failed
}

/// Runs a login. `open` gets the page to show in the browser (once rclone
/// listens); it ends with a token, or when `cancel` is set or `deadline`
/// passes.
pub fn run(rclone: &Rclone, spec: &LoginSpec, cancel: &AtomicBool, deadline: Duration, open: &mut dyn FnMut(&str)) -> Result<Secret, LoginError> {
    // A login left over from before (cancelled, crashed) goes first.
    let _ = rclone.call("config/oauthstop", json!({}));
    let _ = rclone.call("config/delete", json!({ "name": LOGIN_REMOTE }));
    let params: serde_json::Map<String, Value> = spec.params.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
    let first = rclone
        .call(
            "config/create",
            json!({ "name": LOGIN_REMOTE, "type": spec.backend, "parameters": params, "opt": { "nonInteractive": true, "obscure": true } }),
        )
        .map_err(failed)?;
    let result = sign_in(rclone, spec, &first, cancel, deadline, open);
    let token = result.and_then(|()| {
        let config = rclone.call("config/get", json!({ "name": LOGIN_REMOTE })).map_err(failed)?;
        let token = config["token"].as_str().filter(|t| !t.is_empty()).ok_or(LoginError::Failed)?;
        rclone.redactor().add(token);
        if let Some(parts) = Token::from_rclone(token) {
            rclone.redactor().add(parts.access.expose());
            rclone.redactor().add(parts.refresh.expose());
        }
        Ok(Secret::new(token))
    });
    let _ = rclone.call("config/delete", json!({ "name": LOGIN_REMOTE }));
    token
}

fn sign_in(rclone: &Rclone, spec: &LoginSpec, first: &Value, cancel: &AtomicBool, deadline: Duration, open: &mut dyn FnMut(&str)) -> Result<(), LoginError> {
    let Step::Ask { state, option } = step(first) else { return Err(LoginError::Failed) };
    if option != "config_is_local" {
        return Err(LoginError::Failed);
    }
    // The page and "no browser" are per call (rclone forgets `config_*`
    // options after each), so they go with the answer that starts the login.
    let job = rclone
        .call_async(
            "config/update",
            json!({
                "name": LOGIN_REMOTE,
                "parameters": { "config_template": spec.page, "config_auth_no_browser": "true" },
                "opt": { "nonInteractive": true, "continue": true, "state": state, "result": "true" },
            }),
        )
        .map_err(failed)?;
    let end = Instant::now() + deadline;
    let mut opened = false;
    loop {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= end {
            let _ = rclone.call("config/oauthstop", json!({}));
            let _ = rclone.wait_job(job, Duration::from_millis(100));
            return Err(if cancel.load(Ordering::Relaxed) { LoginError::Cancelled } else { LoginError::Expired });
        }
        if !opened {
            let status = rclone.call("config/oauthstatus", json!({})).map_err(failed)?;
            if let Some(url) = status["authUrl"].as_str().filter(|u| u.starts_with("http://127.0.0.1:53682/")) {
                open(url);
                opened = true;
            }
        }
        let status = rclone.call("job/status", json!({ "jobid": job })).map_err(failed)?;
        if status["finished"].as_bool() == Some(true) {
            if status["success"].as_bool() != Some(true) {
                return Err(classify(status["error"].as_str().unwrap_or_default()));
            }
            // Signed in: rclone asks its next question (which drive …);
            // Umzug asks the provider itself, so it stops here.
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// An OAuth token as rclone keeps it (Go's `oauth2.Token` as JSON).
pub struct Token {
    pub access: Secret,
    pub refresh: Secret,
    /// When the access token stops working.
    pub expiry: SystemTime,
}

impl Token {
    /// Reads rclone's form; `None` if it is not one.
    pub fn from_rclone(json: &str) -> Option<Token> {
        let value: Value = serde_json::from_str(json).ok()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Token {
            access: Secret::new(text("access_token")?),
            refresh: Secret::new(text("refresh_token")?),
            expiry: parse_rfc3339(&text("expiry")?)?,
        })
    }

    /// Still usable for a minute or more.
    pub fn fresh(&self) -> bool {
        self.expiry > SystemTime::now() + Duration::from_secs(60)
    }
}

/// Reads an RFC 3339 time as Go writes it: a date, a time, an optional
/// fraction and `Z` or an offset.
fn parse_rfc3339(text: &str) -> Option<SystemTime> {
    let (date, time) = text.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (d.next()??, d.next()??, d.next()??);
    let (clock, offset) = if let Some(clock) = time.strip_suffix('Z') {
        (clock, 0)
    } else {
        let at = time.rfind(['+', '-'])?;
        let (clock, zone) = time.split_at(at);
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let (h, m) = zone[1..].split_once(':')?;
        (clock, sign * (h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60))
    };
    let clock = clock.split('.').next()?;
    let mut c = clock.split(':').map(|p| p.parse::<i64>().ok());
    let (hour, minute, second) = (c.next()??, c.next()??, c.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days since 1970-01-01 from a civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset;
    u64::try_from(secs).ok().map(|s| UNIX_EPOCH + Duration::from_secs(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rclones_questions() {
        // As rclone 1.76 answers config/create for onedrive.
        let first = json!({"Error": "", "Option": {"Name": "config_is_local", "Default": true}, "Result": "", "State": "*oauth-islocal,choose_type,,"});
        assert_eq!(step(&first), Step::Ask { state: "*oauth-islocal,choose_type,,".into(), option: "config_is_local".into() });
        let next = json!({"Error": "", "Option": {"Name": "config_type"}, "State": "choose_type_done"});
        assert_eq!(step(&next), Step::Ask { state: "choose_type_done".into(), option: "config_type".into() });
        assert_eq!(step(&json!({"State": "", "Option": null})), Step::Done);
    }

    #[test]
    fn says_why_a_login_failed_without_showing_it() {
        assert_eq!(classify("config failed to refresh token: oauth authentication was cancelled"), LoginError::Cancelled);
        assert_eq!(
            classify("failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use"),
            LoginError::Busy
        );
        assert_eq!(classify("config failed to refresh token: access_denied: The user has denied access"), LoginError::Denied);
        assert_eq!(classify("anything else"), LoginError::Failed);
    }

    #[test]
    fn reads_tokens_as_go_writes_them() {
        let expiry = UNIX_EPOCH + Duration::from_secs(1_900_000_000);
        let go = r#"{"access_token":"a","token_type":"Bearer","refresh_token":"r","expiry":"2030-03-17T19:46:40.123456+02:00"}"#;
        let token = Token::from_rclone(go).unwrap();
        assert_eq!(token.expiry, expiry);
        assert_eq!(token.access.expose(), "a");
        assert!(Token::from_rclone("{}").is_none());
        assert_eq!(parse_rfc3339("2024-02-29T00:00:00Z"), Some(UNIX_EPOCH + Duration::from_secs(1_709_164_800)));
    }
}
