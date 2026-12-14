//! The route handlers of `server/index.ts` (all of them but the browser console): sign-in, account,
//! containers, snapshots, domains and the admin console. Each returns the JSON body; `http.rs` adds the
//! status, the headers and the error shape.

use std::time::Duration;

use rusqlite::{OptionalExtension, params, params_from_iter};
use serde_json::{Map, Value, json};

use crate::auth::{self, LIMIT_KEYS};
use crate::cli::HOST_RE;
use crate::config::{VERSION, config};
use crate::db::{self, DEFAULT_SETTINGS, DomainRow, Event, InstanceRow, UserRow, all_settings, log_event, now, set_setting, user_by_id};
use crate::error::{ApiResult, HttpError};
use crate::http::Ctx;
use crate::i18n::translate;
use crate::{domains, images, instances, js, lxd, metrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    Open,
    User,
    Admin,
}

#[derive(Debug)]
pub struct Route {
    pub guard: Guard,
    pub method: &'static str,
    pub path: &'static str,
}

const fn r(guard: Guard, method: &'static str, path: &'static str) -> Route {
    Route { guard, method, path }
}

use Guard::{Admin, Open, User};

/// In the order index.ts registered them (the first match wins).
pub static ROUTES: &[Route] = &[
    r(Open, "GET", "/api/auth/me"),
    r(Open, "POST", "/api/auth/login"),
    r(Open, "POST", "/api/auth/2fa"),
    r(Open, "POST", "/api/auth/logout"),
    r(User, "POST", "/api/account/password"),
    r(User, "POST", "/api/account/2fa/setup"),
    r(User, "POST", "/api/account/2fa/enable"),
    r(User, "POST", "/api/account/2fa/disable"),
    r(User, "POST", "/api/account/sessions/revoke"),
    r(User, "GET", "/api/images"),
    r(User, "GET", "/api/overview"),
    r(User, "POST", "/api/instances"),
    r(User, "GET", "/api/instances/:id"),
    r(User, "POST", "/api/instances/:id/actions"),
    r(User, "POST", "/api/instances/:id/retry"),
    r(User, "POST", "/api/instances/:id/reinstall"),
    r(User, "POST", "/api/instances/:id/resize"),
    r(User, "POST", "/api/instances/:id/root-password"),
    r(User, "POST", "/api/instances/:id/initial-password"),
    r(User, "DELETE", "/api/instances/:id"),
    r(User, "GET", "/api/instances/:id/metrics"),
    r(User, "GET", "/api/instances/:id/events"),
    r(User, "GET", "/api/instances/:id/snapshots"),
    r(User, "POST", "/api/instances/:id/snapshots"),
    r(User, "POST", "/api/instances/:id/snapshots/:snap/restore"),
    r(User, "DELETE", "/api/instances/:id/snapshots/:snap"),
    r(User, "GET", "/api/instances/:id/domains"),
    r(User, "POST", "/api/instances/:id/domains"),
    r(User, "DELETE", "/api/instances/:id/domains/:domainId"),
    r(Admin, "GET", "/api/admin/overview"),
    r(Admin, "GET", "/api/admin/users"),
    r(Admin, "POST", "/api/admin/users"),
    r(Admin, "GET", "/api/admin/users/:uid"),
    r(Admin, "PATCH", "/api/admin/users/:uid"),
    r(Admin, "POST", "/api/admin/users/:uid/reset-password"),
    r(Admin, "POST", "/api/admin/users/:uid/reset-2fa"),
    r(Admin, "DELETE", "/api/admin/users/:uid"),
    r(Admin, "GET", "/api/admin/instances"),
    r(Admin, "GET", "/api/admin/events"),
    r(Admin, "GET", "/api/admin/settings"),
    r(Admin, "PUT", "/api/admin/settings"),
    r(Open, "GET", "/api/health"),
];

