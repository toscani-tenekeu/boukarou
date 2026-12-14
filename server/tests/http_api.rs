//! The HTTP API end to end, against the real binary with a throw-away data directory (port of
//! tests/unit/http-api.test.ts). `lxc` is a stand-in that fails every LXD call except `exec`, which it runs
//! locally: enough to drive the browser console (a PTY and a websocket) without LXD. tests/e2e_lxd.rs covers
//! the rest on a real LXD. The steps run in order in one test, as the describe blocks of bun:test did.

mod common;

use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Client, console_run, free_port, totp, wait_for_health};
use regex::Regex;
use serde_json::{Value, json};

struct Server {
    child: Child,
    base: String,
    output: Arc<Mutex<String>>,
    data_dir: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn temp_dir(prefix: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("{prefix}-{}-{}", std::process::id(), rand::random::<u32>()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A stand-in for `lxc`: every LXD call fails, except `exec`, which runs its command locally.
const FAKE_LXC: &str = r#"#!/bin/sh
[ "$1" = exec ] || { echo "Error: fake lxc: no LXD here" >&2; exit 1; }
while [ $# -gt 0 ] && [ "$1" != "--" ]; do shift; done
shift
cd "${TMPDIR:-/tmp}" && exec "$@"
"#;

fn start() -> Server {
    let data_dir = temp_dir("boukarou-http");
    let web_dist = temp_dir("boukarou-dist");
    std::fs::create_dir_all(web_dist.join("assets")).unwrap();
    std::fs::write(web_dist.join("index.html"), "<!doctype html><title>Boukarou test shell</title>").unwrap();
    std::fs::write(web_dist.join("assets/app-123.js"), "console.log(1)").unwrap();
    let fake_lxc = temp_dir("boukarou-fake-lxc").join("lxc");
    std::fs::write(&fake_lxc, FAKE_LXC).unwrap();
    std::fs::set_permissions(&fake_lxc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let port = free_port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_boukarou-server"))
        .env("NODE_ENV", "production")
        .env("PORT", port.to_string())
        .env("HOST", "127.0.0.1")
        .env("BOUKAROU_DATA_DIR", &data_dir)
        .env("BOUKAROU_WEB_DIST", &web_dist)
        .env("BOUKAROU_LXC_BINARY", &fake_lxc)
        .env("BOUKAROU_MANAGE_UFW", "false")
        .env("BOUKAROU_PROJECT", "boukarou-http-test")
        .env("BOUKAROU_NETWORK", "bkhttpbr0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let output = Arc::new(Mutex::new(String::new()));
    let streams = [
        Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>,
        Box::new(child.stderr.take().unwrap()),
    ];
    // Built at once, so the process is killed and reaped whatever happens next.
    let server = Server {
        child,
        base: format!("http://127.0.0.1:{port}"),
        output: output.clone(),
        data_dir,
    };
    for stream in streams {
        let output = output.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let mut o = output.lock().unwrap();
                o.push_str(&line);
                o.push('\n');
            }
        });
    }
    if let Err(e) = wait_for_health(&server.base, Duration::from_secs(60)) {
        panic!("{e}\n{}", output.lock().unwrap());
    }
    server
}

#[test]
fn the_http_api() {
    let server = start();
    let base = server.base.clone();
    let admin_password = std::fs::read_to_string(server.data_dir.join("initial-admin-password"))
        .unwrap()
        .trim()
        .to_string();
    let mut admin = Client::new(&base);

    // ---- server start
    let r = Client::new(&base).get("/api/health");
    assert_eq!(r.status, 200);
    assert_eq!(r.data, json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }));
    assert_eq!(r.header("content-type"), Some("application/json;charset=utf-8"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(admin_password.len(), 20);
    {
        let out = server.output.lock().unwrap();
        assert!(out.contains("Administrator account \"admin\" created"), "{out}");
        assert!(!out.contains(&admin_password));
        assert!(out.contains("LXD is not ready"));
    }

    // ---- sign-in
    let mut c = Client::new(&base);
    let r = c.post("/api/auth/login", json!({ "username": "admin", "password": "wrong-password" }));
    assert_eq!(r.status, 401);
    assert_eq!(r.data["code"], "bad_credentials");
    assert_eq!(c.cookie, "");
    assert_eq!(
        c.post("/api/auth/login", json!({ "username": "nobody", "password": "whatever-123" }))
            .status,
        401
    );

    let r = admin.login("Admin", &admin_password);
    assert_eq!(r.data["user"]["username"], "admin");
    assert_eq!(r.data["user"]["role"], "admin");
    assert_eq!(r.data["user"]["mustChangePassword"], false);
    let cookie = r.header("set-cookie").unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax") && !cookie.contains("Secure"));
    assert_eq!(admin.get("/api/auth/me").data["user"]["username"], "admin");

    let r = admin.request(
        "POST",
        "/api/admin/users",
        Some(r#"{"username":"csrf-user"}"#),
        &[("x-boukarou", "0")],
    );
    assert_eq!((r.status, r.data["code"].as_str()), (403, Some("csrf")));

    let mut anon = Client::new(&base);
    for path in ["/api/overview", "/api/images", "/api/admin/users"] {
        assert_eq!(anon.get(path).status, 401, "{path}");
    }
    assert_eq!(anon.get("/api/auth/me").data["user"], Value::Null);

    let r = admin.post(
        "/api/account/password",
        json!({ "current": admin_password, "password": "another-password-1" }),
    );
    assert_eq!((r.status, r.data["code"].as_str()), (403, Some("admin_cli_only")));

    let mut fr = Client::with_lang(&base, "fr");
    let r = fr.post("/api/auth/login", json!({ "username": "admin", "password": "nope-nope-nope" }));
    assert_eq!(r.data["error"], "Nom d’utilisateur ou mot de passe incorrect.");

    assert_eq!(
        admin.request("POST", "/api/admin/users", Some("{not json"), &[]).data["code"],
        "bad_json"
    );
    let big = admin.post("/api/admin/users", json!({ "username": "big", "note": "x".repeat(70 * 1024) }));
    assert_eq!(big.status, 413);

    // ---- users and limits (admin console)
    let user_password = "first-password-123";
    let r = admin.post(
        "/api/admin/users",
        json!({
            "username": "alice",
            "password": user_password,
            "limits": { "max_instances": 2, "max_cpu": 2, "max_memory_mb": 1024, "max_disk_gb": 10, "max_snapshots": 1, "traffic_gb": 50, "max_domains": 0 },
            "note": "test account",
        }),
    );
    assert_eq!(r.status, 201, "{}", r.text);
    let user_id = r.data["user"]["id"].as_i64().unwrap();
    assert_eq!(r.data["password"], user_password);
    let u = &r.data["user"];
    assert_eq!(
        (u["username"].as_str(), u["role"].as_str(), u["note"].as_str()),
        (Some("alice"), Some("user"), Some("test account"))
    );
    assert_eq!(u["mustChangePassword"], true);
    assert_eq!(
        u["limits"],
        json!({ "max_instances": 2, "max_cpu": 2, "max_memory_mb": 1024, "max_disk_gb": 10, "max_snapshots": 1, "traffic_gb": 50, "max_domains": 0 })
    );
    assert_eq!(
        u["usage"],
        json!({ "instances": 0, "cpu": 0, "memoryMb": 0, "diskGb": 0, "domains": 0 })
    );

    assert_eq!(
        admin.post("/api/admin/users", json!({ "username": "Al" })).data["code"],
        "bad_username"
    );
    assert_eq!(admin.post("/api/admin/users", json!({ "username": "alice" })).status, 409);
    assert_eq!(
        admin
            .post("/api/admin/users", json!({ "username": "bob", "password": "short" }))
            .data["code"],
        "weak_password"
    );
    assert_eq!(
        admin
            .post("/api/admin/users", json!({ "username": "bob", "limits": { "max_cpu": -1 } }))
            .data["code"],
        "bad_limit"
    );
    assert_eq!(
        admin
            .post("/api/admin/users", json!({ "username": "bob", "limits": { "max_cpu": 1.5 } }))
            .data["code"],
        "bad_limit"
    );

    let r = admin.post("/api/admin/users", json!({ "username": "generated", "mustChange": false }));
    assert_eq!(r.status, 201);
    assert!(
        Regex::new("^[a-km-zA-HJ-NP-Z2-9]{16}$")
            .unwrap()
            .is_match(r.data["password"].as_str().unwrap())
    );
    assert_eq!(r.data["user"]["mustChangePassword"], false);
    let generated_id = r.data["user"]["id"].as_i64().unwrap();

    let mut alice = Client::new(&base);
    assert_eq!(alice.login("alice", user_password).data["user"]["mustChangePassword"], true);
    let blocked = alice.get("/api/overview");
    assert_eq!((blocked.status, blocked.data["code"].as_str()), (403, Some("must_change_password")));
    let pw = |current: &str, password: &str| json!({ "current": current, "password": password });
    assert_eq!(
        alice.post("/api/account/password", pw("wrong-current", "second-password-123")).data["code"],
        "bad_current"
    );
    assert_eq!(
        alice.post("/api/account/password", pw(user_password, "short")).data["code"],
        "weak_password"
    );
    assert_eq!(
        alice.post("/api/account/password", pw(user_password, "second-password-123")).status,
        200
    );
    let overview = alice.get("/api/overview");
    assert_eq!(overview.status, 200, "{}", overview.text);
    assert_eq!(overview.data["limits"]["max_instances"], 2);
    assert_eq!(overview.data["limits"]["max_cpu"], 2);
    assert_eq!(overview.data["instances"], json!([]));
    assert!(overview.data["host"]["cpus"].as_u64().unwrap() >= 1);

    let mut alice = Client::new(&base);
    alice.login("alice", "second-password-123");
    for path in [
        "/api/admin/overview",
        "/api/admin/users",
        "/api/admin/settings",
        "/api/admin/events",
    ] {
        assert_eq!(alice.get(path).status, 404, "{path}");
    }
    assert_eq!(
        alice
            .patch(&format!("/api/admin/users/{user_id}"), json!({ "limits": { "max_instances": 99 } }))
            .status,
        404
    );
    assert_eq!(
        alice.get("/api/instances/00000000-0000-0000-0000-000000000000").data["code"],
        "not_found"
    );

    // A user over the instance limit is refused before anything is built.
    admin.patch(&format!("/api/admin/users/{user_id}"), json!({ "limits": { "max_instances": 0 } }));
    let mut alice = Client::new(&base);
    alice.login("alice", "second-password-123");
    let r = alice.post(
        "/api/instances",
        json!({ "name": "over-limit", "imageId": "debian-12", "cpu": 1, "memoryMb": 256, "diskGb": 2 }),
    );
    assert_eq!((r.status, r.data["code"].as_str()), (403, Some("quota")), "{}", r.text);
    assert_eq!(r.data["error"], "This exceeds your instance limit (0 used of 0).");
    let r = alice.post(
        "/api/instances",
        json!({ "name": "Bad Name", "imageId": "debian-12", "cpu": 1, "memoryMb": 256, "diskGb": 2 }),
    );
    assert_eq!(r.data["code"], "bad_name");
    assert!(alice.get("/api/overview").data["instances"].as_array().unwrap().is_empty());

    let r = admin.patch(
        &format!("/api/admin/users/{user_id}"),
        json!({ "limits": { "max_instances": 3, "max_cpu": null } }),
    );
    assert_eq!(r.data["user"]["limits"]["max_instances"], 3);
    assert_eq!(r.data["user"]["limits"]["max_cpu"], Value::Null);
    assert_eq!(r.data["user"]["limits"]["max_memory_mb"], 1024);
    let admin_id = admin.get("/api/auth/me").data["user"]["id"].as_i64().unwrap();
    assert_eq!(
        admin
            .patch(&format!("/api/admin/users/{admin_id}"), json!({ "limits": { "max_cpu": 1 } }))
            .data["code"],
        "admin_fixed"
    );
    assert_eq!(
        admin
            .patch(&format!("/api/admin/users/{admin_id}"), json!({ "disabled": true }))
            .data["code"],
        "admin_fixed"
    );
    assert_eq!(
        admin
            .del(&format!("/api/admin/users/{admin_id}"), json!({ "confirm": "admin" }))
            .data["code"],
        "admin_fixed"
    );

    let mut alice = Client::new(&base);
    alice.login("alice", "second-password-123");
    admin.patch(&format!("/api/admin/users/{user_id}"), json!({ "disabled": true }));
    assert_eq!(alice.get("/api/overview").status, 401);
    let r = Client::new(&base).post("/api/auth/login", json!({ "username": "alice", "password": "second-password-123" }));
    assert_eq!((r.status, r.data["code"].as_str()), (403, Some("disabled")));
    admin.patch(&format!("/api/admin/users/{user_id}"), json!({ "disabled": false }));

    let mut alice = Client::new(&base);
    alice.login("alice", "second-password-123");
    let r = admin.post(&format!("/api/admin/users/{user_id}/reset-password"), json!({}));
    let reset = r.data["password"].as_str().unwrap().to_string();
    assert_eq!(reset.len(), 16);
    assert_eq!(alice.get("/api/overview").status, 401);
    assert_eq!(Client::new(&base).login("alice", &reset).data["user"]["mustChangePassword"], true);

    let mut c = Client::new(&base);
    let p = admin
        .post(&format!("/api/admin/users/{generated_id}/reset-password"), json!({}))
        .data["password"]
        .as_str()
        .unwrap()
        .to_string();
    c.login("generated", &p);
    let stolen = c.cookie.clone();
    assert_eq!(c.post("/api/auth/logout", json!({})).status, 200);
    assert_eq!(c.cookie, "");
    let mut replay = Client::new(&base);
    replay.cookie = stolen;
    assert_eq!(replay.get("/api/auth/me").data["user"], Value::Null);

    assert_eq!(
        admin.del(&format!("/api/admin/users/{user_id}"), json!({ "confirm": "nope" })).data["code"],
        "confirm"
    );
    assert_eq!(
        admin
            .del(&format!("/api/admin/users/{user_id}"), json!({ "confirm": "alice" }))
            .status,
        200
    );
    assert_eq!(admin.get(&format!("/api/admin/users/{user_id}")).status, 404);
    assert_eq!(admin.get("/api/admin/users/abc").status, 404);

    let events = admin.get("/api/admin/events").data["events"].clone();
    let actions: Vec<&str> = events.as_array().unwrap().iter().filter_map(|e| e["action"].as_str()).collect();
    for a in [
        "admin.created",
        "auth.login",
        "user.create",
        "user.update",
        "user.reset_password",
        "user.delete",
    ] {
        assert!(actions.contains(&a), "{a}");
    }
    let first = &events[0];
    assert_eq!(
        first.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["id", "at", "level", "action", "message", "actor", "instanceId", "user"]
    );
    let before = first["id"].as_i64().unwrap();
    let older = admin.get(&format!("/api/admin/events?before={before}")).data["events"].clone();
    assert!(older.as_array().unwrap().iter().all(|e| e["id"].as_i64().unwrap() < before));

    // ---- two-factor sign-in
    let created = admin.post(
        "/api/admin/users",
        json!({ "username": "totp-user", "password": "totp-password-123", "mustChange": false }),
    );
    assert_eq!(created.status, 201);
    let mut u = Client::new(&base);
    u.login("totp-user", "totp-password-123");
    let setup = u.post("/api/account/2fa/setup", json!({}));
    let secret = setup.data["secret"].as_str().unwrap().to_string();
    assert!(setup.data["uri"].as_str().unwrap().starts_with("otpauth://totp/Boukarou%20("));
    assert_eq!(
        u.post("/api/account/2fa/enable", json!({ "code": "000000" })).data["code"],
        "bad_code"
    );
    assert_eq!(u.post("/api/account/2fa/enable", json!({ "code": totp(&secret) })).status, 200);
    assert_eq!(u.post("/api/account/2fa/setup", json!({})).data["code"], "already");

    let mut next = Client::new(&base);
    let step1 = next.post(
        "/api/auth/login",
        json!({ "username": "totp-user", "password": "totp-password-123" }),
    );
    assert_eq!(step1.data["twoFactor"], true);
    assert_eq!(next.cookie, "");
    let ticket = step1.data["ticket"].as_str().unwrap().to_string();
    assert_eq!(
        next.post("/api/auth/2fa", json!({ "ticket": ticket, "code": "000000" })).status,
        401
    );
    let step2 = next.post("/api/auth/2fa", json!({ "ticket": ticket, "code": totp(&secret) }));
    assert_eq!(step2.status, 200);
    assert_eq!(next.get("/api/auth/me").data["user"]["totpEnabled"], true);
    assert_eq!(
        next.post("/api/auth/2fa", json!({ "ticket": ticket, "code": totp(&secret) })).data["code"],
        "ticket_expired"
    );

    // ---- settings
    let s = admin.get("/api/admin/settings").data;
    assert_eq!(s["settings"]["ssh_port_start"], "2200");
    assert!(s["images"].as_array().unwrap().len() > 10, "{}", s["images"]);
    let put = |admin: &mut Client, body: Value| admin.send("PUT", "/api/admin/settings", body);
    assert_eq!(put(&mut admin, json!({ "ssh_port_start": "80" })).data["code"], "bad_ports");
    assert_eq!(put(&mut admin, json!({ "public_host": "not a host!" })).data["code"], "bad_host");
    assert_eq!(put(&mut admin, json!({ "acme_email": "nope" })).data["code"], "bad_email");
    assert_eq!(put(&mut admin, json!({ "default_max_cpu": "-2" })).data["code"], "bad_limit");
    assert_eq!(
        put(&mut admin, json!({ "default_max_cpu": "-2" })).data["error"],
        "Invalid default for max_cpu."
    );
    assert_eq!(put(&mut admin, json!({ "disabled_images": "{" })).data["code"], "bad_images");
    let disabled = json!(["arch", "not-an-image"]).to_string();
    let ok = put(
        &mut admin,
        json!({ "public_host": " 198.51.100.4 ", "default_max_cpu": 2, "disabled_images": disabled }),
    );
    assert_eq!(ok.status, 200, "{}", ok.text);
    assert_eq!(ok.data["settings"]["public_host"], "198.51.100.4");
    assert_eq!(ok.data["settings"]["default_max_cpu"], "2");
    assert_eq!(ok.data["settings"]["disabled_images"], r#"["arch"]"#);
    let ok = put(&mut admin, json!({ "default_max_cpu": "2" }));
    assert_eq!((ok.status, ok.data["settings"]["default_max_cpu"].as_str()), (200, Some("2")));

    // New users get the default limits; turned-off images are hidden.
    let r = admin.post(
        "/api/admin/users",
        json!({ "username": "defaults", "password": "defaults-password-1", "mustChange": false }),
    );
    assert_eq!(r.data["user"]["limits"]["max_cpu"], 2);
    let mut u = Client::new(&base);
    u.login("defaults", "defaults-password-1");
    let images = u.get("/api/images").data["images"].clone();
    let ids: Vec<&str> = images.as_array().unwrap().iter().filter_map(|i| i["id"].as_str()).collect();
    assert!(ids.contains(&"ubuntu-24.04"), "{ids:?}");
    assert!(!ids.contains(&"arch"), "{ids:?}");

    let r = admin.get("/api/admin/overview");
    assert_eq!(r.status, 200, "{}", r.text);
    assert_eq!(r.data["runtime"]["ok"], false);
    assert_eq!(r.data["project"], "boukarou-http-test");
    assert_eq!(r.data["network"], "bkhttpbr0");
    assert_eq!(r.data["pool"], Value::Null);
    assert!(r.data["counts"]["users"].as_i64().unwrap() >= 3);
    assert_eq!(r.data["counts"]["total"], 0);
    assert_eq!(r.data["counts"]["running"], Value::Null);
    assert_eq!(r.data["traffic"], json!({ "rx": 0, "tx": 0 }));
    assert_eq!(r.data["settings"]["publicHost"], "198.51.100.4");
    assert_eq!(r.data["host"]["load"].as_array().unwrap().len(), 3);

    // ---- web interface files
    let page = Client::new(&base).raw("GET", "/admin/users", &[], None);
    assert_eq!(page.status, 200);
    assert!(page.text.contains("Boukarou test shell"));
    assert_eq!(page.header("cache-control"), Some("no-cache"));
    assert_eq!(page.header("content-type"), Some("text/html;charset=utf-8"));
    assert_eq!(page.header("x-frame-options"), Some("DENY"));
    assert!(page.header("content-security-policy").unwrap().contains("frame-ancestors 'none'"));
    let asset = Client::new(&base).raw("GET", "/assets/app-123.js", &[], None);
    assert_eq!(asset.text, "console.log(1)");
    assert!(asset.header("cache-control").unwrap().contains("immutable"));
    for path in [
        "/%2e%2e/%2e%2e/%2e%2e/etc/passwd",
        "/..%2f..%2f..%2fetc%2fpasswd",
        "/assets/%2e%2e/%2e%2e/package.json",
        "/assets/..%2f..%2fCargo.toml",
    ] {
        let text = Client::new(&base).raw("GET", path, &[], None).text;
        assert!(!text.contains("root:"), "{path}");
        assert!(!text.contains("\"name\": \"boukarou\""), "{path}");
        assert!(text.contains("Boukarou test shell"), "{path}");
    }
    assert_eq!(admin.get("/api/nope").status, 404);
    assert_eq!(admin.get("/api/nope").data, json!({ "error": "Not found.", "code": "not_found" }));
    assert_eq!(Client::new(&base).raw("POST", "/", &[], Some("")).status, 404);

    let id = "00000000-0000-0000-0000-000000000000";
    let term = format!("/api/instances/{id}/terminal");
    assert_eq!(Client::new(&base).raw("GET", &term, &[], None).status, 401);
    let cookie = admin.cookie.clone();
    let cross = Client::new(&base).raw("GET", &term, &[("origin", "https://evil.example"), ("cookie", &cookie)], None);
    assert_eq!(cross.status, 403);
    assert_eq!(Client::new(&base).raw("GET", &term, &[("cookie", &cookie)], None).status, 404);

    // ---- browser console
    // A container row as if it had been created; the fake lxc runs the shell locally.
    let id = uuid::Uuid::new_v4().to_string();
    {
        let db = rusqlite::Connection::open(server.data_dir.join("panel.db")).unwrap();
        db.busy_timeout(Duration::from_secs(10)).unwrap();
        db.execute(
            "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,created_at,updated_at) VALUES(?,?,'console-test','debian-12',1,256,2,'running',0,0)",
            rusqlite::params![id, admin_id],
        )
        .unwrap();
    }
    let until = Regex::new(r"console-42[\s\S]*/dev/pts/").unwrap();
    let out = console_run(
        &base,
        &admin.cookie,
        &id,
        "echo console-$((6*7)); tty",
        &until,
        Duration::from_secs(20),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(out.contains("console-42"), "{out}");
    let events = admin.get(&format!("/api/instances/{id}/events")).data["events"].clone();
    let actions: Vec<&str> = events.as_array().unwrap().iter().filter_map(|e| e["action"].as_str()).collect();
    assert!(actions.contains(&"terminal.open"), "{actions:?}");
}
