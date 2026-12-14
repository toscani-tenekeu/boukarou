//! Port of `server/db.ts`: one SQLite connection for the whole process, the schema (identical, and
//! `CREATE ... IF NOT EXISTS`, so databases written by the Bun server open unchanged), settings and events.
//!
//! The connection sits behind a mutex. A call made while the same thread already holds it (a helper used
//! inside [`tx`], say) reuses the open connection instead of deadlocking, like the single synchronous
//! connection of bun:sqlite.

use std::cell::Cell;
use std::sync::{Mutex, OnceLock};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Map, Value};

use crate::config::config;
use crate::error::HttpError;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
  id INTEGER PRIMARY KEY,
  username TEXT NOT NULL UNIQUE COLLATE NOCASE,
  password_hash TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('admin','user')),
  disabled INTEGER NOT NULL DEFAULT 0,
  must_change_password INTEGER NOT NULL DEFAULT 0,
  totp_secret TEXT,
  totp_enabled INTEGER NOT NULL DEFAULT 0,
  -- NULL means unlimited
  max_instances INTEGER,
  max_cpu INTEGER,
  max_memory_mb INTEGER,
  max_disk_gb INTEGER,
  max_snapshots INTEGER,
  traffic_gb INTEGER,
  max_domains INTEGER,
  note TEXT,
  created_at INTEGER NOT NULL,
  last_login_at INTEGER
);

CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL,
  ip TEXT,
  user_agent TEXT
);

CREATE TABLE IF NOT EXISTS instances (
  id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id),
  name TEXT NOT NULL UNIQUE,
  image TEXT NOT NULL,
  cpu INTEGER NOT NULL,
  memory_mb INTEGER NOT NULL,
  disk_gb INTEGER NOT NULL,
  status TEXT NOT NULL,
  progress TEXT,
  error TEXT,
  ssh_port INTEGER UNIQUE,
  ipv4 TEXT,
  ipv6 TEXT,
  ssh_public_key TEXT,
  root_password_once TEXT,
  traffic_blocked INTEGER NOT NULL DEFAULT 0,
  last_cpu_ns INTEGER,
  last_rx INTEGER,
  last_tx INTEGER,
  last_sample_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS metrics (
  instance_id TEXT NOT NULL REFERENCES instances(id) ON DELETE CASCADE,
  at INTEGER NOT NULL,
  cpu_pct REAL NOT NULL,
  mem_used INTEGER NOT NULL,
  mem_total INTEGER NOT NULL,
  disk_used INTEGER NOT NULL,
  rx_bps INTEGER NOT NULL,
  tx_bps INTEGER NOT NULL,
  processes INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS metrics_instance_at ON metrics(instance_id, at);

CREATE TABLE IF NOT EXISTS traffic (
  instance_id TEXT NOT NULL REFERENCES instances(id) ON DELETE CASCADE,
  period TEXT NOT NULL,
  rx INTEGER NOT NULL DEFAULT 0,
  tx INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (instance_id, period)
);

CREATE TABLE IF NOT EXISTS domains (
  id TEXT PRIMARY KEY,
  instance_id TEXT NOT NULL REFERENCES instances(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id),
  domain TEXT NOT NULL UNIQUE,
  target_port INTEGER NOT NULL,
  status TEXT NOT NULL,
  error TEXT,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,
  user_id INTEGER,
  actor_id INTEGER,
  instance_id TEXT,
  level TEXT NOT NULL DEFAULT 'info',
  action TEXT NOT NULL,
  message TEXT
);
CREATE INDEX IF NOT EXISTS events_at ON events(at);
CREATE INDEX IF NOT EXISTS events_instance ON events(instance_id, at);
";

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

thread_local! {
    /// The connection this thread already holds the lock for, while it does.
    static CURRENT: Cell<*const Connection> = const { Cell::new(std::ptr::null()) };
}

fn open() -> Mutex<Connection> {
    let conn = Connection::open(&config().db_file).unwrap_or_else(|e| {
        eprintln!("Cannot open the database {}: {e}", config().db_file.display());
        std::process::exit(1)
    });
    // journal_mode answers with a row, so it is read rather than executed.
    let _: Option<String> = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0)).ok();
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
        .and_then(|()| conn.execute_batch(SCHEMA))
        .unwrap_or_else(|e| {
            eprintln!("Cannot prepare the database {}: {e}", config().db_file.display());
            std::process::exit(1)
        });
    Mutex::new(conn)
}

