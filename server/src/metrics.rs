//! Samples every container once a minute: status, CPU, memory, disk, network and monthly traffic.
use crate::config::config;
use crate::db::{self, Event, InstanceRow, log_event, now};
use crate::instances::{Fail, busy_op, set_traffic_blocked};
use crate::lxd::{self, js};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_millis(60_000);
const RETENTION: i64 = 7 * 24 * 3_600_000;
const DISK_EVERY: i64 = 15 * 60_000;

fn disk_cache() -> &'static Mutex<HashMap<String, (i64, f64)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (i64, f64)>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The traffic period, a calendar month in UTC: "2026-11".
pub fn period(t_ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(t_ms)
        .map(|t| t.format("%Y-%m").to_string())
        .unwrap_or_default()
}

async fn du(path: &str) -> Option<f64> {
    let mut cmd = tokio::process::Command::new("du");
    cmd.args(["-sx", "--block-size=1", path]);
    match lxd::spawn_collect(cmd, Duration::from_millis(120_000), None, false).await {
        Ok((out, _, status)) if status.success() => {
            let first = out.split(char::is_whitespace).next().unwrap_or("");
            let n = js::str_to_number(first);
            Some(if n.is_nan() { 0.0 } else { n })
        }
        _ => None,
    }
}

async fn disk_used(name: &str, state: &Value) -> f64 {
    if let Some(reported) = state.pointer("/disk/root/usage").filter(|v| js::truthy(v)) {
        return js::number(Some(reported));
    }
    let cached = disk_cache().lock().unwrap_or_else(|e| e.into_inner()).get(name).copied();
    if let Some((at, bytes)) = cached
        && now() - at < DISK_EVERY
    {
        return bytes;
    }
    let c = config();
    let socket = c.lxd_socket.to_string_lossy();
    let base = if socket.contains("/snap/") {
        "/var/snap/lxd/common/lxd"
    } else if socket.contains("incus") {
        "/var/lib/incus"
    } else {
        "/var/lib/lxd"
    };
    let bytes = du(&format!("{base}/storage-pools/{}/containers/{}_{name}/rootfs", c.pool, c.project)).await;
    if let Some(b) = bytes {
        disk_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_string(), (now(), b));
    }
    bytes.or(cached.map(|(_, b)| b)).unwrap_or(0.0)
}

/// A number bound the way bun:sqlite binds a JS number: an integer when it is one.
fn sql_num(f: f64) -> rusqlite::types::Value {
    if f.is_finite() && f == f.trunc() && f.abs() < 9.2e18 {
        rusqlite::types::Value::Integer(f as i64)
    } else {
        rusqlite::types::Value::Real(f)
    }
}

static COLLECTING: AtomicBool = AtomicBool::new(false);

/// Samples every container once: status, CPU, memory, disk, network and monthly traffic.
pub async fn collect() -> Result<(), Fail> {
    if COLLECTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = collect_inner().await;
    COLLECTING.store(false, Ordering::SeqCst);
    result
}

struct Sampled {
    row: InstanceRow,
    owner_traffic_gb: Option<i64>,
    owner_role: String,
}

