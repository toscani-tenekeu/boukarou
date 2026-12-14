//! The request plumbing of `server/index.ts`: the entry point every request goes through, the API dispatcher
//! (CSRF header, sign-in and admin guards, forced password change, 64 KiB JSON bodies, the 201 rule, errors
//! translated by `x-lang`), the security headers, and the static interface with its SPA fallback.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::path::{Path as FsPath, PathBuf};
use std::sync::LazyLock;

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequestParts, Path, Query, Request, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures::FutureExt as _;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::auth;
use crate::config::config;
use crate::db::UserRow;
use crate::error::{HttpError, SERVER_MESSAGE};
use crate::i18n::translate_str;
use crate::js;
use crate::routes::{self, Guard};

pub const SECURITY_HEADERS: &[(&str, &str)] = &[
    ("X-Content-Type-Options", "nosniff"),
    ("X-Frame-Options", "DENY"),
    ("Referrer-Policy", "same-origin"),
    (
        "Content-Security-Policy",
        "default-src 'self'; img-src 'self' data:; font-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
    ),
];

/// The largest JSON body, in UTF-16 units as JavaScript counted it.
const BODY_LIMIT: usize = 64 * 1024;

static TERMINAL_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/api/instances/([0-9a-f-]{36})/terminal$").unwrap());
static CREATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/api/(instances|admin/users)$|/(snapshots|domains)$").unwrap());

/// What a route handler sees of its request.
pub struct Ctx {
    pub method: String,
    /// The URL's pathname.
    pub path: String,
    pub query: Vec<(String, String)>,
    pub params: HashMap<String, String>,
    pub body: Map<String, Value>,
    pub ip: String,
    pub token: Option<String>,
    pub user: Option<UserRow>,
    pub secure: bool,
    pub lang: Option<String>,
    pub user_agent: String,
    /// `Set-Cookie` headers to send with the answer.
    pub set_cookies: Vec<String>,
}

impl Ctx {
    /// The signed-in user. Only called by guarded routes, where there is one.
    pub fn user(&self) -> &UserRow {
        self.user.as_ref().expect("guarded route without a user")
    }

    pub fn param(&self, name: &str) -> &str {
        self.params.get(name).map_or("", String::as_str)
    }

    /// `url.searchParams.get(name)`.
    pub fn query_get(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn body_get(&self, key: &str) -> Option<&Value> {
        self.body.get(key)
    }

    /// `String(ctx.body[key] ?? '')`.
    pub fn body_str(&self, key: &str) -> String {
        js::string_or_empty(self.body.get(key))
    }
}

/// A header as `Headers.get` returned it: every value joined with ", ".
pub fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    let values: Vec<String> = headers
        .get_all(name)
        .iter()
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
        .collect();
    if values.is_empty() { None } else { Some(values.join(", ")) }
}

/// The client's address. Behind the panel's own nginx (a domain), the real address comes in
/// X-Forwarded-For, which is only believed from the loopback address.
pub fn client_ip(peer: SocketAddr, headers: &HeaderMap) -> String {
    let remote = peer.ip().to_string();
    if matches!(remote.as_str(), "127.0.0.1" | "::1" | "::ffff:127.0.0.1")
        && let Some(forwarded) = header_str(headers, "x-forwarded-for")
    {
        let first = forwarded.split(',').next().unwrap_or("").trim();
        if !first.is_empty() {
            return first.to_string();
        }
    }
    remote
}

/// `new URL(origin).host`: host and port, the port left out when it is the scheme's default.
pub fn origin_host(origin: &str) -> Option<String> {
    let (scheme, rest) = origin.trim().split_once("://")?;
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if authority.is_empty() {
        return None;
    }
    let host = authority.to_lowercase();
    let default = match scheme.to_lowercase().as_str() {
        "http" | "ws" => ":80",
        "https" | "wss" => ":443",
        "ftp" => ":21",
        _ => "",
    };
    Some(if !default.is_empty() && host.ends_with(default) {
        host[..host.len() - default.len()].to_string()
    } else {
        host
    })
}

