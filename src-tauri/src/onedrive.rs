//! Connecting a personal OneDrive. rclone runs the login in the browser
//! with its own app registration (see `rclone/login.rs`); Umzug then asks
//! Graph which drive it is and keeps the token in the keychain (see
//! accounts.rs). The interface never sees the token.
//!
//! Only personal Microsoft accounts: the login goes to the `consumers`
//! tenant, and a drive that is not `personal` is refused. The token may
//! only read (`Files.Read.All`), so "the source is only read" holds even
//! for Microsoft, not just for Umzug's allowlist.
//!
//! Graph is only read from here: [`Graph`] has no way to send anything
//! but GET.

use crate::rclone::login::LoginSpec;
pub use crate::rclone::login::Token;
use crate::secrets::Secret;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

/// Microsoft Graph.
pub const GRAPH: &str = "https://graph.microsoft.com/v1.0";

/// Scopes of the login: read the files, renew the token, know the name.
pub const LOGIN_SCOPES: &str = "Files.Read.All User.Read offline_access";

/// Scopes rclone may ask for when it renews the token: reading only.
pub const RCLONE_SCOPES: &str = "Files.Read.All offline_access";

/// How long Umzug waits for the login in the browser.
pub const LOGIN_DEADLINE: Duration = Duration::from_secs(10 * 60);

/// What went wrong, as a key the interface turns into a text that says
/// what to do. Never carries a server answer or a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OdError {
    /// Another login holds the port rclone listens on.
    Busy,
    /// Microsoft cannot be reached: offline, DNS, refused.
    Unreachable,
    /// The certificate is not valid (a network that intercepts).
    Certificate,
    /// A work or school account, OneDrive for Business or SharePoint.
    Business,
    /// The person refused access in the browser, or Microsoft refused the
    /// login.
    Denied,
    /// The login in the browser was not finished in time.
    Expired,
    /// The person cancelled.
    Cancelled,
    /// Anything else.
    Failed,
}

impl std::fmt::Display for OdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "onedrive: {self:?}")
    }
}

impl std::error::Error for OdError {}

impl From<crate::http::Transport> for OdError {
    fn from(t: crate::http::Transport) -> OdError {
        use crate::http::Transport;
        match t {
            Transport::NotFound | Transport::Unreachable => OdError::Unreachable,
            Transport::Certificate => OdError::Certificate,
            Transport::Failed => OdError::Failed,
        }
    }
}

impl From<crate::rclone::login::LoginError> for OdError {
    fn from(e: crate::rclone::login::LoginError) -> OdError {
        use crate::rclone::login::LoginError;
        match e {
            LoginError::Busy => OdError::Busy,
            LoginError::Denied => OdError::Denied,
            LoginError::Expired => OdError::Expired,
            LoginError::Cancelled => OdError::Cancelled,
            LoginError::Failed => OdError::Failed,
        }
    }
}

fn transport(error: reqwest::Error) -> OdError {
    crate::http::classify(&error).into()
}

/// The login for a personal OneDrive: `consumers` only, reading only, and
/// a page in `lang` for when the browser is back.
pub fn login_spec(lang: &str) -> LoginSpec {
    let (yes_title, yes_text, no_title, no_text) = if lang.starts_with("de") {
        ("Angemeldet", "Du kannst dieses Fenster schließen und zu Umzug zurückkehren.", "Nicht angemeldet", "Kehre zu Umzug zurück, dort steht, was zu tun ist.")
    } else {
        ("Signed in", "You can close this window and go back to Umzug.", "Not signed in", "Go back to Umzug, it says what to do.")
    };
    let lang = if lang.starts_with("de") { "de" } else { "en" };
    let page = format!(
        "<!doctype html><html lang=\"{lang}\"><meta charset=\"utf-8\"><title>Umzug</title>\
         <body style=\"font:16px -apple-system,sans-serif;margin:4em auto;max-width:30em;text-align:center\">\
         {{{{ if .OK }}}}<h1>{yes_title}</h1><p>{yes_text}</p>{{{{ else }}}}<h1>{no_title}</h1><p>{no_text}</p>{{{{ end }}}}</body></html>"
    );
    LoginSpec {
        backend: "onedrive",
        params: vec![("tenant", "consumers".to_owned()), ("access_scopes", LOGIN_SCOPES.to_owned())],
        page,
    }
}

/// Reads from Graph. Only GET: Umzug never changes anything in OneDrive.
pub struct Graph<'a> {
    base: &'a str,
    access: &'a Secret,
    client: reqwest::blocking::Client,
}