pub async fn call(route: &Route, ctx: &mut Ctx) -> ApiResult<Value> {
    match (route.method, route.path) {
        ("GET", "/api/auth/me") => Ok(me(ctx.user.as_ref())),
        ("POST", "/api/auth/login") => login(ctx).await,
        ("POST", "/api/auth/2fa") => two_factor(ctx),
        ("POST", "/api/auth/logout") => {
            auth::destroy_session(ctx.token.as_deref());
            ctx.set_cookies.push(auth::session_cookie(None, ctx.secure));
            Ok(ok())
        }
        ("POST", "/api/account/password") => change_password(ctx).await,
        ("POST", "/api/account/2fa/setup") => totp_setup(ctx),
        ("POST", "/api/account/2fa/enable") => totp_enable(ctx),
        ("POST", "/api/account/2fa/disable") => totp_disable(ctx).await,
        ("POST", "/api/account/sessions/revoke") => {
            auth::destroy_user_sessions(ctx.user().id, ctx.token.as_deref());
            Ok(ok())
        }
        ("GET", "/api/images") => Ok(json!({ "images": images::available_images() })),
        ("GET", "/api/overview") => overview(ctx).await,
        ("POST", "/api/instances") => {
            let user = ctx.user().clone();
            let row = instances::create_instance(&user, &ctx.body).await?;
            Ok(json!({ "instance": instances::public_instance(&row, Map::new()) }))
        }
        ("GET", "/api/instances/:id") => instance_detail(ctx).await,
        ("POST", "/api/instances/:id/actions") => {
            let (row, _) = load_instance(ctx)?;
            instances::power_action(&row, &ctx.body_str("action"), ctx.user()).await?;
            fresh_instance(&row.id)
        }
        ("POST", "/api/instances/:id/retry") => {
            instances::retry_provisioning(&load_instance(ctx)?.0)?;
            Ok(ok())
        }
        ("POST", "/api/instances/:id/reinstall") => {
            let (row, _) = load_instance(ctx)?;
            if ctx.body_str("confirm") != row.name {
                return Err(HttpError::new(400, "Type the container name to confirm.", "confirm"));
            }
            instances::reinstall(&row, &ctx.body, ctx.user())?;
            Ok(ok())
        }
        ("POST", "/api/instances/:id/resize") => {
            let (row, owner) = load_instance(ctx)?;
            instances::resize(&row, &owner, &ctx.body, ctx.user()).await?;
            fresh_instance(&row.id)
        }
        ("POST", "/api/instances/:id/root-password") => {
            let (row, _) = load_instance(ctx)?;
            Ok(json!({ "password": instances::reset_root_password(&row, ctx.user()).await? }))
        }
        // The password generated when a container is built is handed out exactly once.
        ("POST", "/api/instances/:id/initial-password") => {
            let (row, _) = load_instance(ctx)?;
            if row.user_id != ctx.user().id {
                return Err(HttpError::new(403, "Only the owner can reveal this password.", "forbidden"));
            }
            db::with(|c| c.execute("UPDATE instances SET root_password_once = NULL WHERE id = ?", [&row.id]))?;
            Ok(json!({ "password": row.root_password_once.filter(|p| !p.is_empty()) }))
        }
        ("DELETE", "/api/instances/:id") => {
            let (row, _) = load_instance(ctx)?;
            if ctx.body_str("confirm") != row.name {
                return Err(HttpError::new(400, "Type the container name to confirm.", "confirm"));
            }
            if ["creating", "reinstalling"].contains(&row.status.as_str()) && instances::busy_op(&row.id).is_some() {
                return Err(HttpError::new(409, "Wait for the current operation to finish.", "busy"));
            }
            instances::delete_instance(&row, Some(ctx.user())).await?;
            Ok(ok())
        }
        ("GET", "/api/instances/:id/metrics") => {
            let (row, _) = load_instance(ctx)?;
            let asked = ctx.query_get("range").unwrap_or("");
            let range = if range_ms(asked).is_some() { asked } else { "1h" };
            Ok(json!({ "range": range, "points": metrics::series(&row.id, range_ms(range).unwrap_or(3_600_000), 120) }))
        }
        ("GET", "/api/instances/:id/events") => {
            let (row, _) = load_instance(ctx)?;
            let events = query_events(
                "SELECT e.*, a.username AS actor FROM events e LEFT JOIN users a ON a.id = e.actor_id WHERE e.instance_id = ? ORDER BY e.at DESC LIMIT 100",
                params![row.id],
            )?;
            Ok(json!({ "events": events }))
        }
        ("GET", "/api/instances/:id/snapshots") => {
            let (row, _) = load_instance(ctx)?;
            Ok(json!({ "snapshots": lxd::list_snapshots(&row.name).await.unwrap_or_else(|_| json!([])) }))
        }
        ("POST", "/api/instances/:id/snapshots") => {
            let (row, owner) = load_instance(ctx)?;
            let name = ctx.body_get("name").cloned().unwrap_or(Value::Null);
            instances::create_snapshot(&row, &owner, &name, ctx.user()).await?;
            Ok(ok())
        }
        ("POST", "/api/instances/:id/snapshots/:snap/restore") => {
            let (row, _) = load_instance(ctx)?;
            instances::restore_snapshot(&row, ctx.param("snap"), ctx.user()).await?;
            Ok(ok())
        }
        ("DELETE", "/api/instances/:id/snapshots/:snap") => {
            let (row, _) = load_instance(ctx)?;
            instances::delete_snapshot(&row, ctx.param("snap"), ctx.user()).await?;
            Ok(ok())
        }
        ("GET", "/api/instances/:id/domains") => {
            let (row, _) = load_instance(ctx)?;
            let avail = domains::domains_available().await;
            let mut out = avail.as_object().cloned().unwrap_or_default();
            let reason = translate(avail.get("reason").and_then(Value::as_str), ctx.lang.as_deref());
            out.insert("reason".into(), json!(reason));
            out.insert("publicHost".into(), public_host());
            out.insert("domains".into(), domain_list(&row.id));
            Ok(Value::Object(out))
        }
        ("POST", "/api/instances/:id/domains") => {
            let (row, owner) = load_instance(ctx)?;
            domains::add_domain(&row, &owner, &ctx.body, ctx.user()).await?;
            Ok(json!({ "domains": domain_list(&row.id) }))
        }
        ("DELETE", "/api/instances/:id/domains/:domainId") => {
            let (row, _) = load_instance(ctx)?;
            let d = db::with(|c| {
                c.query_row(
                    "SELECT * FROM domains WHERE id = ? AND instance_id = ?",
                    params![ctx.param("domainId"), row.id],
                    DomainRow::from_row,
                )
                .optional()
            })?;
            let Some(d) = d else {
                return Err(HttpError::new(404, "Domain not found.", "not_found"));
            };
            domains::remove_domain(&d, Some(ctx.user())).await?;
            Ok(ok())
        }
        ("GET", "/api/admin/overview") => admin_overview().await,
        ("GET", "/api/admin/users") => {
            let users = query_users("SELECT * FROM users ORDER BY role = 'admin' DESC, username", [])?;
            Ok(json!({ "users": users.iter().map(admin_user).collect::<ApiResult<Vec<_>>>()? }))
        }
        ("POST", "/api/admin/users") => create_user(ctx).await,
        ("GET", "/api/admin/users/:uid") => {
            let u = target_user(ctx)?;
            let rows = query_instances("SELECT * FROM instances WHERE user_id = ? ORDER BY created_at DESC", params![u.id])?;
            let list: Vec<Value> = rows
                .iter()
                .map(|r| instances::public_instance(r, owner_extra(u.id, &u.username)))
                .collect();
            Ok(json!({ "user": admin_user(&u)?, "instances": list }))
        }
        ("PATCH", "/api/admin/users/:uid") => update_user(ctx),
        ("POST", "/api/admin/users/:uid/reset-password") => {
            let u = target_user(ctx)?;
            if u.is_admin() {
                return Err(HttpError::new(
                    403,
                    "Reset the administrator password on the server: sudo boukarou reset-admin-password",
                    "admin_cli_only",
                ));
            }
            let password = auth::generate_password(16);
            let hash = auth::hash_password(&password).await;
            db::with(|c| {
                c.execute(
                    "UPDATE users SET password_hash = ?, must_change_password = 1 WHERE id = ?",
                    params![hash, u.id],
                )
            })?;
            auth::destroy_user_sessions(u.id, None);
            log_event(Event {
                user_id: Some(u.id),
                actor_id: Some(ctx.user().id),
                action: "user.reset_password",
                message: Some(u.username.clone()),
                ..Default::default()
            });
            Ok(json!({ "password": password }))
        }
        ("POST", "/api/admin/users/:uid/reset-2fa") => {
            let u = target_user(ctx)?;
            db::with(|c| c.execute("UPDATE users SET totp_enabled = 0, totp_secret = NULL WHERE id = ?", [u.id]))?;
            log_event(Event {
                user_id: Some(u.id),
                actor_id: Some(ctx.user().id),
                action: "user.reset_2fa",
                message: Some(u.username.clone()),
                ..Default::default()
            });
            Ok(ok())
        }
        ("DELETE", "/api/admin/users/:uid") => delete_user(ctx).await,
        ("GET", "/api/admin/instances") => {
            let rows = db::with(|c| {
                let mut stmt =
                    c.prepare("SELECT i.*, u.username FROM instances i JOIN users u ON u.id = i.user_id ORDER BY i.created_at DESC")?;
                let rows = stmt.query_map([], |r| Ok((InstanceRow::from_row(r)?, db::text(r, "username")?)))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            })?;
            let list: Vec<Value> = rows
                .iter()
                .map(|(row, username)| instances::public_instance(row, owner_extra(row.user_id, username)))
                .collect();
            Ok(json!({ "instances": list }))
        }
        ("GET", "/api/admin/events") => {
            // `Number(searchParams.get('before')) || Number.MAX_SAFE_INTEGER`
            let before = ctx.query_get("before").map_or(0.0, js::string_to_number);
            let before = if before == 0.0 || before.is_nan() {
                9_007_199_254_740_991.0
            } else {
                before
            };
            let events = query_events(
                "SELECT e.*, a.username AS actor, u.username AS username FROM events e
                 LEFT JOIN users a ON a.id = e.actor_id LEFT JOIN users u ON u.id = e.user_id
                 WHERE e.id < ? ORDER BY e.id DESC LIMIT 100",
                params![before],
            )?;
            Ok(json!({ "events": events }))
        }
        ("GET", "/api/admin/settings") => Ok(json!({ "settings": all_settings(), "images": images::images_json() })),
        ("PUT", "/api/admin/settings") => update_settings(ctx),
        ("GET", "/api/health") => Ok(json!({ "ok": true, "version": VERSION })),
        _ => Err(HttpError::new(404, "Not found.", "not_found")),
    }
}

