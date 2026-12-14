//! A thin layer over the LXD (or Incus) command line. Every container lives in one
//! dedicated project, on one dedicated bridge.
use crate::config::config;
use crate::error::LxdError;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

/// JavaScript coercions (`Number(x)`, `String(x)`, truthiness, `Math.round`, JSON numbers), so that
/// request bodies and LXD answers are read exactly as the TypeScript server read them.
pub mod js {
    use serde_json::Value;

    pub fn truthy(v: &Value) -> bool {
        match v {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
            Value::String(s) => !s.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
        }
    }

    /// `Number(value)`; a missing value is `undefined`, which is NaN.
    pub fn number(v: Option<&Value>) -> f64 {
        match v {
            None => f64::NAN,
            Some(Value::Null) => 0.0,
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => str_to_number(s),
            Some(a @ Value::Array(_)) => str_to_number(&string(a)),
            Some(Value::Object(_)) => f64::NAN,
        }
    }

    fn is_js_space(c: char) -> bool {
        c.is_whitespace() || c == '\u{feff}'
    }

    /// `Number(string)`: trims, empty is 0, hex/octal/binary prefixes, Infinity, otherwise a decimal literal.
    pub fn str_to_number(s: &str) -> f64 {
        let t = s.trim_matches(is_js_space);
        if t.is_empty() {
            return 0.0;
        }
        for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
            if let Some(digits) = t.strip_prefix(prefix) {
                if digits.is_empty() {
                    return f64::NAN;
                }
                let mut acc = 0f64;
                for c in digits.chars() {
                    match c.to_digit(radix) {
                        Some(d) => acc = acc * f64::from(radix) + f64::from(d),
                        None => return f64::NAN,
                    }
                }
                return acc;
            }
        }
        match t {
            "Infinity" | "+Infinity" => return f64::INFINITY,
            "-Infinity" => return f64::NEG_INFINITY,
            _ => {}
        }
        let body = t.strip_prefix(['+', '-']).unwrap_or(t);
        let (mantissa, exponent) = match body.find(['e', 'E']) {
            Some(i) => (&body[..i], Some(&body[i + 1..])),
            None => (body, None),
        };
        let mut parts = mantissa.splitn(2, '.');
        let int = parts.next().unwrap_or("");
        let frac = parts.next().unwrap_or("");
        let digits_ok = |x: &str| x.chars().all(|c| c.is_ascii_digit());
        if (int.is_empty() && frac.is_empty()) || !digits_ok(int) || !digits_ok(frac) {
            return f64::NAN;
        }
        if let Some(e) = exponent {
            let e = e.strip_prefix(['+', '-']).unwrap_or(e);
            if e.is_empty() || !digits_ok(e) {
                return f64::NAN;
            }
        }
        t.parse::<f64>().unwrap_or(f64::NAN)
    }

    /// `String(value)`.
    pub fn string(v: &Value) -> String {
        match v {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => {
                if n.is_i64() || n.is_u64() {
                    n.to_string()
                } else {
                    number_to_string(n.as_f64().unwrap_or(f64::NAN))
                }
            }
            Value::String(s) => s.clone(),
            Value::Array(items) => items
                .iter()
                .map(|i| if i.is_null() { String::new() } else { string(i) })
                .collect::<Vec<_>>()
                .join(","),
            Value::Object(_) => "[object Object]".into(),
        }
    }

    /// `String(value ?? fallback)`: a missing or null value takes the fallback.
    pub fn string_or(v: Option<&Value>, fallback: &str) -> String {
        match v {
            None | Some(Value::Null) => fallback.to_string(),
            Some(v) => string(v),
        }
    }

    pub fn number_to_string(f: f64) -> String {
        if f.is_nan() {
            "NaN".into()
        } else if f.is_infinite() {
            if f > 0.0 { "Infinity".into() } else { "-Infinity".into() }
        } else if f == f.trunc() && f.abs() < 1e21 {
            format!("{:.0}", if f == 0.0 { 0.0 } else { f })
        } else {
            serde_json::Number::from_f64(f).map(|n| n.to_string()).unwrap_or_default()
        }
    }

    pub fn is_integer(f: f64) -> bool {
        f.is_finite() && f == f.trunc()
    }

    /// `Math.round`.
    pub fn round(f: f64) -> f64 {
        (f + 0.5).floor()
    }

    /// A number as `JSON.stringify` writes it: integers without a fraction, NaN and Infinity as null.
    pub fn num(f: f64) -> Value {
        if !f.is_finite() {
            Value::Null
        } else if f == f.trunc() && f.abs() < 9.007_199_254_740_992e15 {
            Value::from(f as i64)
        } else {
            serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null)
        }
    }

    /// `s.slice(0, n)`.
    pub fn head(s: &str, n: usize) -> String {
        s.chars().take(n).collect()
    }

    /// `s.slice(-n)`.
    pub fn tail(s: &str, n: usize) -> String {
        let count = s.chars().count();
        s.chars().skip(count.saturating_sub(n)).collect()
    }
}

