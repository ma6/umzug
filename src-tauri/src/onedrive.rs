//! Connecting a personal OneDrive: the person logs in with Microsoft in the
//! browser (OAuth 2 with PKCE, answer to a loopback address on this Mac),
//! Umzug asks Graph which drive it is and hands the token to rclone. The
//! token goes straight to the keychain (see accounts.rs); the interface
//! never sees it.
//!
//! Only personal Microsoft accounts: the login goes to the `consumers`
//! authority, and a drive that is not `personal` is refused. As a source
//! the token may only read (`Files.Read.All`), so "the source is only
//! read" holds even for Microsoft, not just for Umzug's allowlist.
//!
//! Graph is only read from here: [`Graph`] has no way to send anything
//! but GET.

use crate::secrets::Secret;
use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The app registration "Umzug" at Microsoft: a public client (no secret)
/// for personal accounts, redirect `http://localhost`. Not a secret.
/// Empty until the registration exists; then OneDrive cannot be connected.
pub const CLIENT_ID: &str = "";

/// Scopes of the login: read the files, renew the token, know the name.
pub const LOGIN_SCOPES: &str = "Files.Read.All offline_access User.Read";

/// Scopes rclone may ask for when it renews the token: reading only.
pub const RCLONE_SCOPES: &str = "Files.Read.All offline_access";

/// How long Umzug waits for the login in the browser.
pub const LOGIN_DEADLINE: Duration = Duration::from_secs(10 * 60);

/// What went wrong, as a key the interface turns into a text that says
/// what to do. Never carries a server answer or a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OdError {
    /// This build has no app registration (see [`CLIENT_ID`]).
    NotSetUp,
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

fn transport(error: reqwest::Error) -> OdError {
    crate::http::classify(&error).into()
}

/// Where the login and Graph are. Tests point it at a fake server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub client_id: String,
    /// E.g. `https://login.microsoftonline.com/consumers`.
    pub authority: String,
    /// E.g. `https://graph.microsoft.com/v1.0`.
    pub graph: String,
}

impl Endpoints {
    /// Microsoft's endpoints with Umzug's registration; `None` if this
    /// build has none.
    pub fn microsoft() -> Option<Endpoints> {
        (!CLIENT_ID.is_empty()).then(|| Endpoints {
            client_id: CLIENT_ID.to_owned(),
            authority: "https://login.microsoftonline.com/consumers".to_owned(),
            graph: "https://graph.microsoft.com/v1.0".to_owned(),
        })
    }
}

/// URL-safe base64 without padding (RFC 4648 §5), as PKCE wants it.
fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

fn random(len: usize) -> Result<Vec<u8>, OdError> {
    use ring::rand::SecureRandom;
    let mut bytes = vec![0; len];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| OdError::Failed)?;
    Ok(bytes)
}

/// The PKCE challenge for a verifier (S256).
fn challenge(verifier: &str) -> String {
    base64url(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref())
}

/// A started login: the page to open in the browser, and the loopback
/// address on this Mac where Microsoft sends the person back.
pub struct Login {
    pub page: String,
    redirect: String,
    /// Secret: whoever has it and the code can get the token.
    verifier: Secret,
    state: String,
    listeners: Vec<TcpListener>,
}

/// Starts a login: listens on a free port of this Mac (IPv4 and, if it
/// can, IPv6, since `localhost` may be either) and builds the page.
pub fn start(endpoints: &Endpoints) -> Result<Login, OdError> {
    if endpoints.client_id.is_empty() {
        return Err(OdError::NotSetUp);
    }
    let v4 = TcpListener::bind("127.0.0.1:0").map_err(|_| OdError::Failed)?;
    let port = v4.local_addr().map_err(|_| OdError::Failed)?.port();
    let mut listeners = vec![v4];
    if let Ok(v6) = TcpListener::bind(("::1", port)) {
        listeners.push(v6);
    }
    for listener in &listeners {
        listener.set_nonblocking(true).map_err(|_| OdError::Failed)?;
    }
    let verifier = base64url(&random(32)?);
    let state = base64url(&random(16)?);
    let redirect = format!("http://localhost:{port}");
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &endpoints.client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect)
        .append_pair("response_mode", "query")
        .append_pair("scope", LOGIN_SCOPES)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account")
        .finish();
    let page = format!("{}/oauth2/v2.0/authorize?{query}", endpoints.authority);
    Ok(Login { page, redirect, verifier: Secret::new(verifier), state, listeners })
}

/// What the browser brought back to the loopback address.
#[derive(Debug, PartialEq, Eq)]
enum Callback {
    /// Not the answer to this login (a favicon, a stray request).
    Other,
    Code(String),
    Error(OdError),
}

