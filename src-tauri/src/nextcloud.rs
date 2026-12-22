//! Finding a Nextcloud and logging in with Login Flow v2: the person only
//! types the address and logs in in the browser; the app password Nextcloud
//! hands out goes straight to the keychain (see accounts.rs). Nothing here
//! goes through rclone: these are plain HTTPS calls to the person's own
//! Nextcloud.
//!
//! http:// is allowed only for addresses in the home network (private IP
//! ranges, `.local`, this Mac); https always needs a valid certificate,
//! checked by macOS.

use crate::secrets::Secret;
use serde::Serialize;
use serde_json::Value;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::Url;

const TIMEOUT: Duration = Duration::from_secs(15);
/// How long Nextcloud keeps a login open (20 minutes).
pub const LOGIN_DEADLINE: Duration = Duration::from_secs(20 * 60);
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// What went wrong, as a key the interface turns into a text that says
/// what to do. Never carries a server answer or a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NcError {
    /// Not an address.
    Invalid,
    /// http:// outside the home network.
    Insecure,
    /// The name does not exist (DNS).
    NotFound,
    /// No answer: connection refused, timeout, offline.
    Unreachable,
    /// The certificate is not valid.
    Certificate,
    /// Something answers, but it is not a Nextcloud.
    NotNextcloud,
    /// The Nextcloud is in maintenance mode.
    Maintenance,
    /// The login in the browser was not finished in time.
    Expired,
    /// Nextcloud refused the app password.
    Denied,
    /// The person cancelled.
    Cancelled,
    /// Anything else.
    Failed,
}

impl std::fmt::Display for NcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "nextcloud: {self:?}")
    }
}

impl std::error::Error for NcError {}

/// A normalised Nextcloud address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Address {
    /// Scheme, host, port and the folder Nextcloud is installed in; no
    /// trailing slash. E.g. `https://example.org/nextcloud`.
    pub base: String,
    pub host: String,
    /// False for http:// (only allowed in the home network).
    pub encrypted: bool,
}

/// Path parts after which an address points into Nextcloud, not at it.
const INNER: [&str; 7] = ["index.php", "apps", "login", "remote.php", "ocs", "status.php", "s"];

/// Turns what the person typed into a Nextcloud address: adds https://,
/// drops paths into the web interface, refuses http:// outside the home
/// network and addresses with a user name in them.
pub fn normalize(input: &str) -> Result<Address, NcError> {
    let text = input.trim();
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return Err(NcError::Invalid);
    }
    let with_scheme = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    let url = Url::parse(&with_scheme).map_err(|_| NcError::Invalid)?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return Err(NcError::Invalid);
    }
    let host = url.host_str().filter(|h| !h.is_empty()).ok_or(NcError::Invalid)?.to_owned();
    let encrypted = url.scheme() == "https";
    if !encrypted && !is_home_network(&url) {
        return Err(NcError::Insecure);
    }
    let mut folder = Vec::new();
    for segment in url.path_segments().into_iter().flatten() {
        if INNER.contains(&segment) {
            break;
        }
        if !segment.is_empty() {
            folder.push(segment);
        }
    }
    let mut base = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
    if let Some(port) = url.port() {
        base.push_str(&format!(":{port}"));
    }
    for segment in folder {
        base.push('/');
        base.push_str(segment);
    }
    Ok(Address { base, host, encrypted })
}

/// This Mac, a private IP address or a `.local` name.
fn is_home_network(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => {
            let name = name.to_ascii_lowercase();
            name == "localhost" || name.ends_with(".local")
        }
        Some(url::Host::Ipv4(ip)) => is_private(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => is_private(IpAddr::V6(ip)),
        None => false,
    }
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80,
    }
}

/// An address Nextcloud sent back (login page, poll endpoint, server):
/// must follow the same rules as one the person typed.
fn checked(url: &str) -> Result<Url, NcError> {
    let parsed = Url::parse(url).map_err(|_| NcError::Failed)?;
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" if is_home_network(&parsed) => Ok(parsed),
        _ => Err(NcError::Insecure),
    }
}