/// The pathname as the WHATWG URL parser leaves it: backslashes are slashes and `.`/`..` segments
/// (also written `%2e`) are worked out.
pub fn pathname(raw: &str) -> String {
    let raw = raw.replace('\\', "/");
    let mut out: Vec<&str> = Vec::new();
    let segments: Vec<&str> = raw.split('/').skip(1).collect();
    let n = segments.len();
    for (i, seg) in segments.into_iter().enumerate() {
        let last = i + 1 == n;
        let lower = seg.to_ascii_lowercase();
        match lower.as_str() {
            "." | "%2e" => {
                if last {
                    out.push("");
                }
            }
            ".." | ".%2e" | "%2e." | "%2e%2e" => {
                out.pop();
                if last {
                    out.push("");
                }
            }
            _ => out.push(seg),
        }
    }
    format!("/{}", out.join("/"))
}

/// `URLSearchParams`: `+` is a space, percent escapes are decoded.
pub fn parse_query(q: Option<&str>) -> Vec<(String, String)> {
    let decode = |s: &str| {
        let s = s.replace('+', " ");
        percent_encoding::percent_decode_str(&s).decode_utf8_lossy().into_owned()
    };
    q.unwrap_or("")
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode(k), decode(v))
        })
        .collect()
}

fn text_response(status: u16, text: &'static str) -> Response {
    let mut r = Response::new(Body::from(text));
    *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain;charset=utf-8"));
    r
}

fn add_security_headers(headers: &mut HeaderMap) {
    for (k, v) in SECURITY_HEADERS {
        if let Ok(name) = HeaderName::from_bytes(k.as_bytes()) {
            headers.insert(name, HeaderValue::from_static(v));
        }
    }
}

/// `Response.json(data, { status, headers: { ...SECURITY_HEADERS, 'Cache-Control': 'no-store', ...extra } })`.
pub fn json_response(status: u16, mut body: Value, set_cookies: &[String]) -> Response {
    js::js_numbers(&mut body);
    let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"null".to_vec());
    let mut r = Response::new(Body::from(bytes));
    *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json;charset=utf-8"));
    add_security_headers(h);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for c in set_cookies {
        if let Ok(v) = HeaderValue::from_str(c) {
            h.append(header::SET_COOKIE, v);
        }
    }
    r
}

/// Every request comes here (the `fetch` of Bun.serve).
pub async fn entry(ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request) -> Response {
    let path = pathname(req.uri().path());
    if let Some(m) = TERMINAL_PATH.captures(&path) {
        let id = m[1].to_string();
        return terminal_entry(peer, id, req).await;
    }
    if path.starts_with("/api/") {
        return handle_api(peer, path, req).await;
    }
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return text_response(404, "Not Found");
    }
    serve_static(&path).await
}

// ---- browser console ----------------------------------------------------------

/// Hands a websocket upgrade to the terminal module. A request that is not a websocket upgrade gets the
/// same answers `upgradeTerminal` gave (403 cross-site, 401 signed out, 404 not yours), else 400.
async fn terminal_entry(peer: SocketAddr, id: String, req: Request) -> Response {
    let (mut parts, _body) = req.into_parts();
    let query: HashMap<String, String> = parse_query(parts.uri.query()).into_iter().rev().collect();
    match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(ws) => crate::terminal::upgrade(Ok(ws), Path(id), Query(query), ConnectInfo(peer), parts.headers).await,
        Err(_) => terminal_refusal(&parts.headers, &id),
    }
}

fn terminal_refusal(headers: &HeaderMap, id: &str) -> Response {
    if let Some(origin) = header_str(headers, "origin")
        && origin_host(&origin) != header_str(headers, "host")
    {
        return text_response(403, "Forbidden");
    }
    let user = auth::session_user(auth::cookie_token(header_str(headers, "cookie").as_deref()).as_deref());
    let Some(user) = user.filter(|u| u.must_change_password == 0) else {
        return text_response(401, "Unauthorized");
    };
    match crate::instances::get_row(id) {
        Some(row) if row.user_id == user.id || user.is_admin() => text_response(400, "Upgrade failed"),
        _ => text_response(404, "Not Found"),
    }
}

// ---- API dispatch -------------------------------------------------------------