/// Reads the request line `GET /?code=…&state=… HTTP/1.1`.
fn parse_callback(request_line: &str, state: &str) -> Callback {
    let mut parts = request_line.split_whitespace();
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else { return Callback::Other };
    let Some(query) = target.strip_prefix("/?") else { return Callback::Other };
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let get = |key: &str| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    if get("state") != Some(state) {
        return Callback::Other;
    }
    if let Some(code) = get("code").filter(|c| !c.is_empty()) {
        return Callback::Code(code.to_owned());
    }
    match get("error") {
        Some("access_denied" | "consent_required" | "interaction_required") => Callback::Error(OdError::Denied),
        Some(_) => Callback::Error(OdError::Failed),
        None => Callback::Other,
    }
}

/// The page the browser shows once it is back on this Mac.
fn answer_page(stream: &mut TcpStream, done: bool, lang: &str) {
    let (title, text) = match (lang.starts_with("de"), done) {
        (true, true) => ("Angemeldet", "Du kannst dieses Fenster schließen und zu Umzug zurückkehren."),
        (true, false) => ("Nicht angemeldet", "Kehre zu Umzug zurück; dort steht, was zu tun ist."),
        (false, true) => ("Logged in", "You can close this window and go back to Umzug."),
        (false, false) => ("Not logged in", "Go back to Umzug; it says what to do."),
    };
    let body = format!(
        "<!doctype html><html lang=\"{lang}\"><meta charset=\"utf-8\"><title>Umzug</title>\
         <body style=\"font:16px -apple-system,sans-serif;margin:4em auto;max-width:30em;text-align:center\">\
         <h1>{title}</h1><p>{text}</p></body></html>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
        body.len()
    );
}