fn ok() -> Value {
    json!({ "ok": true })
}

fn me(u: Option<&UserRow>) -> Value {
    json!({ "user": auth::public_user(u), "version": VERSION })
}

fn public_host() -> Value {
    match all_settings().get("public_host").and_then(Value::as_str) {
        Some(h) if !h.is_empty() => json!(h),
        _ => Value::Null,
    }
}

fn owner_extra(id: i64, username: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("owner".into(), json!({ "id": id, "username": username }));
    m
}

fn domain_list(instance_id: &str) -> Value {
    domains::list_domains(instance_id)
}

/// The container in the path, if the user may see it (its owner or the administrator), and its owner.
fn load_instance(ctx: &Ctx) -> ApiResult<(InstanceRow, UserRow)> {
    let user = ctx.user();
    let row = instances::get_row(ctx.param("id"))
        .filter(|row| row.user_id == user.id || user.is_admin())
        .ok_or_else(|| HttpError::new(404, "Container not found.", "not_found"))?;
    let owner = user_by_id(row.user_id).ok_or_else(HttpError::server)?;
    Ok((row, owner))
}

fn fresh_instance(id: &str) -> ApiResult<Value> {
    let row = instances::get_row(id).ok_or_else(HttpError::server)?;
    Ok(json!({ "instance": instances::public_instance(&row, Map::new()) }))
}