/// The `lxc` (or `incus`) executable: the configured one, else the first that exists.
pub fn lxc_binary() -> &'static str {
    static BINARY: OnceLock<String> = OnceLock::new();
    BINARY.get_or_init(|| {
        let configured = config().lxc_binary.clone();
        [
            configured.as_str(),
            "/snap/bin/lxc",
            "/usr/bin/incus",
            "/usr/sbin/lxc",
            "/usr/bin/lxc",
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .find(|p| Path::new(p).exists())
        .unwrap_or("lxc")
        .to_string()
    })
}

pub(crate) fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

async fn read_all(pipe: Option<impl AsyncRead + Unpin>) -> String {
    let mut buf = Vec::new();
    if let Some(mut p) = pipe {
        let _ = p.read_to_end(&mut buf).await;
    }
    String::from_utf8_lossy(&buf).into_owned()
}

pub(crate) fn exit_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

/// Runs a program with a timeout: SIGTERM when it runs out, like `Bun.spawn({ timeout })`.
/// Returns stdout, stderr and the exit status. Spawn errors come back as io errors.
pub(crate) async fn spawn_collect(
    mut cmd: tokio::process::Command,
    timeout: Duration,
    input: Option<String>,
    capture_stderr: bool,
) -> std::io::Result<(String, String, std::process::ExitStatus)> {
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(if capture_stderr { Stdio::piped() } else { Stdio::null() })
        .kill_on_drop(true);
    let mut child = cmd.spawn()?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        tokio::spawn(async move {
            let _ = stdin.write_all(text.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });
    }
    let out = tokio::spawn(read_all(child.stdout.take()));
    let err = tokio::spawn(read_all(child.stderr.take()));
    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => status?,
        Err(_) => {
            if let Some(pid) = child.id() {
                // SAFETY: plain kill(2) on our own child's pid.
                unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
            }
            child.wait().await?
        }
    };
    let stdout = out.await.unwrap_or_default();
    let stderr = err.await.unwrap_or_default();
    Ok((stdout, stderr, status))
}

/// Runs the CLI with an argument list (never through a shell). `input` goes to stdin,
/// which keeps secrets such as passwords out of the process list.
pub async fn run(args: &[String], timeout: Duration, input: Option<String>) -> Result<(String, String), LxdError> {
    let mut cmd = tokio::process::Command::new(lxc_binary());
    cmd.args(args).env("LC_ALL", "C");
    let (stdout, stderr, status) = match spawn_collect(cmd, timeout, input, true).await {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(LxdError("LXD is not installed on this host.".into()));
        }
        Err(e) => return Err(LxdError(e.to_string())),
    };
    if matches!(status.signal(), Some(libc::SIGTERM) | Some(libc::SIGKILL)) {
        let secs = (timeout.as_millis() as f64 / 1000.0 + 0.5).floor();
        let what = args.iter().take(2).cloned().collect::<Vec<_>>().join(" ");
        return Err(LxdError(format!("Timed out after {secs}s: {what}")));
    }
    if !status.success() {
        let text = if stderr.is_empty() { &stdout } else { &stderr };
        let trimmed = text.trim();
        let cleaned = match trimmed.strip_prefix("Error:") {
            Some(rest) => rest.trim_start(),
            None => trimmed,
        };
        let message = js::tail(cleaned, 1500);
        return Err(LxdError(if message.is_empty() {
            format!("exit {}", exit_code(status))
        } else {
            message
        }));
    }
    Ok((stdout, stderr))
}

