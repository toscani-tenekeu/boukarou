//! End-to-end test of the main features against a running Boukarou server and a real LXD (port of
//! tests/e2e/lxd.test.ts).
//!
//! It needs the same environment as the server it talks to (see .github/workflows/e2e.yml):
//!   NODE_ENV=production PORT=<port> BOUKAROU_PROJECT=<scratch project> BOUKAROU_NETWORK=<scratch bridge>
//!   BOUKAROU_MANAGE_UFW=false BOUKAROU_DATA_DIR=<scratch dir>
//! and `lxc`, `ssh`, `ssh-keygen` and `sshpass` on the PATH. The server is reached at http://127.0.0.1:$PORT
//! (BOUKAROU_E2E_BASE_URL overrides it). It creates and deletes real containers: run it only on a throw-away
//! machine such as a CI runner, never on a server you care about. It is ignored by a plain `cargo test`:
//!
//!   cargo test --release --test e2e_lxd -- --ignored --nocapture --test-threads=1
//!
//! The steps run in order and share their state, like the tests of one bun:test describe block: a step that
//! fails is reported and the next one still runs. Each step has the time limit the TypeScript test had (30
//! minutes unless it said otherwise); a step that runs over it ends the run, after the cleanup.

mod common;

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::{Client, Res};
use regex::Regex;
use serde_json::{Value, json};

const MINUTE: u64 = 60;
/// `bun test --timeout 1800000`: the limit of a step that names none.
const DEFAULT_STEP_MINUTES: u64 = 30;
const CONTAINERS: [&str; 3] = ["e2e-ubuntu", "e2e-debian", "e2e-alpine"];

// ---- helpers -----------------------------------------------------------------

struct Out {
    code: Option<i32>,
    out: String,
    err: String,
}

fn sh(cmd: &[&str], extra_env: &[(&str, &str)]) -> Out {
    let mut c = Command::new(cmd[0]);
    c.args(&cmd[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in extra_env {
        c.env(k, v);
    }
    match c.output() {
        Ok(o) => Out {
            code: o.status.code(),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
        },
        Err(e) => Out {
            code: None,
            out: String::new(),
            err: format!("{}: {e}", cmd[0]),
        },
    }
}

/// `lxc <command> --project <project> <args>`: --project goes before any `--`, so it is never passed to a
/// command run with `lxc exec`.
fn lxc_in(project: &str, command: &str, args: &[&str]) -> Out {
    let mut cmd = vec!["lxc", command, "--project", project];
    cmd.extend_from_slice(args);
    sh(&cmd, &[])
}

/// Leave nothing behind, even when a step failed (the TypeScript afterAll).
fn cleanup(project: &str) {
    for name in CONTAINERS {
        lxc_in(project, "delete", &[name, "--force"]);
    }
}

struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        cleanup(&self.0);
    }
}

const SSH_OPTIONS: [&str; 8] = [
    "-o",
    "StrictHostKeyChecking=no",
    "-o",
    "UserKnownHostsFile=/dev/null",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "LogLevel=ERROR",
];