fn range_ms(range: &str) -> Option<i64> {
    match range {
        "1h" => Some(3_600_000),
        "6h" => Some(6 * 3_600_000),
        "24h" => Some(24 * 3_600_000),
        "7d" => Some(7 * 24 * 3_600_000),
        _ => None,
    }
}

// ---- auth -----------------------------------------------------------------------

/// Checked for unknown users too, so a wrong username takes as long as a wrong password.
const DUMMY_HASH: &str = "$argon2id$v=19$m=65536,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

async fn login(ctx: &mut Ctx) -> ApiResult<Value> {
    let username = ctx.body_str("username").trim().to_lowercase();
    let password = ctx.body_str("password");
    let (ip_key, user_key) = (format!("ip:{}", ctx.ip), format!("u:{username}"));
    if auth::is_throttled(&[&ip_key, &user_key]) {
        return Err(HttpError::new(
            429,
            "Too many attempts. Wait 15 minutes and try again.",
            "throttled",
        ));
    }
    let u = db::user_by_name(&username);
    let ok = auth::verify_password(&password, Some(u.as_ref().map_or(DUMMY_HASH, |u| u.password_hash.as_str()))).await;
    let u = match u {
        Some(u) if ok && u.disabled == 0 => u,
        other => {
            auth::record_failure(&[&ip_key, &user_key]);
            if other.is_some() && ok {
                return Err(HttpError::new(
                    403,
                    "This account is disabled. Contact the administrator.",
                    "disabled",
                ));
            }
            return Err(HttpError::new(401, "Wrong username or password.", "bad_credentials"));
        }
    };
    if u.totp_enabled != 0 {
        return Ok(json!({ "twoFactor": true, "ticket": auth::issue_two_factor_ticket(u.id) }));
    }
    auth::clear_failures(&[&user_key]);
    let token = auth::create_session(u.id, &ctx.ip, &ctx.user_agent);
    ctx.set_cookies.push(auth::session_cookie(Some(&token), ctx.secure));
    log_event(Event {
        user_id: Some(u.id),
        actor_id: Some(u.id),
        action: "auth.login",
        message: Some(ctx.ip.clone()),
        ..Default::default()
    });
    Ok(me(Some(&u)))
}

fn two_factor(ctx: &mut Ctx) -> ApiResult<Value> {
    let ip_key = format!("ip:{}", ctx.ip);
    if auth::is_throttled(&[&ip_key]) {
        return Err(HttpError::new(
            429,
            "Too many attempts. Wait 15 minutes and try again.",
            "throttled",
        ));
    }
    let ticket = ctx.body_str("ticket");
    let Some(user_id) = auth::consume_two_factor_ticket(&ticket, true) else {
        return Err(HttpError::new(401, "Your sign-in expired. Start again.", "ticket_expired"));
    };
    let u = user_by_id(user_id).ok_or_else(HttpError::server)?;
    if !auth::verify_totp(u.totp_secret.as_deref(), &ctx.body_str("code")) {
        auth::record_failure(&[&ip_key, &format!("u:{}", u.username)]);
        return Err(HttpError::new(401, "That code is not valid.", "bad_code"));
    }
    auth::consume_two_factor_ticket(&ticket, false);
    let token = auth::create_session(u.id, &ctx.ip, &ctx.user_agent);
    ctx.set_cookies.push(auth::session_cookie(Some(&token), ctx.secure));
    log_event(Event {
        user_id: Some(u.id),
        actor_id: Some(u.id),
        action: "auth.login",
        message: Some(format!("{} (2FA)", ctx.ip)),
        ..Default::default()
    });
    Ok(me(Some(&u)))
}

// ---- account --------------------------------------------------------------------

async fn change_password(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = ctx.user().clone();
    if u.is_admin() {
        return Err(HttpError::new(
            403,
            "The administrator password can only be changed on the server: sudo boukarou reset-admin-password",
            "admin_cli_only",
        ));
    }
    if !auth::verify_password(&ctx.body_str("current"), Some(&u.password_hash)).await {
        return Err(HttpError::new(401, "Your current password is not correct.", "bad_current"));
    }
    if !auth::valid_password(ctx.body_get("password")) {
        return Err(HttpError::new(400, "Use at least 10 characters.", "weak_password"));
    }
    let hash = auth::hash_password(&ctx.body_str("password")).await;
    db::with(|c| {
        c.execute(
            "UPDATE users SET password_hash = ?, must_change_password = 0 WHERE id = ?",
            params![hash, u.id],
        )
    })?;
    auth::destroy_user_sessions(u.id, ctx.token.as_deref());
    log_event(Event {
        user_id: Some(u.id),
        actor_id: Some(u.id),
        action: "account.password",
        ..Default::default()
    });
    Ok(ok())
}

fn totp_setup(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = ctx.user();
    if u.totp_enabled != 0 {
        return Err(HttpError::new(409, "Two-factor sign-in is already on.", "already"));
    }
    let secret = auth::new_totp_secret();
    db::with(|c| c.execute("UPDATE users SET totp_secret = ? WHERE id = ?", params![secret, u.id]))?;
    let uri = auth::totp_uri(&secret, &u.username, &format!("Boukarou ({})", sys::hostname()));
    Ok(json!({ "secret": secret, "uri": uri }))
}