/// Runs `f` with the connection, taking the lock unless this thread already holds it.
fn enter<R>(f: impl FnOnce(&Connection) -> R) -> R {
    let current = CURRENT.with(Cell::get);
    if !current.is_null() {
        // SAFETY: the pointer is only set while an outer frame of this same thread holds the guard, and
        // it is cleared before that guard is dropped (see `Reset`).
        return f(unsafe { &*current });
    }
    let guard = DB.get_or_init(open).lock().unwrap_or_else(|e| e.into_inner());
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(std::ptr::null()));
        }
    }
    CURRENT.with(|c| c.set(&*guard as *const Connection));
    let _reset = Reset;
    f(&guard)
}

/// Opens the database (and creates the schema) now rather than on first use.
pub fn init() {
    enter(|_| ());
}

/// Milliseconds since the epoch. Unit tests can set the clock with [`set_test_now`].
pub fn now() -> i64 {
    #[cfg(test)]
    if let Some(t) = TEST_NOW.with(Cell::get) {
        return t;
    }
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
thread_local! {
    static TEST_NOW: Cell<Option<i64>> = const { Cell::new(None) };
}

/// `setSystemTime` of bun:test, for the calling test's thread only. `None` goes back to the real clock.
#[cfg(test)]
pub fn set_test_now(t: Option<i64>) {
    TEST_NOW.with(|c| c.set(t));
}

pub fn with<T>(f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    enter(f)
}

/// Runs the function in one immediate transaction: committed when it returns `Ok`, rolled back otherwise.
pub fn tx<T>(f: impl FnOnce(&Connection) -> Result<T, HttpError>) -> Result<T, HttpError> {
    enter(|c| {
        c.execute_batch("BEGIN IMMEDIATE")?;
        match f(c) {
            Ok(v) => {
                c.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = c.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    })
}

// ---- rows -------------------------------------------------------------------

/// An integer column. A REAL (bun:sqlite stores a JavaScript number that is not a whole number as one) is
/// truncated rather than refused.
pub fn int(r: &Row, col: &str) -> rusqlite::Result<i64> {
    opt_int(r, col)?.ok_or_else(|| rusqlite::Error::InvalidColumnType(0, col.into(), rusqlite::types::Type::Null))
}

pub fn opt_int(r: &Row, col: &str) -> rusqlite::Result<Option<i64>> {
    Ok(match r.get_ref(col)? {
        ValueRef::Null => None,
        ValueRef::Integer(i) => Some(i),
        ValueRef::Real(f) => Some(f as i64),
        ValueRef::Text(t) => std::str::from_utf8(t).ok().and_then(|s| s.trim().parse().ok()),
        ValueRef::Blob(_) => None,
    })
}

pub fn text(r: &Row, col: &str) -> rusqlite::Result<String> {
    Ok(opt_text(r, col)?.unwrap_or_default())
}

pub fn opt_text(r: &Row, col: &str) -> rusqlite::Result<Option<String>> {
    Ok(match r.get_ref(col)? {
        ValueRef::Null => None,
        ValueRef::Integer(i) => Some(i.to_string()),
        ValueRef::Real(f) => Some(crate::js::f64_string(f)),
        ValueRef::Text(t) | ValueRef::Blob(t) => Some(String::from_utf8_lossy(t).into_owned()),
    })
}

/// A row as a JSON object, column names as keys (what bun:sqlite's `.get()` returned).
pub fn row_json(r: &Row) -> rusqlite::Result<Map<String, Value>> {
    let stmt = r.as_ref();
    let mut out = Map::new();
    for i in 0..stmt.column_count() {
        let name = stmt.column_name(i)?.to_string();
        let v = match r.get_ref(i)? {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(n) => Value::from(n),
            ValueRef::Real(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
            ValueRef::Text(t) | ValueRef::Blob(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        };
        out.insert(name, v);
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    /// "admin" or "user".
    pub role: String,
    pub disabled: i64,
    pub must_change_password: i64,
    pub totp_secret: Option<String>,
    pub totp_enabled: i64,
    pub max_instances: Option<i64>,
    pub max_cpu: Option<i64>,
    pub max_memory_mb: Option<i64>,
    pub max_disk_gb: Option<i64>,
    pub max_snapshots: Option<i64>,
    pub traffic_gb: Option<i64>,
    pub max_domains: Option<i64>,
    pub note: Option<String>,
    pub created_at: i64,
    pub last_login_at: Option<i64>,
}

impl UserRow {
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(UserRow {
            id: int(r, "id")?,
            username: text(r, "username")?,
            password_hash: text(r, "password_hash")?,
            role: text(r, "role")?,
            disabled: int(r, "disabled")?,
            must_change_password: int(r, "must_change_password")?,
            totp_secret: opt_text(r, "totp_secret")?,
            totp_enabled: int(r, "totp_enabled")?,
            max_instances: opt_int(r, "max_instances")?,
            max_cpu: opt_int(r, "max_cpu")?,
            max_memory_mb: opt_int(r, "max_memory_mb")?,
            max_disk_gb: opt_int(r, "max_disk_gb")?,
            max_snapshots: opt_int(r, "max_snapshots")?,
            traffic_gb: opt_int(r, "traffic_gb")?,
            max_domains: opt_int(r, "max_domains")?,
            note: opt_text(r, "note")?,
            created_at: int(r, "created_at")?,
            last_login_at: opt_int(r, "last_login_at")?,
        })
    }

    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }

    /// The limit column named by one of `auth::LIMIT_KEYS`.
    pub fn limit(&self, key: &str) -> Option<i64> {
        match key {
            "max_instances" => self.max_instances,
            "max_cpu" => self.max_cpu,
            "max_memory_mb" => self.max_memory_mb,
            "max_disk_gb" => self.max_disk_gb,
            "max_snapshots" => self.max_snapshots,
            "traffic_gb" => self.traffic_gb,
            "max_domains" => self.max_domains,
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstanceRow {
    pub id: String,
    pub user_id: i64,
    pub name: String,
    pub image: String,
    pub cpu: i64,
    pub memory_mb: i64,
    pub disk_gb: i64,
    pub status: String,
    pub progress: Option<String>,
    pub error: Option<String>,
    pub ssh_port: Option<i64>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub ssh_public_key: Option<String>,
    pub root_password_once: Option<String>,
    pub traffic_blocked: i64,
    pub last_cpu_ns: Option<i64>,
    pub last_rx: Option<i64>,
    pub last_tx: Option<i64>,
    pub last_sample_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl InstanceRow {
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(InstanceRow {
            id: text(r, "id")?,
            user_id: int(r, "user_id")?,
            name: text(r, "name")?,
            image: text(r, "image")?,
            cpu: int(r, "cpu")?,
            memory_mb: int(r, "memory_mb")?,
            disk_gb: int(r, "disk_gb")?,
            status: text(r, "status")?,
            progress: opt_text(r, "progress")?,
            error: opt_text(r, "error")?,
            ssh_port: opt_int(r, "ssh_port")?,
            ipv4: opt_text(r, "ipv4")?,
            ipv6: opt_text(r, "ipv6")?,
            ssh_public_key: opt_text(r, "ssh_public_key")?,
            root_password_once: opt_text(r, "root_password_once")?,
            traffic_blocked: int(r, "traffic_blocked")?,
            last_cpu_ns: opt_int(r, "last_cpu_ns")?,
            last_rx: opt_int(r, "last_rx")?,
            last_tx: opt_int(r, "last_tx")?,
            last_sample_at: opt_int(r, "last_sample_at")?,
            created_at: int(r, "created_at")?,
            updated_at: int(r, "updated_at")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DomainRow {
    pub id: String,
    pub instance_id: String,
    pub user_id: i64,
    pub domain: String,
    pub target_port: i64,
    pub status: String,
    pub error: Option<String>,
    pub created_at: i64,
}

impl DomainRow {
    pub fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(DomainRow {
            id: text(r, "id")?,
            instance_id: text(r, "instance_id")?,
            user_id: int(r, "user_id")?,
            domain: text(r, "domain")?,
            target_port: int(r, "target_port")?,
            status: text(r, "status")?,
            error: opt_text(r, "error")?,
            created_at: int(r, "created_at")?,
        })
    }
}

// ---- settings ---------------------------------------------------------------

pub const DEFAULT_SETTINGS: &[(&str, &str)] = &[
    ("public_host", ""),
    ("ssh_port_start", "2200"),
    ("ssh_port_end", "2999"),
    ("acme_email", ""),
    // Limits given to a new user; empty means unlimited.
    ("default_max_instances", ""),
    ("default_max_cpu", ""),
    ("default_max_memory_mb", ""),
    ("default_max_disk_gb", ""),
    ("default_max_snapshots", ""),
    ("default_traffic_gb", ""),
    ("default_max_domains", ""),
    ("disabled_images", "[]"),
];

fn default_setting(key: &str) -> &'static str {
    DEFAULT_SETTINGS.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

pub fn get_setting(key: &str) -> String {
    let row = with(|c| {
        c.query_row("SELECT value FROM settings WHERE key = ?", [key], |r| text(r, "value"))
            .optional()
    });
    match row {
        Ok(Some(v)) => v,
        Ok(None) => default_setting(key).to_string(),
        Err(e) => {
            tracing::error!("settings: {e}");
            default_setting(key).to_string()
        }
    }
}

pub fn set_setting(key: &str, value: &str) {
    if let Err(e) = with(|c| {
        c.execute(
            "INSERT INTO settings(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
    }) {
        tracing::error!("settings: {e}");
    }
}

/// Every setting as strings: the defaults (in their order) overlaid with the stored values.
pub fn all_settings() -> Map<String, Value> {
    let mut out: Map<String, Value> = DEFAULT_SETTINGS
        .iter()
        .map(|(k, v)| (k.to_string(), Value::String(v.to_string())))
        .collect();
    let rows = with(|c| {
        let mut stmt = c.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((text(r, "key")?, text(r, "value")?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    });
    match rows {
        Ok(rows) => {
            for (k, v) in rows {
                out.insert(k, Value::String(v));
            }
        }
        Err(e) => tracing::error!("settings: {e}"),
    }
    out
}

// ---- events -----------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Event<'a> {
    pub user_id: Option<i64>,
    pub actor_id: Option<i64>,
    pub instance_id: Option<&'a str>,
    /// "info", "warning" or "error".
    pub level: &'a str,
    pub action: &'a str,
    pub message: Option<String>,
}

impl Default for Event<'_> {
    fn default() -> Self {
        Event {
            user_id: None,
            actor_id: None,
            instance_id: None,
            level: "info",
            action: "",
            message: None,
        }
    }
}

pub fn log_event(e: Event) {
    let r = with(|c| {
        c.execute(
            "INSERT INTO events(at, user_id, actor_id, instance_id, level, action, message) VALUES(?,?,?,?,?,?,?)",
            params![now(), e.user_id, e.actor_id, e.instance_id, e.level, e.action, e.message],
        )
    });
    if let Err(err) = r {
        tracing::error!("event {}: {err}", e.action);
    }
}

pub fn user_by_id(id: i64) -> Option<UserRow> {
    with(|c| c.query_row("SELECT * FROM users WHERE id = ?", [id], UserRow::from_row).optional())
        .ok()
        .flatten()
}

/// `SELECT * FROM users WHERE username = ?` (the column is case-insensitive).
pub fn user_by_name(username: &str) -> Option<UserRow> {
    with(|c| {
        c.query_row("SELECT * FROM users WHERE username = ?", [username], UserRow::from_row)
            .optional()
    })
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_fall_back_to_defaults_and_can_be_changed() {
        assert_eq!(get_setting("ssh_port_start"), "2200");
        assert_eq!(get_setting("no-such-setting"), "");
        set_setting("public_host", "203.0.113.7");
        assert_eq!(get_setting("public_host"), "203.0.113.7");
        let all = all_settings();
        assert_eq!(
            all.keys().take(DEFAULT_SETTINGS.len()).cloned().collect::<Vec<_>>(),
            DEFAULT_SETTINGS.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>()
        );
        assert_eq!(all["public_host"], "203.0.113.7");
        assert_eq!(all["disabled_images"], "[]");
        set_setting("public_host", "");
    }

    #[test]
    fn tx_rolls_back_everything_when_the_function_fails() {
        let r: Result<(), HttpError> = tx(|_| {
            set_setting("acme_email", "rollback@example.com");
            Err(HttpError::new(404, "Not found.", "boom"))
        });
        assert_eq!(r.unwrap_err().code, "boom");
        assert_eq!(get_setting("acme_email"), "");
        tx(|_| {
            set_setting("acme_email", "kept@example.com");
            Ok(())
        })
        .unwrap();
        assert_eq!(get_setting("acme_email"), "kept@example.com");
        set_setting("acme_email", "");
    }

    #[test]
    fn events_are_recorded() {
        log_event(Event {
            action: "test.event",
            message: Some("hello".into()),
            ..Default::default()
        });
        let (level, msg): (String, String) = with(|c| {
            c.query_row("SELECT level, message FROM events WHERE action = 'test.event'", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
        })
        .unwrap();
        assert_eq!((level.as_str(), msg.as_str()), ("info", "hello"));
    }

    #[test]
    fn the_test_clock_is_per_thread() {
        set_test_now(Some(42));
        assert_eq!(now(), 42);
        set_test_now(None);
        assert!(now() > 1_700_000_000_000);
    }
}