enum Match {
    Found(&'static routes::Route, HashMap<String, String>),
    /// A path parameter that `decodeURIComponent` refused.
    BadParam,
    None,
}

fn match_route(method: &str, path: &str) -> Match {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    for r in routes::ROUTES {
        let rparts: Vec<&str> = r.path.split('/').filter(|p| !p.is_empty()).collect();
        if rparts.len() != parts.len() {
            continue;
        }
        let mut params = HashMap::new();
        let mut ok = true;
        for (p, actual) in rparts.iter().zip(&parts) {
            if let Some(name) = p.strip_prefix(':') {
                let Some(v) = js::decode_uri_component(actual) else {
                    return Match::BadParam;
                };
                params.insert(name.to_string(), v);
            } else if p != actual {
                ok = false;
                break;
            }
        }
        // A route with the same path and another method is still a 404.
        if ok && r.method == method {
            return Match::Found(r, params);
        }
    }
    Match::None
}

async fn handle_api(peer: SocketAddr, path: String, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let headers = &parts.headers;
    let method = parts.method.as_str().to_string();
    let mut ctx = Ctx {
        method: method.clone(),
        query: parse_query(parts.uri.query()),
        path,
        params: HashMap::new(),
        body: Map::new(),
        ip: client_ip(peer, headers),
        token: auth::cookie_token(header_str(headers, "cookie").as_deref()),
        user: None,
        secure: header_str(headers, "x-forwarded-proto").as_deref() == Some("https"),
        lang: header_str(headers, "x-lang"),
        user_agent: header_str(headers, "user-agent").unwrap_or_default(),
        set_cookies: Vec::new(),
    };
    let fail = |ctx: &Ctx, status: u16, error: &str, code: &str| {
        json_response(
            status,
            json!({ "error": translate_str(error, ctx.lang.as_deref()), "code": code }),
            &ctx.set_cookies,
        )
    };
    let reads = method == "GET" || method == "HEAD";

    // Changes must come from the panel's own scripts: this blocks cross-site form posts.
    if !reads && header_str(headers, "x-boukarou").as_deref() != Some("1") {
        return fail(&ctx, 403, "Missing request header.", "csrf");
    }
    ctx.user = auth::session_user(ctx.token.as_deref());

    let (route, params) = match match_route(&method, &ctx.path) {
        Match::Found(r, p) => (r, p),
        Match::BadParam => return fail(&ctx, 500, SERVER_MESSAGE, "server"),
        Match::None => return fail(&ctx, 404, "Not found.", "not_found"),
    };
    ctx.params = params;

    if route.guard != Guard::Open {
        let Some(user) = &ctx.user else {
            return fail(&ctx, 401, "Please sign in.", "auth");
        };
        if user.must_change_password != 0 && ctx.path != "/api/account/password" {
            return fail(&ctx, 403, "Choose a new password first.", "must_change_password");
        }
        if route.guard == Guard::Admin && !user.is_admin() {
            return fail(&ctx, 404, "Not found.", "not_found");
        }
    }

    if !reads {
        // A body over 3 bytes per allowed unit is over the limit whatever it holds.
        let Ok(bytes) = axum::body::to_bytes(body, BODY_LIMIT * 3 + 4).await else {
            return fail(&ctx, 413, "Request too large.", "too_large");
        };
        let text = String::from_utf8_lossy(&bytes);
        if js::len16(&text) > BODY_LIMIT {
            return fail(&ctx, 413, "Request too large.", "too_large");
        }
        if !text.is_empty() {
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(m)) => ctx.body = m,
                Ok(_) => {}
                Err(_) => return fail(&ctx, 400, "Invalid JSON.", "bad_json"),
            }
        }
    }

    let result = AssertUnwindSafe(routes::call(route, &mut ctx)).catch_unwind().await;
    match result {
        Ok(Ok(value)) => {
            let status = if method == "POST" && CREATED.is_match(&ctx.path) {
                201
            } else {
                200
            };
            json_response(status, value, &ctx.set_cookies)
        }
        Ok(Err(HttpError { status, message, code })) => fail(&ctx, status, &message, &code),
        // The panic itself was printed by the panic hook (the TypeScript's console.error).
        Err(_) => fail(&ctx, 500, SERVER_MESSAGE, "server"),
    }
}

// ---- static interface ---------------------------------------------------------

fn mime(path: &FsPath) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => "text/html;charset=utf-8",
        Some("js" | "mjs" | "cjs") => "text/javascript;charset=utf-8",
        Some("css") => "text/css;charset=utf-8",
        Some("json" | "map") => "application/json;charset=utf-8",
        Some("webmanifest") => "application/manifest+json;charset=utf-8",
        Some("txt") => "text/plain;charset=utf-8",
        Some("xml") => "text/xml;charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// `path.normalize` of an absolute path: `.`/`..` worked out (never above the root), doubled slashes collapsed,
