//! Custom domains: an nginx reverse proxy on the host, with a Let's Encrypt certificate (webroot).
use crate::config::config;
use crate::db::{self, DomainRow, Event, InstanceRow, UserRow, get_setting, log_event, now};
use crate::error::{ApiResult, HttpError};
use crate::instances::Fail;
use crate::lxd::{self, js};
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const PREFIX: &str = "boukarou-domain-";

/// A Node-style message for a file system error: "ENOENT: no such file or directory, open '/x'".
fn fs_error(e: &std::io::Error, syscall: &str, path: &Path) -> String {
    let (code, text) = match e.raw_os_error() {
        Some(libc::ENOENT) => ("ENOENT", "no such file or directory"),
        Some(libc::EACCES) => ("EACCES", "permission denied"),
        Some(libc::EPERM) => ("EPERM", "operation not permitted"),
        Some(libc::EEXIST) => ("EEXIST", "file already exists"),
        Some(libc::ENOTDIR) => ("ENOTDIR", "not a directory"),
        Some(libc::EISDIR) => ("EISDIR", "illegal operation on a directory"),
        Some(libc::EROFS) => ("EROFS", "read-only file system"),
        Some(libc::ENOSPC) => ("ENOSPC", "no space left on device"),
        _ => return e.to_string(),
    };
    format!("{code}: {text}, {syscall} '{}'", path.display())
}

async fn command(bin: &str, args: &[&str], timeout_ms: u64) -> Result<String, Fail> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.args(args);
    let (stdout, stderr, status) = lxd::spawn_collect(cmd, Duration::from_millis(timeout_ms), None, true)
        .await
        .map_err(|e| {
            Fail::Other(if e.kind() == std::io::ErrorKind::NotFound {
                format!("Executable not found in $PATH: \"{bin}\"")
            } else {
                e.to_string()
            })
        })?;
    if !status.success() {
        let text = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("exit {}", lxd::exit_code(status))
        };
        return Err(Fail::Other(js::tail(text.trim(), 1500)));
    }
    Ok(stdout)
}

async fn exists(p: &str) -> bool {
    tokio::fs::metadata(p).await.is_ok()
}

async fn binaries() -> (Option<&'static str>, Option<&'static str>) {
    let nginx = if exists("/usr/sbin/nginx").await {
        Some("/usr/sbin/nginx")
    } else {
        None
    };
    let mut certbot = None;
    for c in ["/snap/bin/certbot", "/usr/bin/certbot"] {
        if exists(c).await {
            certbot = Some(c);
            break;
        }
    }
    (nginx, certbot)
}

async fn availability() -> Result<(), &'static str> {
    let (nginx, certbot) = binaries().await;
    if nginx.is_none() || certbot.is_none() {
        return Err("nginx and certbot are not installed on the host.");
    }
    if get_setting("public_host").is_empty() {
        return Err("The administrator has not set the server's public address yet.");
    }
    Ok(())
}

/// { available, reason }
pub async fn domains_available() -> Value {
    match availability().await {
        Ok(()) => json!({ "available": true, "reason": null }),
        Err(reason) => json!({ "available": false, "reason": reason }),
    }
}

/// `domainToASCII`: the WHATWG URL host parser; "" for anything that is not a valid host.
fn domain_to_ascii(s: &str) -> String {
    url::Host::parse(s).map(|h| h.to_string()).unwrap_or_default()
}

fn domain_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^([a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9-]{1,62}$").expect("valid regex"))
}

/// A domain name in lower-case ASCII (punycode), or a 400.
pub fn normalize_domain(value: Option<&Value>) -> ApiResult<String> {
    let raw = js::string_or(value, "").trim().to_lowercase();
    let raw = raw.strip_suffix('.').unwrap_or(&raw);
    let ascii = domain_to_ascii(raw);
    // The TS pattern starts with (?=.{1,253}$), which the length checks here already cover.
    if ascii.is_empty() || ascii.chars().count() > 253 || !domain_re().is_match(&ascii) {
        return Err(HttpError::new(
            400,
            "Enter a valid domain name, for example app.example.com.",
            "bad_domain",
        ));
    }
    Ok(ascii)
}