fn totp_enable(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = ctx.user();
    let secret = u.totp_secret.as_deref().filter(|s| !s.is_empty());
    if secret.is_none() || !auth::verify_totp(secret, &ctx.body_str("code")) {
        return Err(HttpError::new(
            400,
            "That code is not valid. Check the time on your phone.",
            "bad_code",
        ));
    }
    db::with(|c| c.execute("UPDATE users SET totp_enabled = 1 WHERE id = ?", [u.id]))?;
    log_event(Event {
        user_id: Some(u.id),
        actor_id: Some(u.id),
        action: "account.2fa_on",
        ..Default::default()
    });
    Ok(ok())
}

async fn totp_disable(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = ctx.user().clone();
    if !auth::verify_password(&ctx.body_str("password"), Some(&u.password_hash)).await {
        return Err(HttpError::new(401, "Your password is not correct.", "bad_current"));
    }
    if !auth::verify_totp(u.totp_secret.as_deref(), &ctx.body_str("code")) {
        return Err(HttpError::new(400, "That code is not valid.", "bad_code"));
    }
    db::with(|c| c.execute("UPDATE users SET totp_enabled = 0, totp_secret = NULL WHERE id = ?", [u.id]))?;
    log_event(Event {
        user_id: Some(u.id),
        actor_id: Some(u.id),
        action: "account.2fa_off",
        ..Default::default()
    });
    Ok(ok())
}

// ---- containers -----------------------------------------------------------------

fn usage_of(u: &UserRow) -> Value {
    let x = instances::usage(u.id, None);
    json!({ "instances": x.instances, "cpu": x.cpu, "memoryMb": x.memory_mb, "diskGb": x.disk_gb })
}

async fn overview(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = ctx.user();
    let rows = query_instances("SELECT * FROM instances WHERE user_id = ? ORDER BY created_at DESC", params![u.id])?;
    let list: Vec<Value> = rows.iter().map(|r| instances::public_instance(r, Map::new())).collect();
    Ok(json!({
        "instances": list,
        "usage": usage_of(u),
        "limits": auth::public_limits(u),
        "diskQuotaEnforced": lxd::supports_disk_quota().await,
        "host": { "cpus": sys::cpus(), "memoryMb": (sys::total_mem() as f64 / 1_048_576.0).round() as i64 },
    }))
}

/// `value ?? 0` for a path inside the LXD state.
fn or_zero(state: &Value, pointer: &str) -> Value {
    match state.pointer(pointer) {
        None | Some(Value::Null) => json!(0),
        Some(v) => v.clone(),
    }
}

async fn instance_detail(ctx: &mut Ctx) -> ApiResult<Value> {
    let (row, owner) = load_instance(ctx)?;
    let mut live = Value::Null;
    if !["creating", "deleting"].contains(&row.status.as_str())
        && let Ok(state) = lxd::get_state(&row.name).await
        && js::truthy(Some(&state))
    {
        let mut l = json!({
            "status": lxd::map_status(state.get("status").and_then(Value::as_str)),
            "memUsed": or_zero(&state, "/memory/usage"),
            "processes": or_zero(&state, "/processes"),
            "pid": or_zero(&state, "/pid"),
        });
        if let (Some(l), Ok(Value::Object(addrs))) = (l.as_object_mut(), serde_json::to_value(lxd::addresses_of(Some(&state)))) {
            l.extend(addrs);
        }
        live = l;
    }
    let mut traffic = metrics::traffic_for(&row.id).as_object().cloned().unwrap_or_default();
    traffic.insert(
        "quotaGb".into(),
        if owner.is_admin() { Value::Null } else { json!(owner.traffic_gb) },
    );
    Ok(json!({
        "instance": instances::public_instance(&row, owner_extra(owner.id, &owner.username)),
        "live": live,
        "traffic": traffic,
        "limits": { "maxSnapshots": if owner.is_admin() { Value::Null } else { json!(owner.max_snapshots) } },
        "diskQuotaEnforced": lxd::supports_disk_quota().await,
    }))
}

// ---- queries --------------------------------------------------------------------

