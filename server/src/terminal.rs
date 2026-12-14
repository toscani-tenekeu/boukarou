//! The browser console: a websocket bridged to `lxc exec` in a pseudo-terminal.
//!
//! Protocol (as server/index.ts): the client sends JSON text frames, `{"t":"i","d":"<input>"}` for
//! keystrokes and `{"t":"r","c":<cols>,"r":<rows>}` to resize; the server sends the terminal's
//! output as binary frames and closes the socket when the shell exits.
use crate::auth::{cookie_token, session_user};
use crate::db::{Event, InstanceRow, log_event};
use crate::http::SECURITY_HEADERS;
use crate::instances::get_row;
use crate::lxd::{self, js};
use axum::body::Body;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, Query};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

const MAX_TERMINALS: i64 = 6;
const MAX_PAYLOAD: usize = 1024 * 1024;

fn open_terminals() -> &'static Mutex<HashMap<i64, i64>> {
    static OPEN: OnceLock<Mutex<HashMap<i64, i64>>> = OnceLock::new();
    OPEN.get_or_init(Default::default)
}

fn open_count(user_id: i64) -> i64 {
    open_terminals()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&user_id)
        .copied()
        .unwrap_or(0)
}

fn text_response(status: u16, body: &'static str) -> Response {
    let mut res = Response::new(Body::from(body));
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain;charset=utf-8"));
    res
}