async fn run_ms(args: Vec<String>, timeout_ms: u64) -> Result<(String, String), LxdError> {
    run(&args, Duration::from_millis(timeout_ms), None).await
}

fn project_args() -> [String; 2] {
    ["--project".to_string(), config().project.clone()]
}

fn with_project(mut args: Vec<String>) -> Vec<String> {
    args.extend(project_args());
    args
}

/// `encodeURIComponent`.
pub(crate) fn q(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub async fn query(path: &str, timeout: Duration) -> Result<Value, LxdError> {
    let (stdout, _) = run(&strings(&["query", path]), timeout, None).await?;
    serde_json::from_str(&stdout).map_err(|e| LxdError(e.to_string()))
}

async fn query_ms(path: &str, ms: u64) -> Result<Value, LxdError> {
    query(path, Duration::from_millis(ms)).await
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for k in path {
        cur = cur.get(*k)?;
    }
    Some(cur)
}

/// `a?.b?.c || fallback` for a string value.
fn str_or(v: &Value, path: &[&str], fallback: &str) -> Value {
    match str_at(v, path) {
        Some(x) if js::truthy(x) => x.clone(),
        _ => Value::from(fallback),
    }
}

// ---- runtime setup ---------------------------------------------------------

pub async fn runtime_info() -> Value {
    match query_ms("/1.0", 10_000).await {
        Ok(info) => json!({
            "ok": true,
            "server": str_or(&info, &["environment", "server"], "lxd"),
            "version": str_or(&info, &["environment", "server_version"], ""),
            "kernel": str_or(&info, &["environment", "kernel_version"], ""),
            "storageDriver": pool_driver().await.unwrap_or_default(),
        }),
        Err(e) => json!({ "ok": false, "error": e.0 }),
    }
}

fn driver_cache() -> &'static Mutex<Option<String>> {
    static CACHE: Mutex<Option<String>> = Mutex::new(None);
    &CACHE
}

pub async fn pool_driver() -> Result<String, LxdError> {
    if let Some(d) = driver_cache().lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Ok(d);
    }
    let pool = query_ms(&format!("/1.0/storage-pools/{}", q(&config().pool)), 10_000).await?;
    let driver = pool.get("driver").and_then(Value::as_str).map(str::to_string);
    if let Some(d) = &driver {
        *driver_cache().lock().unwrap_or_else(|e| e.into_inner()) = Some(d.clone());
    }
    Ok(driver.unwrap_or_default())
}

/// Disk sizes are only enforced by some storage drivers.
pub async fn supports_disk_quota() -> bool {
    let driver = pool_driver().await.unwrap_or_else(|_| "dir".into());
    ["btrfs", "zfs", "lvm", "ceph"].contains(&driver.as_str())
}

fn names_of(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten().filter_map(|x| x.get("name"))
}

pub async fn ensure_runtime() -> Result<(), LxdError> {
    let c = config();
    // A dedicated bridge, so containers never share address space with anything else on the host.
    let networks = query_ms("/1.0/networks?recursion=1", 15_000).await?;
    if !names_of(&networks).any(|n| n.as_str() == Some(c.network.as_str())) {
        run_ms(
            strings(&[
                "network",
                "create",
                &c.network,
                "ipv4.address=auto",
                "ipv4.nat=true",
                "ipv6.address=auto",
                "ipv6.nat=true",
            ]),
            120_000,
        )
        .await?;
    }
    let projects = query_ms("/1.0/projects?recursion=1", 15_000).await?;
    if !names_of(&projects).any(|n| n.as_str() == Some(c.project.as_str())) {
        run_ms(
            strings(&[
                "project",
                "create",
                &c.project,
                "-c",
                "features.images=false",
                "-c",
                "features.profiles=true",
                "-c",
                "features.storage.volumes=true",
                "-c",
                "features.networks=false",
            ]),
            120_000,
        )
        .await?;
    }
    let profile_path = format!("/1.0/profiles/default?project={}", q(&c.project));
    let profile = query_ms(&profile_path, 20_000).await?;
    let mut devices = match profile.get("devices") {
        Some(Value::Object(d)) => d.clone(),
        _ => Map::new(),
    };
    let eth0 = json!({ "type": "nic", "name": "eth0", "network": c.network });
    let eth0_same = devices.get("eth0").map(|d| d.to_string()) == Some(eth0.to_string());
    let pool_same = devices.get("root").and_then(|r| r.get("pool")) == Some(&Value::from(c.pool.clone()));
    if !eth0_same || !pool_same {
        devices.insert("eth0".into(), eth0);
        devices.insert("root".into(), json!({ "type": "disk", "path": "/", "pool": c.pool }));
        let mut body = match profile {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        body.insert("devices".into(), Value::Object(devices));
        let body = Value::Object(body).to_string();
        run_ms(strings(&["query", "-X", "PUT", "-d", &body, &profile_path]), 120_000).await?;
    }
    Ok(())
}

/// `Bun.which`: the first executable file of that name on PATH.
pub(crate) fn which(name: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| {
        std::fs::metadata(p)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    })
}