/// Waits until the browser comes back with a code, until `deadline` or
/// until `cancel` is set. `lang` is the language of the page shown then.
pub fn wait(login: &Login, cancel: &AtomicBool, deadline: Duration, lang: &str) -> Result<String, OdError> {
    let end = Instant::now() + deadline;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(OdError::Cancelled);
        }
        if Instant::now() >= end {
            return Err(OdError::Expired);
        }
        for listener in &login.listeners {
            let Ok((mut stream, _)) = listener.accept() else { continue };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            match parse_callback(&line, &login.state) {
                Callback::Other => {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
                Callback::Code(code) => {
                    answer_page(&mut stream, true, lang);
                    return Ok(code);
                }
                Callback::Error(error) => {
                    answer_page(&mut stream, false, lang);
                    return Err(error);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// An OAuth token from Microsoft.
pub struct Token {
    pub access: Secret,
    pub refresh: Secret,
    /// When the access token stops working.
    pub expiry: SystemTime,
}

impl Token {
    /// The token as rclone keeps it (Go's `oauth2.Token` as JSON).
    pub fn to_rclone(&self) -> Secret {
        let json = serde_json::json!({
            "access_token": self.access.expose(),
            "token_type": "Bearer",
            "refresh_token": self.refresh.expose(),
            "expiry": rfc3339(self.expiry),
        });
        Secret::new(json.to_string())
    }

    /// Reads rclone's form back; `None` if it is not one.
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

/// Exchanges the code from the browser for a token.
pub fn exchange(endpoints: &Endpoints, login: &Login, code: &str) -> Result<Token, OdError> {
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &endpoints.client_id)
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", &login.redirect)
        .append_pair("code_verifier", login.verifier.expose())
        .append_pair("scope", LOGIN_SCOPES)
        .finish();
    token_request(endpoints, form)
}

/// Renews a token with its refresh token, for the scopes rclone uses.
pub fn renew(endpoints: &Endpoints, refresh: &Secret) -> Result<Token, OdError> {
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &endpoints.client_id)
        .append_pair("grant_type", "refresh_token")
        .append_pair("refresh_token", refresh.expose())
        .append_pair("scope", RCLONE_SCOPES)
        .finish();
    token_request(endpoints, form)
}

fn token_request(endpoints: &Endpoints, form: String) -> Result<Token, OdError> {
    let answer = crate::http::client()?
        .post(format!("{}/oauth2/v2.0/token", endpoints.authority))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .map_err(transport)?;
    let status = answer.status();
    let body = answer.text().map_err(transport)?;
    parse_token(status.as_u16(), &body, SystemTime::now())
}

fn parse_token(status: u16, body: &str, now: SystemTime) -> Result<Token, OdError> {
    let json: Value = serde_json::from_str(body).map_err(|_| OdError::Failed)?;
    if !(200..300).contains(&status) {
        return Err(match json.get("error").and_then(Value::as_str) {
            Some("invalid_grant" | "access_denied" | "consent_required" | "interaction_required") => OdError::Denied,
            _ => OdError::Failed,
        });
    }
    let text = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned).ok_or(OdError::Failed);
    let seconds = json.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
    Ok(Token {
        access: Secret::new(text("access_token")?),
        refresh: Secret::new(text("refresh_token")?),
        expiry: now + Duration::from_secs(seconds),
    })
}

/// Reads from Graph. Only GET: Umzug never changes anything in OneDrive.
pub struct Graph<'a> {
    endpoints: &'a Endpoints,
    access: &'a Secret,
    client: reqwest::blocking::Client,
}

impl<'a> Graph<'a> {
    pub fn new(endpoints: &'a Endpoints, access: &'a Secret) -> Result<Graph<'a>, OdError> {
        Ok(Graph { endpoints, access, client: crate::http::client()? })
    }

    /// GET `path` below the Graph address, e.g. `/me/drive`.
    pub fn get(&self, path: &str) -> Result<Value, OdError> {
        let answer = self
            .client
            .get(format!("{}{path}", self.endpoints.graph))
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

/// `2030-01-02T03:04:05Z` for a point in time (UTC, whole seconds).
fn rfc3339(time: SystemTime) -> String {
    let secs = time.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// Reads what [`rfc3339`] writes and what Go writes: a date, a time, an
/// optional fraction and `Z` or an offset.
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
    // Days since 1970-01-01 from a civil date (inverse of the above).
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
    use std::io::Read;
    use std::sync::Arc;

    fn at(server: &str) -> Endpoints {
        Endpoints { client_id: "test-client".into(), authority: server.into(), graph: server.into() }
    }

    #[test]
    fn encodes_pkce_as_the_rfc_says() {
        // RFC 7636, appendix B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn builds_the_login_page() {
        assert_eq!(start(&Endpoints { client_id: String::new(), ..at("https://x") }).err(), Some(OdError::NotSetUp));
        let login = start(&at("https://login.example/consumers")).unwrap();
        let page = url::Url::parse(&login.page).unwrap();
        assert_eq!(page.path(), "/consumers/oauth2/v2.0/authorize");
        let query: std::collections::HashMap<_, _> = page.query_pairs().into_owned().collect();
        assert_eq!(query["client_id"], "test-client");
        assert_eq!(query["scope"], LOGIN_SCOPES);
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["code_challenge"], challenge(login.verifier.expose()));
        assert_eq!(query["state"], login.state);
        assert!(query["redirect_uri"].starts_with("http://localhost:"));
        assert!(!login.page.contains(login.verifier.expose()), "the verifier stays on this Mac");
        let other = start(&at("https://login.example/consumers")).unwrap();
        assert_ne!(login.state, other.state);
        assert_ne!(login.verifier, other.verifier);
    }

    #[test]
    fn reads_what_the_browser_brings_back() {
        assert_eq!(parse_callback("GET /?code=abc&state=s1 HTTP/1.1\r\n", "s1"), Callback::Code("abc".into()));
        assert_eq!(parse_callback("GET /?code=abc&state=other HTTP/1.1", "s1"), Callback::Other);
        assert_eq!(parse_callback("GET /?code=abc HTTP/1.1", "s1"), Callback::Other);
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1", "s1"), Callback::Other);
        assert_eq!(parse_callback("POST /?code=abc&state=s1 HTTP/1.1", "s1"), Callback::Other);
        assert_eq!(
            parse_callback("GET /?error=access_denied&error_description=x&state=s1 HTTP/1.1", "s1"),
            Callback::Error(OdError::Denied)
        );
        assert_eq!(parse_callback("GET /?error=server_error&state=s1 HTTP/1.1", "s1"), Callback::Error(OdError::Failed));
    }

    /// Plays the browser: sends `target` to the login's loopback address.
    fn browse(login: &Login, target: &str) -> String {
        let port = login.redirect.rsplit(':').next().unwrap().to_owned();
        let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        write!(stream, "GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    }

    #[test]
    fn waits_for_the_browser() {
        let login = Arc::new(start(&at("https://login.example/consumers")).unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let waiting = {
            let (login, cancel) = (Arc::clone(&login), Arc::clone(&cancel));
            std::thread::spawn(move || wait(&login, &cancel, Duration::from_secs(10), "de"))
        };
        assert!(browse(&login, "/favicon.ico").starts_with("HTTP/1.1 404"));
        let page = browse(&login, &format!("/?code=der-code&state={}", login.state));
        assert!(page.contains("Du kannst dieses Fenster schließen"));
        assert_eq!(waiting.join().unwrap(), Ok("der-code".into()));
    }

    #[test]
    fn a_login_ends_in_time_or_when_cancelled() {
        let login = start(&at("https://login.example/consumers")).unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(wait(&login, &cancel, Duration::from_millis(200), "en"), Err(OdError::Expired));
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(wait(&login, &cancel, Duration::from_secs(10), "en"), Err(OdError::Cancelled));
    }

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
    fn exchanges_the_code_for_a_token() {
        let (server, requests) = fake_server(vec![(
            200,
            r#"{"token_type":"Bearer","scope":"Files.Read.All","expires_in":3600,"access_token":"AT-123456","refresh_token":"RT-123456"}"#.into(),
        )]);
        let endpoints = at(&server);
        let login = start(&endpoints).unwrap();
        let token = exchange(&endpoints, &login, "der-code").unwrap();
        assert_eq!(token.access.expose(), "AT-123456");
        assert_eq!(token.refresh.expose(), "RT-123456");
        assert!(token.fresh());
        let request = requests.recv().unwrap();
        assert!(request.starts_with("POST /oauth2/v2.0/token "));
        assert!(request.contains("grant_type=authorization_code"));
        assert!(request.contains("code=der-code"));
        assert!(request.contains(&format!("code_verifier={}", login.verifier.expose())));
        assert!(!request.contains("client_secret"), "a public client has no secret");
    }

    #[test]
    fn a_refused_code_is_denied() {
        let (server, _) = fake_server(vec![
            (400, r#"{"error":"invalid_grant","error_description":"AADSTS70000: …"}"#.into()),
            (500, r#"{"error":"server_error"}"#.into()),
        ]);
        let endpoints = at(&server);
        let login = start(&endpoints).unwrap();
        assert_eq!(exchange(&endpoints, &login, "alt").err(), Some(OdError::Denied));
        assert_eq!(exchange(&endpoints, &login, "alt").err(), Some(OdError::Failed));
        assert_eq!(exchange(&at("http://127.0.0.1:1"), &login, "x").err(), Some(OdError::Unreachable));
    }

    #[test]
    fn renews_with_reading_scopes_only() {
        let (server, requests) =
            fake_server(vec![(200, r#"{"expires_in":3600,"access_token":"AT-neu-1234","refresh_token":"RT-neu-1234"}"#.into())]);
        let token = renew(&at(&server), &Secret::new("RT-alt-1234")).unwrap();
        assert_eq!(token.refresh.expose(), "RT-neu-1234");
        let request = requests.recv().unwrap();
        assert!(request.contains("grant_type=refresh_token"));
        assert!(request.contains("scope=Files.Read.All+offline_access"));
        assert!(!request.contains("ReadWrite"));
    }

    #[test]
    fn describes_a_personal_drive_and_refuses_others() {
        let me = r#"{"displayName":"Łucja Wiśniewska","userPrincipalName":"lucja@example.org","mail":null}"#;
        let drive = r#"{"id":"0123abcd","driveType":"personal","quota":{"total":5368709120,"remaining":5000000000}}"#;
        let (server, requests) = fake_server(vec![(200, me.into()), (200, drive.into())]);
        let endpoints = at(&server);
        let access = Secret::new("AT-123456");
        let info = describe(&Graph::new(&endpoints, &access).unwrap()).unwrap();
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
        let endpoints = at(&server);
        assert_eq!(describe(&Graph::new(&endpoints, &access).unwrap()).err(), Some(OdError::Business));

        let (server, _) = fake_server(vec![(401, "{}".into())]);
        let endpoints = at(&server);
        assert_eq!(describe(&Graph::new(&endpoints, &access).unwrap()).err(), Some(OdError::Denied));
    }

    #[test]
    fn keeps_the_token_in_rclones_form() {
        let expiry = UNIX_EPOCH + Duration::from_secs(1_900_000_000);
        let token = Token { access: Secret::new("AT-1"), refresh: Secret::new("RT-1"), expiry };
        let json = token.to_rclone();
        assert!(json.expose().contains(r#""expiry":"2030-03-17T17:46:40Z""#), "{}", json.expose());
        let back = Token::from_rclone(json.expose()).unwrap();
        assert_eq!(back.access.expose(), "AT-1");
        assert_eq!(back.expiry, expiry);
        // What Go writes after a renewal: fraction and offset.
        let go = r#"{"access_token":"a","token_type":"Bearer","refresh_token":"r","expiry":"2030-03-17T19:46:40.123456+02:00"}"#;
        assert_eq!(Token::from_rclone(go).unwrap().expiry, expiry);
        assert!(Token::from_rclone("{}").is_none());
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(parse_rfc3339("2024-02-29T00:00:00Z"), Some(UNIX_EPOCH + Duration::from_secs(1_709_164_800)));
        assert_eq!(rfc3339(UNIX_EPOCH + Duration::from_secs(1_709_164_800)), "2024-02-29T00:00:00Z");
    }
}