async fn collect_inner() -> Result<(), Fail> {
    let Ok(live) = lxd::list_instances().await else { return Ok(()) };
    let mut by_name: HashMap<String, Value> = HashMap::new();
    for i in live.as_array().cloned().unwrap_or_default() {
        if let Some(n) = i.get("name").and_then(Value::as_str) {
            by_name.insert(n.to_string(), i.clone());
        }
    }
    let rows = db::with(|c| {
        let mut st = c.prepare(
            "SELECT i.*, u.traffic_gb AS owner_traffic_gb, u.role AS owner_role FROM instances i JOIN users u ON u.id = i.user_id",
        )?;
        st.query_map([], |r| {
            Ok(Sampled {
                row: InstanceRow::from_row(r)?,
                owner_traffic_gb: r.get("owner_traffic_gb")?,
                owner_role: r.get("owner_role")?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
    })?;
    let t = now();
    let p = period(t);
    for Sampled {
        row,
        owner_traffic_gb,
        owner_role,
    } in rows
    {
        let Some(inst) = by_name.get(&row.name) else {
            if ["running", "stopped", "frozen"].contains(&row.status.as_str()) && busy_op(&row.id).is_none() {
                db::with(|c| c.execute("UPDATE instances SET status='unknown', updated_at=? WHERE id=?", params![t, row.id]))?;
            }
            continue;
        };
        let empty = json!({});
        let state = inst.get("state").filter(|s| !s.is_null()).unwrap_or(&empty);
        let status = lxd::status_of(inst);
        let settled = !["creating", "reinstalling", "deleting"].contains(&row.status.as_str()) && busy_op(&row.id).is_none();
        let addr = lxd::addresses_of(Some(state));
        if settled {
            // A failed container stays failed until it is retried or reinstalled.
            let new_status = if row.status == "failed" { "failed" } else { status };
            db::with(|c| {
                c.execute(
                    "UPDATE instances SET status=?, ipv4=COALESCE(?, ipv4), ipv6=COALESCE(?, ipv6), updated_at=? WHERE id=?",
                    params![new_status, addr.ipv4, addr.ipv6, t, row.id],
                )
            })?;
        }
        if row.status == "creating" || row.status == "deleting" {
            continue;
        }

        let num_at = |ptr: &str| js::number(Some(state.pointer(ptr).filter(|v| !v.is_null()).unwrap_or(&Value::from(0))));
        let cpu_ns = num_at("/cpu/usage");
        let mut rx = 0f64;
        let mut tx = 0f64;
        if let Some(nets) = state.get("network").and_then(Value::as_object) {
            for (ifname, net) in nets {
                if ifname == "lo" {
                    continue;
                }
                let counter = |k: &str| {
                    js::number(Some(
                        net.get("counters")
                            .and_then(|c| c.get(k))
                            .filter(|v| !v.is_null())
                            .unwrap_or(&Value::from(0)),
                    ))
                };
                rx += counter("bytes_received");
                tx += counter("bytes_sent");
            }
        }
        let elapsed = match row.last_sample_at {
            Some(last) if last != 0 => ((t - last) as f64 / 1000.0).max(1.0),
            _ => 0.0,
        };
        // Counters reset on reboot.
        let delta = |cur: f64, prev: Option<i64>| match prev {
            None => 0.0,
            Some(prev) if cur >= prev as f64 => cur - prev as f64,
            Some(_) => cur,
        };
        let cpu_pct = match row.last_cpu_ns {
            Some(last) if elapsed != 0.0 => (delta(cpu_ns, Some(last)) / 1e9 / elapsed / (row.cpu.max(1) as f64) * 100.0).min(100.0),
            _ => 0.0,
        };
        let d_rx = delta(rx, row.last_rx);
        let d_tx = delta(tx, row.last_tx);
        let disk = disk_used(&row.name, state).await;

        if status == "running" || row.last_sample_at.is_some_and(|v| v != 0) {
            let mem_total = {
                let total = num_at("/memory/total");
                if total != 0.0 && !total.is_nan() {
                    total
                } else {
                    (row.memory_mb * 1_048_576) as f64
                }
            };
            let values = [
                rusqlite::types::Value::Text(row.id.clone()),
                rusqlite::types::Value::Integer(t),
                sql_num(js::round(cpu_pct * 10.0) / 10.0),
                sql_num(num_at("/memory/usage")),
                sql_num(mem_total),
                sql_num(disk),
                sql_num(if elapsed != 0.0 { js::round(d_rx / elapsed) } else { 0.0 }),
                sql_num(if elapsed != 0.0 { js::round(d_tx / elapsed) } else { 0.0 }),
                sql_num(num_at("/processes")),
            ];
            db::with(|c| {
                c.execute(
                    "INSERT INTO metrics(instance_id, at, cpu_pct, mem_used, mem_total, disk_used, rx_bps, tx_bps, processes) VALUES(?,?,?,?,?,?,?,?,?)",
                    rusqlite::params_from_iter(values),
                )
            })?;
        }
        db::with(|c| {
            c.execute(
                "UPDATE instances SET last_cpu_ns=?, last_rx=?, last_tx=?, last_sample_at=? WHERE id=?",
                params![sql_num(cpu_ns), sql_num(rx), sql_num(tx), t, row.id],
            )
        })?;

        if d_rx != 0.0 || d_tx != 0.0 {
            db::with(|c| {
                c.execute(
                    "INSERT INTO traffic(instance_id, period, rx, tx) VALUES(?,?,?,?)
                     ON CONFLICT(instance_id, period) DO UPDATE SET rx = rx + excluded.rx, tx = tx + excluded.tx",
                    params![row.id, p, sql_num(d_rx), sql_num(d_tx)],
                )
            })?;
        }

        // Monthly traffic quota per container, set by the administrator on the owner.
        let quota = if owner_role == "admin" { None } else { owner_traffic_gb };
        let used: f64 = db::with(|c| {
            c.query_row(
                "SELECT rx + tx AS used FROM traffic WHERE instance_id=? AND period=?",
                params![row.id, p],
                |r| r.get::<_, f64>(0),
            )
            .optional()
        })?
        .unwrap_or(0.0);
        let should_block = quota.is_some_and(|q| used >= q as f64 * 1e9);
        if should_block != (row.traffic_blocked != 0) && busy_op(&row.id).is_none() {
            match set_traffic_blocked(&row, should_block).await {
                Ok(()) => log_event(Event {
                    user_id: Some(row.user_id),
                    instance_id: Some(&row.id),
                    level: if should_block { "warning" } else { "info" },
                    action: if should_block { "traffic.blocked" } else { "traffic.restored" },
                    message: Some(if should_block {
                        format!("Monthly traffic quota of {} GB reached", quota.unwrap_or_default())
                    } else {
                        "Network restored".into()
                    }),
                    ..Default::default()
                }),
                Err(e) => eprintln!("traffic limit update failed {} {}", row.name, e.message),
            }
        }
    }
    db::with(|c| c.execute("DELETE FROM metrics WHERE at < ?", [t - RETENTION]))?;
    db::with(|c| c.execute("DELETE FROM events WHERE at < ?", [t - 180 * 24 * 3_600_000]))?;
    Ok(())
}

async fn collect_logged() {
    if let Err(e) = collect().await {
        eprintln!("metrics {}", e.message());
    }
}

/// Starts sampling: once after 5 s, then every minute. Call it inside the tokio runtime.
pub fn start_collector() {
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(5_000)).await;
        collect_logged().await;
    });
    tokio::spawn(async {
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + INTERVAL, INTERVAL);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            tokio::spawn(collect_logged());
        }
    });
}