/// An HTTP client that checks certificates with macOS and follows
/// redirects only to https or within the same server.
fn client() -> Result<reqwest::blocking::Client, NcError> {
    use rustls_platform_verifier::BuilderVerifierExt;
    // ring, as for the updater: aws-lc-rs (post-quantum key exchange)
    // would add a C library to the build for no gain here.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|_| NcError::Failed)?
        .with_no_client_auth();
    let redirects = reqwest::redirect::Policy::custom(|attempt| {
        let same_server = attempt.previous().first().is_some_and(|first| first.host_str() == attempt.url().host_str());
        if attempt.previous().len() >= 5 {
            attempt.stop()
        } else if attempt.url().scheme() == "https" || same_server {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    reqwest::blocking::Client::builder()
        .tls_backend_preconfigured(tls)
        .timeout(TIMEOUT)
        .connect_timeout(TIMEOUT)
        .redirect(redirects)
        .user_agent(concat!("Umzug/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| NcError::Failed)
}

/// Sorts a transport error into what the person can do about it. Reads
/// only the error chain's descriptions, never passes them on.
fn classify(error: &reqwest::Error) -> NcError {
    let mut text = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(e) = source {
        text.push_str(&e.to_string().to_ascii_lowercase());
        text.push(' ');
        source = e.source();
    }
    if text.contains("certificate") || text.contains("invalid peer") || text.contains("tls handshake") || text.contains("handshake") {
        NcError::Certificate
    } else if text.contains("dns error") || text.contains("failed to lookup") || text.contains("nodename nor servname") {
        NcError::NotFound
    } else if error.is_timeout() || error.is_connect() {
        NcError::Unreachable
    } else {
        NcError::Failed
    }
}

/// What `status.php` says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub version: String,
    pub product: String,
}

/// Is there a Nextcloud at `address`?
pub fn probe(address: &Address) -> Result<Status, NcError> {
    let answer = client()?.get(format!("{}/status.php", address.base)).send().map_err(|e| classify(&e))?;
    if !answer.status().is_success() {
        return Err(NcError::NotNextcloud);
    }
    parse_status(&answer.text().map_err(|e| classify(&e))?)
}

fn parse_status(body: &str) -> Result<Status, NcError> {
    let json: Value = serde_json::from_str(body).map_err(|_| NcError::NotNextcloud)?;
    if json.get("installed").and_then(Value::as_bool) != Some(true) {
        return Err(NcError::NotNextcloud);
    }
    if json.get("maintenance").and_then(Value::as_bool) == Some(true) {
        return Err(NcError::Maintenance);
    }
    Ok(Status {
        version: json.get("versionstring").and_then(Value::as_str).unwrap_or_default().to_owned(),
        product: json.get("productname").and_then(Value::as_str).unwrap_or("Nextcloud").to_owned(),
    })
}

/// A started login: the page to open in the browser and where to ask
/// whether it is done.
pub struct Login {
    pub page: String,
    endpoint: String,
    /// Secret: whoever has it receives the app password.
    pub token: Secret,
}

/// Starts Login Flow v2.
pub fn start(address: &Address) -> Result<Login, NcError> {
    let answer = client()?
        .post(format!("{}/index.php/login/v2", address.base))
        .header("OCS-APIRequest", "true")
        .send()
        .map_err(|e| classify(&e))?;
    if !answer.status().is_success() {
        return Err(NcError::NotNextcloud);
    }
    parse_login(&answer.text().map_err(|e| classify(&e))?)
}

fn parse_login(body: &str) -> Result<Login, NcError> {
    let json: Value = serde_json::from_str(body).map_err(|_| NcError::NotNextcloud)?;
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned).ok_or(NcError::NotNextcloud);
    let page = text(json.get("login"))?;
    let endpoint = text(json.pointer("/poll/endpoint"))?;
    let token = text(json.pointer("/poll/token"))?;
    checked(&page)?;
    checked(&endpoint)?;
    Ok(Login { page, endpoint, token: Secret::new(token) })
}

/// What the finished login hands over.
pub struct Credentials {
    /// The server's own address, normalised.
    pub server: Address,
    pub login_name: String,
    pub app_password: Secret,
}

/// Asks every `interval` whether the login in the browser is done, until
/// `deadline` or until `cancel` is set.
pub fn poll(login: &Login, cancel: &AtomicBool, deadline: Duration, interval: Duration) -> Result<Credentials, NcError> {
    let client = client()?;
    let end = Instant::now() + deadline;
    let body = url::form_urlencoded::Serializer::new(String::new()).append_pair("token", login.token.expose()).finish();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(NcError::Cancelled);
        }
        if Instant::now() >= end {
            return Err(NcError::Expired);
        }
        let answer = client
            .post(&login.endpoint)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body.clone())
            .send();
        match answer {
            Ok(answer) if answer.status().is_success() => {
                return parse_credentials(&answer.text().map_err(|e| classify(&e))?);
            }
            // 404: not logged in yet. Network trouble: try again until
            // the deadline, the person may be switching networks.
            Ok(answer) if answer.status() == reqwest::StatusCode::NOT_FOUND => {}
            Ok(_) | Err(_) => {}
        }
        let wake = Instant::now() + interval;
        while Instant::now() < wake && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100).min(interval));
        }
    }
}