/// `dns.resolve4`: A records straight from the DNS servers in /etc/resolv.conf (no hosts file, no search list).
async fn resolve4(name: &str) -> Vec<String> {
    use hickory_resolver::proto::rr::RData;
    let Ok(builder) = hickory_resolver::TokioResolver::builder_tokio() else {
        return vec![];
    };
    let Ok(resolver) = builder.build() else { return vec![] };
    let fqdn = if name.ends_with('.') {
        name.to_string()
    } else {
        format!("{name}.")
    };
    match resolver.ipv4_lookup(fqdn.as_str()).await {
        Ok(lookup) => lookup
            .answers()
            .iter()
            .filter_map(|r| match &r.data {
                RData::A(a) => Some(a.0.to_string()),
                _ => None,
            })
            .collect(),
        Err(_) => vec![],
    }
}

async fn public_ipv4() -> ApiResult<String> {
    let host = get_setting("public_host");
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return Ok(host);
    }
    resolve4(&host)
        .await
        .into_iter()
        .next()
        .ok_or_else(|| HttpError::new(503, "The server's public IPv4 address is not known.", "no_public_ip"))
}

struct Paths {
    available: String,
    enabled: String,
    cert: String,
}

fn paths(id: &str) -> Paths {
    let c = config();
    Paths {
        available: format!("{}/{PREFIX}{id}.conf", c.nginx_sites_available.display()),
        enabled: format!("{}/{PREFIX}{id}.conf", c.nginx_sites_enabled.display()),
        cert: format!("{PREFIX}{id}"),
    }
}

fn location(ip: &str, port: i64) -> String {
    let proto = if port == 443 { "https" } else { "http" };
    let tls = if proto == "https" {
        "\n    proxy_ssl_server_name on;\n    proxy_ssl_verify off;"
    } else {
        ""
    };
    format!(
        "  location / {{
    proxy_pass {proto}://{ip}:{port};
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection \"upgrade\";
    proxy_read_timeout 3600s;
    proxy_request_buffering off;
    proxy_buffering off;{tls}
  }}"
    )
}

fn acme() -> String {
    format!(
        "  location ^~ /.well-known/acme-challenge/ {{
    root {};
    default_type text/plain;
  }}",
        config().acme_root.display()
    )
}

fn http_conf(domain: &str, ip: &str, port: i64) -> String {
    format!(
        "server {{
  listen 80;
  listen [::]:80;
  server_name {domain};
  client_max_body_size 0;
{}
{}
}}
",
        acme(),
        location(ip, port)
    )
}

fn tls_conf(domain: &str, ip: &str, port: i64, cert: &str) -> String {
    format!(
        "server {{
  listen 80;
  listen [::]:80;
  server_name {domain};
{}
  location / {{ return 301 https://$host$request_uri; }}
}}
server {{
  listen 443 ssl;
  listen [::]:443 ssl;
  http2 on;
  server_name {domain};
  client_max_body_size 0;
  ssl_certificate /etc/letsencrypt/live/{cert}/fullchain.pem;
  ssl_certificate_key /etc/letsencrypt/live/{cert}/privkey.pem;
  ssl_protocols TLSv1.2 TLSv1.3;
{}
}}
",
        acme(),
        location(ip, port)
    )
}

async fn write(path: &str, content: &str) -> Result<(), Fail> {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = format!("{path}.tmp-{}", std::process::id());
    let (tmp2, content) = (tmp.clone(), content.to_string());
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&tmp2)?;
        f.write_all(content.as_bytes())
    })
    .await
    .map_err(|e| Fail::Other(e.to_string()))?
    .map_err(|e| Fail::Other(fs_error(&e, "open", Path::new(&tmp))))?;
    tokio::fs::rename(&tmp, path)
        .await
        .map_err(|e| Fail::Other(fs_error(&e, "rename", Path::new(&tmp))))?;
    Ok(())
}

async fn reload(nginx: &str) -> Result<(), Fail> {
    command(nginx, &["-t"], 30_000).await?;
    command("systemctl", &["reload", "nginx"], 30_000).await?;
    Ok(())
}