fn query_instances(sql: &str, p: impl rusqlite::Params) -> ApiResult<Vec<InstanceRow>> {
    Ok(db::with(|c| {
        let mut stmt = c.prepare(sql)?;
        let rows = stmt.query_map(p, InstanceRow::from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    })?)
}

fn query_users(sql: &str, p: impl rusqlite::Params) -> ApiResult<Vec<UserRow>> {
    Ok(db::with(|c| {
        let mut stmt = c.prepare(sql)?;
        let rows = stmt.query_map(p, UserRow::from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    })?)
}

/// Events in their public shape.
fn query_events(sql: &str, p: impl rusqlite::Params) -> ApiResult<Vec<Value>> {
    Ok(db::with(|c| {
        let mut stmt = c.prepare(sql)?;
        let has_username = stmt.column_names().any(|n| n == "username");
        let rows = stmt.query_map(p, |r| {
            Ok(json!({
                "id": db::int(r, "id")?,
                "at": db::int(r, "at")?,
                "level": db::text(r, "level")?,
                "action": db::text(r, "action")?,
                "message": db::opt_text(r, "message")?,
                "actor": db::opt_text(r, "actor")?,
                "instanceId": db::opt_text(r, "instance_id")?,
                "user": if has_username { db::opt_text(r, "username")? } else { None },
            }))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    })?)
}

// ---- admin ----------------------------------------------------------------------

/// Reads `body.limits` over `base`: `null` or `""` clears a limit, anything else must be a whole number >= 0.
fn limits_from_body(body: &Map<String, Value>, base: Vec<(&'static str, Option<i64>)>) -> ApiResult<Vec<(&'static str, Option<i64>)>> {
    let mut out = base;
    let empty = Map::new();
    let limits = match body.get("limits") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(m)) => m,
        Some(Value::Array(_)) => &empty,
        // `k in "text"` throws a TypeError in JavaScript.
        Some(_) => return Err(HttpError::server()),
    };
    for (k, slot) in out.iter_mut() {
        let Some(v) = limits.get(*k) else { continue };
        if v.is_null() || v.as_str() == Some("") {
            *slot = None;
        } else {
            let n = js::number(v);
            if !js::is_integer(n) || n < 0.0 || n > i64::MAX as f64 {
                return Err(HttpError::new(400, format!("Invalid value for {k}."), "bad_limit"));
            }
            *slot = Some(n as i64);
        }
    }
    Ok(out)
}

fn admin_user(u: &UserRow) -> ApiResult<Value> {
    let x = instances::usage(u.id, None);
    let domains: i64 = db::with(|c| c.query_row("SELECT COUNT(*) AS n FROM domains WHERE user_id = ?", [u.id], |r| db::int(r, "n")))?;
    let mut out = auth::public_user(Some(u));
    if let Some(m) = out.as_object_mut() {
        m.insert(
            "usage".into(),
            json!({ "instances": x.instances, "cpu": x.cpu, "memoryMb": x.memory_mb, "diskGb": x.disk_gb, "domains": domains }),
        );
    }
    Ok(out)
}

fn target_user(ctx: &Ctx) -> ApiResult<UserRow> {
    let n = js::string_to_number(ctx.param("uid"));
    let found = if js::is_integer(n) { user_by_id(n as i64) } else { None };
    found.ok_or_else(|| HttpError::new(404, "User not found.", "not_found"))
}

async fn admin_overview() -> ApiResult<Value> {
    let runtime = lxd::runtime_info().await;
    let pool = match lxd::query(
        &format!("/1.0/storage-pools/{}/resources", config().pool),
        Duration::from_millis(15_000),
    )
    .await
    {
        Ok(r) if r.is_object() => json!({ "used": or_zero(&r, "/space/used"), "total": or_zero(&r, "/space/total") }),
        // No pool information: shown as unknown.
        _ => Value::Null,
    };
    let (mut counts, users, traffic) = db::with(|c| {
        let counts = c.query_row(
            "SELECT COUNT(*) AS total, SUM(status='running') AS running, SUM(status='stopped') AS stopped, SUM(status='failed') AS failed,
                    COALESCE(SUM(cpu),0) AS cpu, COALESCE(SUM(memory_mb),0) AS memory_mb, COALESCE(SUM(disk_gb),0) AS disk_gb FROM instances",
            [],
            db::row_json,
        )?;
        let users = c.query_row("SELECT COUNT(*) AS n FROM users", [], |r| db::int(r, "n"))?;
        let traffic = c.query_row(
            "SELECT COALESCE(SUM(rx),0) AS rx, COALESCE(SUM(tx),0) AS tx FROM traffic WHERE period = ?",
            [metrics::period(now())],
            db::row_json,
        )?;
        Ok((counts, users, traffic))
    })?;
    counts.insert("users".into(), json!(users));
    let events = query_events(
        "SELECT e.*, a.username AS actor, u.username AS username FROM events e
         LEFT JOIN users a ON a.id = e.actor_id LEFT JOIN users u ON u.id = e.user_id ORDER BY e.at DESC LIMIT 15",
        [],
    )?;
    Ok(json!({
        "host": {
            "hostname": sys::hostname(),
            "cpus": sys::cpus(),
            "load": sys::loadavg(),
            "memTotal": sys::total_mem(),
            "memFree": sys::free_mem(),
            "uptime": sys::uptime(),
            "platform": sys::platform(),
        },
        "runtime": runtime,
        "pool": pool,
        "project": config().project,
        "network": config().network,
        "counts": counts,
        "traffic": traffic,
        "settings": { "publicHost": all_settings().get("public_host").cloned().unwrap_or(json!("")) },
        "events": events,
        "version": VERSION,
    }))
}

async fn create_user(ctx: &mut Ctx) -> ApiResult<Value> {
    let username = ctx.body_str("username").trim().to_lowercase();
    if !auth::USERNAME_RE.is_match(&username) {
        return Err(HttpError::new(
            400,
            "Usernames are 3–32 characters: lowercase letters, digits, dot, dash or underscore, starting with a letter.",
            "bad_username",
        ));
    }
    if db::user_by_name(&username).is_some() {
        return Err(HttpError::new(409, "That username is taken.", "username_taken"));
    }
    let mut password = if js::truthy(ctx.body_get("password")) {
        ctx.body_str("password")
    } else {
        String::new()
    };
    if password.is_empty() {
        password = auth::generate_password(16);
    } else if !auth::valid_password(Some(&Value::String(password.clone()))) {
        return Err(HttpError::new(400, "Use at least 10 characters.", "weak_password"));
    }
    let s = all_settings();
    let defaults = LIMIT_KEYS
        .iter()
        .map(|k| {
            let v = s.get(&format!("default_{k}")).and_then(Value::as_str).unwrap_or("");
            let n = js::string_to_number(v);
            (*k, if v.is_empty() || !js::is_integer(n) { None } else { Some(n as i64) })
        })
        .collect();
    let limits = limits_from_body(&ctx.body, defaults)?;
    let hash = auth::hash_password(&password).await;
    let must_change = i64::from(ctx.body_get("mustChange") != Some(&Value::Bool(false)));
    let note = js::slice16(&ctx.body_str("note"), 300);
    let sql = format!(
        "INSERT INTO users(username, password_hash, role, must_change_password, {}, note, created_at) VALUES(?,?, 'user', ?, {}, ?, ?)",
        LIMIT_KEYS.join(","),
        LIMIT_KEYS.map(|_| "?").join(",")
    );
    let mut values: Vec<rusqlite::types::Value> = vec![username.clone().into(), hash.into(), must_change.into()];
    values.extend(limits.iter().map(|(_, v)| rusqlite::types::Value::from(*v)));
    values.push(note.into());
    values.push(now().into());
    let id = db::with(|c| {
        c.execute(&sql, params_from_iter(values))?;
        Ok(c.last_insert_rowid())
    })?;
    log_event(Event {
        user_id: Some(id),
        actor_id: Some(ctx.user().id),
        action: "user.create",
        message: Some(username),
        ..Default::default()
    });
    let u = user_by_id(id).ok_or_else(HttpError::server)?;
    Ok(json!({ "user": admin_user(&u)?, "password": password }))
}

fn update_user(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = target_user(ctx)?;
    if u.is_admin() && (js::truthy(ctx.body_get("disabled")) || js::truthy(ctx.body_get("limits"))) {
        return Err(HttpError::new(
            400,
            "The administrator account is always enabled and unlimited.",
            "admin_fixed",
        ));
    }
    let limits = limits_from_body(&ctx.body, LIMIT_KEYS.iter().map(|k| (*k, u.limit(k))).collect())?;
    let disabled = if js::is_nullish(ctx.body_get("disabled")) {
        u.disabled
    } else {
        i64::from(js::truthy(ctx.body_get("disabled")))
    };
    let note = if js::is_nullish(ctx.body_get("note")) {
        u.note.clone()
    } else {
        Some(js::slice16(&ctx.body_str("note"), 300))
    };
    let sql = format!(
        "UPDATE users SET {}, disabled = ?, note = ? WHERE id = ?",
        LIMIT_KEYS.map(|k| format!("{k} = ?")).join(", ")
    );
    let mut values: Vec<rusqlite::types::Value> = limits.iter().map(|(_, v)| rusqlite::types::Value::from(*v)).collect();
    values.push(disabled.into());
    values.push(note.into());
    values.push(u.id.into());
    db::with(|c| c.execute(&sql, params_from_iter(values)))?;
    if disabled != 0 && u.disabled == 0 {
        auth::destroy_user_sessions(u.id, None);
    }
    log_event(Event {
        user_id: Some(u.id),
        actor_id: Some(ctx.user().id),
        action: "user.update",
        message: Some(u.username.clone()),
        ..Default::default()
    });
    let fresh = user_by_id(u.id).ok_or_else(HttpError::server)?;
    Ok(json!({ "user": admin_user(&fresh)? }))
}

async fn delete_user(ctx: &mut Ctx) -> ApiResult<Value> {
    let u = target_user(ctx)?;
    if u.is_admin() {
        return Err(HttpError::new(400, "The administrator account cannot be deleted.", "admin_fixed"));
    }
    if ctx.body_str("confirm") != u.username {
        return Err(HttpError::new(400, "Type the username to confirm.", "confirm"));
    }
    let rows = query_instances("SELECT * FROM instances WHERE user_id = ?", params![u.id])?;
    for row in &rows {
        instances::delete_instance(row, Some(ctx.user())).await?;
    }
    db::with(|c| c.execute("DELETE FROM users WHERE id = ?", [u.id]))?;
    log_event(Event {
        actor_id: Some(ctx.user().id),
        action: "user.delete",
        message: Some(format!("{} ({} container(s) removed)", u.username, rows.len())),
        ..Default::default()
    });
    Ok(ok())
}

static EMAIL_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\S+@\S+\.\S+$").unwrap());

fn update_settings(ctx: &mut Ctx) -> ApiResult<Value> {
    let mut next: Map<String, Value> = all_settings();
    for (k, _) in DEFAULT_SETTINGS {
        if let Some(v) = ctx.body.get(*k) {
            let s = if v.is_null() {
                String::new()
            } else {
                js::string(v).trim().to_string()
            };
            next.insert(k.to_string(), Value::String(s));
        }
    }
    let get = |next: &Map<String, Value>, k: &str| next.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let start = js::string_to_number(&get(&next, "ssh_port_start"));
    let end = js::string_to_number(&get(&next, "ssh_port_end"));
    if !js::is_integer(start) || !js::is_integer(end) || start < 1024.0 || end > 65535.0 || end < start {
        return Err(HttpError::new(400, "The SSH port range must be within 1024–65535.", "bad_ports"));
    }
    for k in LIMIT_KEYS {
        let v = get(&next, &format!("default_{k}"));
        let n = js::string_to_number(&v);
        if !v.is_empty() && (!js::is_integer(n) || n < 0.0) {
            return Err(HttpError::new(400, format!("Invalid default for {k}."), "bad_limit"));
        }
    }
    let host = get(&next, "public_host");
    if !host.is_empty() && !HOST_RE.is_match(&host) {
        return Err(HttpError::new(400, "Enter an IP address or host name.", "bad_host"));
    }
    let email = get(&next, "acme_email");
    if !email.is_empty() && !EMAIL_RE.is_match(&email) {
        return Err(HttpError::new(400, "Enter a valid email or leave it empty.", "bad_email"));
    }
    let list = match serde_json::from_str::<Value>(&get(&next, "disabled_images")) {
        Ok(Value::Array(list)) => list,
        _ => return Err(HttpError::new(400, "Invalid image list.", "bad_images")),
    };
    let kept: Vec<Value> = list
        .into_iter()
        .filter(|id| id.as_str().is_some_and(|id| images::IMAGES.iter().any(|i| i.id == id)))
        .collect();
    next.insert("disabled_images".into(), Value::String(Value::Array(kept).to_string()));
    for (k, v) in &next {
        set_setting(k, v.as_str().unwrap_or(""));
    }
    log_event(Event {
        actor_id: Some(ctx.user().id),
        action: "settings.update",
        ..Default::default()
    });
    Ok(json!({ "settings": all_settings() }))
}

/// What `node:os` reported about the host, read from /proc.
mod sys {
    use serde_json::{Value, json};

    fn read(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    pub fn hostname() -> String {
        read("/proc/sys/kernel/hostname").trim().to_string()
    }

    /// `os.cpus().length`: the processors listed in /proc/cpuinfo.
    pub fn cpus() -> usize {
        let n = read("/proc/cpuinfo").lines().filter(|l| l.starts_with("processor")).count();
        if n > 0 {
            n
        } else {
            std::thread::available_parallelism().map_or(1, usize::from)
        }
    }

    fn meminfo(key: &str) -> Option<u64> {
        read("/proc/meminfo").lines().find_map(|l| {
            let rest = l.strip_prefix(key)?.strip_prefix(':')?;
            rest.trim().trim_end_matches("kB").trim().parse::<u64>().ok().map(|kb| kb * 1024)
        })
    }

    pub fn total_mem() -> u64 {
        meminfo("MemTotal").unwrap_or(0)
    }

    pub fn free_mem() -> u64 {
        meminfo("MemAvailable").or_else(|| meminfo("MemFree")).unwrap_or(0)
    }

    pub fn loadavg() -> Value {
        let text = read("/proc/loadavg");
        let v: Vec<f64> = text.split_whitespace().take(3).map(|x| x.parse().unwrap_or(0.0)).collect();
        json!([
            v.first().copied().unwrap_or(0.0),
            v.get(1).copied().unwrap_or(0.0),
            v.get(2).copied().unwrap_or(0.0)
        ])
    }

    pub fn uptime() -> f64 {
        read("/proc/uptime")
            .split_whitespace()
            .next()
            .and_then(|x| x.parse().ok())
            .unwrap_or(0.0)
    }

    /// `${os.type()} ${os.release()}`.
    pub fn platform() -> String {
        let os = read("/proc/sys/kernel/ostype");
        let os = os.trim();
        format!(
            "{} {}",
            if os.is_empty() { "Linux" } else { os },
            read("/proc/sys/kernel/osrelease").trim()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_from_the_body() {
        let base: Vec<(&'static str, Option<i64>)> = LIMIT_KEYS.iter().map(|k| (*k, Some(1))).collect();
        let body = json!({ "limits": { "max_cpu": "4", "max_disk_gb": null, "traffic_gb": "", "max_domains": 0 } });
        let out = limits_from_body(body.as_object().unwrap(), base.clone()).unwrap();
        let get = |k: &str| out.iter().find(|(x, _)| *x == k).unwrap().1;
        assert_eq!(get("max_cpu"), Some(4));
        assert_eq!(get("max_disk_gb"), None);
        assert_eq!(get("traffic_gb"), None);
        assert_eq!(get("max_domains"), Some(0));
        assert_eq!(get("max_instances"), Some(1));
        for bad in [json!(-1), json!(1.5), json!("abc"), json!(true)] {
            let body = json!({ "limits": { "max_cpu": bad } });
            let e = limits_from_body(body.as_object().unwrap(), base.clone());
            if bad == json!(true) {
                // Number(true) is 1, a whole number: accepted, as in the TypeScript.
                assert!(e.is_ok());
            } else {
                assert_eq!(e.unwrap_err().message, "Invalid value for max_cpu.");
            }
        }
        assert_eq!(
            limits_from_body(json!({ "limits": "x" }).as_object().unwrap(), base)
                .unwrap_err()
                .status,
            500
        );
    }

    #[test]
    fn routes_are_unique() {
        for (i, a) in ROUTES.iter().enumerate() {
            for b in &ROUTES[i + 1..] {
                assert!(!(a.method == b.method && a.path == b.path), "{} {}", a.method, a.path);
            }
        }
    }

    #[test]
    fn host_facts() {
        assert!(sys::cpus() >= 1);
        assert!(sys::total_mem() > 0);
        assert!(sys::platform().starts_with("Linux "));
    }
}