/// a trailing slash kept.
fn normalize_abs(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    let mut s = format!("/{}", out.join("/"));
    if p.ends_with('/') && s != "/" {
        s.push('/');
    }
    s
}

async fn is_file(p: &FsPath) -> bool {
    tokio::fs::metadata(p).await.is_ok_and(|m| m.is_file())
}

async fn serve_static(path: &str) -> Response {
    let dist = &config().web_dist;
    let index = dist.join("index.html");
    let target: PathBuf = match js::decode_uri_component(path) {
        Some(decoded) => {
            let requested = normalize_abs(&decoded);
            let file = dist.join(requested.trim_start_matches('/'));
            let inside = file.starts_with(dist);
            if inside && requested != "/" && is_file(&file).await {
                file
            } else {
                index
            }
        }
        None => index,
    };
    let Ok(bytes) = tokio::fs::read(&target).await else {
        return text_response(503, "The interface has not been built. Run: cd web && bun run build");
    };
    let immutable = target.to_string_lossy().contains("/assets/");
    let mut r = Response::new(Body::from(bytes));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(&target)));
    add_security_headers(h);
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if immutable {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    r
}

impl IntoResponse for HttpError {
    /// An error outside the dispatcher (no `x-lang` known): `{ error, code }` in English.
    fn into_response(self) -> Response {
        json_response(self.status, json!({ "error": self.message, "code": self.code }), &[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pathnames_like_the_url_parser() {
        assert_eq!(pathname("/api/health"), "/api/health");
        assert_eq!(pathname("/%2e%2e/%2e%2e/%2e%2e/etc/passwd"), "/etc/passwd");
        assert_eq!(pathname("/assets/%2e%2e/%2e%2e/package.json"), "/package.json");
        assert_eq!(pathname("/..%2f..%2fetc%2fpasswd"), "/..%2f..%2fetc%2fpasswd");
        assert_eq!(pathname("/a/b/.."), "/a/");
        assert_eq!(pathname("/"), "/");
        assert_eq!(normalize_abs("/../../../etc/passwd"), "/etc/passwd");
        assert_eq!(normalize_abs("/admin/users/"), "/admin/users/");
    }

    #[test]
    fn origins_and_queries() {
        assert_eq!(origin_host("https://evil.example").as_deref(), Some("evil.example"));
        assert_eq!(origin_host("http://Panel.example:80").as_deref(), Some("panel.example"));
        assert_eq!(origin_host("http://127.0.0.1:1974").as_deref(), Some("127.0.0.1:1974"));
        assert_eq!(origin_host("null"), None);
        assert_eq!(
            parse_query(Some("range=6h&x=a+b%20c&range=1h")),
            vec![
                ("range".to_string(), "6h".to_string()),
                ("x".to_string(), "a b c".to_string()),
                ("range".to_string(), "1h".to_string())
            ]
        );
    }

    #[test]
    fn client_ip_trusts_forwarded_for_only_from_loopback() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_static(" 203.0.113.9 , 10.0.0.1"));
        assert_eq!(client_ip("127.0.0.1:5000".parse().unwrap(), &h), "203.0.113.9");
        assert_eq!(client_ip("198.51.100.2:5000".parse().unwrap(), &h), "198.51.100.2");
        assert_eq!(client_ip("127.0.0.1:5000".parse().unwrap(), &HeaderMap::new()), "127.0.0.1");
    }

    #[test]
    fn routes_match_by_shape_then_method() {
        assert!(matches!(match_route("GET", "/api/health"), Match::Found(r, _) if r.path == "/api/health"));
        assert!(matches!(match_route("POST", "/api/health"), Match::None));
        match match_route("DELETE", "/api/instances/abc/snapshots/s%201") {
            Match::Found(r, p) => {
                assert_eq!(r.path, "/api/instances/:id/snapshots/:snap");
                assert_eq!(p["snap"], "s 1");
            }
            _ => panic!("no route"),
        }
        assert!(matches!(match_route("GET", "/api/instances/%E0%A4%A"), Match::BadParam));
    }
}