fn server_name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\bserver_name\s+([^;]+);").expect("valid regex"))
}

/// Refuses a name that another nginx site on the host already serves.
async fn assert_name_free(domain: &str, own_file: &str) -> Result<(), Fail> {
    let dir = config().nginx_sites_enabled.clone();
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else {
        return Ok(());
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let full = format!("{}/{}", dir.display(), entry.file_name().to_string_lossy());
        if full == own_file {
            continue;
        }
        let content = tokio::fs::read(&full)
            .await
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        for m in server_name_re().captures_iter(&content) {
            if m[1].split_whitespace().any(|n| n == domain) {
                return Err(HttpError::new(409, format!("{domain} is already served by this host."), "domain_taken").into());
            }
        }
    }
    Ok(())
}

// nginx changes happen one at a time.
fn serial() -> &'static Arc<tokio::sync::Mutex<()>> {
    static S: OnceLock<Arc<tokio::sync::Mutex<()>>> = OnceLock::new();
    S.get_or_init(|| Arc::new(tokio::sync::Mutex::new(())))
}

pub fn public_domain(d: &DomainRow) -> Value {
    json!({
        "id": d.id,
        "domain": d.domain,
        "targetPort": d.target_port,
        "status": d.status,
        "error": d.error,
        "createdAt": d.created_at,
    })
}