fn names(values: &Value) -> Vec<String> {
    values
        .as_array()
        .map(|a| a.iter().filter_map(|v| v["name"].as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn actions(r: &Res) -> Vec<String> {
    r.data["events"]
        .as_array()
        .map(|a| a.iter().filter_map(|e| e["action"].as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// JavaScript truthiness, for `if (x)` and `!x` on JSON values.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

// ---- state shared by the steps -------------------------------------------------

struct State {
    base: String,
    project: String,
    network: String,
    data_dir: PathBuf,
    admin: Client,
    user: Client,
    key_file: PathBuf,
    admin_password: String,
    user_id: i64,
    /// The containers by key (ubuntu, debian, alpine), as the API last returned them.
    c: HashMap<&'static str, Value>,
}

const USER_PASSWORD: &str = "e2e-user-password-1";

impl State {
    fn lxc(&self, command: &str, args: &[&str]) -> Out {
        lxc_in(&self.project, command, args)
    }

    fn inst(&self, k: &str) -> &Value {
        self.c
            .get(k)
            .unwrap_or_else(|| panic!("no {k} container: an earlier step did not create it"))
    }

    fn id(&self, k: &str) -> String {
        self.inst(k)["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{k} has no id: {}", self.inst(k)))
            .to_string()
    }

    fn name(&self, k: &str) -> String {
        self.inst(k)["name"].as_str().unwrap_or_default().to_string()
    }

    fn ssh_port(&self, k: &str) -> u16 {
        self.inst(k)["sshPort"]
            .as_u64()
            .unwrap_or_else(|| panic!("{k} has no sshPort: {}", self.inst(k))) as u16
    }

    fn client(&mut self, who: &str) -> &mut Client {
        if who == "admin" { &mut self.admin } else { &mut self.user }
    }

    fn console_run(&self, who: &str, k: &str, command: &str, until: &str) -> String {
        let cookie = if who == "admin" { &self.admin.cookie } else { &self.user.cookie };
        let until = Regex::new(until).unwrap();
        common::console_run(&self.base, cookie, &self.id(k), command, &until, Duration::from_secs(60)).unwrap_or_else(|e| panic!("{e}"))
    }

    fn ssh_with_key(&self, port: u16, command: &str) -> String {
        let port = port.to_string();
        let key = self.key_file.to_string_lossy().into_owned();
        let mut last = Out {
            code: Some(-1),
            out: String::new(),
            err: String::new(),
        };
        for _ in 0..10 {
            let mut cmd = vec!["ssh"];
            cmd.extend(SSH_OPTIONS);
            cmd.extend(["-o", "BatchMode=yes", "-i", &key, "-p", &port, "root@127.0.0.1", command]);
            last = sh(&cmd, &[]);
            if last.code == Some(0) {
                return last.out;
            }
            std::thread::sleep(Duration::from_secs(3));
        }
        panic!("ssh with key failed: {}", last.err)
    }

    fn ssh_with_password(&self, port: u16, password: &str, command: &str) -> String {
        let port = port.to_string();
        let mut last = Out {
            code: Some(-1),
            out: String::new(),
            err: String::new(),
        };
        for _ in 0..10 {
            let mut cmd = vec!["sshpass", "-e", "ssh"];
            cmd.extend(SSH_OPTIONS);
            cmd.extend(["-o", "PubkeyAuthentication=no", "-p", &port, "root@127.0.0.1", command]);
            last = sh(&cmd, &[("SSHPASS", password)]);
            if last.code == Some(0) {
                return last.out;
            }
            std::thread::sleep(Duration::from_secs(3));
        }
        panic!("ssh with password failed: {}", last.err)
    }
}

/// Polls a container until it has `wanted` status and is not busy; returns `{ instance, live }`.
fn wait_for_status(c: &mut Client, id: &str, wanted: &str, timeout: Duration) -> Value {
    let deadline = Instant::now() + timeout;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let r = c.get(&format!("/api/instances/{id}"));
        last = r.data["instance"].clone();
        if last["status"] == wanted && !truthy(&last["busy"]) {
            return r.data;
        }
        if last["status"] == "failed" {
            panic!("{} failed: {}", last["name"].as_str().unwrap_or_default(), last["error"]);
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    panic!("timed out waiting for {wanted}; last state: {last}")
}

// ---- the scenario --------------------------------------------------------------

fn server_and_lxd_ready(s: &mut State) {
    let health = Client::new(&s.base).get("/api/health");
    assert_eq!(health.data["ok"], true, "{}", health.text);
    assert_eq!(s.lxc("project", &["show", &s.project]).code, Some(0));
    assert_eq!(sh(&["lxc", "network", "show", &s.network], &[]).code, Some(0));
    let profile = s.lxc("profile", &["show", "default"]).out;
    assert!(profile.contains(&format!("network: {}", s.network)), "{profile}");
}

fn admin_bootstrap(s: &mut State) {
    s.admin_password = std::fs::read_to_string(s.data_dir.join("initial-admin-password"))
        .unwrap()
        .trim()
        .to_string();
    assert_eq!(s.admin_password.len(), 20);
    let wrong = Client::new(&s.base).post(
        "/api/auth/login",
        json!({ "username": "admin", "password": format!("{}x", s.admin_password) }),
    );
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.data["code"], "bad_credentials");
    let password = s.admin_password.clone();
    let r = s.admin.login("admin", &password);
    assert_eq!(r.data["user"]["role"], "admin");

    let overview = s.admin.get("/api/admin/overview");
    assert_eq!(overview.data["runtime"]["ok"], true, "{}", overview.text);
    assert_eq!(overview.data["project"], s.project.as_str());
    assert!(
        overview.data["pool"]["total"].as_f64().is_some_and(|t| t > 0.0),
        "{}",
        overview.data["pool"]
    );
}

fn admin_creates_user(s: &mut State) {
    let r = s.admin.post(
        "/api/admin/users",
        json!({
            "username": "e2e-user",
            "password": USER_PASSWORD,
            "mustChange": false,
            "limits": { "max_instances": 2, "max_cpu": 2, "max_memory_mb": 1024, "max_disk_gb": 10, "max_snapshots": 1, "max_domains": 1 },
        }),
    );
    assert_eq!(r.status, 201, "{}", r.text);
    s.user_id = r.data["user"]["id"].as_i64().unwrap();
}

fn user_signs_in(s: &mut State) {
    let r = s.user.login("e2e-user", USER_PASSWORD);
    let u = &r.data["user"];
    assert_eq!(u["role"], "user");
    assert_eq!(u["limits"]["max_instances"], 2);
    assert_eq!(u["limits"]["max_cpu"], 2);
    assert_eq!(s.user.get("/api/admin/overview").status, 404);
    let images = s.user.get("/api/images").data["images"].clone();
    let ids: Vec<&str> = images.as_array().unwrap().iter().filter_map(|i| i["id"].as_str()).collect();
    for id in ["ubuntu-24.04", "debian-12", "alpine-3.24"] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
}

fn containers_are_created(s: &mut State) {
    let key = s.key_file.to_string_lossy().into_owned();
    assert_eq!(
        sh(&["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "e2e", "-f", &key], &[]).code,
        Some(0)
    );
    let ssh_key = std::fs::read_to_string(format!("{key}.pub")).unwrap().trim().to_string();
    let ubuntu = s.user.post(
        "/api/instances",
        json!({ "name": "e2e-ubuntu", "imageId": "ubuntu-24.04", "cpu": 1, "memoryMb": 512, "diskGb": 4, "sshKey": ssh_key }),
    );
    assert_eq!(ubuntu.status, 201, "{}", ubuntu.text);
    assert_eq!(ubuntu.data["instance"]["status"], "creating");
    s.c.insert("ubuntu", ubuntu.data["instance"].clone());
    let debian = s.user.post(
        "/api/instances",
        json!({ "name": "e2e-debian", "imageId": "debian-12", "cpu": 1, "memoryMb": 512, "diskGb": 4 }),
    );
    assert_eq!(debian.status, 201, "{}", debian.text);
    s.c.insert("debian", debian.data["instance"].clone());
    // The administrator has no limits.
    let alpine = s.admin.post(
        "/api/instances",
        json!({ "name": "e2e-alpine", "imageId": "alpine-3.24", "cpu": 4, "memoryMb": 256, "diskGb": 2 }),
    );
    assert_eq!(alpine.status, 201, "{}", alpine.text);
    s.c.insert("alpine", alpine.data["instance"].clone());
    let ports: std::collections::HashSet<u16> = ["ubuntu", "debian", "alpine"].iter().map(|k| s.ssh_port(k)).collect();
    assert_eq!(ports.len(), 3);
}

fn limits_on_create(s: &mut State) {
    let third = s.user.post(
        "/api/instances",
        json!({ "name": "e2e-third", "imageId": "debian-12", "cpu": 1, "memoryMb": 128, "diskGb": 1 }),
    );
    assert_eq!(third.status, 403);
    assert_eq!(third.data["code"], "quota");
    assert_eq!(third.data["error"], "This exceeds your instance limit (2 used of 2).");
    let dup = s.admin.post(
        "/api/instances",
        json!({ "name": "e2e-ubuntu", "imageId": "debian-12", "cpu": 1, "memoryMb": 128, "diskGb": 1 }),
    );
    assert_eq!(dup.status, 409);
}

fn containers_run(s: &mut State) {
    let ipv4 = Regex::new(r"^\d+\.\d+\.\d+\.\d+$").unwrap();
    for (k, who) in [("ubuntu", "user"), ("debian", "user"), ("alpine", "admin")] {
        let id = s.id(k);
        let r = wait_for_status(s.client(who), &id, "running", Duration::from_secs(20 * MINUTE));
        s.c.insert(k, r["instance"].clone());
        assert_eq!(r["live"]["status"], "running", "{r}");
        assert!(r["instance"]["ipv4"].as_str().is_some_and(|ip| ipv4.is_match(ip)), "{r}");
        assert_eq!(r["live"]["ipv4"], r["instance"]["ipv4"]);
        let name = s.name(k);
        assert_eq!(s.lxc("list", &[&name, "--format", "csv", "-c", "s"]).out.trim(), "RUNNING");
    }
    // Resources were applied to the LXD instances.
    assert_eq!(s.lxc("config", &["get", "e2e-ubuntu", "limits.cpu"]).out.trim(), "1");
    assert_eq!(s.lxc("config", &["get", "e2e-ubuntu", "limits.memory"]).out.trim(), "512MiB");
    assert_eq!(
        s.lxc("config", &["get", "e2e-ubuntu", "user.boukarou.id"]).out.trim(),
        s.id("ubuntu")
    );
}

fn listings(s: &mut State) {
    let mine = s.user.get("/api/overview");
    let mut mine_names = names(&mine.data["instances"]);
    mine_names.sort();
    assert_eq!(mine_names, ["e2e-debian", "e2e-ubuntu"]);
    assert_eq!(
        mine.data["usage"],
        json!({ "instances": 2, "cpu": 2, "memoryMb": 1024, "diskGb": 8 })
    );
    let all = s.admin.get("/api/admin/instances");
    let mut owned: Vec<String> = all.data["instances"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["name"].as_str().is_some_and(|n| n.starts_with("e2e-")))
        .map(|i| {
            format!(
                "{}:{}",
                i["name"].as_str().unwrap(),
                i["owner"]["username"].as_str().unwrap_or("undefined")
            )
        })
        .collect();
    owned.sort();
    assert_eq!(owned, ["e2e-alpine:admin", "e2e-debian:e2e-user", "e2e-ubuntu:e2e-user"]);
    let detail = s.admin.get(&format!("/api/admin/users/{}", s.user_id));
    assert_eq!(detail.data["user"]["usage"]["instances"], 2, "{}", detail.text);
    assert_eq!(detail.data["user"]["usage"]["cpu"], 2, "{}", detail.text);
    // Another user's container is invisible.
    let alpine = s.id("alpine");
    assert_eq!(s.user.get(&format!("/api/instances/{alpine}")).status, 404);
}

fn initial_password(s: &mut State) {
    let debian = s.id("debian");
    let path = format!("/api/instances/{debian}/initial-password");
    assert_eq!(s.admin.post(&path, json!({})).status, 403);
    let first = s.user.post(&path, json!({}));
    let password = first.data["password"].as_str().unwrap_or_default().to_string();
    assert!(Regex::new(r"^\S{18}$").unwrap().is_match(&password), "{}", first.text);
    assert_eq!(s.user.post(&path, json!({})).data["password"], Value::Null);
    let out = s.ssh_with_password(s.ssh_port("debian"), &password, "cat /etc/os-release");
    assert!(out.contains("ID=debian"), "{out}");
}

fn ssh_with_key(s: &mut State) {
    let out = s.ssh_with_key(s.ssh_port("ubuntu"), ". /etc/os-release && echo \"$ID $VERSION_ID\"");
    assert_eq!(out.trim(), "ubuntu 24.04");
}

fn browser_console(s: &mut State) {
    let out = s.console_run("user", "ubuntu", "echo console-$((6*7)) && hostname", "console-42");
    assert!(out.contains("console-42"), "{out}");
    let alpine = s.console_run("admin", "alpine", "cat /etc/alpine-release; echo alpine-$((40+2))", "alpine-42");
    assert!(Regex::new(r"3\.24").unwrap().is_match(&alpine), "{alpine}");
}

fn console_refusals(s: &mut State) {
    let path = format!("/api/instances/{}/terminal", s.id("alpine"));
    let user_cookie = s.user.cookie.clone();
    let admin_cookie = s.admin.cookie.clone();
    assert_eq!(common::raw(&s.base, "GET", &path, &[("cookie", &user_cookie)], None).status, 404);
    assert_eq!(common::raw(&s.base, "GET", &path, &[], None).status, 401);
    let cross = common::raw(
        &s.base,
        "GET",
        &path,
        &[("cookie", &admin_cookie), ("origin", "https://evil.example")],
        None,
    );
    assert_eq!(cross.status, 403);
}

/// One power action by the user; the status the API answers with.
fn act(user: &mut Client, path: &str, action: &str) -> String {
    let r = user.post(path, json!({ "action": action }));
    assert_eq!(r.status, 200, "{action}: {}", r.text);
    r.data["instance"]["status"].as_str().unwrap_or_default().to_string()
}

fn power_actions(s: &mut State) {
    let path = format!("/api/instances/{}/actions", s.id("debian"));
    let lxd_status = |s: &State| s.lxc("list", &["e2e-debian", "--format", "csv", "-c", "s"]).out.trim().to_string();
    assert_eq!(act(&mut s.user, &path, "stop"), "stopped");
    assert_eq!(lxd_status(s), "STOPPED");
    assert_eq!(s.user.post(&path, json!({ "action": "stop" })).data["code"], "bad_state");
    assert_eq!(act(&mut s.user, &path, "start"), "running");
    assert_eq!(lxd_status(s), "RUNNING");
    assert_eq!(act(&mut s.user, &path, "restart"), "running");
    assert_eq!(lxd_status(s), "RUNNING");
    assert_eq!(act(&mut s.user, &path, "freeze"), "frozen");
    assert_eq!(lxd_status(s), "FROZEN");
    assert_eq!(act(&mut s.user, &path, "unfreeze"), "running");
    assert_eq!(lxd_status(s), "RUNNING");
    assert_eq!(s.user.post(&path, json!({ "action": "explode" })).status, 404);
}

fn resize_limits(s: &mut State) {
    let path = format!("/api/instances/{}/resize", s.id("ubuntu"));
    let cpu = s.user.post(&path, json!({ "cpu": 2 }));
    assert_eq!(cpu.status, 403);
    assert_eq!(cpu.data["error"], "This exceeds your vCPU limit (1 used of 2).");
    assert_eq!(s.user.post(&path, json!({ "diskGb": 7 })).data["code"], "quota");
    assert_eq!(s.user.post(&path, json!({ "diskGb": 3 })).data["code"], "disk_shrink");
    let ok = s.user.post(&path, json!({ "memoryMb": 384, "diskGb": 5 }));
    assert_eq!(ok.status, 200, "{}", ok.text);
    assert_eq!(ok.data["instance"]["memoryMb"], 384);
    assert_eq!(ok.data["instance"]["diskGb"], 5);
    assert_eq!(s.lxc("config", &["get", "e2e-ubuntu", "limits.memory"]).out.trim(), "384MiB");
    let detail = s.user.get(&format!("/api/instances/{}", s.id("ubuntu")));
    if truthy(&detail.data["diskQuotaEnforced"]) {
        assert_eq!(s.lxc("config", &["device", "get", "e2e-ubuntu", "root", "size"]).out.trim(), "5GiB");
    }
}

fn snapshots(s: &mut State) {
    let id = s.id("ubuntu");
    let port = s.ssh_port("ubuntu");
    s.ssh_with_key(port, "echo before > /root/marker");
    let snaps = format!("/api/instances/{id}/snapshots");
    assert_eq!(s.user.post(&snaps, json!({ "name": "bad name" })).data["code"], "bad_snapshot");
    let created = s.user.post(&snaps, json!({ "name": "snap1" }));
    assert_eq!(created.status, 201, "{}", created.text);
    let list = s.user.get(&snaps).data["snapshots"].clone();
    assert_eq!(names(&list), ["snap1"]);
    assert!(s.lxc("info", &["e2e-ubuntu"]).out.contains("snap1"));
    let second = s.user.post(&snaps, json!({ "name": "snap2" }));
    assert_eq!(second.status, 403);
    assert_eq!(second.data["code"], "quota");

    s.ssh_with_key(port, "echo after > /root/marker");
    let restored = s.user.post(&format!("{snaps}/snap1/restore"), json!({}));
    assert_eq!(restored.status, 200, "{}", restored.text);
    // The file written after the snapshot is gone: the container is back in the snapshot's state.
    let mut marker = s.lxc("exec", &["e2e-ubuntu", "--", "cat", "/root/marker"]);
    let mut i = 0;
    while i < 10 && marker.code != Some(0) {
        std::thread::sleep(Duration::from_secs(2));
        marker = s.lxc("exec", &["e2e-ubuntu", "--", "cat", "/root/marker"]);
        i += 1;
    }
    let state = format!(
        "exit {:?}: {}\n{}",
        marker.code,
        marker.err,
        s.lxc("list", &["e2e-ubuntu", "--format", "csv", "-c", "ns"]).out
    );
    assert_eq!(marker.out.trim(), "before", "{state}");
    assert_eq!(s.user.get(&format!("/api/instances/{id}")).data["instance"]["status"], "running");

    assert_eq!(s.user.del(&format!("{snaps}/snap1"), json!({})).status, 200);
    assert_eq!(s.user.get(&snaps).data["snapshots"], json!([]));
}

fn root_password_reset(s: &mut State) {
    let r = s.user.post(&format!("/api/instances/{}/root-password", s.id("debian")), json!({}));
    assert_eq!(r.status, 200, "{}", r.text);
    let password = r.data["password"].as_str().unwrap_or_default().to_string();
    let out = s.ssh_with_password(s.ssh_port("debian"), &password, "whoami");
    assert_eq!(out.trim(), "root");
}

fn metrics_and_activity(s: &mut State) {
    let id = s.id("ubuntu");
    let deadline = Instant::now() + Duration::from_secs(3 * MINUTE);
    let mut points = Value::Null;
    while Instant::now() < deadline {
        points = s.user.get(&format!("/api/instances/{id}/metrics?range=1h")).data["points"].clone();
        if points.as_array().is_some_and(|p| !p.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    let points = points.as_array().cloned().unwrap_or_default();
    assert!(!points.is_empty());
    let last = points.last().unwrap();
    assert!(last["memUsed"].as_f64().is_some_and(|v| v > 0.0), "{last}");
    assert!(last["processes"].as_f64().is_some_and(|v| v > 0.0), "{last}");
    for range in ["6h", "24h", "7d", "bogus"] {
        assert_eq!(
            s.user.get(&format!("/api/instances/{id}/metrics?range={range}")).status,
            200,
            "{range}"
        );
    }

    let events = actions(&s.user.get(&format!("/api/instances/{id}/events")));
    for a in [
        "instance.create",
        "instance.ready",
        "instance.resize",
        "snapshot.create",
        "snapshot.restore",
        "snapshot.delete",
        "terminal.open",
    ] {
        assert!(events.iter().any(|e| e == a), "{a} in {events:?}");
    }
    let overview = s.admin.get("/api/admin/overview");
    assert!(
        overview.data["counts"]["running"].as_f64().is_some_and(|n| n >= 3.0),
        "{}",
        overview.data["counts"]
    );
}

fn domains_unavailable(s: &mut State) {
    let path = format!("/api/instances/{}/domains", s.id("ubuntu"));
    let r = s.user.get(&path);
    assert_eq!(r.data["available"], false, "{}", r.text);
    assert!(r.data["reason"].as_str().unwrap_or_default().contains("nginx"), "{}", r.text);
    let add = s.user.post(&path, json!({ "domain": "app.example.com", "port": 80 }));
    assert_eq!(add.status, 503, "{}", add.text);
}

fn reinstall(s: &mut State) {
    s.console_run("admin", "alpine", "touch /root/old-file && echo touched-$((1+1))", "touched-2");
    let path = format!("/api/instances/{}/reinstall", s.id("alpine"));
    assert_eq!(s.admin.post(&path, json!({ "confirm": "wrong" })).data["code"], "confirm");
    let r = s.admin.post(&path, json!({ "confirm": "e2e-alpine", "imageId": "alpine-3.24" }));
    assert_eq!(r.status, 200, "{}", r.text);
    let id = s.id("alpine");
    wait_for_status(&mut s.admin, &id, "running", Duration::from_secs(10 * MINUTE));
    assert_eq!(s.lxc("exec", &["e2e-alpine", "--", "ls", "/root"]).code, Some(0));
    let old = s.lxc("exec", &["e2e-alpine", "--", "ls", "/root/old-file"]);
    assert!(old.err.contains("No such file"), "{}", old.err);
}

fn containers_are_deleted(s: &mut State) {
    let ubuntu = s.id("ubuntu");
    assert_eq!(
        s.user.del(&format!("/api/instances/{ubuntu}"), json!({ "confirm": "nope" })).data["code"],
        "confirm"
    );
    for (k, who) in [("ubuntu", "user"), ("debian", "user"), ("alpine", "admin")] {
        let (id, name) = (s.id(k), s.name(k));
        let client = s.client(who);
        let r = client.del(&format!("/api/instances/{id}"), json!({ "confirm": name }));
        assert_eq!(r.status, 200, "{}", r.text);
        assert_eq!(client.get(&format!("/api/instances/{id}")).status, 404);
    }
    assert!(!s.lxc("list", &["--format", "csv", "-c", "n"]).out.contains("e2e-"));
    let all = s.admin.get("/api/admin/instances").data["instances"].clone();
    let left: Vec<&Value> = all
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["name"].as_str().is_some_and(|n| n.starts_with("e2e-")))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(
        s.user.get("/api/overview").data["usage"],
        json!({ "instances": 0, "cpu": 0, "memoryMb": 0, "diskGb": 0 })
    );
}

fn user_signs_out(s: &mut State) {
    let cookie = s.user.cookie.clone();
    assert_eq!(s.user.post("/api/auth/logout", json!({})).status, 200);
    let mut replay = Client::new(&s.base);
    replay.cookie = cookie;
    assert_eq!(replay.get("/api/overview").status, 401);
}

fn admin_deletes_user(s: &mut State) {
    assert_eq!(
        s.admin
            .del(&format!("/api/admin/users/{}", s.user_id), json!({ "confirm": "e2e-user" }))
            .status,
        200
    );
    let r = Client::new(&s.base).post("/api/auth/login", json!({ "username": "e2e-user", "password": USER_PASSWORD }));
    assert_eq!(r.status, 401);
}

fn cli_reset_admin_password(s: &mut State) {
    // The command line of the binary under test, with the same environment as the server.
    let o = Command::new(env!("CARGO_BIN_EXE_boukarou-server"))
        .arg("reset-admin-password")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let fresh = Regex::new(r"password: (\S+)")
        .unwrap()
        .captures(&out)
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    assert_eq!(fresh.len(), 20, "{out}");
    assert_eq!(s.admin.get("/api/admin/overview").status, 401);
    let old = Client::new(&s.base).post("/api/auth/login", json!({ "username": "admin", "password": s.admin_password }));
    assert_eq!(old.status, 401);
    let mut again = Client::new(&s.base);
    assert_eq!(again.login("admin", &fresh).data["user"]["role"], "admin");
}

type Step = (&'static str, u64, fn(&mut State));

const STEPS: &[Step] = &[
    (
        "the server is up and LXD is ready with the scratch project and bridge",
        DEFAULT_STEP_MINUTES,
        server_and_lxd_ready,
    ),
    (
        "admin bootstrap: initial password, wrong password refused, sign-in works",
        DEFAULT_STEP_MINUTES,
        admin_bootstrap,
    ),
    (
        "the administrator creates a user with limits",
        DEFAULT_STEP_MINUTES,
        admin_creates_user,
    ),
    (
        "the user signs in, sees the images and no admin console",
        DEFAULT_STEP_MINUTES,
        user_signs_in,
    ),
    (
        "containers are created from Ubuntu 24.04, Debian 12 and Alpine 3.24",
        DEFAULT_STEP_MINUTES,
        containers_are_created,
    ),
    (
        "limits: a third container and a duplicate name are refused",
        DEFAULT_STEP_MINUTES,
        limits_on_create,
    ),
    ("all three containers finish provisioning and run", 25, containers_run),
    (
        "listings: the user sees their two containers and usage, the admin sees all three",
        DEFAULT_STEP_MINUTES,
        listings,
    ),
    (
        "the generated root password is revealed once, to the owner only",
        3,
        initial_password,
    ),
    ("SSH works with the key given at creation", 2, ssh_with_key),
    (
        "the browser console runs commands in the container (Ubuntu, Alpine)",
        3,
        browser_console,
    ),
    (
        "the console refuses another user, anonymous and cross-site connections",
        DEFAULT_STEP_MINUTES,
        console_refusals,
    ),
    ("power actions: stop, start, restart, freeze, unfreeze", 5, power_actions),
    (
        "limits: resizing beyond the vCPU or disk limit is refused; within the limit it applies",
        DEFAULT_STEP_MINUTES,
        resize_limits,
    ),
    ("snapshots: create, limit, restore and delete", 5, snapshots),
    ("the root password can be reset and works over SSH", 3, root_password_reset),
    ("metrics are collected and the activity log is filled", 4, metrics_and_activity),
    (
        "custom domains report that nginx and certbot are missing on this host",
        DEFAULT_STEP_MINUTES,
        domains_unavailable,
    ),
    ("reinstall gives a fresh system", 12, reinstall),
    ("containers are deleted, with their SSH ports", 5, containers_are_deleted),
    (
        "the user signs out; the old session no longer works",
        DEFAULT_STEP_MINUTES,
        user_signs_out,
    ),
    ("the administrator deletes the user", DEFAULT_STEP_MINUTES, admin_deletes_user),
    (
        "reset-admin-password on the command line replaces the password and signs the admin out",
        DEFAULT_STEP_MINUTES,
        cli_reset_admin_password,
    ),
];

/// Ends the run when a step goes over its time limit, after the cleanup: a step cannot be stopped from
/// outside, and the next ones would only fail behind it.
fn watchdog(project: String) -> mpsc::Sender<Option<(&'static str, u64)>> {
    let (tx, rx) = mpsc::channel::<Option<(&'static str, u64)>>();
    std::thread::spawn(move || {
        let mut current: Option<(&'static str, u64, Instant)> = None;
        loop {
            let wait = current.map_or(Duration::from_secs(3600), |(_, _, deadline)| {
                deadline.saturating_duration_since(Instant::now())
            });
            match rx.recv_timeout(wait) {
                Ok(Some((name, minutes))) => current = Some((name, minutes, Instant::now() + Duration::from_secs(minutes * MINUTE))),
                Ok(None) => current = None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some((name, minutes, deadline)) = current
                        && Instant::now() >= deadline
                    {
                        eprintln!("FAILED (timed out after {minutes} min): {name}");
                        cleanup(&project);
                        std::process::exit(1);
                    }
                }
            }
        }
    });
    tx
}

#[test]
#[ignore = "needs a running server and a real LXD (see .github/workflows/e2e.yml)"]
fn boukarou_on_lxd() {
    let env = |name: &str| {
        std::env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| {
            panic!("{name} is not set. Run this test with the same environment as the server (see .github/workflows/e2e.yml).")
        })
    };
    let port = env("PORT");
    let project = env("BOUKAROU_PROJECT");
    let network = env("BOUKAROU_NETWORK");
    let data_dir = PathBuf::from(env("BOUKAROU_DATA_DIR"));
    let base = std::env::var("BOUKAROU_E2E_BASE_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("http://127.0.0.1:{port}"))
        .trim_end_matches('/')
        .to_string();
    let key_dir = std::env::temp_dir().join(format!("boukarou-e2e-key-{}-{}", std::process::id(), rand::random::<u32>()));
    std::fs::create_dir_all(&key_dir).unwrap();

    let _cleanup = Cleanup(project.clone());
    let mut state = State {
        admin: Client::new(&base),
        user: Client::new(&base),
        base,
        project: project.clone(),
        network,
        data_dir,
        key_file: key_dir.join("id_ed25519"),
        admin_password: String::new(),
        user_id: 0,
        c: HashMap::new(),
    };

    let timer = watchdog(project);
    let mut failed = Vec::new();
    for (name, minutes, step) in STEPS {
        eprintln!("--- {name}");
        let _ = timer.send(Some((name, *minutes)));
        let started = Instant::now();
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| step(&mut state)));
        let _ = timer.send(None);
        let took = started.elapsed().as_secs_f64();
        match result {
            Ok(()) => eprintln!("ok ({took:.1} s): {name}"),
            Err(_) => {
                eprintln!("FAILED ({took:.1} s): {name}");
                failed.push(*name);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&key_dir);
    assert!(
        failed.is_empty(),
        "{} of {} steps failed:\n  {}",
        failed.len(),
        STEPS.len(),
        failed.join("\n  ")
    );
}