async fn ufw(args: &[&str]) -> String {
    let mut cmd = tokio::process::Command::new("ufw");
    cmd.args(args);
    match spawn_collect(cmd, Duration::from_millis(30_000), None, false).await {
        Ok((out, _, status)) if status.success() => out,
        _ => String::new(),
    }
}

pub async fn ufw_active() -> bool {
    config().manage_ufw && which("ufw").is_some() && ufw(&["status"]).await.contains("Status: active")
}

/// Opens or closes a firewall rule when UFW is active and managing it is allowed.
pub async fn ufw_rule(args: &[&str]) {
    if ufw_active().await {
        ufw(args).await;
    }
}

/// UFW drops DHCP and DNS on new bridges; let containers reach them.
pub async fn ensure_firewall() -> Result<(), LxdError> {
    if !ufw_active().await {
        return Ok(());
    }
    let n = config().network.as_str();
    for (port, proto) in [("53", "udp"), ("53", "tcp"), ("67", "udp"), ("547", "udp")] {
        ufw(&["allow", "in", "on", n, "to", "any", "port", port, "proto", proto]).await;
    }
    ufw(&["route", "allow", "in", "on", n]).await;
    ufw(&["route", "allow", "out", "on", n]).await;
    Ok(())
}

fn object_values(v: Option<&Value>) -> impl Iterator<Item = (&String, &Value)> {
    v.and_then(Value::as_object).into_iter().flatten()
}

fn addresses_list(net: &Value) -> impl Iterator<Item = &Value> {
    net.get("addresses").and_then(Value::as_array).into_iter().flatten()
}