fn domain_rows(sql: &str, instance_id: &str) -> Vec<DomainRow> {
    db::with(|c| {
        let mut st = c.prepare(sql)?;
        st.query_map([instance_id], DomainRow::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()
    })
    .unwrap_or_default()
}

/// The domains of a container, in their public shape, oldest first.
pub fn list_domains(instance_id: &str) -> Value {
    Value::Array(
        domain_rows("SELECT * FROM domains WHERE instance_id = ? ORDER BY created_at", instance_id)
            .iter()
            .map(public_domain)
            .collect(),
    )
}

/// Attaches a domain; the nginx site and certificate are made in the background. Returns the new id.
pub async fn add_domain(instance: &InstanceRow, owner: &UserRow, body: &Map<String, Value>, actor: &UserRow) -> ApiResult<String> {
    if let Err(reason) = availability().await {
        return Err(HttpError::new(503, reason, "domains_unavailable"));
    }
    let name = normalize_domain(body.get("domain"))?;
    if config().reserved_domains.contains(&name) {
        return Err(HttpError::new(409, format!("{name} is reserved."), "domain_reserved"));
    }
    let port = match body.get("targetPort") {
        Some(v) if js::truthy(v) => js::number(Some(v)),
        _ => 80.0,
    };
    if !js::is_integer(port) || !(1.0..=65535.0).contains(&port) {
        return Err(HttpError::new(400, "Port must be between 1 and 65535.", "bad_port"));
    }
    let port = port as i64;
    let Some(ipv4) = instance.ipv4.clone().filter(|ip| !ip.is_empty()) else {
        return Err(HttpError::new(409, "The container has no private address yet.", "no_ip"));
    };
    if owner.role != "admin"
        && let Some(max) = owner.max_domains
    {
        let count: i64 = db::with(|c| c.query_row("SELECT COUNT(*) AS n FROM domains WHERE user_id = ?", [owner.id], |r| r.get(0)))?;
        if count >= max {
            return Err(HttpError::new(403, format!("Your account allows {max} domain(s)."), "quota"));
        }
    }
    if db::with(|c| {
        c.query_row("SELECT 1 FROM domains WHERE domain = ?", [&name], |_| Ok(()))
            .optional()
    })?
    .is_some()
    {
        return Err(HttpError::new(409, format!("{name} is already attached."), "domain_taken"));
    }
    let ip = public_ipv4().await?;
    if !resolve4(&name).await.contains(&ip) {
        return Err(HttpError::new(
            400,
            format!("Create an A record for {name} pointing to {ip}, wait for it to propagate, then try again."),
            "dns",
        ));
    }

    let mut bytes = [0u8; 8];
    rand::fill(&mut bytes);
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    db::with(|c| {
        c.execute(
            "INSERT INTO domains(id, instance_id, user_id, domain, target_port, status, created_at) VALUES(?,?,?,?,?,'provisioning',?)",
            params![id, instance.id, instance.user_id, name, port, now()],
        )
    })?;
    log_event(Event {
        user_id: Some(instance.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&instance.id),
        action: "domain.add",
        message: Some(name.clone()),
        ..Default::default()
    });

    let (job_id, instance) = (id.clone(), instance.clone());
    let lock = serial().clone().lock_owned();
    tokio::spawn(async move {
        let _turn = lock.await;
        provision(&job_id, &instance, &name, &ipv4, port).await;
    });
    Ok(id)
}

async fn provision(id: &str, instance: &InstanceRow, name: &str, ip: &str, port: i64) {
    let p = paths(id);
    let (nginx, certbot) = binaries().await;
    let result: Result<(), Fail> = async {
        let challenge = config().acme_root.join(".well-known/acme-challenge");
        tokio::fs::create_dir_all(&challenge)
            .await
            .map_err(|e| Fail::Other(fs_error(&e, "mkdir", &challenge)))?;
        assert_name_free(name, &p.enabled).await?;
        write(&p.available, &http_conf(name, ip, port)).await?;
        if let Err(e) = tokio::fs::symlink(&p.available, &p.enabled).await
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(Fail::Other(format!(
                "{} -> '{}'",
                fs_error(&e, "symlink", Path::new(&p.available)),
                p.enabled
            )));
        }
        let nginx = nginx.ok_or_else(|| Fail::Other("nginx and certbot are not installed on the host.".into()))?;
        let certbot = certbot.ok_or_else(|| Fail::Other("nginx and certbot are not installed on the host.".into()))?;
        reload(nginx).await?;
        let email = get_setting("acme_email");
        let acme_root = config().acme_root.to_string_lossy().into_owned();
        let mut args = vec![
            "certonly",
            "--webroot",
            "--webroot-path",
            &acme_root,
            "-d",
            name,
            "--cert-name",
            &p.cert,
            "--non-interactive",
            "--agree-tos",
        ];
        if email.is_empty() {
            args.push("--register-unsafely-without-email");
        } else {
            args.extend(["--email", &email]);
        }
        args.extend(["--keep-until-expiring", "--deploy-hook", "systemctl reload nginx"]);
        command(certbot, &args, 240_000).await?;
        write(&p.available, &tls_conf(name, ip, port, &p.cert)).await?;
        reload(nginx).await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            let _ = db::with(|c| c.execute("UPDATE domains SET status='active', error=NULL WHERE id=?", [id]));
            log_event(Event {
                user_id: Some(instance.user_id),
                instance_id: Some(&instance.id),
                action: "domain.active",
                message: Some(name.to_string()),
                ..Default::default()
            });
        }
        Err(error) => {
            let message = error.message();
            let _ = tokio::fs::remove_file(&p.enabled).await;
            let _ = tokio::fs::remove_file(&p.available).await;
            if let Some(nginx) = nginx {
                let _ = reload(nginx).await;
            }
            let _ = db::with(|c| {
                c.execute(
                    "UPDATE domains SET status='failed', error=? WHERE id=?",
                    params![js::head(&message, 1000), id],
                )
            });
            log_event(Event {
                user_id: Some(instance.user_id),
                instance_id: Some(&instance.id),
                level: "error",
                action: "domain.failed",
                message: Some(format!("{name}: {}", js::head(&message, 300))),
                ..Default::default()
            });
        }
    }
}

