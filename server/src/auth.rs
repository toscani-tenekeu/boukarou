//! Port of `server/auth.ts`: password hashing (Argon2id, compatible with the hashes `Bun.password` wrote),
//! sessions, sign-in throttling, TOTP (RFC 6238) and the public shape of a user.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::db::{self, UserRow, now};
use crate::js;

pub const SESSION_COOKIE: &str = "boukarou_session";
pub const SESSION_TTL: i64 = 7 * 24 * 3_600_000;
pub const SESSION_IDLE: i64 = 24 * 3_600_000;

// ---- passwords --------------------------------------------------------------

/// Bun.password's defaults: Argon2id, 64 MiB, 2 passes, 1 lane, 32-byte output.
fn hasher() -> Argon2<'static> {
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65_536, 2, 1, Some(32)).expect("argon2 parameters"),
    )
}

/// A `$argon2id$v=19$m=65536,t=2,p=1$...` PHC string, like `Bun.password.hashSync`.
pub fn hash_password_sync(password: &str) -> String {
    hasher().hash_password(password.as_bytes()).expect("argon2 hash").to_string()
}

/// [`hash_password_sync`] off the async runtime (Argon2 takes a while on purpose).
pub async fn hash_password(password: &str) -> String {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || hash_password_sync(&password))
        .await
        .expect("hash task")
}

/// Checks a password against a stored PHC hash. A missing or malformed hash never verifies.
pub fn verify_password_sync(password: &str, stored: Option<&str>) -> bool {
    let Some(stored) = stored.filter(|s| !s.is_empty()) else {
        return false;
    };
    let Ok(hash) = PasswordHash::new(stored) else { return false };
    hasher().verify_password(password.as_bytes(), &hash).is_ok()
}

pub async fn verify_password(password: &str, stored: Option<&str>) -> bool {
    let password = password.to_string();
    let stored = stored.map(str::to_string);
    tokio::task::spawn_blocking(move || verify_password_sync(&password, stored.as_deref()))
        .await
        .unwrap_or(false)
}

/// Easy to read aloud and type: no 0/O or 1/l/I.
const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub fn generate_password(len: usize) -> String {
    let mut out = String::with_capacity(len);
    let limit = 256 - (256 % ALPHABET.len());
    while out.len() < len {
        let mut bytes = vec![0u8; len * 2];
        rand::fill(&mut bytes[..]);
        for b in bytes {
            if usize::from(b) < limit {
                out.push(ALPHABET[usize::from(b) % ALPHABET.len()] as char);
            }
            if out.len() == len {
                break;
            }
        }
    }
    out
}

pub static USERNAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9._-]{2,31}$").unwrap());

/// A password is a string of 10 to 200 characters (UTF-16 units, as in JavaScript).
pub fn valid_password(p: Option<&Value>) -> bool {
    matches!(p, Some(Value::String(s)) if (10..=200).contains(&js::len16(s)))
}

// ---- sessions ---------------------------------------------------------------