/// The API's JSON 404, for a path that is not a container id (the TS server's route pattern
/// only took ids of 36 hex digits and dashes; anything else fell through to the API router).
fn api_not_found() -> Response {
    let mut res = Response::new(Body::from(r#"{"error":"Not found.","code":"not_found"}"#));
    *res.status_mut() = StatusCode::NOT_FOUND;
    let h = res.headers_mut();
    for (k, v) in SECURITY_HEADERS {
        if let Ok(v) = HeaderValue::from_str(v) {
            h.insert(*k, v);
        }
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json;charset=utf-8"));
    res
}

fn id_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[0-9a-f-]{36}$").expect("valid regex"))
}

/// `new URL(origin).host`, or None when the origin is not a URL.
fn origin_host(origin: &str) -> Option<String> {
    let url = url::Url::parse(origin).ok()?;
    let host = url.host_str().unwrap_or("");
    Some(match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    })
}

/// `Math.min(max, Math.max(min, Number(value) || fallback))`.
fn clamp(value: f64, fallback: f64, min: f64, max: f64) -> f64 {
    let v = if value.is_nan() || value == 0.0 { fallback } else { value };
    v.max(min).min(max)
}

fn param_number(q: &HashMap<String, String>, key: &str) -> f64 {
    // `Number(searchParams.get(key))`: a missing parameter is null, which is 0.
    q.get(key).map_or(0.0, |v| js::str_to_number(v))
}

/// GET /api/instances/{id}/terminal: checks the origin, the session, access and the per-user limit,
/// then upgrades to the console websocket. Mount it with `any(...)` so other methods get the same answers.
pub async fn upgrade(
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    ConnectInfo(_peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !id_re().is_match(&id) {
        return api_not_found();
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        let ok = origin.to_str().ok().and_then(origin_host).is_some_and(|o| Some(o.as_str()) == host);
        if !ok {
            return text_response(403, "Forbidden");
        }
    }
    let cookie = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
    let user = match session_user(cookie_token(cookie).as_deref()) {
        Some(u) if u.must_change_password == 0 => u,
        _ => return text_response(401, "Unauthorized"),
    };
    let row = match get_row(&id) {
        Some(r) if r.user_id == user.id || user.role == "admin" => r,
        _ => return text_response(404, "Not Found"),
    };
    if open_count(user.id) >= MAX_TERMINALS {
        return text_response(429, "Too Many Requests");
    }
    let cols = clamp(param_number(&q, "cols"), 100.0, 20.0, 500.0);
    let rows = clamp(param_number(&q, "rows"), 30.0, 5.0, 300.0);
    match ws {
        Ok(ws) => ws
            .max_message_size(MAX_PAYLOAD)
            .max_frame_size(MAX_PAYLOAD)
            .on_upgrade(move |socket| session(socket, user.id, row, cols, rows)),
        Err(_) => text_response(400, "Upgrade failed"),
    }
}

enum ToPty {
    Input(Vec<u8>),
    Resize(u16, u16),
}

fn size(rows: f64, cols: f64) -> pty_process::Size {
    pty_process::Size::new(rows as u16, cols as u16)
}

fn spawn_shell(name: &str, cols: f64, rows: f64) -> pty_process::Result<(pty_process::Pty, tokio::process::Child)> {
    let (pty, pts) = pty_process::open()?;
    pty.resize(size(rows, cols))?;
    let cmd = lxd::shell_command(name);
    let child = pty_process::Command::new(&cmd[0])
        .args(&cmd[1..])
        .env("TERM", "xterm-256color")
        .spawn(pts)?;
    Ok((pty, child))
}

/// One parsed client frame, as the TS `message` handler reads it.
fn parse_frame(text: &str, cols0: f64, rows0: f64) -> Option<ToPty> {
    let parsed: Value = serde_json::from_str(text).ok()?;
    let obj = parsed.as_object()?;
    match obj.get("t").and_then(Value::as_str) {
        Some("i") => obj.get("d").and_then(Value::as_str).map(|d| ToPty::Input(d.as_bytes().to_vec())),
        Some("r") => {
            let c = clamp(js::number(obj.get("c")), cols0, 20.0, 500.0);
            let r = clamp(js::number(obj.get("r")), rows0, 5.0, 300.0);
            Some(ToPty::Resize(c as u16, r as u16))
        }
        _ => None,
    }
}

async fn session(socket: WebSocket, user_id: i64, instance: InstanceRow, cols: f64, rows: f64) {
    *open_terminals()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(user_id)
        .or_insert(0) += 1;
    log_event(Event {
        user_id: Some(instance.user_id),
        actor_id: Some(user_id),
        instance_id: Some(&instance.id),
        action: "terminal.open",
        message: Some(instance.name.clone()),
        ..Default::default()
    });
    let (mut sink, mut stream) = socket.split();

    // `lxc exec` in a pseudo-terminal: resizing the terminal resizes the shell inside the container.
    match spawn_shell(&instance.name, cols, rows) {
        Ok((pty, mut child)) => {
            let pid = child.id();
            let (mut reader, mut writer) = pty.into_split();
            let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
            let read_task = tokio::spawn(async move {
                let mut buf = vec![0u8; 16 * 1024];
                loop {
                    match reader.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if out_tx.send(buf[..n].to_vec()).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
            let (in_tx, mut in_rx) = mpsc::unbounded_channel::<ToPty>();
            let write_task = tokio::spawn(async move {
                while let Some(msg) = in_rx.recv().await {
                    match msg {
                        ToPty::Input(bytes) => {
                            if writer.write_all(&bytes).await.is_err() {
                                break;
                            }
                        }
                        ToPty::Resize(c, r) => {
                            let _ = writer.resize(pty_process::Size::new(r, c));
                        }
                    }
                }
            });

            let mut exited = false;
            loop {
                tokio::select! {
                    out = out_rx.recv(), if !exited => match out {
                        Some(bytes) => { let _ = sink.send(Message::Binary(bytes.into())).await; }
                        None => { let _ = child.wait().await; exited = true; }
                    },
                    status = child.wait(), if !exited => {
                        let _ = status;
                        exited = true;
                    },
                    msg = stream.next() => match msg {
                        Some(Ok(Message::Text(t))) => {
                            if let Some(m) = parse_frame(t.as_str(), cols, rows) { let _ = in_tx.send(m); }
                        }
                        Some(Ok(Message::Binary(b))) => {
                            if let Some(m) = parse_frame(&String::from_utf8_lossy(&b), cols, rows) { let _ = in_tx.send(m); }
                        }
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => break,
                    },
                }
                if exited {
                    // The shell ended: pass on what it printed last, then close the socket.
                    while let Ok(Some(bytes)) = tokio::time::timeout(Duration::from_millis(200), out_rx.recv()).await {
                        let _ = sink.send(Message::Binary(bytes.into())).await;
                    }
                    let _ = sink
                        .send(Message::Close(Some(CloseFrame {
                            code: 1000,
                            reason: "".into(),
                        })))
                        .await;
                    break;
                }
            }
            if !exited && let Some(pid) = pid {
                // SAFETY: kill(2) on our own child's pid, like `proc.kill()` (SIGTERM).
                unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
            }
            drop(in_tx);
            read_task.abort();
            write_task.abort();
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
        }
        Err(e) => {
            eprintln!("terminal: could not start the console for {}: {e}", instance.name);
            let _ = sink
                .send(Message::Close(Some(CloseFrame {
                    code: 1011,
                    reason: "".into(),
                })))
                .await;
        }
    }
    let mut open = open_terminals().lock().unwrap_or_else(|e| e.into_inner());
    let n = open.get(&user_id).copied().unwrap_or(1);
    open.insert(user_id, (n - 1).max(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_clamped_like_the_ts_server() {
        assert_eq!(clamp(0.0, 100.0, 20.0, 500.0), 100.0);
        assert_eq!(clamp(f64::NAN, 30.0, 5.0, 300.0), 30.0);
        assert_eq!(clamp(9999.0, 100.0, 20.0, 500.0), 500.0);
        assert_eq!(clamp(3.0, 30.0, 5.0, 300.0), 5.0);
        let q: HashMap<String, String> = [("cols".to_string(), "160".to_string())].into();
        assert_eq!(param_number(&q, "cols"), 160.0);
        assert_eq!(param_number(&q, "rows"), 0.0);
    }

    #[test]
    fn frames() {
        assert!(matches!(parse_frame(r#"{"t":"i","d":"ls\n"}"#, 100.0, 30.0), Some(ToPty::Input(b)) if b == b"ls\n"));
        assert!(matches!(
            parse_frame(r#"{"t":"r","c":160,"r":40}"#, 100.0, 30.0),
            Some(ToPty::Resize(160, 40))
        ));
        assert!(matches!(parse_frame(r#"{"t":"r"}"#, 100.0, 30.0), Some(ToPty::Resize(100, 30))));
        assert!(matches!(
            parse_frame(r#"{"t":"r","c":"1000","r":1}"#, 100.0, 30.0),
            Some(ToPty::Resize(500, 5))
        ));
        assert!(parse_frame(r#"{"t":"i","d":5}"#, 100.0, 30.0).is_none());
        assert!(parse_frame("null", 100.0, 30.0).is_none());
        assert!(parse_frame("not json", 100.0, 30.0).is_none());
    }

    #[test]
    fn origins() {
        assert_eq!(origin_host("https://panel.example.com").as_deref(), Some("panel.example.com"));
        assert_eq!(origin_host("http://127.0.0.1:1974").as_deref(), Some("127.0.0.1:1974"));
        assert_eq!(origin_host("https://Panel.Example.com:443").as_deref(), Some("panel.example.com"));
        assert_eq!(origin_host("null"), None);
    }

    async fn status_of(addr: SocketAddr, path: &str, extra: &str) -> String {
        use tokio::io::AsyncWriteExt as _;
        let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\n{extra}Connection: close\r\n\r\n");
        tcp.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        tcp.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_websocket_runs_a_shell_in_a_pseudo_terminal() {
        use crate::db;
        use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
        let (token, id) = {
            let _g = crate::instances::tests::db_lock();
            let token = uuid::Uuid::new_v4().to_string();
            let id = uuid::Uuid::new_v4().to_string();
            db::with(|c| {
                c.execute(
                    "INSERT INTO users(username, password_hash, role, created_at) VALUES(?, 'x', 'admin', 0)",
                    [format!("console-{}", &id[..8])],
                )?;
                let uid = c.last_insert_rowid();
                c.execute(
                    "INSERT INTO sessions(id, user_id, created_at, expires_at, last_seen_at) VALUES(?,?,0,?,?)",
                    rusqlite::params![crate::auth::sha(&token), uid, i64::MAX, db::now()],
                )?;
                c.execute(
                    "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,created_at,updated_at) VALUES(?,?,?,'debian-12',1,256,2,'running',0,0)",
                    rusqlite::params![id, uid, format!("console-{}", &id[..8])],
                )?;
                Ok(())
            })
            .unwrap();
            (token, id)
        };
        let app = axum::Router::new().route("/api/instances/{id}/terminal", axum::routing::any(upgrade));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
                .await
                .unwrap();
        });
        let cookie = format!("Cookie: boukarou_session={token}\r\n");
        let path = format!("/api/instances/{id}/terminal");
        assert!(status_of(addr, &path, "").await.starts_with("HTTP/1.1 401"));
        let cross = status_of(addr, &path, &format!("{cookie}Origin: https://evil.example\r\n")).await;
        assert!(cross.starts_with("HTTP/1.1 403") && cross.ends_with("Forbidden"), "{cross}");
        let missing = "/api/instances/00000000-0000-0000-0000-000000000000/terminal";
        assert!(status_of(addr, missing, &cookie).await.starts_with("HTTP/1.1 404"));
        let plain = status_of(addr, &path, &format!("{cookie}Origin: http://{addr}\r\n")).await;
        assert!(plain.starts_with("HTTP/1.1 400") && plain.ends_with("Upgrade failed"), "{plain}");
        let bad = status_of(addr, "/api/instances/nope/terminal", "").await;
        assert!(
            bad.starts_with("HTTP/1.1 404") && bad.ends_with(r#"{"error":"Not found.","code":"not_found"}"#),
            "{bad}"
        );

        let mut req = format!("ws://{addr}{path}?cols=160&rows=40").into_client_request().unwrap();
        req.headers_mut()
            .insert("cookie", format!("boukarou_session={token}").parse().unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        ws.send(tungstenite::Message::text(r#"{"t":"r","c":120,"r":33}"#)).await.unwrap();
        ws.send(tungstenite::Message::text(
            r#"{"t":"i","d":"echo console-$((6*7)); tty; stty size; exit\n"}"#,
        ))
        .await
        .unwrap();
        let re = Regex::new(r"console-42[\s\S]*/dev/pts/[\s\S]*33 120").unwrap();
        let mut output = String::new();
        let mut closed = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(msg)) = tokio::time::timeout_at(deadline, ws.next()).await {
            match msg.unwrap() {
                tungstenite::Message::Binary(b) => output.push_str(&String::from_utf8_lossy(&b)),
                tungstenite::Message::Close(_) => {
                    closed = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(re.is_match(&output), "output: {output}");
        assert!(closed, "the socket closes when the shell exits");
        let actions: Vec<String> = db::with(|c| {
            let mut st = c.prepare("SELECT action FROM events WHERE instance_id = ?")?;
            st.query_map([&id], |r| r.get(0))?.collect()
        })
        .unwrap();
        assert!(actions.contains(&"terminal.open".to_string()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(open_terminals().lock().unwrap().values().sum::<i64>(), 0);
    }
}