/// Removes the nginx site and the certificate of a domain, then its row.
pub async fn remove_domain(domain: &DomainRow, actor: Option<&UserRow>) -> ApiResult<()> {
    db::with(|c| c.execute("UPDATE domains SET status='deleting' WHERE id=?", [&domain.id]))?;
    {
        let _turn = serial().lock().await;
        let p = paths(&domain.id);
        let (nginx, certbot) = binaries().await;
        let _ = tokio::fs::remove_file(&p.enabled).await;
        let _ = tokio::fs::remove_file(&p.available).await;
        if let Some(nginx) = nginx {
            let _ = reload(nginx).await;
        }
        if let Some(certbot) = certbot {
            let _ = command(certbot, &["delete", "--cert-name", &p.cert, "--non-interactive"], 60_000).await;
        }
    }
    db::with(|c| c.execute("DELETE FROM domains WHERE id=?", [&domain.id]))?;
    log_event(Event {
        user_id: Some(domain.user_id),
        actor_id: actor.map(|a| a.id),
        instance_id: Some(&domain.instance_id),
        action: "domain.remove",
        message: Some(domain.domain.clone()),
        ..Default::default()
    });
    Ok(())
}

/// Removes every domain of a container (called when the container is deleted).
pub async fn remove_instance_domains(instance_id: &str) {
    for d in domain_rows("SELECT * FROM domains WHERE instance_id = ?", instance_id) {
        let _ = remove_domain(&d, None).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_are_normalised_to_lower_case_ascii() {
        assert_eq!(normalize_domain(Some(&json!(" App.Example.COM. "))).unwrap(), "app.example.com");
        assert_eq!(
            normalize_domain(Some(&json!("café.example.com"))).unwrap(),
            "xn--caf-dma.example.com"
        );
    }

    #[test]
    fn invalid_domains_are_refused() {
        let long = format!("{}.com", "a".repeat(64));
        for bad in [
            "",
            "localhost",
            "example",
            "-a.example.com",
            "a..example.com",
            "a_b.example.com",
            "example.123",
            "1.2.3.4",
            "a b.com",
            &long,
        ] {
            let e = normalize_domain(Some(&json!(bad))).unwrap_err();
            assert_eq!((e.status, e.code.as_str()), (400, "bad_domain"), "{bad}");
        }
        assert_eq!(normalize_domain(None).unwrap_err().code, "bad_domain");
    }

    #[test]
    fn nginx_sites_match_the_typescript_templates() {
        let _g = crate::instances::tests::db_lock();
        let acme_root = config().acme_root.display().to_string();
        let http = http_conf("app.example.com", "10.0.0.5", 8080);
        assert!(http.starts_with("server {\n  listen 80;\n  listen [::]:80;\n  server_name app.example.com;\n  client_max_body_size 0;\n"));
        assert!(http.contains(&format!("  location ^~ /.well-known/acme-challenge/ {{\n    root {acme_root};\n    default_type text/plain;\n  }}\n  location / {{\n    proxy_pass http://10.0.0.5:8080;\n")));
        assert!(http.ends_with("    proxy_buffering off;\n  }\n}\n"));
        let tls = tls_conf("app.example.com", "10.0.0.5", 443, "boukarou-domain-ab");
        assert!(tls.contains("  location / { return 301 https://$host$request_uri; }\n}\nserver {\n  listen 443 ssl;"));
        assert!(tls.contains("proxy_pass https://10.0.0.5:443;"));
        assert!(tls.contains("    proxy_buffering off;\n    proxy_ssl_server_name on;\n    proxy_ssl_verify off;\n  }\n}\n"));
        assert!(tls.contains("  ssl_certificate /etc/letsencrypt/live/boukarou-domain-ab/fullchain.pem;\n"));
        assert!(http.contains("    proxy_set_header Connection \"upgrade\";\n"));
    }

    #[test]
    fn public_shape() {
        let d = DomainRow {
            id: "ab".into(),
            instance_id: "i".into(),
            user_id: 1,
            domain: "a.example.com".into(),
            target_port: 80,
            status: "active".into(),
            error: None,
            created_at: 5,
        };
        assert_eq!(
            public_domain(&d).to_string(),
            r#"{"id":"ab","domain":"a.example.com","targetPort":80,"status":"active","error":null,"createdAt":5}"#
        );
    }

    #[test]
    fn node_style_fs_errors() {
        let e = std::io::Error::from_raw_os_error(libc::EACCES);
        assert_eq!(
            fs_error(&e, "open", Path::new("/etc/x")),
            "EACCES: permission denied, open '/etc/x'"
        );
    }
}