#[derive(Debug, Clone, Copy)]
struct MetricRow {
    at: f64,
    cpu_pct: f64,
    mem_used: f64,
    mem_total: f64,
    disk_used: f64,
    rx_bps: f64,
    tx_bps: f64,
    processes: f64,
}

/// Readings for a chart, averaged down to about `points` values.
pub fn series(instance_id: &str, range_ms: i64, points: usize) -> Value {
    series_at(now(), instance_id, range_ms, points)
}

fn series_at(t: i64, instance_id: &str, range_ms: i64, points: usize) -> Value {
    let since = t - range_ms;
    let rows = db::with(|c| {
        let mut st = c.prepare(
            "SELECT at, cpu_pct, mem_used, mem_total, disk_used, rx_bps, tx_bps, processes FROM metrics WHERE instance_id = ? AND at >= ? ORDER BY at",
        )?;
        st.query_map(params![instance_id, since], |r| {
            Ok(MetricRow {
                at: r.get(0)?,
                cpu_pct: r.get(1)?,
                mem_used: r.get(2)?,
                mem_total: r.get(3)?,
                disk_used: r.get(4)?,
                rx_bps: r.get(5)?,
                tx_bps: r.get(6)?,
                processes: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()
    })
    .unwrap_or_default();
    if rows.len() <= points {
        return Value::Array(rows.iter().map(shape).collect());
    }
    let bucket = range_ms as f64 / points as f64;
    let mut out: Vec<MetricRow> = Vec::new();
    let mut current: Option<(f64, Vec<MetricRow>)> = None;
    for r in rows {
        let b = ((r.at - since as f64) / bucket).floor();
        match &mut current {
            Some((cb, items)) if *cb == b => items.push(r),
            _ => {
                if let Some((_, items)) = current.take() {
                    out.push(average(&items));
                }
                current = Some((b, vec![r]));
            }
        }
    }
    if let Some((_, items)) = current {
        out.push(average(&items));
    }
    Value::Array(out.iter().map(shape).collect())
}

fn average(items: &[MetricRow]) -> MetricRow {
    let n = items.len() as f64;
    let sum = |f: fn(&MetricRow) -> f64| items.iter().fold(0.0, |s, r| s + f(r));
    let last = items[items.len() - 1];
    MetricRow {
        at: last.at,
        cpu_pct: sum(|r| r.cpu_pct) / n,
        mem_used: sum(|r| r.mem_used) / n,
        mem_total: last.mem_total,
        disk_used: last.disk_used,
        rx_bps: sum(|r| r.rx_bps) / n,
        tx_bps: sum(|r| r.tx_bps) / n,
        processes: last.processes,
    }
}

fn shape(r: &MetricRow) -> Value {
    json!({
        "at": js::num(r.at),
        "cpu": js::num(js::round(r.cpu_pct * 10.0) / 10.0),
        "memUsed": js::num(js::round(r.mem_used)),
        "memTotal": js::num(r.mem_total),
        "diskUsed": js::num(r.disk_used),
        "rx": js::num(js::round(r.rx_bps)),
        "tx": js::num(js::round(r.tx_bps)),
        "processes": js::num(r.processes),
    })
}

/// This month's traffic of a container: { period, rx, tx }.
pub fn traffic_for(instance_id: &str) -> Value {
    let p = period(now());
    let row = db::with(|c| {
        c.query_row(
            "SELECT rx, tx FROM traffic WHERE instance_id=? AND period=?",
            params![instance_id, p],
            |r| Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?)),
        )
        .optional()
    })
    .ok()
    .flatten();
    let (rx, tx) = row.unwrap_or((0.0, 0.0));
    json!({ "period": period(now()), "rx": js::num(rx), "tx": js::num(tx) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::tests::db_lock;

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        use chrono::TimeZone;
        chrono::Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp_millis()
    }

    #[test]
    fn the_traffic_period_is_the_utc_calendar_month() {
        assert_eq!(period(utc(2026, 11, 30, 23, 59)), "2026-11");
        assert_eq!(period(utc(2026, 12, 1, 0, 0)), "2026-12");
    }

    #[test]
    fn series_returns_raw_points_for_short_ranges_and_averages_long_ones() {
        let _g = db_lock();
        let t0 = utc(2026, 1, 1, 0, 0);
        let uid = db::with(|c| {
            c.execute(
                "INSERT INTO users(username, password_hash, role, created_at) VALUES(?, 'x', 'user', ?)",
                params![format!("metrics-owner-{}", uuid::Uuid::new_v4()), t0],
            )?;
            Ok(c.last_insert_rowid())
        })
        .unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        db::with(|c| {
            c.execute(
                "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,created_at,updated_at) VALUES(?,?,?,'ubuntu-24.04',1,512,5,'running',?,?)",
                params![id, uid, format!("m{}", &id[..8]), t0, t0],
            )?;
            // One reading a minute for 6 hours: CPU alternates 10 and 30.
            for m in 0..360i64 {
                c.execute(
                    "INSERT INTO metrics(instance_id, at, cpu_pct, mem_used, mem_total, disk_used, rx_bps, tx_bps, processes) VALUES(?,?,?,?,?,?,?,?,?)",
                    params![id, t0 - (360 - m) * 60_000, if m % 2 == 1 { 30 } else { 10 }, 1000, 4000, 500, 100, 200, 7],
                )?;
            }
            Ok(())
        })
        .unwrap();
        let hour = series_at(t0, &id, 3_600_000, 120);
        let hour = hour.as_array().unwrap();
        assert_eq!(hour.len(), 60);
        assert_eq!(hour[0]["memUsed"], json!(1000));
        assert_eq!(hour[0]["memTotal"], json!(4000));
        assert_eq!(hour[0]["diskUsed"], json!(500));
        assert_eq!(hour[0]["rx"], json!(100));
        assert_eq!(hour[0]["tx"], json!(200));
        assert_eq!(hour[0]["processes"], json!(7));
        // 6-minute buckets of six readings each: every average is exactly 20.
        let six = series_at(t0, &id, 6 * 3_600_000, 60);
        let six = six.as_array().unwrap();
        assert_eq!(six.len(), 60);
        for p in six {
            assert_eq!(p["cpu"].to_string(), "20");
        }
        assert_eq!(series_at(t0, &uuid::Uuid::new_v4().to_string(), 3_600_000, 120), json!([]));
        let first = hour[0].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(first, ["at", "cpu", "memUsed", "memTotal", "diskUsed", "rx", "tx", "processes"]);
    }

    #[test]
    fn traffic_for_an_unknown_container_is_zero() {
        let _g = db_lock();
        let t = traffic_for("nope");
        assert_eq!(t["rx"], json!(0));
        assert_eq!(t["period"], json!(period(now())));
    }
}