/// Every IPv4 used on our bridge across all projects: pinned addresses and live leases.
pub async fn addresses_on_network() -> Result<Vec<String>, LxdError> {
    let all = query_ms("/1.0/instances?recursion=2&all-projects=true", 30_000).await?;
    let network = config().network.as_str();
    let mut out: Vec<String> = Vec::new();
    let mut add = |ip: &str| {
        if !out.iter().any(|x| x == ip) {
            out.push(ip.to_string());
        }
    };
    for inst in all.as_array().into_iter().flatten() {
        let nics: Vec<&Value> = object_values(inst.get("expanded_devices"))
            .map(|(_, d)| d)
            .filter(|d| d.get("type").and_then(Value::as_str) == Some("nic") && d.get("network").and_then(Value::as_str) == Some(network))
            .collect();
        for nic in &nics {
            if let Some(ip) = nic.get("ipv4.address").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                add(ip);
            }
        }
        if nics.is_empty() {
            continue;
        }
        for (_, net) in object_values(inst.get("state").and_then(|s| s.get("network"))) {
            for a in addresses_list(net) {
                if a.get("family").and_then(Value::as_str) == Some("inet")
                    && a.get("scope").and_then(Value::as_str) == Some("global")
                    && let Some(ip) = a.get("address").and_then(Value::as_str)
                {
                    add(ip);
                }
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkInfo {
    pub ipv4: String,
    pub ipv6: String,
}

pub async fn network_info() -> Result<NetworkInfo, LxdError> {
    let n = query_ms(&format!("/1.0/networks/{}", q(&config().network)), 10_000).await?;
    let get = |k: &str| {
        n.get("config")
            .and_then(|c| c.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    Ok(NetworkInfo {
        ipv4: get("ipv4.address"),
        ipv6: get("ipv6.address"),
    })
}

// ---- instances -------------------------------------------------------------

pub async fn list_instances() -> Result<Value, LxdError> {
    query_ms(&format!("/1.0/instances?recursion=2&project={}", q(&config().project)), 30_000).await
}

pub async fn get_instance(name: &str) -> Option<Value> {
    query_ms(
        &format!("/1.0/instances/{}?recursion=1&project={}", q(name), q(&config().project)),
        20_000,
    )
    .await
    .ok()
}

pub async fn get_state(name: &str) -> Result<Value, LxdError> {
    query_ms(
        &format!("/1.0/instances/{}/state?project={}", q(name), q(&config().project)),
        20_000,
    )
    .await
}

/// LXD's status, as the panel names it.
pub fn map_status(status: Option<&str>) -> &'static str {
    match status.unwrap_or("").to_lowercase().as_str() {
        "running" => "running",
        "stopped" => "stopped",
        "frozen" => "frozen",
        "error" => "failed",
        _ => "unknown",
    }
}

/// `mapStatus(x.status)` for an LXD object.
pub fn status_of(v: &Value) -> &'static str {
    match v.get("status") {
        Some(Value::String(s)) => map_status(Some(s)),
        None | Some(Value::Null) => map_status(None),
        Some(other) => map_status(Some(&js::string(other))),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Addresses {
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
}

/// The first global IPv4 and IPv6 of a container, leaving out the loopback interface.
pub fn addresses_of(state: Option<&Value>) -> Addresses {
    let mut out = Addresses::default();
    for (ifname, net) in object_values(state.and_then(|s| s.get("network"))) {
        if ifname == "lo" {
            continue;
        }
        for a in addresses_list(net) {
            if a.get("scope").and_then(Value::as_str) != Some("global") {
                continue;
            }
            let family = a.get("family").and_then(Value::as_str);
            let address = a.get("address").and_then(Value::as_str).map(str::to_string);
            if family == Some("inet") && out.ipv4.is_none() {
                out.ipv4 = address.clone();
            }
            if family == Some("inet6") && out.ipv6.is_none() {
                out.ipv6 = address;
            }
        }
    }
    out
}

pub async fn init(image: &str, name: &str, settings: &[(&str, String)]) -> Result<(String, String), LxdError> {
    let mut args = with_project(strings(&["init", image, name]));
    for (k, v) in settings {
        args.push("-c".into());
        args.push(format!("{k}={v}"));
    }
    run_ms(args, 15 * 60_000).await // the first use of an image downloads it
}

pub async fn start(name: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(strings(&["start", name])), 120_000).await
}

pub async fn stop(name: &str) -> Result<(String, String), LxdError> {
    let mut args = with_project(strings(&["stop", name]));
    args.extend(strings(&["--timeout", "30", "--force"]));
    run_ms(args, 90_000).await
}

pub async fn restart(name: &str) -> Result<(String, String), LxdError> {
    let mut args = with_project(strings(&["restart", name]));
    args.extend(strings(&["--timeout", "30", "--force"]));
    run_ms(args, 120_000).await
}

pub async fn freeze(name: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(strings(&["pause", name])), 60_000).await
}

pub async fn unfreeze(name: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(strings(&["start", name])), 60_000).await
}

pub async fn remove(name: &str) -> Result<(String, String), LxdError> {
    let mut args = with_project(strings(&["delete", name]));
    args.push("--force".into());
    run_ms(args, 180_000).await
}

pub async fn rebuild(image: &str, name: &str) -> Result<(String, String), LxdError> {
    let mut args = with_project(strings(&["rebuild", image, name]));
    args.push("--force".into());
    run_ms(args, 15 * 60_000).await
}

fn pairs_args(pairs: &[(&str, String)]) -> Vec<String> {
    pairs.iter().map(|(k, v)| format!("{k}={v}")).collect()
}

pub async fn set_config(name: &str, pairs: &[(&str, String)]) -> Result<(String, String), LxdError> {
    let mut args = strings(&["config", "set", name]);
    args.extend(pairs_args(pairs));
    run_ms(with_project(args), 60_000).await
}

pub async fn override_device(name: &str, device: &str, pairs: &[(&str, String)]) -> Result<(String, String), LxdError> {
    // "override" copies a profile device onto the instance; it fails harmlessly when it is already local.
    let _ = run_ms(with_project(strings(&["config", "device", "override", name, device])), 30_000).await;
    let mut args = strings(&["config", "device", "set", name, device]);
    args.extend(pairs_args(pairs));
    run_ms(with_project(args), 60_000).await
}

pub async fn unset_device(name: &str, device: &str, key: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(strings(&["config", "device", "unset", name, device, key])), 30_000).await
}

pub async fn add_proxy(name: &str, device: &str, listen_port: i64, connect_port: u16) -> Result<(String, String), LxdError> {
    let listen = format!("listen=tcp:0.0.0.0:{listen_port}");
    let connect = format!("connect=tcp:127.0.0.1:{connect_port}");
    run_ms(
        with_project(strings(&["config", "device", "add", name, device, "proxy", &listen, &connect])),
        30_000,
    )
    .await
}

pub async fn exec(name: &str, script: &str, timeout: Duration, input: Option<String>) -> Result<(String, String), LxdError> {
    let mut args = with_project(strings(&["exec", name]));
    args.extend(strings(&["--", "sh", "-c", script]));
    run(&args, timeout, input).await
}

/// The command that opens an interactive root shell in a container, for the browser console.
pub fn shell_command(name: &str) -> Vec<String> {
    let mut cmd = vec![lxc_binary().to_string(), "exec".into(), name.to_string()];
    cmd.extend(project_args());
    cmd.extend(strings(&[
        "--force-interactive",
        "--cwd",
        "/root",
        "--env",
        "TERM=xterm-256color",
        "--env",
        "HOME=/root",
        "--env",
        "USER=root",
        "--env",
        "LANG=C.UTF-8",
        "--",
        "/bin/sh",
        "-c",
        "if command -v bash >/dev/null 2>&1; then exec bash -l; else exec sh -l; fi",
    ]));
    cmd
}

// ---- snapshots -------------------------------------------------------------

/// `Date.parse` of an RFC 3339 time, in ms; None (JSON null) when it does not parse.
pub(crate) fn parse_time_ms(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp_millis())
}