fn parse_credentials(body: &str) -> Result<Credentials, NcError> {
    let json: Value = serde_json::from_str(body).map_err(|_| NcError::Failed)?;
    let text = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned).ok_or(NcError::Failed);
    let server = text("server")?;
    checked(&server)?;
    Ok(Credentials {
        server: normalize(&server)?,
        login_name: text("loginName")?,
        app_password: Secret::new(text("appPassword")?),
    })
}

/// Names the Nextcloud does not allow (Nextcloud 30 and newer say so).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Forbidden {
    pub characters: Vec<String>,
    pub names: Vec<String>,
    pub basenames: Vec<String>,
    pub extensions: Vec<String>,
}

/// What Umzug knows about a connected Nextcloud account. No secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub server: Address,
    /// The ID in WebDAV paths; may differ from the login name.
    pub user_id: String,
    pub login_name: String,
    pub display_name: String,
    pub version: String,
    /// Bytes free and in all; `None` if there is no limit.
    pub quota_free: Option<u64>,
    pub quota_total: Option<u64>,
    pub forbidden: Forbidden,
    /// A known provider, see [`provider`].
    pub provider: Option<&'static str>,
}

impl Info {
    /// The WebDAV address rclone uses.
    pub fn webdav(&self) -> String {
        let id: String = url::form_urlencoded::byte_serialize(self.user_id.as_bytes()).collect();
        format!("{}/remote.php/dav/files/{}", self.server.base, id.replace('+', "%20"))
    }
}

/// Asks the Nextcloud who the account is and what it allows.
pub fn describe(credentials: &Credentials) -> Result<Info, NcError> {
    let client = client()?;
    let get = |path: &str| -> Result<Value, NcError> {
        let answer = client
            .get(format!("{}/{path}", credentials.server.base))
            .basic_auth(&credentials.login_name, Some(credentials.app_password.expose()))
            .header("OCS-APIRequest", "true")
            .header("Accept", "application/json")
            .send()
            .map_err(|e| classify(&e))?;
        match answer.status().as_u16() {
            200..=299 => serde_json::from_str(&answer.text().map_err(|e| classify(&e))?).map_err(|_| NcError::NotNextcloud),
            401 | 403 => Err(NcError::Denied),
            503 => Err(NcError::Maintenance),
            _ => Err(NcError::Failed),
        }
    };
    let user = get("ocs/v1.php/cloud/user?format=json")?;
    let capabilities = get("ocs/v2.php/cloud/capabilities?format=json")?;
    parse_info(credentials, &user, &capabilities)
}

