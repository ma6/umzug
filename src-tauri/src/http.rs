//! The HTTP client for Umzug's own calls (Nextcloud login, Microsoft login
//! and Graph): certificates are checked by macOS, redirects go only to
//! https or within the same server. Copying never goes through here; that
//! is rclone's job.

use std::sync::Arc;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);

/// What went wrong on the way, before any server answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// The name does not exist (DNS).
    NotFound,
    /// No answer: connection refused, timeout, offline.
    Unreachable,
    /// The certificate is not valid.
    Certificate,
    /// Anything else, including a client that could not be built.
    Failed,
}

/// An HTTP client that checks certificates with macOS and follows
/// redirects only to https or within the same server, at most five.
pub fn client() -> Result<reqwest::blocking::Client, Transport> {
    use rustls_platform_verifier::BuilderVerifierExt;
    // ring, as for the updater: aws-lc-rs (post-quantum key exchange)
    // would add a C library to the build for no gain here.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|_| Transport::Failed)?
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
        .map_err(|_| Transport::Failed)
}

/// Sorts a transport error into what the person can do about it. Reads
/// only the error chain's descriptions, never passes them on.
pub fn classify(error: &reqwest::Error) -> Transport {
    let mut text = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(e) = source {
        text.push_str(&e.to_string().to_ascii_lowercase());
        text.push(' ');
        source = e.source();
    }
    if text.contains("certificate") || text.contains("invalid peer") || text.contains("handshake") {
        Transport::Certificate
    } else if text.contains("dns error") || text.contains("failed to lookup") || text.contains("nodename nor servname") {
        Transport::NotFound
    } else if error.is_timeout() || error.is_connect() {
        Transport::Unreachable
    } else {
        Transport::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_transport_errors() {
        let client = client().unwrap();
        // Nothing listens on port 1 of this Mac.
        let refused = client.get("http://127.0.0.1:1/").send().unwrap_err();
        assert_eq!(classify(&refused), Transport::Unreachable);
        let unknown = client.get("https://umzug-test.invalid/").send().unwrap_err();
        assert_eq!(classify(&unknown), Transport::NotFound);
    }
}