pub async fn list_snapshots(name: &str) -> Result<Value, LxdError> {
    let list = query_ms(
        &format!("/1.0/instances/{}/snapshots?recursion=1&project={}", q(name), q(&config().project)),
        20_000,
    )
    .await?;
    let out: Vec<Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let created = s.get("created_at").and_then(Value::as_str).and_then(parse_time_ms);
            json!({
                "name": s.get("name").cloned().unwrap_or(Value::Null),
                "createdAt": created,
                "stateful": s.get("stateful").is_some_and(js::truthy),
                "size": s.get("size").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    Ok(Value::Array(out))
}

pub async fn create_snapshot(name: &str, snap: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(strings(&["snapshot", name, snap])), 15 * 60_000).await
}

pub async fn delete_snapshot(name: &str, snap: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(vec!["delete".into(), format!("{name}/{snap}")]), 5 * 60_000).await
}

pub async fn restore_snapshot(name: &str, snap: &str) -> Result<(String, String), LxdError> {
    run_ms(with_project(strings(&["restore", name, snap])), 15 * 60_000).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_status_matches_the_panel_names() {
        assert_eq!(map_status(Some("Running")), "running");
        assert_eq!(map_status(Some("STOPPED")), "stopped");
        assert_eq!(map_status(Some("Frozen")), "frozen");
        assert_eq!(map_status(Some("Error")), "failed");
        assert_eq!(map_status(Some("Starting")), "unknown");
        assert_eq!(map_status(None), "unknown");
    }

    #[test]
    fn addresses_of_picks_first_global_ipv4_and_ipv6() {
        let state = json!({
            "network": {
                "lo": { "addresses": [{ "family": "inet", "scope": "global", "address": "127.0.0.9" }] },
                "eth0": { "addresses": [
                    { "family": "inet6", "scope": "link", "address": "fe80::1" },
                    { "family": "inet", "scope": "global", "address": "10.20.30.40" },
                    { "family": "inet6", "scope": "global", "address": "fd42::40" },
                    { "family": "inet", "scope": "global", "address": "10.20.30.41" }
                ] }
            }
        });
        let a = addresses_of(Some(&state));
        assert_eq!(
            a,
            Addresses {
                ipv4: Some("10.20.30.40".into()),
                ipv6: Some("fd42::40".into())
            }
        );
        assert_eq!(serde_json::to_string(&addresses_of(None)).unwrap(), r#"{"ipv4":null,"ipv6":null}"#);
    }

    #[test]
    fn encode_uri_component() {
        assert_eq!(q("a b/c?d=é"), "a%20b%2Fc%3Fd%3D%C3%A9");
        assert_eq!(q("web-1_x.y!~*'()"), "web-1_x.y!~*'()");
    }

    #[test]
    fn js_number_coercion() {
        use js::*;
        assert_eq!(number(Some(&json!("12"))), 12.0);
        assert_eq!(number(Some(&json!(" 0x10 "))), 16.0);
        assert_eq!(number(Some(&json!(""))), 0.0);
        assert_eq!(number(Some(&Value::Null)), 0.0);
        assert!(number(None).is_nan());
        assert!(number(Some(&json!("two"))).is_nan());
        assert!(number(Some(&json!("inf"))).is_nan());
        assert_eq!(number(Some(&json!("1e3"))), 1000.0);
        assert_eq!(number(Some(&json!(".5"))), 0.5);
        assert_eq!(number(Some(&json!([7]))), 7.0);
        assert!(number(Some(&json!({}))).is_nan());
        assert_eq!(number(Some(&json!(true))), 1.0);
        assert_eq!(string(&json!(1.5)), "1.5");
        assert_eq!(string(&json!(2.0)), "2");
        assert_eq!(string(&json!([1, null, "a"])), "1,,a");
        assert_eq!(num(20.0), json!(20));
        assert_eq!(num(f64::NAN), Value::Null);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(tail("abcdef", 3), "def");
    }

    #[test]
    fn the_console_command_stays_inside_the_project() {
        let _g = crate::instances::tests::db_lock();
        let cmd = shell_command("web-1");
        assert_eq!(cmd[0], config().lxc_binary);
        assert_eq!(cmd[1..3], ["exec", "web-1"]);
        let i = cmd.iter().position(|x| x == "--project").unwrap();
        assert_eq!(cmd[i + 1], config().project);
        assert!(cmd.contains(&"--force-interactive".to_string()));
    }

    #[tokio::test]
    async fn a_failing_lxc_surfaces_as_an_lxd_error() {
        drop(crate::instances::tests::db_lock());
        let e = run(&strings(&["list"]), Duration::from_secs(10), None).await.unwrap_err();
        assert_eq!(e.0, "fake lxc: no LXD here");
        assert!(get_instance("anything").await.is_none());
        assert_eq!(runtime_info().await, json!({ "ok": false, "error": "fake lxc: no LXD here" }));
        assert!(!supports_disk_quota().await);
        assert!(addresses_on_network().await.is_err());
    }

    #[tokio::test]
    async fn run_passes_stdin_and_times_out() {
        drop(crate::instances::tests::db_lock());
        // The fake lxc runs `exec` locally: `exec <name> --project p -- sh -c <script>`.
        let (out, _) = exec("x", "cat; echo \"$LC_ALL\"", Duration::from_secs(10), Some("secret\n".into()))
            .await
            .unwrap();
        assert_eq!(out, "secret\nC\n");
        let e = exec("x", "sleep 5", Duration::from_millis(1000), None).await.unwrap_err();
        assert_eq!(e.0, "Timed out after 1s: exec x");
        let e = exec("x", "echo '  Error:   bad thing  ' >&2; exit 3", Duration::from_secs(10), None)
            .await
            .unwrap_err();
        assert_eq!(e.0, "bad thing");
        let e = exec("x", "exit 4", Duration::from_secs(10), None).await.unwrap_err();
        assert_eq!(e.0, "exit 4");
        let long = exec(
            "x",
            "printf 'x%.0s' $(seq 1 2000) >&2; printf END >&2; exit 1",
            Duration::from_secs(10),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(long.0.chars().count(), 1500);
        assert!(long.0.ends_with("END"));
    }

    #[test]
    fn snapshot_times_parse_like_date_parse() {
        assert_eq!(parse_time_ms("2026-01-01T00:00:00.123456789Z"), Some(1_767_225_600_123));
        assert_eq!(parse_time_ms("nope"), None);
    }
}
