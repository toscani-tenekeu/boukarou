//! Helpers shared by the integration tests (port of tests/lib/client.ts): an HTTP client for the Boukarou
//! API that keeps the session cookie and sends the `x-boukarou` header like the web interface, an RFC 6238
//! TOTP written separately from the server's code, `wait_for_health`, `free_port` and `console_run`, which
//! types a command into the browser console of a container over its websocket.
//!
//! Each test binary uses only some of these.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, KeyInit, Mac};
use regex::Regex;
use serde_json::{Value, json};
use sha1::Sha1;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

/// How long one HTTP request may take before the test gives up on it.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

pub struct Res {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    /// The body as text (static files, or JSON).
    pub text: String,
    /// The body parsed as JSON, or `null` when it is not JSON.
    pub data: Value,
}

impl Res {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// `host:port` of an `http://` base URL, for the socket and the Host header.
fn authority(base: &str) -> (String, u16) {
    let url = url::Url::parse(base).unwrap_or_else(|e| panic!("bad base URL {base}: {e}"));
    let host = url.host_str().unwrap_or("127.0.0.1").to_string();
    (host, url.port_or_known_default().unwrap_or(80))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Decodes a `Transfer-Encoding: chunked` body.
fn dechunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = find(body, b"\r\n") {
        let size_line = String::from_utf8_lossy(&body[..eol]);
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        body = &body[eol + 2..];
        if size == 0 || body.len() < size {
            out.extend_from_slice(&body[..size.min(body.len())]);
            break;
        }
        out.extend_from_slice(&body[..size]);
        body = body.get(size + 2..).unwrap_or(&[]);
    }
    out
}

/// One HTTP/1.1 request on its own connection. The path is sent exactly as given (no normalisation), so
/// the tests can try `..` and percent-encoded paths.
pub fn try_raw(base: &str, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&str>) -> std::io::Result<Res> {
    let (host, port) = authority(base);
    let addr = (host.as_str(), port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::other(format!("cannot resolve {host}")))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(10))?;
    s.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    s.set_write_timeout(Some(REQUEST_TIMEOUT))?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    match body {
        Some(b) => req.push_str(&format!("Content-Length: {}\r\n\r\n{b}", b.len())),
        None => req.push_str("\r\n"),
    }
    s.write_all(req.as_bytes())?;
    let mut bytes = Vec::new();
    s.read_to_end(&mut bytes)?;
    let split = find(&bytes, b"\r\n\r\n").unwrap_or(bytes.len());
    let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
    let raw_body = bytes.get(split + 4..).unwrap_or(&[]);
    let mut lines = head.lines();
    let status = lines.next().unwrap_or("").split(' ').nth(1).unwrap_or("0").parse().unwrap_or(0);
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let chunked = headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked"));
    let body = if chunked { dechunk(raw_body) } else { raw_body.to_vec() };
    let text = String::from_utf8_lossy(&body).into_owned();
    Ok(Res {
        status,
        headers,
        data: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
    })
}

pub fn raw(base: &str, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&str>) -> Res {
    try_raw(base, method, path, headers, body).unwrap_or_else(|e| panic!("{method} {base}{path}: {e}"))
}

/// A small HTTP client for the Boukarou API that keeps the session cookie, like a browser would.
#[derive(Clone)]
pub struct Client {
    pub base: String,
    pub cookie: String,
    pub lang: Option<String>,
}

impl Client {
    pub fn new(base: &str) -> Client {
        Client {
            base: base.to_string(),
            cookie: String::new(),
            lang: None,
        }
    }

    pub fn with_lang(base: &str, lang: &str) -> Client {
        Client {
            lang: Some(lang.to_string()),
            ..Client::new(base)
        }
    }

    /// A request without the client's cookie or headers, the path sent as is (like `fetch`).
    pub fn raw(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&str>) -> Res {
        raw(&self.base, method, path, headers, body)
    }

    pub fn request(&mut self, method: &str, path: &str, body: Option<&str>, extra: &[(&str, &str)]) -> Res {
        let cookie = self.cookie.clone();
        let lang = self.lang.clone();
        let mut headers: Vec<(&str, &str)> = extra.to_vec();
        if !cookie.is_empty() {
            headers.push(("cookie", &cookie));
        }
        if let Some(l) = &lang {
            headers.push(("x-lang", l));
        }
        if method != "GET" && method != "HEAD" && !extra.iter().any(|(k, _)| k.eq_ignore_ascii_case("x-boukarou")) {
            headers.push(("x-boukarou", "1"));
        }
        if body.is_some() {
            headers.push(("content-type", "application/json"));
        }
        let r = raw(&self.base, method, path, &headers, body);
        if let Some(set) = r.header("set-cookie") {
            let value = set.split(';').next().unwrap_or("");
            self.cookie = if value.ends_with('=') { String::new() } else { value.to_string() };
        }
        r
    }

    pub fn send(&mut self, method: &str, path: &str, body: Value) -> Res {
        self.request(method, path, Some(&body.to_string()), &[])
    }

    pub fn get(&mut self, path: &str) -> Res {
        self.request("GET", path, None, &[])
    }

    pub fn post(&mut self, path: &str, body: Value) -> Res {
        self.send("POST", path, body)
    }

    pub fn put(&mut self, path: &str, body: Value) -> Res {
        self.send("PUT", path, body)
    }