pub(crate) fn sha(value: &str) -> String {
    hex(&Sha256::digest(value.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_token(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    rand::fill(&mut bytes[..]);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Starts a session and returns its token; only the SHA-256 of the token is stored.
pub fn create_session(user_id: i64, ip: &str, user_agent: &str) -> String {
    let token = random_token(32);
    let t = now();
    let r = db::with(|c| {
        c.execute(
            "INSERT INTO sessions(id, user_id, created_at, expires_at, last_seen_at, ip, user_agent) VALUES(?,?,?,?,?,?,?)",
            params![sha(&token), user_id, t, t + SESSION_TTL, t, ip, js::slice16(user_agent, 300)],
        )?;
        c.execute("UPDATE users SET last_login_at = ? WHERE id = ?", params![t, user_id])
    });
    if let Err(e) = r {
        tracing::error!("session: {e}");
    }
    token
}

pub fn session_cookie(token: Option<&str>, secure: bool) -> String {
    let base = format!(
        "{SESSION_COOKIE}={}; Path=/; HttpOnly; SameSite=Lax{}",
        token.unwrap_or(""),
        if secure { "; Secure" } else { "" }
    );
    if token.is_some() {
        format!("{base}; Max-Age={}", SESSION_TTL / 1000)
    } else {
        format!("{base}; Max-Age=0")
    }
}

pub fn destroy_session(token: Option<&str>) {
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        let _ = db::with(|c| c.execute("DELETE FROM sessions WHERE id = ?", [sha(token)]));
    }
}

/// Signs a user out everywhere, except (optionally) the session of `except_token`.
pub fn destroy_user_sessions(user_id: i64, except_token: Option<&str>) {
    let _ = db::with(|c| match except_token.filter(|t| !t.is_empty()) {
        Some(t) => c.execute("DELETE FROM sessions WHERE user_id = ? AND id <> ?", params![user_id, sha(t)]),
        None => c.execute("DELETE FROM sessions WHERE user_id = ?", [user_id]),
    });
}

/// The signed-in user of a session token. Expired, idle and disabled sessions are deleted.
pub fn session_user(token: Option<&str>) -> Option<UserRow> {
    let token = token.filter(|t| !t.is_empty())?;
    let id = sha(token);
    db::with(|c| {
        let found = c
            .query_row(
                "SELECT s.expires_at, s.last_seen_at, u.* FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.id = ?",
                [&id],
                |r| Ok((db::int(r, "expires_at")?, db::int(r, "last_seen_at")?, UserRow::from_row(r)?)),
            )
            .optional()?;
        let Some((expires_at, last_seen_at, user)) = found else {
            return Ok(None);
        };
        let t = now();
        if expires_at < t || last_seen_at + SESSION_IDLE < t || user.disabled != 0 {
            c.execute("DELETE FROM sessions WHERE id = ?", [&id])?;
            return Ok(None);
        }
        if t - last_seen_at > 60_000 {
            c.execute("UPDATE sessions SET last_seen_at = ? WHERE id = ?", params![t, id])?;
        }
        Ok(Some(user))
    })
    .unwrap_or_else(|e| {
        tracing::error!("session: {e}");
        None
    })
}

/// The session token in a Cookie header.
pub fn cookie_token(header: Option<&str>) -> Option<String> {
    for part in header.unwrap_or("").split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let key = kv.next().unwrap_or("");
        if key == SESSION_COOKIE {
            let value = kv.next().unwrap_or("");
            // decodeURIComponent; a malformed value is kept as it is (it matches no session).
            return Some(js::decode_uri_component(value).unwrap_or_else(|| value.to_string()));
        }
    }
    None
}

/// Deletes expired and idle sessions (the TypeScript ran this every hour).
pub fn cleanup_sessions() {
    let t = now();
    let _ = db::with(|c| {
        c.execute(
            "DELETE FROM sessions WHERE expires_at < ? OR last_seen_at < ?",
            params![t, t - SESSION_IDLE],
        )
    });
}

// ---- brute-force protection -------------------------------------------------

struct Attempts {
    start: i64,
    count: u32,
}

static ATTEMPTS: LazyLock<Mutex<HashMap<String, Attempts>>> = LazyLock::new(Default::default);
const WINDOW: i64 = 15 * 60_000;
const LIMIT: u32 = 10;

fn attempts() -> std::sync::MutexGuard<'static, HashMap<String, Attempts>> {
    ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_throttled(keys: &[&str]) -> bool {
    let t = now();
    let mut map = attempts();
    keys.iter().any(|key| {
        let Some(a) = map.get(*key) else { return false };
        if t - a.start > WINDOW {
            map.remove(*key);
            return false;
        }
        a.count >= LIMIT
    })
}

pub fn record_failure(keys: &[&str]) {
    let t = now();
    let mut map = attempts();
    for key in keys {
        match map.get_mut(*key) {
            Some(a) if t - a.start <= WINDOW => a.count += 1,
            _ => {
                map.insert(key.to_string(), Attempts { start: t, count: 1 });
            }
        }
    }
}

pub fn clear_failures(keys: &[&str]) {
    let mut map = attempts();
    for key in keys {
        map.remove(*key);
    }
}

// ---- TOTP (RFC 6238) --------------------------------------------------------

const B32: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// 160 random bits as 32 base32 characters.
pub fn new_totp_secret() -> String {
    let mut bytes = [0u8; 20];
    rand::fill(&mut bytes[..]);
    let bits: String = bytes.iter().map(|b| format!("{b:08b}")).collect();
    bits.as_bytes()
        .as_chunks::<5>()
        .0
        .iter()
        .map(|c| B32[usize::from_str_radix(std::str::from_utf8(c).unwrap_or("0"), 2).unwrap_or(0)] as char)
        .collect()
}

fn b32decode(text: &str) -> Vec<u8> {
    let mut bits = String::new();
    for c in text.trim_end_matches('=').to_uppercase().chars() {
        if let Some(v) = B32.iter().position(|b| char::from(*b) == c) {
            bits.push_str(&format!("{v:05b}"));
        }
    }
    bits.as_bytes()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap_or("0"), 2).unwrap_or(0))
        .collect()
}

