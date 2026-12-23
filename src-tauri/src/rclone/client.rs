//! A minimal HTTP/1.1 client for rclone's remote control API over a unix
//! socket: one POST with a JSON body per connection. No dependencies, so
//! nothing new to licence-check. Parameters and responses are never logged;
//! error messages carry only rclone's `error` field, never its `input` echo,
//! which can contain what was sent.

use serde_json::Value;
use std::fmt;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// Generous: long work runs as a job (`_async`), so a call only waits for
/// rclone to accept it or to answer a status question.
const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug)]
pub enum CallError {
    /// The socket could not be reached or the connection broke.
    Io(std::io::Error),
    /// The answer was not HTTP or not JSON.
    Protocol(String),
    /// rclone answered with an error status and message.
    Rclone { status: u16, message: String },
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallError::Io(e) => write!(f, "rclone is not reachable: {e}"),
            CallError::Protocol(m) => write!(f, "unexpected answer from rclone: {m}"),
            CallError::Rclone { status, message } => write!(f, "rclone refused ({status}): {message}"),
        }
    }
}

impl std::error::Error for CallError {}

/// Sends `params` to `path` (e.g. `core/version`) and returns the JSON body.
pub fn post(socket: &Path, path: &str, params: &Value) -> Result<Value, CallError> {
    let body = serde_json::to_vec(params).map_err(|e| CallError::Protocol(e.to_string()))?;
    let mut stream = UnixStream::connect(socket).map_err(CallError::Io)?;
    stream.set_read_timeout(Some(TIMEOUT)).map_err(CallError::Io)?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(CallError::Io)?;
    let head = format!(
        "POST /{path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).map_err(CallError::Io)?;
    stream.write_all(&body).map_err(CallError::Io)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(CallError::Io)?;
    parse_response(&raw)
}

/// Parses a complete HTTP/1.1 response (the server closed the connection).
fn parse_response(raw: &[u8]) -> Result<Value, CallError> {
    let split = find(raw, b"\r\n\r\n").ok_or_else(|| CallError::Protocol("no end of headers".into()))?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| CallError::Protocol("headers not UTF-8".into()))?;
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| CallError::Protocol("no status line".into()))?;
    let mut chunked = false;
    let mut length = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("transfer-encoding") && value.eq_ignore_ascii_case("chunked") {
                chunked = true;
            } else if name.eq_ignore_ascii_case("content-length") {
                length = value.parse::<usize>().ok();
            }
        }
    }
    let rest = &raw[split + 4..];
    let body = if chunked {
        dechunk(rest)?
    } else if let Some(n) = length {
        rest.get(..n).ok_or_else(|| CallError::Protocol("body shorter than Content-Length".into()))?.to_vec()
    } else {
        rest.to_vec()
    };
    let json: Value = serde_json::from_slice(&body).map_err(|e| CallError::Protocol(format!("body is not JSON: {e}")))?;
    if status == 200 {
        Ok(json)
    } else {
        let message = json.get("error").and_then(Value::as_str).unwrap_or("no message").to_owned();
        Err(CallError::Rclone { status, message })
    }
}

fn dechunk(mut data: &[u8]) -> Result<Vec<u8>, CallError> {
    let mut out = Vec::new();
    loop {
        let end = find(data, b"\r\n").ok_or_else(|| CallError::Protocol("broken chunk".into()))?;
        let size_text = std::str::from_utf8(&data[..end]).map_err(|_| CallError::Protocol("broken chunk".into()))?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| CallError::Protocol("broken chunk size".into()))?;
        data = &data[end + 2..];
        if size == 0 {
            return Ok(out);
        }
        let chunk = data.get(..size).ok_or_else(|| CallError::Protocol("chunk shorter than announced".into()))?;
        out.extend_from_slice(chunk);
        data = data.get(size + 2..).ok_or_else(|| CallError::Protocol("chunk without end".into()))?;
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::net::UnixListener;

    #[test]
    fn reads_content_length() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 17\r\n\r\n{\"version\":\"1.0\"}";
        assert_eq!(parse_response(raw).unwrap(), json!({"version": "1.0"}));
    }

    #[test]
    fn reads_chunked() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\n{\"a\":1\r\n1\r\n}\r\n0\r\n\r\n";
        assert_eq!(parse_response(raw).unwrap(), json!({"a": 1}));
    }

    #[test]
    fn errors_carry_only_the_message_not_the_input() {
        let body = r#"{"error":"didn't find section in config file","input":{"name":"umzug_x","parameters":{"pass":"geheim"}},"status":500}"#;
        let raw = format!("HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        let err = parse_response(raw.as_bytes()).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("didn't find section"), "{text}");
        assert!(!text.contains("geheim"), "{text}");
        assert!(matches!(err, CallError::Rclone { status: 500, .. }));
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(parse_response(b"nonsense"), Err(CallError::Protocol(_))));
        assert!(matches!(parse_response(b"HTTP/1.1 200 OK\r\n\r\nnot json"), Err(CallError::Protocol(_))));
    }

    #[test]
    fn posts_json_over_a_unix_socket() {
        let dir = std::env::temp_dir().join(format!("umzug-client-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("s.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            // The client may send head and body in separate writes: read
            // until the head and Content-Length bytes of body are there.
            let mut bytes = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = conn.read(&mut buf).unwrap();
                bytes.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                        .unwrap_or(0);
                    if bytes.len() >= end + 4 + length {
                        break;
                    }
                }
                assert!(n > 0, "connection closed early");
            }
            let request = String::from_utf8_lossy(&bytes).to_string();
            conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}").unwrap();
            request
        });
        let answer = post(&socket, "core/version", &json!({"x": 1})).unwrap();
        let request = server.join().unwrap();
        assert_eq!(answer, json!({"ok": true}));
        assert!(request.starts_with("POST /core/version HTTP/1.1\r\n"), "{request}");
        assert!(request.ends_with("{\"x\":1}"), "{request}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