    pub fn patch(&mut self, path: &str, body: Value) -> Res {
        self.send("PATCH", path, body)
    }

    pub fn del(&mut self, path: &str, body: Value) -> Res {
        self.send("DELETE", path, body)
    }

    pub fn login(&mut self, username: &str, password: &str) -> Res {
        let r = self.post("/api/auth/login", json!({ "username": username, "password": password }));
        assert_eq!(r.status, 200, "login {username} failed: {} {}", r.status, r.text);
        r
    }
}

/// Waits until GET /api/health answers 2xx and returns its JSON, or fails after `timeout`.
pub fn wait_for_health(base: &str, timeout: Duration) -> Result<Value, String> {
    let deadline = Instant::now() + timeout;
    let mut last = String::new();
    while Instant::now() < deadline {
        match try_raw(base, "GET", "/api/health", &[], None) {
            Ok(r) if (200..300).contains(&r.status) => return Ok(r.data),
            Ok(r) => last = format!("status {}", r.status),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("server did not become healthy: {last}"))
}

/// RFC 6238 TOTP (SHA-1, 6 digits, 30 s) at `at_ms`, written separately from the server's code.
pub fn totp_at(base32_secret: &str, at_ms: i64) -> String {
    const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut bits = String::new();
    for c in base32_secret.trim_end_matches('=').to_uppercase().chars() {
        let v = ALPHABET.find(c).expect("base32 secret");
        bits.push_str(&format!("{v:05b}"));
    }
    let key: Vec<u8> = (0..bits.len() / 8)
        .map(|i| u8::from_str_radix(&bits[i * 8..i * 8 + 8], 2).unwrap())
        .collect();
    let counter = (at_ms.div_euclid(30_000) as u64).to_be_bytes();
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(&key).unwrap();
    mac.update(&counter);
    let h = mac.finalize().into_bytes();
    let offset = usize::from(h[h.len() - 1] & 0xf);
    let code = u32::from_be_bytes([h[offset], h[offset + 1], h[offset + 2], h[offset + 3]]) & 0x7fff_ffff;
    format!("{:06}", code % 1_000_000)
}

/// The current TOTP code of a secret.
pub fn totp(base32_secret: &str) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    totp_at(base32_secret, now.as_millis() as i64)
}

/// A free TCP port on 127.0.0.1.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Opens the browser console of a container, types a command and waits for `until` in the output.
pub fn console_run(base: &str, cookie: &str, id: &str, command: &str, until: &Regex, timeout: Duration) -> Result<String, String> {
    let ws_base = match base.strip_prefix("http") {
        Some(rest) => format!("ws{rest}"),
        None => base.to_string(),
    };
    let url = format!("{ws_base}/api/instances/{id}/terminal?cols=160&rows=40");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut req = url.as_str().into_client_request().map_err(|e| format!("console: {e}"))?;
        if !cookie.is_empty() {
            req.headers_mut()
                .insert("cookie", cookie.parse().map_err(|e| format!("console: bad cookie: {e}"))?);
        }
        let (mut ws, _) = match tokio::time::timeout_at(deadline, tokio_tungstenite::connect_async(req)).await {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => return Err(format!("console websocket error: {e}. Output:\n")),
            Err(_) => return Err(format!("console: no {until} within {} ms. Output:\n", timeout.as_millis())),
        };
        let open = async {
            ws.send(tungstenite::Message::text(json!({ "t": "r", "c": 160, "r": 40 }).to_string()))
                .await?;
            ws.send(tungstenite::Message::text(
                json!({ "t": "i", "d": format!("{command}\n") }).to_string(),
            ))
            .await
        };
        if let Err(e) = open.await {
            return Err(format!("console websocket error: {e}. Output:\n"));
        }
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let output = String::from_utf8_lossy(&bytes).into_owned();
            if until.is_match(&output) {
                let _ = ws.close(None).await;
                return Ok(output);
            }
            match tokio::time::timeout_at(deadline, ws.next()).await {
                Err(_) => {
                    let _ = ws.close(None).await;
                    return Err(format!("console: no {until} within {} ms. Output:\n{output}", timeout.as_millis()));
                }
                Ok(None) => return Err(format!("console closed before {until}. Output:\n{output}")),
                Ok(Some(Err(e))) => return Err(format!("console websocket error: {e}. Output:\n{output}")),
                Ok(Some(Ok(msg))) => match msg {
                    tungstenite::Message::Binary(b) => bytes.extend_from_slice(&b),
                    tungstenite::Message::Text(t) => bytes.extend_from_slice(t.as_str().as_bytes()),
                    tungstenite::Message::Close(frame) => {
                        let code = frame.map(|f| u16::from(f.code).to_string()).unwrap_or_default();
                        return Err(format!("console closed ({code}) before {until}. Output:\n{output}"));
                    }
                    _ => {}
                },
            }
        }
    })
}

#[test]
fn totp_matches_the_rfc_6238_test_vectors() {
    // RFC 6238 appendix B, SHA-1, secret "12345678901234567890", last 6 digits.
    let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"; // gitleaks:allow (public RFC test vector)
    assert_eq!(totp_at(secret, 59_000), "287082");
    assert_eq!(totp_at(secret, 1_111_111_109_000), "081804");
    assert_eq!(totp_at(secret, 1_234_567_890_000), "005924");
    assert_eq!(totp_at(secret, 20_000_000_000_000), "353130");
}