fn hotp(key: &[u8], counter: u64) -> String {
    let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(key).expect("HMAC takes any key size");
    mac.update(&counter.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let o = usize::from(h[h.len() - 1] & 0xf);
    let n = u32::from_be_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]) & 0x7fff_ffff;
    format!("{:06}", n % 1_000_000)
}

/// The 6-digit code of a secret at a moment (ms), as an authenticator app shows it.
pub fn totp_at(secret: &str, t_ms: i64) -> String {
    hotp(&b32decode(secret), (t_ms.div_euclid(30_000)) as u64)
}

/// Checks a code (spaces ignored), accepting one 30-second step of clock drift either way.
pub fn verify_totp(secret: Option<&str>, code: &str) -> bool {
    let clean: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(secret) = secret.filter(|s| !s.is_empty()) else {
        return false;
    };
    if clean.len() != 6 || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let key = b32decode(secret);
    let step = now().div_euclid(30_000);
    [-1i64, 0, 1]
        .iter()
        .any(|d| bool::from(hotp(&key, (step + d) as u64).as_bytes().ct_eq(clean.as_bytes())))
}

pub fn totp_uri(secret: &str, username: &str, issuer: &str) -> String {
    format!(
        "otpauth://totp/{}:{}?secret={secret}&issuer={}&digits=6&period=30",
        js::encode_uri_component(issuer),
        js::encode_uri_component(username),
        js::encode_uri_component(issuer)
    )
}

// A short-lived ticket between "password correct" and "code correct".
struct Ticket {
    user_id: i64,
    exp: i64,
}

static TICKETS: LazyLock<Mutex<HashMap<String, Ticket>>> = LazyLock::new(Default::default);

pub fn issue_two_factor_ticket(user_id: i64) -> String {
    let ticket = random_token(24);
    TICKETS.lock().unwrap_or_else(|e| e.into_inner()).insert(
        ticket.clone(),
        Ticket {
            user_id,
            exp: now() + 5 * 60_000,
        },
    );
    ticket
}

/// The user of a ticket, or `None` when it is unknown or expired. `keep` leaves it usable once more.
pub fn consume_two_factor_ticket(ticket: &str, keep: bool) -> Option<i64> {
    let mut map = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
    let user_id = match map.get(ticket) {
        Some(v) if v.exp >= now() => v.user_id,
        _ => {
            map.remove(ticket);
            return None;
        }
    };
    if !keep {
        map.remove(ticket);
    }
    Some(user_id)
}

// ---- public user shape ------------------------------------------------------

pub const LIMIT_KEYS: [&str; 7] = [
    "max_instances",
    "max_cpu",
    "max_memory_mb",
    "max_disk_gb",
    "max_snapshots",
    "traffic_gb",
    "max_domains",
];

/// The limits as shown to the interface: the administrator has none.
pub fn public_limits(u: &UserRow) -> Map<String, Value> {
    LIMIT_KEYS
        .iter()
        .map(|k| (k.to_string(), if u.is_admin() { Value::Null } else { json!(u.limit(k)) }))
        .collect()
}