impl<'a> Graph<'a> {
    /// `base` is [`GRAPH`]; tests point it at a fake server.
    pub fn new(base: &'a str, access: &'a Secret) -> Result<Graph<'a>, OdError> {
        Ok(Graph { base, access, client: crate::http::client()? })
    }

    /// GET `path` below the Graph address, e.g. `/me/drive`.
    pub fn get(&self, path: &str) -> Result<Value, OdError> {
        let answer = self
            .client
            .get(format!("{}{path}", self.base))
            .bearer_auth(self.access.expose())
            .header("Accept", "application/json")
            .send()
            .map_err(transport)?;
        match answer.status().as_u16() {
            200..=299 => serde_json::from_str(&answer.text().map_err(transport)?).map_err(|_| OdError::Failed),
            401 | 403 => Err(OdError::Denied),
            _ => Err(OdError::Failed),
        }
    }
}

/// What Umzug knows about a connected OneDrive. No secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub drive_id: String,
    pub drive_type: String,
    pub display_name: String,
    /// The Microsoft account's address, to tell several apart.
    pub email: String,
    pub quota_free: Option<u64>,
    pub quota_total: Option<u64>,
}

/// Asks Graph who logged in and which drive it is. Refuses anything but
/// a personal OneDrive.
pub fn describe(graph: &Graph) -> Result<Info, OdError> {
    let me = graph.get("/me")?;
    let drive = graph.get("/me/drive")?;
    parse_info(&me, &drive)
}

fn parse_info(me: &Value, drive: &Value) -> Result<Info, OdError> {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let drive_type = text(drive, "driveType").ok_or(OdError::Failed)?;
    if drive_type != "personal" {
        return Err(OdError::Business);
    }
    let email = text(me, "mail").or_else(|| text(me, "userPrincipalName")).unwrap_or_default();
    let display_name = text(me, "displayName")
        .or_else(|| drive.pointer("/owner/user/displayName").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| email.clone());
    let bytes = |key: &str| drive.pointer(&format!("/quota/{key}")).and_then(Value::as_u64);
    Ok(Info {
        drive_id: text(drive, "id").ok_or(OdError::Failed)?,
        drive_type,
        display_name,
        email,
        quota_free: bytes("remaining"),
        quota_total: bytes("total"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    /// Answers each connection with the next answer and hands back what
    /// was asked.
    fn fake_server(answers: Vec<(u16, String)>) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                    request.push_str(&line);
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body_in = vec![0; length];
                reader.read_exact(&mut body_in).unwrap();
                request.push_str(&String::from_utf8_lossy(&body_in));
                let _ = tx.send(request);
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (address, rx)
    }

    #[test]
    fn describes_a_personal_drive_and_refuses_others() {
        let me = r#"{"displayName":"Łucja Wiśniewska","userPrincipalName":"lucja@example.org","mail":null}"#;
        let drive = r#"{"id":"0123abcd","driveType":"personal","quota":{"total":5368709120,"remaining":5000000000}}"#;
        let (server, requests) = fake_server(vec![(200, me.into()), (200, drive.into())]);
                let access = Secret::new("AT-123456");
        let info = describe(&Graph::new(&server, &access).unwrap()).unwrap();
        assert_eq!(info.drive_id, "0123abcd");
        assert_eq!(info.display_name, "Łucja Wiśniewska");
        assert_eq!(info.email, "lucja@example.org");
        assert_eq!(info.quota_total, Some(5_368_709_120));
        let first = requests.recv().unwrap();
        assert!(first.starts_with("GET /me "));
        assert!(first.to_ascii_lowercase().contains("authorization: bearer at-123456"));
        assert!(requests.recv().unwrap().starts_with("GET /me/drive "));

        let business = r#"{"id":"b!xyz","driveType":"business"}"#;
        let (server, _) = fake_server(vec![(200, me.into()), (200, business.into())]);
                assert_eq!(describe(&Graph::new(&server, &access).unwrap()).err(), Some(OdError::Business));

        let (server, _) = fake_server(vec![(401, "{}".into())]);
                assert_eq!(describe(&Graph::new(&server, &access).unwrap()).err(), Some(OdError::Denied));
    }

    #[test]
    fn logs_in_for_personal_accounts_and_reading_only() {
        let spec = login_spec("de-DE");
        assert_eq!(spec.backend, "onedrive");
        assert!(spec.params.contains(&("tenant", "consumers".to_owned())));
        let scopes = &spec.params.iter().find(|(k, _)| *k == "access_scopes").unwrap().1;
        assert!(!scopes.contains("Write"), "{scopes}");
        assert!(spec.page.contains("{{ if .OK }}") && spec.page.contains("Angemeldet"));
        assert!(!spec.page.contains('\n'), "rclone refuses options with line breaks");
        assert!(login_spec("en").page.contains("Signed in"));
    }
}