fn parse_info(credentials: &Credentials, user: &Value, capabilities: &Value) -> Result<Info, NcError> {
    let data = user.pointer("/ocs/data").ok_or(NcError::NotNextcloud)?;
    let user_id = data.get("id").and_then(Value::as_str).ok_or(NcError::NotNextcloud)?.to_owned();
    let display_name = data.get("displayname").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(&user_id).to_owned();
    // Nextcloud reports "no limit" as a negative or missing total.
    let bytes = |key: &str| data.pointer(&format!("/quota/{key}")).and_then(Value::as_i64).filter(|n| *n >= 0).map(|n| n as u64);
    let quota_total = data.pointer("/quota/quota").and_then(Value::as_i64).filter(|n| *n >= 0).and(bytes("total"));
    let quota_free = quota_total.and(bytes("free"));
    let caps = capabilities.pointer("/ocs/data").ok_or(NcError::NotNextcloud)?;
    let list = |key: &str| -> Vec<String> {
        caps.pointer(&format!("/capabilities/files/{key}"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    Ok(Info {
        server: credentials.server.clone(),
        user_id,
        login_name: credentials.login_name.clone(),
        display_name,
        version: caps.pointer("/version/string").and_then(Value::as_str).unwrap_or_default().to_owned(),
        quota_free,
        quota_total,
        forbidden: Forbidden {
            characters: list("forbidden_filename_characters"),
            names: list("forbidden_filenames"),
            basenames: list("forbidden_filename_basenames"),
            extensions: list("forbidden_filename_extensions"),
        },
        provider: provider(&credentials.server.host),
    })
}

/// Providers whose limits a person cannot change, by host. The interface
/// explains each one (`places.provider.*`); see docs/plaene/umzug-1.md.
pub fn provider(host: &str) -> Option<&'static str> {
    let host = host.to_ascii_lowercase();
    let under = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    if under("your-storageshare.de") {
        Some("hetzner")
    } else if under("magentacloud.de") {
        Some("magenta")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn base(input: &str) -> String {
        normalize(input).unwrap().base
    }

    #[test]
    fn normalises_what_people_type() {
        assert_eq!(base("cloud.example.org"), "https://cloud.example.org");
        assert_eq!(base("  https://cloud.example.org/  "), "https://cloud.example.org");
        assert_eq!(base("https://cloud.example.org/index.php/apps/files/?dir=/Fotos"), "https://cloud.example.org");
        assert_eq!(base("cloud.example.org/apps/files"), "https://cloud.example.org");
        assert_eq!(base("example.org/nextcloud/index.php/login"), "https://example.org/nextcloud");
        assert_eq!(base("https://example.org:8443/nc/"), "https://example.org:8443/nc");
        assert_eq!(base("HTTPS://Cloud.Example.org"), "https://cloud.example.org");
        assert_eq!(normalize("cloud.example.org").unwrap().host, "cloud.example.org");
        for bad in ["", "   ", "ftp://example.org", "https://user:pw@example.org", "https://soeren@example.org", "cloud example org", "https://"] {
            assert!(normalize(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn allows_http_only_in_the_home_network() {
        for home in [
            "http://127.0.0.1:8081",
            "http://localhost",
            "http://192.168.178.20/nextcloud",
            "http://10.0.0.5",
            "http://172.16.1.1",
            "http://172.31.255.1",
            "http://nas.local",
            "http://169.254.10.10",
            "http://[fd12::1]",
            "http://[::1]:8080",
        ] {
            let address = normalize(home).unwrap_or_else(|e| panic!("{home}: {e}"));
            assert!(!address.encrypted, "{home}");
        }
        for outside in [
            "http://cloud.example.org",
            "http://192.168.1.1.example.com",
            "http://172.32.0.1",
            "http://8.8.8.8",
            "http://local",
            "http://nas.local.example.org",
            "http://[2001:db8::1]",
        ] {
            assert_eq!(normalize(outside), Err(NcError::Insecure), "{outside}");
        }
    }

    #[test]
    fn knows_some_providers() {
        assert_eq!(provider("nx12345.your-storageshare.de"), Some("hetzner"));
        assert_eq!(provider("magentacloud.de"), Some("magenta"));
        assert_eq!(provider("your-storageshare.de.example.org"), None);
        assert_eq!(provider("cloud.example.org"), None);
    }

    #[test]
    fn reads_status() {
        let ok = r#"{"installed":true,"maintenance":false,"versionstring":"32.0.15","productname":"Nextcloud"}"#;
        assert_eq!(parse_status(ok).unwrap().version, "32.0.15");
        assert_eq!(parse_status(r#"{"installed":true,"maintenance":true}"#), Err(NcError::Maintenance));
        assert_eq!(parse_status(r#"{"installed":false}"#), Err(NcError::NotNextcloud));
        assert_eq!(parse_status("<html>Hello</html>"), Err(NcError::NotNextcloud));
    }

    #[test]
    fn refuses_login_addresses_that_leave_https() {
        let login = |page: &str, endpoint: &str| {
            parse_login(&format!(r#"{{"poll":{{"token":"t","endpoint":"{endpoint}"}},"login":"{page}"}}"#))
        };
        assert!(login("https://c.example/login/v2/flow/x", "https://c.example/login/v2/poll").is_ok());
        assert!(login("http://192.168.1.2/login/v2/flow/x", "http://192.168.1.2/login/v2/poll").is_ok());
        assert_eq!(login("https://c.example/flow", "http://evil.example/poll").err(), Some(NcError::Insecure));
        assert!(parse_login(r#"{"login":"https://c.example"}"#).is_err());
    }

    fn credentials() -> Credentials {
        Credentials { server: normalize("cloud.example.org").unwrap(), login_name: "soeren@example.org".into(), app_password: Secret::new("x") }
    }

    #[test]
    fn reads_account_and_capabilities() {
        let user: Value = serde_json::from_str(
            r#"{"ocs":{"data":{"id":"soeren k","displayname":"Søren Kühn","quota":{"free":10,"used":40,"total":50,"relative":80,"quota":50}}}}"#,
        )
        .unwrap();
        let caps: Value = serde_json::from_str(
            r#"{"ocs":{"data":{"version":{"string":"32.0.15"},"capabilities":{"files":{"forbidden_filename_characters":["\\",":"],"forbidden_filenames":[".htaccess"],"forbidden_filename_basenames":["con"],"forbidden_filename_extensions":[".part"]}}}}}"#,
        )
        .unwrap();
        let info = parse_info(&credentials(), &user, &caps).unwrap();
        assert_eq!(info.user_id, "soeren k");
        assert_eq!(info.display_name, "Søren Kühn");
        assert_eq!((info.quota_free, info.quota_total), (Some(10), Some(50)));
        assert_eq!(info.forbidden.characters, ["\\", ":"]);
        assert_eq!(info.forbidden.basenames, ["con"]);
        assert_eq!(info.version, "32.0.15");
        assert_eq!(info.webdav(), "https://cloud.example.org/remote.php/dav/files/soeren%20k");

        let unlimited: Value =
            serde_json::from_str(r#"{"ocs":{"data":{"id":"lucja","displayname":"","quota":{"free":123,"quota":-3}}}}"#).unwrap();
        let info = parse_info(&credentials(), &unlimited, &caps).unwrap();
        assert_eq!((info.quota_free, info.quota_total, info.display_name.as_str()), (None, None, "lucja"));
    }

    /// A one-shot HTTP server: answers each request with the next of
    /// `answers` (status, body), then stops. Returns its address.
    fn fake_server(answers: Vec<(u16, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in answers {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut request = vec![0; length];
                let _ = reader.read_exact(&mut request);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        address
    }

    fn login_at(server: &str) -> Login {
        Login { page: format!("{server}/login/v2/flow/x"), endpoint: format!("{server}/login/v2/poll"), token: Secret::new("poll-token") }
    }

    #[test]
    fn polls_until_the_login_is_done() {
        let server = fake_server(vec![
            (404, "[]".into()),
            (404, "[]".into()),
            (200, r#"{"server":"http://127.0.0.1:8081","loginName":"lucja","appPassword":"GEHEIM-app"}"#.into()),
        ]);
        let cancel = AtomicBool::new(false);
        let done = poll(&login_at(&server), &cancel, Duration::from_secs(10), Duration::from_millis(10)).unwrap();
        assert_eq!(done.server.base, "http://127.0.0.1:8081");
        assert_eq!(done.login_name, "lucja");
        assert_eq!(done.app_password.expose(), "GEHEIM-app");
    }

    #[test]
    fn a_login_ends_in_time_or_when_cancelled() {
        let server = fake_server(vec![(404, "[]".into()); 200]);
        let cancel = AtomicBool::new(false);
        let expired = poll(&login_at(&server), &cancel, Duration::from_millis(200), Duration::from_millis(20));
        assert_eq!(expired.err(), Some(NcError::Expired));

        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let cancelled = poll(&login_at(&server), &cancel, Duration::from_secs(30), Duration::from_secs(5));
        assert_eq!(cancelled.err(), Some(NcError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(2), "cancelling took too long");
    }

    #[test]
    fn a_login_answer_must_name_a_safe_server() {
        let server = fake_server(vec![(200, r#"{"server":"http://cloud.example.org","loginName":"x","appPassword":"y"}"#.into())]);
        let cancel = AtomicBool::new(false);
        let refused = poll(&login_at(&server), &cancel, Duration::from_secs(5), Duration::from_millis(10));
        assert_eq!(refused.err(), Some(NcError::Insecure));
    }

    #[test]
    fn sorts_transport_errors() {
        let refused = probe(&normalize("http://127.0.0.1:1").unwrap());
        assert_eq!(refused, Err(NcError::Unreachable));
        let not_nextcloud = fake_server(vec![(200, "<html></html>".into())]);
        assert_eq!(probe(&normalize(&not_nextcloud).unwrap()), Err(NcError::NotNextcloud));
        let missing = fake_server(vec![(404, "".into())]);
        assert_eq!(probe(&normalize(&missing).unwrap()), Err(NcError::NotNextcloud));
    }
}