/// A user as the interface sees it: never the password hash or the TOTP secret.
pub fn public_user(u: Option<&UserRow>) -> Value {
    let Some(u) = u else { return Value::Null };
    json!({
        "id": u.id,
        "username": u.username,
        "role": u.role,
        "disabled": u.disabled != 0,
        "mustChangePassword": u.must_change_password != 0,
        "totpEnabled": u.totp_enabled != 0,
        "limits": public_limits(u),
        "note": u.note.clone().unwrap_or_default(),
        "createdAt": u.created_at,
        "lastLoginAt": u.last_login_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{set_test_now, user_by_id};

    fn make_user(username: &str, role: &str) -> UserRow {
        let hash = hash_password_sync("correct horse battery");
        let id = db::with(|c| {
            c.execute(
                "INSERT INTO users(username, password_hash, role, created_at, max_instances, max_cpu) VALUES(?, ?, ?, ?, 3, 4)",
                params![username, hash, role, now()],
            )?;
            Ok(c.last_insert_rowid())
        })
        .unwrap();
        user_by_id(id).unwrap()
    }

    fn count_sessions(user_id: i64) -> i64 {
        db::with(|c| c.query_row("SELECT COUNT(*) FROM sessions WHERE user_id = ?", [user_id], |r| r.get(0))).unwrap()
    }

    #[test]
    fn hashes_with_argon2id_and_verifies_only_the_right_password() {
        let hash = hash_password_sync("a long secret phrase");
        assert!(hash.starts_with("$argon2id$v=19$m=65536,t=2,p=1$"));
        assert!(verify_password_sync("a long secret phrase", Some(&hash)));
        assert!(!verify_password_sync("a long secret phrasE", Some(&hash)));
        assert!(!verify_password_sync("", Some(&hash)));
        assert_ne!(hash_password_sync("same password"), hash_password_sync("same password"));
    }

    #[test]
    fn verifies_a_hash_written_by_bun_password() {
        // Bun.password.hash("correct horse battery") with Bun's defaults (32-byte salt).
        let bun = "$argon2id$v=19$m=65536,t=2,p=1$SwwfxMbMmjoHdY96FulDU3nUe4LfIrI5LV2PJDy28QE$LulI5lvdQPdrbnLBogLPAOSYznFniExtWCvSm5oXx4s";
        assert!(verify_password_sync("correct horse battery", Some(bun)));
        assert!(!verify_password_sync("correct horse batterY", Some(bun)));
    }

    #[tokio::test]
    async fn async_hashing_matches_the_sync_one() {
        let h = hash_password("from the cli").await;
        assert!(verify_password("from the cli", Some(&h)).await);
        assert!(verify_password("from the cli", Some(&hash_password_sync("from the cli"))).await);
    }

    #[test]
    fn a_missing_or_malformed_stored_hash_never_verifies() {
        assert!(!verify_password_sync("x", None));
        assert!(!verify_password_sync("x", Some("")));
        assert!(!verify_password_sync("x", Some("not-a-hash")));
        // The dummy hash the login route checks against for unknown users.
        assert!(!verify_password_sync(
            "x",
            Some("$argon2id$v=19$m=65536,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
        ));
    }

    #[test]
    fn generated_passwords_avoid_look_alikes_and_differ() {
        let ok = Regex::new("^[a-km-zA-HJ-NP-Z2-9]+$").unwrap();
        for len in [10, 16, 20, 64] {
            let p = generate_password(len);
            assert_eq!(p.len(), len);
            assert!(ok.is_match(&p));
            assert!(!p.contains(['0', '1', 'l', 'I', 'O']));
        }
        let seen: std::collections::HashSet<_> = (0..200).map(|_| generate_password(20)).collect();
        assert_eq!(seen.len(), 200);
    }

    #[test]
    fn input_validation() {
        for ok in ["bob", "alice.smith", "a_b-c", "x23", &"a".repeat(32)] {
            assert!(USERNAME_RE.is_match(ok), "{ok}");
        }
        for bad in ["", "ab", "1bob", "Bob", "bob smith", "bob@x", "-bob", &"a".repeat(33), "émile"] {
            assert!(!USERNAME_RE.is_match(bad), "{bad}");
        }
        assert!(valid_password(Some(&json!("1234567890"))));
        assert!(valid_password(Some(&json!("x".repeat(200)))));
        assert!(!valid_password(Some(&json!("123456789"))));
        assert!(!valid_password(Some(&json!("x".repeat(201)))));
        assert!(!valid_password(Some(&json!(1234567890))));
        assert!(!valid_password(Some(&Value::Null)));
        assert!(!valid_password(None));
    }

    #[test]
    fn a_new_session_resolves_to_its_user_and_only_a_hash_is_stored() {
        let u = make_user("sess-basic", "user");
        let token = create_session(u.id, "10.0.0.1", "test agent");
        assert!(token.len() >= 40);
        assert_eq!(session_user(Some(&token)).map(|x| x.id), Some(u.id));
        assert!(user_by_id(u.id).unwrap().last_login_at.is_some());
        let raw: Option<i64> = db::with(|c| {
            c.query_row("SELECT 1 FROM sessions WHERE id = ?", [&token], |r| r.get(0))
                .optional()
        })
        .unwrap();
        assert_eq!(raw, None);
        assert_eq!(count_sessions(u.id), 1);
    }

    #[test]
    fn unknown_empty_and_destroyed_tokens_give_no_user() {
        let u = make_user("sess-destroy", "user");
        let token = create_session(u.id, "", "");
        assert!(session_user(None).is_none());
        assert!(session_user(Some("nope")).is_none());
        destroy_session(Some(&token));
        assert!(session_user(Some(&token)).is_none());
    }

    #[test]
    fn sessions_end_after_24_hours_idle_and_after_7_days_in_total() {
        let u = make_user("sess-expiry", "user");
        let start = chrono::Utc::now().timestamp_millis();
        set_test_now(Some(start));
        let idle = create_session(u.id, "", "");
        set_test_now(Some(start + 25 * 3_600_000));
        assert!(session_user(Some(&idle)).is_none());

        set_test_now(Some(start));
        let active = create_session(u.id, "", "");
        // Used every 20 hours: never idle, but still capped at 7 days.
        let mut h = 20;
        while h < 7 * 24 {
            set_test_now(Some(start + h * 3_600_000));
            assert_eq!(session_user(Some(&active)).map(|x| x.id), Some(u.id), "hour {h}");
            h += 20;
        }
        set_test_now(Some(start + 7 * 24 * 3_600_000 + 60_000));
        assert!(session_user(Some(&active)).is_none());
        set_test_now(None);
    }

    #[test]
    fn a_disabled_account_loses_its_sessions() {
        let u = make_user("sess-disabled", "user");
        let token = create_session(u.id, "", "");
        db::with(|c| c.execute("UPDATE users SET disabled = 1 WHERE id = ?", [u.id])).unwrap();
        assert!(session_user(Some(&token)).is_none());
        assert_eq!(count_sessions(u.id), 0);
    }

    #[test]
    fn destroy_user_sessions_can_keep_the_current_session() {
        let u = make_user("sess-revoke", "user");
        let keep = create_session(u.id, "", "");
        let other = create_session(u.id, "", "");
        destroy_user_sessions(u.id, Some(&keep));
        assert_eq!(session_user(Some(&keep)).map(|x| x.id), Some(u.id));
        assert!(session_user(Some(&other)).is_none());
        destroy_user_sessions(u.id, None);
        assert!(session_user(Some(&keep)).is_none());
    }

    #[test]
    fn cleanup_removes_only_stale_sessions() {
        let u = make_user("sess-cleanup", "user");
        let start = chrono::Utc::now().timestamp_millis();
        set_test_now(Some(start - 2 * SESSION_IDLE));
        create_session(u.id, "", "");
        set_test_now(Some(start));
        let fresh = create_session(u.id, "", "");
        cleanup_sessions();
        assert_eq!(count_sessions(u.id), 1);
        assert!(session_user(Some(&fresh)).is_some());
        set_test_now(None);
    }

    #[test]
    fn cookies() {
        assert_eq!(cookie_token(Some("a=1; boukarou_session=abc%3D; b=2")).as_deref(), Some("abc="));
        assert_eq!(cookie_token(Some("boukarou_session=x=y")).as_deref(), Some("x=y"));
        assert_eq!(cookie_token(Some("other=1")), None);
        assert_eq!(cookie_token(None), None);
        let set = session_cookie(Some("tok"), true);
        assert!(set.contains("boukarou_session=tok"));
        assert!(set.contains("HttpOnly"));
        assert!(set.contains("SameSite=Lax"));
        assert!(set.contains("Secure"));
        assert!(set.contains(&format!("Max-Age={}", 7 * 24 * 3600)));
        assert!(!session_cookie(Some("tok"), false).contains("Secure"));
        assert!(session_cookie(None, false).contains("Max-Age=0"));
        assert_eq!(
            session_cookie(None, false),
            "boukarou_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
        );
    }

    #[test]
    fn ten_failures_in_15_minutes_block_the_key_until_the_window_passes() {
        let start = chrono::Utc::now().timestamp_millis();
        set_test_now(Some(start));
        let key = format!("ip:throttle-{}", rand::random::<u64>());
        for _ in 0..9 {
            record_failure(&[&key]);
        }
        assert!(!is_throttled(&[&key]));
        record_failure(&[&key]);
        assert!(is_throttled(&[&key]));
        assert!(is_throttled(&["ip:someone-else", &key]));
        assert!(!is_throttled(&["ip:someone-else"]));
        set_test_now(Some(start + 16 * 60_000));
        assert!(!is_throttled(&[&key]));
        set_test_now(None);
    }

    #[test]
    fn clear_failures_resets_the_count() {
        let key = format!("u:clear-{}", rand::random::<u64>());
        for _ in 0..10 {
            record_failure(&[&key]);
        }
        assert!(is_throttled(&[&key]));
        clear_failures(&[&key]);
        assert!(!is_throttled(&[&key]));
    }

    // RFC 6238 appendix B, SHA-1 secret "12345678901234567890".
    const RFC_SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"; // gitleaks:allow (public RFC test vector)

    #[test]
    fn totp_matches_the_rfc_6238_test_vectors() {
        for (seconds, code) in [
            (59i64, "287082"),
            (1_111_111_109, "081804"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
        ] {
            set_test_now(Some(seconds * 1000));
            assert_eq!(totp_at(RFC_SECRET, seconds * 1000), code);
            assert!(verify_totp(Some(RFC_SECRET), code));
            assert!(verify_totp(Some(RFC_SECRET), &format!(" {} {} ", &code[..3], &code[3..])));
        }
        set_test_now(None);
    }

    #[test]
    fn totp_accepts_one_step_of_clock_drift_not_two() {
        let t = 1_700_000_000_000;
        set_test_now(Some(t));
        assert!(verify_totp(Some(RFC_SECRET), &totp_at(RFC_SECRET, t - 30_000)));
        assert!(verify_totp(Some(RFC_SECRET), &totp_at(RFC_SECRET, t + 30_000)));
        assert!(!verify_totp(Some(RFC_SECRET), &totp_at(RFC_SECRET, t - 90_000)));
        set_test_now(None);
    }

    #[test]
    fn totp_rejects_malformed_codes_and_missing_secrets() {
        assert!(!verify_totp(Some(RFC_SECRET), "12345"));
        assert!(!verify_totp(Some(RFC_SECRET), "abcdef"));
        assert!(!verify_totp(Some(RFC_SECRET), ""));
        assert!(!verify_totp(None, "123456"));
    }

    #[test]
    fn new_secrets_are_32_base32_characters_and_work_end_to_end() {
        let secret = new_totp_secret();
        assert!(Regex::new("^[A-Z2-7]{32}$").unwrap().is_match(&secret));
        assert!(verify_totp(Some(&secret), &totp_at(&secret, now())));
        assert_eq!(
            totp_uri(&secret, "bob", "Boukarou (host)"),
            format!("otpauth://totp/Boukarou%20(host):bob?secret={secret}&issuer=Boukarou%20(host)&digits=6&period=30")
        );
    }

    #[test]
    fn a_two_factor_ticket_works_once_and_expires_after_5_minutes() {
        let start = chrono::Utc::now().timestamp_millis();
        set_test_now(Some(start));
        let ticket = issue_two_factor_ticket(42);
        assert_eq!(ticket.len(), 32);
        assert_eq!(consume_two_factor_ticket(&ticket, true), Some(42));
        assert_eq!(consume_two_factor_ticket(&ticket, false), Some(42));
        assert_eq!(consume_two_factor_ticket(&ticket, false), None);
        let late = issue_two_factor_ticket(7);
        set_test_now(Some(start + 5 * 60_000 + 1000));
        assert_eq!(consume_two_factor_ticket(&late, false), None);
        set_test_now(None);
    }

    #[test]
    fn the_public_shape_never_exposes_the_hash_or_secret() {
        let u = make_user("shape-user", "user");
        let p = public_user(Some(&u));
        let text = p.to_string();
        assert!(!text.contains(&u.password_hash));
        assert!(p.get("password_hash").is_none() && p.get("totp_secret").is_none());
        assert_eq!(p["limits"]["max_instances"], 3);
        assert_eq!(p["limits"]["max_cpu"], 4);
        assert_eq!(p["limits"]["max_memory_mb"], Value::Null);
        assert_eq!(
            p.as_object().unwrap().keys().collect::<Vec<_>>(),
            [
                "id",
                "username",
                "role",
                "disabled",
                "mustChangePassword",
                "totpEnabled",
                "limits",
                "note",
                "createdAt",
                "lastLoginAt"
            ]
        );
        assert_eq!(p["limits"].as_object().unwrap().keys().collect::<Vec<_>>(), LIMIT_KEYS);
    }

    #[test]
    fn the_administrator_is_always_shown_as_unlimited() {
        let a = make_user("shape-admin", "admin");
        assert!(public_user(Some(&a))["limits"].as_object().unwrap().values().all(Value::is_null));
        assert_eq!(public_user(None), Value::Null);
    }
}
