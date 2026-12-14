//! Containers: create, power, reinstall, resize, snapshots, traffic limiting and delete.
use crate::auth::generate_password;
use crate::db::{self, Event, InstanceRow, UserRow, get_setting, log_event, now};
use crate::error::{ApiResult, HttpError, LxdError};
use crate::images::image_by_id;
use crate::lxd::{self, js};
use regex::Regex;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

pub fn name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^[a-z][a-z0-9-]{1,30}[a-z0-9]$")
}

pub fn snap_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^[a-zA-Z0-9][a-zA-Z0-9._-]{0,62}$")
}

pub fn ssh_key_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(
        &R,
        r"^(ssh-(rsa|ed25519|dss)|ecdsa-sha2-nistp(256|384|521)|sk-(ssh-ed25519|ecdsa-sha2-nistp256)@openssh\.com) [A-Za-z0-9+/=]+( [^\r\n]{0,200})?$",
    )
}

pub fn valid_name(s: &str) -> bool {
    name_re().is_match(s)
}
pub fn valid_snapshot(s: &str) -> bool {
    snap_re().is_match(s)
}
pub fn valid_ssh_key(s: &str) -> bool {
    ssh_key_re().is_match(s)
}

/// Any failure inside a job, keeping the original message (`error.message` in TS).
#[derive(Debug)]
pub enum Fail {
    Http(HttpError),
    Lxd(LxdError),
    Db(rusqlite::Error),
    Other(String),
}

impl Fail {
    pub fn message(&self) -> String {
        match self {
            Fail::Http(e) => e.message.clone(),
            Fail::Lxd(e) => e.0.clone(),
            Fail::Db(e) => e.to_string(),
            Fail::Other(m) => m.clone(),
        }
    }
}

impl From<HttpError> for Fail {
    fn from(e: HttpError) -> Self {
        Fail::Http(e)
    }
}
impl From<LxdError> for Fail {
    fn from(e: LxdError) -> Self {
        Fail::Lxd(e)
    }
}
impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Self {
        Fail::Db(e)
    }
}
impl From<Fail> for HttpError {
    fn from(f: Fail) -> Self {
        match f {
            Fail::Http(e) => e,
            Fail::Lxd(e) => e.into(),
            Fail::Db(e) => e.into(),
            Fail::Other(_) => HttpError::new(500, "Something went wrong on the server.", "server"),
        }
    }
}

// ---- one operation at a time per container, two builds at once -------------

fn busy() -> &'static Mutex<HashMap<String, String>> {
    static BUSY: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    BUSY.get_or_init(Default::default)
}

/// Held while an operation runs on a container; dropping it releases the container.
#[must_use]
pub struct Unlock(Option<String>);

impl Unlock {
    fn noop() -> Self {
        Unlock(None)
    }
}

impl Drop for Unlock {
    fn drop(&mut self) {
        if let Some(id) = self.0.take() {
            busy().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        }
    }
}

pub fn lock_instance(id: &str, op: &str) -> ApiResult<Unlock> {
    let mut map = busy().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(current) = map.get(id) {
        return Err(HttpError::new(
            409,
            format!("Another operation is running ({current}). Try again in a moment."),
            "busy",
        ));
    }
    map.insert(id.to_string(), op.to_string());
    Ok(Unlock(Some(id.to_string())))
}

pub fn busy_op(id: &str) -> Option<String> {
    busy().lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
}

type Job = Pin<Box<dyn Future<Output = Result<(), Fail>> + Send>>;

struct Queue {
    jobs: VecDeque<Job>,
    running: usize,
}

const CONCURRENCY: usize = 2;

fn queue() -> &'static Mutex<Queue> {
    static QUEUE: OnceLock<Mutex<Queue>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        Mutex::new(Queue {
            jobs: VecDeque::new(),
            running: 0,
        })
    })
}

fn enqueue(job: impl Future<Output = Result<(), Fail>> + Send + 'static) {
    queue().lock().unwrap_or_else(|e| e.into_inner()).jobs.push_back(Box::pin(job));
    pump();
}

fn pump() {
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    while q.running < CONCURRENCY {
        let Some(job) = q.jobs.pop_front() else { break };
        q.running += 1;
        tokio::spawn(async move {
            if let Err(e) = job.await {
                eprintln!("job failed {}", e.message());
            }
            queue().lock().unwrap_or_else(|e| e.into_inner()).running -= 1;
            pump();
        });
    }
}

// ---- helpers ---------------------------------------------------------------

pub fn get_row(id: &str) -> Option<InstanceRow> {
    db::with(|c| {
        c.query_row("SELECT * FROM instances WHERE id = ?", [id], InstanceRow::from_row)
            .optional()
    })
    .ok()
    .flatten()
}

/// `update(id, fields)`: sets the columns and `updated_at`.
fn update(id: &str, fields: &[(&str, SqlValue)]) -> rusqlite::Result<()> {
    let sets: Vec<String> = fields.iter().map(|(k, _)| format!("{k} = ?")).collect();
    let sql = format!("UPDATE instances SET {}, updated_at = ? WHERE id = ?", sets.join(", "));
    let mut values: Vec<SqlValue> = fields.iter().map(|(_, v)| v.clone()).collect();
    values.push(SqlValue::Integer(now()));
    values.push(SqlValue::Text(id.to_string()));
    db::with(|c| c.execute(&sql, rusqlite::params_from_iter(values)).map(|_| ()))
}

fn text(s: &str) -> SqlValue {
    SqlValue::Text(s.to_string())
}
fn opt_text(s: Option<&str>) -> SqlValue {
    s.map_or(SqlValue::Null, text)
}
const NULL: SqlValue = SqlValue::Null;

fn shell_quote(v: &str) -> String {
    format!("'{}'", v.replace('\'', "'\\''"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub instances: i64,
    pub cpu: i64,
    pub memory_mb: i64,
    pub disk_gb: i64,
}

fn usage_on(c: &Connection, user_id: i64, except_id: Option<&str>) -> rusqlite::Result<Usage> {
    c.query_row(
        "SELECT COUNT(*) AS instances, COALESCE(SUM(cpu),0) AS cpu, COALESCE(SUM(memory_mb),0) AS memory_mb,
                COALESCE(SUM(disk_gb),0) AS disk_gb
         FROM instances WHERE user_id = ? AND id IS NOT ?",
        params![user_id, except_id],
        |r| {
            Ok(Usage {
                instances: r.get(0)?,
                cpu: r.get(1)?,
                memory_mb: r.get(2)?,
                disk_gb: r.get(3)?,
            })
        },
    )
}

pub fn usage(user_id: i64, except_id: Option<&str>) -> Usage {
    db::with(|c| usage_on(c, user_id, except_id)).unwrap_or(Usage {
        instances: 0,
        cpu: 0,
        memory_mb: 0,
        disk_gb: 0,
    })
}

/// The resources a request asks for, already validated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resources {
    pub cpu: i64,
    pub memory_mb: i64,
    pub disk_gb: i64,
}

fn check_quota(user: &UserRow, u: Usage, r: Resources, new_instance: bool) -> ApiResult<()> {
    let check = |limit: Option<i64>, used: i64, add: i64, label: &str| -> ApiResult<()> {
        match limit {
            Some(limit) if used + add > limit => Err(HttpError::new(
                403,
                format!("This exceeds your {label} limit ({used} used of {limit})."),
                "quota",
            )),
            _ => Ok(()),
        }
    };
    if new_instance {
        check(user.max_instances, u.instances, 1, "instance")?;
    }
    check(user.max_cpu, u.cpu, r.cpu, "vCPU")?;
    check(user.max_memory_mb, u.memory_mb, r.memory_mb, "memory (MB)")?;
    check(user.max_disk_gb, u.disk_gb, r.disk_gb, "disk (GB)")
}

/// `assertQuota` inside a transaction that already holds the connection.
fn quota_on(c: &Connection, user: &UserRow, r: Resources, new_instance: bool, except_id: Option<&str>) -> ApiResult<()> {
    if user.role == "admin" {
        return Ok(());
    }
    check_quota(user, usage_on(c, user.id, except_id)?, r, new_instance)
}

/// Refuses a request that would go over the user's limits. The administrator has none.
pub fn assert_quota(user: &UserRow, r: Resources, new_instance: bool, except_id: Option<&str>) -> ApiResult<()> {
    if user.role == "admin" {
        return Ok(());
    }
    let u = db::with(|c| usage_on(c, user.id, except_id))?;
    check_quota(user, u, r, new_instance)
}

/// True when nothing on the host listens on this TCP port.
fn host_port_free(port: i64) -> bool {
    u16::try_from(port).is_ok_and(|p| std::net::TcpListener::bind(("0.0.0.0", p)).is_ok())
}

/// The first port in the range that no container uses and no other program listens on.
fn pick_port() -> ApiResult<i64> {
    let setting = |key: &str, fallback: i64| {
        let n = js::str_to_number(&get_setting(key));
        if n.is_nan() || n == 0.0 { fallback } else { n as i64 }
    };
    let start = setting("ssh_port_start", 2200);
    let end = setting("ssh_port_end", 2999);
    let used: HashSet<i64> = db::with(|c| {
        let mut st = c.prepare("SELECT ssh_port FROM instances WHERE ssh_port IS NOT NULL")?;
        st.query_map([], |r| r.get::<_, i64>(0))?.collect()
    })?;
    let mut p = start;
    while p <= end {
        if !used.contains(&p) && host_port_free(p) {
            return Ok(p);
        }
        p += 1;
    }
    Err(HttpError::new(
        503,
        "No SSH port is left in the configured range. Ask the administrator to widen it.",
        "no_port",
    ))
}

async fn allocate_ipv4() -> Result<Option<String>, Fail> {
    let info = lxd::network_info().await?;
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"^(\d+)\.(\d+)\.(\d+)\.(\d+)/(\d+)$");
    let Some(m) = r.captures(&info.ipv4) else { return Ok(None) };
    let bits: f64 = m[5].parse().unwrap_or(f64::NAN);
    if !(16.0..=24.0).contains(&bits) {
        return Ok(None); // an unusual network: plain DHCP instead
    }
    let prefix = format!("{}.{}.{}.", &m[1], &m[2], &m[3]);
    let mut used: HashSet<String> = db::with(|c| {
        let mut st = c.prepare("SELECT ipv4 FROM instances WHERE ipv4 IS NOT NULL")?;
        st.query_map([], |r| r.get::<_, String>(0))?.collect()
    })?;
    used.insert(info.ipv4.split('/').next().unwrap_or("").to_string());
    // Addresses already pinned or leased on this bridge by any project.
    for ip in lxd::addresses_on_network().await.unwrap_or_default() {
        used.insert(ip);
    }
    Ok((20..250).map(|i| format!("{prefix}{i}")).find(|ip| !used.contains(ip)))
}

async fn wait_for_ipv4(name: &str, timeout_ms: i64) -> Result<lxd::Addresses, Fail> {
    let deadline = now() + timeout_ms;
    while now() < deadline {
        let state = lxd::get_state(name).await.ok();
        let a = lxd::addresses_of(state.as_ref());
        if a.ipv4.is_some() {
            return Ok(a);
        }
        tokio::time::sleep(Duration::from_millis(2000)).await;
    }
    Err(Fail::Other("The container did not get a network address in time.".into()))
}

// Root SSH login with a password, on every supported distribution.
const SSH_BOOTSTRAP: &str = r#"
set -eu
export DEBIAN_FRONTEND=noninteractive
try() { n=0; until "$@"; do n=$((n+1)); [ $n -ge 5 ] && return 1; sleep 3; done; }
if command -v apt-get >/dev/null 2>&1; then
  try apt-get update -q
  try apt-get install -y -q openssh-server sudo
elif command -v dnf >/dev/null 2>&1; then
  try dnf install -y -q openssh-server sudo
elif command -v yum >/dev/null 2>&1; then
  try yum install -y -q openssh-server sudo
elif command -v apk >/dev/null 2>&1; then
  try apk add --no-cache openssh sudo
elif command -v pacman >/dev/null 2>&1; then
  try pacman -Sy --noconfirm openssh sudo
elif command -v zypper >/dev/null 2>&1; then
  try zypper --non-interactive install openssh sudo
elif command -v emerge >/dev/null 2>&1; then
  emerge --quiet-build=y net-misc/openssh app-admin/sudo || true
fi
mkdir -p /etc/ssh/sshd_config.d /run/sshd /root/.ssh
chmod 700 /root/.ssh
for f in /etc/ssh/sshd_config /etc/ssh/sshd_config.d/*.conf; do
  [ -f "$f" ] || continue
  case "$f" in */00-boukarou.conf) continue;; esac
  sed -i -E 's/^[[:space:]]*(PermitRootLogin|PasswordAuthentication|KbdInteractiveAuthentication|PermitEmptyPasswords)[[:space:]]+/# boukarou: &/' "$f"
done
if ! grep -qE '^[[:space:]]*Include[[:space:]]+/etc/ssh/sshd_config.d' /etc/ssh/sshd_config 2>/dev/null; then
  printf 'Include /etc/ssh/sshd_config.d/*.conf\n' | cat - /etc/ssh/sshd_config > /tmp/sshd_config && mv /tmp/sshd_config /etc/ssh/sshd_config
fi
cat > /etc/ssh/sshd_config.d/00-boukarou.conf <<'CONF'
PermitRootLogin yes
PasswordAuthentication yes
KbdInteractiveAuthentication no
PermitEmptyPasswords no
CONF
ssh-keygen -A >/dev/null 2>&1 || true
if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  systemctl enable ssh >/dev/null 2>&1 || systemctl enable sshd >/dev/null 2>&1 || true
  systemctl restart ssh >/dev/null 2>&1 || systemctl restart sshd >/dev/null 2>&1 || true
elif command -v rc-service >/dev/null 2>&1; then
  rc-update add sshd default >/dev/null 2>&1 || true
  rc-service sshd restart >/dev/null 2>&1 || true
else
  /usr/sbin/sshd >/dev/null 2>&1 || true
fi
"#;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

async fn set_root_password(name: &str, password: &str) -> Result<(), LxdError> {
    lxd::exec(name, "chpasswd", ms(60_000), Some(format!("root:{password}\n"))).await?;
    lxd::exec(
        name,
        "passwd -u root >/dev/null 2>&1 || true; command -v bash >/dev/null 2>&1 && (usermod -s /bin/bash root 2>/dev/null || true); true",
        ms(30_000),
        None,
    )
    .await?;
    Ok(())
}

async fn add_ssh_key(name: &str, key: Option<&str>) -> Result<(), LxdError> {
    let Some(key) = key.filter(|k| !k.is_empty()) else { return Ok(()) };
    let script = format!(
        "mkdir -p /root/.ssh && chmod 700 /root/.ssh && printf '%s\\n' {} >> /root/.ssh/authorized_keys && chmod 600 /root/.ssh/authorized_keys",
        shell_quote(key)
    );
    lxd::exec(name, &script, ms(30_000), None).await?;
    Ok(())
}

fn step(id: &str, progress: &str) -> Result<(), Fail> {
    update(id, &[("progress", text(progress))])?;
    Ok(())
}

/// Brings a freshly booted or rebuilt container to a state where its owner can sign in.
async fn bootstrap(row: &InstanceRow) -> Result<String, Fail> {
    step(&row.id, "network")?;
    let addr = wait_for_ipv4(&row.name, 90_000).await?;
    update(
        &row.id,
        &[("ipv4", opt_text(addr.ipv4.as_deref())), ("ipv6", opt_text(addr.ipv6.as_deref()))],
    )?;
    step(&row.id, "ssh")?;
    lxd::exec(&row.name, SSH_BOOTSTRAP, ms(10 * 60_000), None).await?;
    step(&row.id, "credentials")?;
    let password = generate_password(18);
    set_root_password(&row.name, &password).await?;
    add_ssh_key(&row.name, row.ssh_public_key.as_deref()).await?;
    Ok(password)
}

fn valid_resources(cpu: f64, memory_mb: f64, disk_gb: f64) -> ApiResult<Resources> {
    if !js::is_integer(cpu) || !(1.0..=256.0).contains(&cpu) {
        return Err(HttpError::new(400, "vCPU must be a whole number from 1.", "bad_cpu"));
    }
    if !js::is_integer(memory_mb) || memory_mb < 128.0 {
        return Err(HttpError::new(400, "Memory must be at least 128 MB.", "bad_memory"));
    }
    if !js::is_integer(disk_gb) || disk_gb < 1.0 {
        return Err(HttpError::new(400, "Disk must be at least 1 GB.", "bad_disk"));
    }
    Ok(Resources {
        cpu: cpu as i64,
        memory_mb: memory_mb as i64,
        disk_gb: disk_gb as i64,
    })
}

/// `Number(body[key] ?? fallback)`.
fn number_or(body: &Map<String, Value>, key: &str, fallback: i64) -> f64 {
    match body.get(key) {
        None | Some(Value::Null) => fallback as f64,
        v => js::number(v),
    }
}

// ---- create ----------------------------------------------------------------

pub async fn create_instance(user: &UserRow, body: &Map<String, Value>) -> ApiResult<InstanceRow> {
    let name = js::string_or(body.get("name"), "").trim().to_lowercase();
    if !valid_name(&name) {
        return Err(HttpError::new(
            400,
            "Use 3–32 lowercase letters, digits or hyphens, starting with a letter.",
            "bad_name",
        ));
    }
    let image = image_by_id(&js::string_or(body.get("imageId"), ""))
        .ok_or_else(|| HttpError::new(400, "Choose an operating system.", "bad_image"))?;
    let values = valid_resources(
        js::number(body.get("cpu")),
        js::number(body.get("memoryMb")),
        js::number(body.get("diskGb")),
    )?;
    let key = js::string_or(body.get("sshKey"), "").trim().to_string();
    if !key.is_empty() && !valid_ssh_key(&key) {
        return Err(HttpError::new(400, "That SSH public key is not valid.", "bad_key"));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let port = pick_port()?;
    db::tx(|c| {
        quota_on(c, user, values, true, None)?;
        if c.query_row("SELECT 1 FROM instances WHERE name = ?", [&name], |_| Ok(()))
            .optional()?
            .is_some()
        {
            return Err(HttpError::new(409, "That name is already taken.", "name_taken"));
        }
        if c.query_row("SELECT 1 FROM instances WHERE ssh_port = ?", [port], |_| Ok(()))
            .optional()?
            .is_some()
        {
            return Err(HttpError::new(
                409,
                "Another container was created at the same moment. Try again.",
                "busy",
            ));
        }
        c.execute(
            "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,progress,ssh_port,ssh_public_key,created_at,updated_at)
             VALUES(?,?,?,?,?,?,?,'creating','queued',?,?,?,?)",
            params![
                id,
                user.id,
                name,
                image.id,
                values.cpu,
                values.memory_mb,
                values.disk_gb,
                port,
                if key.is_empty() { None } else { Some(&key) },
                now(),
                now()
            ],
        )?;
        Ok(())
    })?;
    if lxd::get_instance(&name).await.is_some() {
        db::with(|c| c.execute("DELETE FROM instances WHERE id = ?", [&id]))?;
        return Err(HttpError::new(
            409,
            "A container with that name already exists on this host.",
            "name_taken",
        ));
    }
    log_event(Event {
        user_id: Some(user.id),
        actor_id: Some(user.id),
        instance_id: Some(&id),
        action: "instance.create",
        message: Some(format!("{name} ({} {})", image.name, image.version)),
        ..Default::default()
    });
    let job_id = id.clone();
    enqueue(async move { provision(&job_id).await });
    get_row(&id).ok_or_else(|| HttpError::new(500, "Something went wrong on the server.", "server"))
}

async fn provision(id: &str) -> Result<(), Fail> {
    // Already locked by a retry that is running: carry on without the lock.
    let _unlock = lock_instance(id, "create").unwrap_or_else(|_| Unlock::noop());
    let Some(mut row) = get_row(id) else {
        return Err(Fail::Other("Cannot read properties of undefined (reading 'image')".into()));
    };
    let result: Result<String, Fail> = async {
        let image = image_by_id(&row.image).ok_or_else(|| Fail::Other("Cannot read properties of null (reading 'alias')".into()))?;
        step(id, "image")?;
        if lxd::get_instance(&row.name).await.is_some() {
            lxd::remove(&row.name).await?; // left over from an earlier failed attempt
        }
        lxd::init(
            image.alias,
            &row.name,
            &[
                ("limits.cpu", row.cpu.to_string()),
                ("limits.memory", format!("{}MiB", row.memory_mb)),
                ("security.nesting", "true".into()),
                ("user.boukarou.id", row.id.clone()),
            ],
        )
        .await?;
        step(id, "configure")?;
        if lxd::supports_disk_quota().await {
            lxd::override_device(&row.name, "root", &[("size", format!("{}GiB", row.disk_gb))]).await?;
        }
        if let Some(ip) = allocate_ipv4().await? {
            lxd::override_device(&row.name, "eth0", &[("ipv4.address", ip.clone())]).await?;
            update(id, &[("ipv4", text(&ip))])?;
        }
        let port = row.ssh_port.unwrap_or_default();
        lxd::add_proxy(&row.name, &format!("ssh{port}"), port, 22).await?;
        step(id, "start")?;
        lxd::start(&row.name).await?;
        row = get_row(id).ok_or_else(|| Fail::Other("Cannot read properties of null (reading 'name')".into()))?;
        let password = bootstrap(&row).await?;
        lxd::ufw_rule(&["allow", &format!("{}/tcp", port_text(row.ssh_port))]).await;
        Ok(password)
    }
    .await;
    match result {
        Ok(password) => {
            update(
                id,
                &[
                    ("status", text("running")),
                    ("progress", NULL),
                    ("error", NULL),
                    ("root_password_once", text(&password)),
                ],
            )?;
            log_event(Event {
                user_id: Some(row.user_id),
                instance_id: Some(id),
                action: "instance.ready",
                message: Some(row.name.clone()),
                ..Default::default()
            });
        }
        Err(error) => {
            let message = error.message();
            update(
                id,
                &[
                    ("status", text("failed")),
                    ("progress", NULL),
                    ("error", text(&js::head(&message, 1500))),
                ],
            )?;
            log_event(Event {
                user_id: Some(row.user_id),
                instance_id: Some(id),
                level: "error",
                action: "instance.failed",
                message: Some(js::head(&message, 500)),
                ..Default::default()
            });
        }
    }
    Ok(())
}

fn port_text(port: Option<i64>) -> String {
    port.map_or_else(|| "null".to_string(), |p| p.to_string())
}

pub fn retry_provisioning(row: &InstanceRow) -> ApiResult<()> {
    if row.status != "failed" {
        return Err(HttpError::new(409, "Only a failed container can be retried.", "bad_state"));
    }
    update(
        &row.id,
        &[("status", text("creating")), ("progress", text("queued")), ("error", NULL)],
    )?;
    let id = row.id.clone();
    enqueue(async move { provision(&id).await });
    Ok(())
}

// ---- power actions ---------------------------------------------------------

struct Action {
    from: &'static [&'static str],
    to: &'static str,
}

fn action_def(action: &str) -> Option<Action> {
    Some(match action {
        "start" => Action {
            from: &["stopped"],
            to: "running",
        },
        "stop" => Action {
            from: &["running", "frozen"],
            to: "stopped",
        },
        "restart" => Action {
            from: &["running"],
            to: "running",
        },
        "freeze" => Action {
            from: &["running"],
            to: "frozen",
        },
        "unfreeze" => Action {
            from: &["frozen"],
            to: "running",
        },
        _ => return None,
    })
}

async fn run_action(action: &str, name: &str) -> Result<(String, String), LxdError> {
    match action {
        "start" => lxd::start(name).await,
        "stop" => lxd::stop(name).await,
        "restart" => lxd::restart(name).await,
        "freeze" => lxd::freeze(name).await,
        _ => lxd::unfreeze(name).await,
    }
}

pub async fn power_action(row: &InstanceRow, action: &str, actor: &UserRow) -> ApiResult<()> {
    let def = action_def(action).ok_or_else(|| HttpError::new(404, "Unknown action.", "bad_action"))?;
    let live = lxd::get_instance(&row.name).await;
    let status = match &live {
        Some(l) => lxd::status_of(l).to_string(),
        None => row.status.clone(),
    };
    if !def.from.contains(&status.as_str()) {
        return Err(HttpError::new(409, format!("The container is {status}."), "bad_state"));
    }
    let _unlock = lock_instance(&row.id, action)?;
    run_action(action, &row.name).await?;
    if row.status != "failed" {
        update(&row.id, &[("status", text(def.to))])?;
    }
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: &format!("instance.{action}"),
        message: Some(row.name.clone()),
        ..Default::default()
    });
    Ok(())
}

// ---- reinstall -------------------------------------------------------------

pub fn reinstall(row: &InstanceRow, body: &Map<String, Value>, actor: &UserRow) -> ApiResult<()> {
    let image = image_by_id(&js::string_or(body.get("imageId"), &row.image))
        .ok_or_else(|| HttpError::new(400, "Choose an operating system.", "bad_image"))?;
    if ["creating", "deleting", "reinstalling"].contains(&row.status.as_str()) {
        return Err(HttpError::new(409, "The container is busy.", "busy"));
    }
    let key = match body.get("sshKey") {
        None | Some(Value::Null) => row.ssh_public_key.clone(),
        Some(v) => Some(js::string(v).trim().to_string()).filter(|k| !k.is_empty()),
    };
    if let Some(k) = key.as_deref().filter(|k| !k.is_empty())
        && !valid_ssh_key(k)
    {
        return Err(HttpError::new(400, "That SSH public key is not valid.", "bad_key"));
    }
    let unlock = lock_instance(&row.id, "reinstall")?;
    update(
        &row.id,
        &[
            ("status", text("reinstalling")),
            ("progress", text("image")),
            ("image", text(image.id)),
            ("ssh_public_key", opt_text(key.as_deref())),
            ("error", NULL),
        ],
    )?;
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: "instance.reinstall",
        message: Some(format!("{} {}", image.name, image.version)),
        ..Default::default()
    });
    let row = row.clone();
    enqueue(async move {
        let _unlock = unlock;
        let result: Result<String, Fail> = async {
            let _ = lxd::stop(&row.name).await;
            lxd::rebuild(image.alias, &row.name).await?;
            step(&row.id, "start")?;
            lxd::start(&row.name).await?;
            let fresh = get_row(&row.id).ok_or_else(|| Fail::Other("Cannot read properties of null (reading 'name')".into()))?;
            bootstrap(&fresh).await
        }
        .await;
        match result {
            Ok(password) => {
                update(
                    &row.id,
                    &[
                        ("status", text("running")),
                        ("progress", NULL),
                        ("root_password_once", text(&password)),
                    ],
                )?;
            }
            Err(error) => {
                let message = error.message();
                update(
                    &row.id,
                    &[
                        ("status", text("failed")),
                        ("progress", NULL),
                        ("error", text(&js::head(&message, 1500))),
                    ],
                )?;
                log_event(Event {
                    user_id: Some(row.user_id),
                    instance_id: Some(&row.id),
                    level: "error",
                    action: "instance.failed",
                    message: Some(js::head(&message, 500)),
                    ..Default::default()
                });
            }
        }
        Ok(())
    });
    Ok(())
}

// ---- resize ----------------------------------------------------------------

pub async fn resize(row: &InstanceRow, owner: &UserRow, body: &Map<String, Value>, actor: &UserRow) -> ApiResult<()> {
    let values = valid_resources(
        number_or(body, "cpu", row.cpu),
        number_or(body, "memoryMb", row.memory_mb),
        number_or(body, "diskGb", row.disk_gb),
    )?;
    if values.disk_gb < row.disk_gb {
        return Err(HttpError::new(
            400,
            "Disk can only grow. Shrinking could destroy data.",
            "disk_shrink",
        ));
    }
    assert_quota(owner, values, false, Some(&row.id))?;
    let _unlock = lock_instance(&row.id, "resize")?;
    lxd::set_config(
        &row.name,
        &[
            ("limits.cpu", values.cpu.to_string()),
            ("limits.memory", format!("{}MiB", values.memory_mb)),
        ],
    )
    .await?;
    if values.disk_gb != row.disk_gb && lxd::supports_disk_quota().await {
        lxd::override_device(&row.name, "root", &[("size", format!("{}GiB", values.disk_gb))]).await?;
    }
    update(
        &row.id,
        &[
            ("cpu", SqlValue::Integer(values.cpu)),
            ("memory_mb", SqlValue::Integer(values.memory_mb)),
            ("disk_gb", SqlValue::Integer(values.disk_gb)),
        ],
    )?;
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: "instance.resize",
        message: Some(format!("{} vCPU | {} MB | {} GB", values.cpu, values.memory_mb, values.disk_gb)),
        ..Default::default()
    });
    Ok(())
}

// ---- root password ---------------------------------------------------------

pub async fn reset_root_password(row: &InstanceRow, actor: &UserRow) -> ApiResult<String> {
    let live = lxd::get_instance(&row.name).await;
    if live.as_ref().is_none_or(|l| lxd::status_of(l) != "running") {
        return Err(HttpError::new(409, "Start the container first.", "bad_state"));
    }
    let _unlock = lock_instance(&row.id, "password")?;
    let password = generate_password(18);
    set_root_password(&row.name, &password).await?;
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: "instance.root_password",
        message: Some(row.name.clone()),
        ..Default::default()
    });
    Ok(password)
}

// ---- snapshots -------------------------------------------------------------

pub async fn create_snapshot(row: &InstanceRow, owner: &UserRow, name: &Value, actor: &UserRow) -> ApiResult<()> {
    let given = js::string_or(Some(name), "").trim().to_string();
    let snap = if given.is_empty() {
        format!("snap-{}", chrono::Utc::now().format("%Y%m%d%H%M%S"))
    } else {
        given
    };
    if !valid_snapshot(&snap) {
        return Err(HttpError::new(
            400,
            "Snapshot names use letters, digits, dots, dashes or underscores.",
            "bad_snapshot",
        ));
    }
    let existing = lxd::list_snapshots(&row.name).await?;
    let existing = existing.as_array().cloned().unwrap_or_default();
    if owner.role != "admin"
        && let Some(max) = owner.max_snapshots
        && existing.len() as i64 >= max
    {
        return Err(HttpError::new(
            403,
            format!("You can keep {max} snapshot(s) per container. Delete one first."),
            "quota",
        ));
    }
    if existing
        .iter()
        .any(|s| s.get("name").and_then(Value::as_str) == Some(snap.as_str()))
    {
        return Err(HttpError::new(409, "A snapshot with that name already exists.", "snapshot_exists"));
    }
    let _unlock = lock_instance(&row.id, "snapshot")?;
    lxd::create_snapshot(&row.name, &snap).await?;
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: "snapshot.create",
        message: Some(snap),
        ..Default::default()
    });
    Ok(())
}

pub async fn restore_snapshot(row: &InstanceRow, snap: &str, actor: &UserRow) -> ApiResult<()> {
    if !valid_snapshot(snap) {
        return Err(HttpError::new(400, "Invalid snapshot.", "bad_snapshot"));
    }
    let _unlock = lock_instance(&row.id, "restore")?;
    lxd::restore_snapshot(&row.name, snap).await?;
    if let Some(live) = lxd::get_instance(&row.name).await {
        update(&row.id, &[("status", text(lxd::status_of(&live)))])?;
    }
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: "snapshot.restore",
        message: Some(snap.to_string()),
        ..Default::default()
    });
    Ok(())
}

pub async fn delete_snapshot(row: &InstanceRow, snap: &str, actor: &UserRow) -> ApiResult<()> {
    if !valid_snapshot(snap) {
        return Err(HttpError::new(400, "Invalid snapshot.", "bad_snapshot"));
    }
    let _unlock = lock_instance(&row.id, "snapshot")?;
    lxd::delete_snapshot(&row.name, snap).await?;
    log_event(Event {
        user_id: Some(row.user_id),
        actor_id: Some(actor.id),
        instance_id: Some(&row.id),
        action: "snapshot.delete",
        message: Some(snap.to_string()),
        ..Default::default()
    });
    Ok(())
}

// ---- traffic limiting ------------------------------------------------------

pub async fn set_traffic_blocked(row: &InstanceRow, blocked: bool) -> ApiResult<()> {
    if blocked {
        lxd::override_device(
            &row.name,
            "eth0",
            &[("limits.ingress", "1kbit".into()), ("limits.egress", "1kbit".into())],
        )
        .await?;
    } else {
        let _ = lxd::unset_device(&row.name, "eth0", "limits.ingress").await;
        let _ = lxd::unset_device(&row.name, "eth0", "limits.egress").await;
    }
    update(&row.id, &[("traffic_blocked", SqlValue::Integer(i64::from(blocked)))])?;
    Ok(())
}

// ---- delete ----------------------------------------------------------------

/// Removes the container, its domains, its firewall rule and its row.
pub async fn delete_instance(row: &InstanceRow, actor: Option<&UserRow>) -> ApiResult<()> {
    let _unlock = lock_instance(&row.id, "delete")?;
    update(&row.id, &[("status", text("deleting")), ("progress", NULL)])?;
    let result: Result<(), Fail> = async {
        crate::domains::remove_instance_domains(&row.id).await;
        if lxd::get_instance(&row.name).await.is_some() {
            lxd::remove(&row.name).await?;
        }
        if let Some(port) = row.ssh_port.filter(|p| *p != 0) {
            lxd::ufw_rule(&["delete", "allow", &format!("{port}/tcp")]).await;
        }
        db::with(|c| c.execute("DELETE FROM instances WHERE id = ?", [&row.id]))?;
        log_event(Event {
            user_id: Some(row.user_id),
            actor_id: actor.map(|a| a.id),
            instance_id: Some(&row.id),
            action: "instance.delete",
            message: Some(row.name.clone()),
            ..Default::default()
        });
        Ok(())
    }
    .await;
    if let Err(error) = result {
        let message = js::head(&format!("Delete failed: {}", error.message()), 1500);
        update(&row.id, &[("status", text("failed")), ("error", text(&message))])?;
        return Err(error.into());
    }
    Ok(())
}

// ---- after a restart of the panel ------------------------------------------

/// Picks up the work a restart of the panel interrupted. Call it inside the tokio runtime.
pub fn recover_interrupted() {
    let rows = db::with(|c| {
        let mut st = c.prepare("SELECT * FROM instances WHERE status IN ('creating','reinstalling','deleting')")?;
        st.query_map([], InstanceRow::from_row)?.collect::<rusqlite::Result<Vec<_>>>()
    })
    .unwrap_or_default();
    for row in rows {
        match row.status.as_str() {
            "deleting" => enqueue(async move {
                let _ = delete_instance(&row, None).await;
                Ok(())
            }),
            "creating" => {
                let _ = update(&row.id, &[("status", text("creating")), ("progress", text("queued"))]);
                enqueue(async move { provision(&row.id).await });
            }
            _ => {
                let _ = update(
                    &row.id,
                    &[
                        ("status", text("failed")),
                        ("progress", NULL),
                        ("error", text("The panel restarted during the reinstall. Run it again.")),
                    ],
                );
            }
        }
    }
}

// ---- public shape ----------------------------------------------------------

pub fn public_instance(row: &InstanceRow, extra: Map<String, Value>) -> Value {
    let image = match image_by_id(&row.image) {
        Some(i) => json!({ "id": i.id, "family": i.family, "name": i.name, "version": i.version }),
        None => json!({ "id": row.image, "family": "linux", "name": row.image, "version": "" }),
    };
    let public_host = get_setting("public_host");
    let mut out = json!({
        "id": row.id,
        "name": row.name,
        "userId": row.user_id,
        "image": image,
        "cpu": row.cpu,
        "memoryMb": row.memory_mb,
        "diskGb": row.disk_gb,
        "status": row.status,
        "progress": row.progress,
        "error": row.error,
        "busy": busy_op(&row.id),
        "sshPort": row.ssh_port,
        "sshHost": if public_host.is_empty() { None } else { Some(public_host) },
        "ipv4": row.ipv4,
        "ipv6": row.ipv6,
        "hasSshKey": row.ssh_public_key.as_deref().is_some_and(|k| !k.is_empty()),
        "trafficBlocked": row.traffic_blocked != 0,
        "passwordPending": row.root_password_once.as_deref().is_some_and(|p| !p.is_empty()),
        "createdAt": row.created_at,
    });
    if let Value::Object(m) = &mut out {
        for (k, v) in extra {
            m.insert(k, v);
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::MutexGuard;

    /// Serialises the tests that share the database.
    pub(crate) fn db_lock() -> MutexGuard<'static, ()> {
        // The configuration under test already points at a scratch directory and a fake `lxc` (config.rs).
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn make_user(username: &str, limits: [Option<i64>; 5], role: &str) -> UserRow {
        let id = db::with(|c| {
            c.execute(
                "INSERT INTO users(username, password_hash, role, created_at, max_instances, max_cpu, max_memory_mb, max_disk_gb, max_snapshots)
                 VALUES(?,?,?,?,?,?,?,?,?)",
                params![username, "x", role, now(), limits[0], limits[1], limits[2], limits[3], limits[4]],
            )?;
            Ok(c.last_insert_rowid())
        })
        .unwrap();
        db::user_by_id(id).unwrap()
    }

    fn unique(prefix: &str) -> String {
        format!("{prefix}-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
    }

    fn add_instance(user: &UserRow, cpu: i64, memory_mb: i64, disk_gb: i64) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        db::with(|c| {
            c.execute(
                "INSERT INTO instances(id,user_id,name,image,cpu,memory_mb,disk_gb,status,created_at,updated_at)
                 VALUES(?,?,?,?,?,?,?,'running',?,?)",
                params![
                    id,
                    user.id,
                    format!("c{}", &id[..8]),
                    "ubuntu-24.04",
                    cpu,
                    memory_mb,
                    disk_gb,
                    now(),
                    now()
                ],
            )
        })
        .unwrap();
        id
    }

    fn res(cpu: i64, memory_mb: i64, disk_gb: i64) -> Resources {
        Resources { cpu, memory_mb, disk_gb }
    }

    #[test]
    fn usage_sums_per_user_optionally_leaving_one_out() {
        let _g = db_lock();
        let u = make_user(&unique("usage"), [None; 5], "user");
        assert_eq!(
            usage(u.id, None),
            Usage {
                instances: 0,
                cpu: 0,
                memory_mb: 0,
                disk_gb: 0
            }
        );
        let a = add_instance(&u, 1, 512, 5);
        add_instance(&u, 2, 1024, 10);
        assert_eq!(
            usage(u.id, None),
            Usage {
                instances: 2,
                cpu: 3,
                memory_mb: 1536,
                disk_gb: 15
            }
        );
        assert_eq!(
            usage(u.id, Some(&a)),
            Usage {
                instances: 1,
                cpu: 2,
                memory_mb: 1024,
                disk_gb: 10
            }
        );
        assert_eq!(
            serde_json::to_string(&usage(u.id, Some(&a))).unwrap(),
            r#"{"instances":1,"cpu":2,"memory_mb":1024,"disk_gb":10}"#
        );
    }

    #[test]
    fn quota_allows_up_to_each_limit_and_refuses_one_more() {
        let _g = db_lock();
        let u = make_user(&unique("quota-edge"), [Some(2), Some(3), Some(2048), Some(20), None], "user");
        add_instance(&u, 1, 1024, 10);
        assert!(assert_quota(&u, res(2, 1024, 10), true, None).is_ok());
        let e = assert_quota(&u, res(3, 1, 1), true, None).unwrap_err();
        assert_eq!(
            (e.status, e.code.as_str(), e.message.as_str()),
            (403, "quota", "This exceeds your vCPU limit (1 used of 3).")
        );
        assert!(
            assert_quota(&u, res(1, 1025, 1), true, None)
                .unwrap_err()
                .message
                .contains("memory (MB)")
        );
        assert!(
            assert_quota(&u, res(1, 1, 11), true, None)
                .unwrap_err()
                .message
                .contains("disk (GB)")
        );
        add_instance(&u, 1, 512, 5);
        assert_eq!(
            assert_quota(&u, res(0, 0, 0), true, None).unwrap_err().message,
            "This exceeds your instance limit (2 used of 2)."
        );
    }

    #[test]
    fn zero_forbids_empty_is_unlimited_admin_has_none() {
        let _g = db_lock();
        let none = make_user(&unique("quota-zero"), [Some(0), None, None, None, None], "user");
        assert_eq!(assert_quota(&none, res(1, 128, 1), true, None).unwrap_err().code, "quota");
        let free = make_user(&unique("quota-free"), [None; 5], "user");
        for _ in 0..5 {
            add_instance(&free, 64, 65536, 500);
        }
        assert!(assert_quota(&free, res(256, 1 << 20, 10_000), true, None).is_ok());
        let admin = make_user(&unique("quota-admin"), [Some(0), Some(0), None, None, None], "admin");
        assert!(assert_quota(&admin, res(64, 99999, 999), true, None).is_ok());
    }

    #[test]
    fn resize_counts_the_other_containers_only() {
        let _g = db_lock();
        let u = make_user(&unique("quota-resize"), [Some(1), Some(4), None, None, None], "user");
        let id = add_instance(&u, 2, 512, 5);
        assert!(assert_quota(&u, res(4, 512, 5), false, Some(&id)).is_ok());
        assert_eq!(assert_quota(&u, res(5, 512, 5), false, Some(&id)).unwrap_err().code, "quota");
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // a test-only lock that serialises database tests
    async fn create_instance_validates_before_anything_reaches_lxd() {
        let _g = db_lock();
        let valid = json!({ "name": "web-1", "imageId": "ubuntu-24.04", "cpu": 1, "memoryMb": 512, "diskGb": 5 });
        let cases: Vec<(Value, &str)> = vec![
            (json!({ "name": "my web" }), "bad_name"),
            (json!({ "name": "ab" }), "bad_name"),
            (json!({ "name": "1web" }), "bad_name"),
            (json!({ "name": "web-" }), "bad_name"),
            (json!({ "name": "web_1" }), "bad_name"),
            (json!({ "name": "a".repeat(33) }), "bad_name"),
            (json!({ "imageId": "windows-11" }), "bad_image"),
            (json!({ "imageId": null }), "bad_image"),
            (json!({ "cpu": 0 }), "bad_cpu"),
            (json!({ "cpu": 1.5 }), "bad_cpu"),
            (json!({ "cpu": 257 }), "bad_cpu"),
            (json!({ "cpu": "two" }), "bad_cpu"),
            (json!({ "memoryMb": 127 }), "bad_memory"),
            (json!({ "diskGb": 0 }), "bad_disk"),
            (json!({ "sshKey": "not a key" }), "bad_key"),
            (json!({ "sshKey": "ssh-ed25519 AAAA\nssh-rsa AAAA" }), "bad_key"),
        ];
        for (patch, code) in cases {
            let u = make_user(&unique(&format!("val-{code}")), [None; 5], "user");
            let mut body = valid.as_object().unwrap().clone();
            for (k, v) in patch.as_object().unwrap() {
                if k == "imageId" && v.is_null() {
                    body.remove(k);
                } else {
                    body.insert(k.clone(), v.clone());
                }
            }
            let e = create_instance(&u, &body).await.unwrap_err();
            assert_eq!((e.status, e.code.as_str()), (400, code), "{patch}");
            assert_eq!(usage(u.id, None).instances, 0);
        }
        let u = make_user(&unique("val-quota"), [Some(1), None, None, None, None], "user");
        add_instance(&u, 1, 512, 5);
        let e = create_instance(&u, valid.as_object().unwrap()).await.unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (403, "quota"));
        assert_eq!(usage(u.id, None).instances, 1);

        let owner = make_user(&unique("val-dup-owner"), [None; 5], "user");
        let taken_id = add_instance(&owner, 1, 512, 5);
        let taken = get_row(&taken_id).unwrap().name;
        let u = make_user(&unique("val-dup"), [None; 5], "user");
        let mut body = valid.as_object().unwrap().clone();
        body.insert("name".into(), json!(taken));
        assert_eq!(create_instance(&u, &body).await.unwrap_err().code, "name_taken");
    }

    #[test]
    fn name_patterns() {
        for ok in ["snap1", "before-upgrade", "v1.2_final", "A"] {
            assert!(valid_snapshot(ok), "{ok}");
        }
        for bad in ["", "-x", ".x", "a/b", "a b", "../x", &"x".repeat(64)] {
            assert!(!valid_snapshot(bad), "{bad}");
        }
        let body = "AAAAC3NzaC1lZDI1NTE5AAAAIGx1Y2t5IGtleSBmb3IgdGVzdHMgb25seSAxMjM0";
        for ok in [
            format!("ssh-ed25519 {body}"),
            format!("ssh-ed25519 {body} me@laptop"),
            format!("ssh-rsa {body}"),
            format!("ecdsa-sha2-nistp256 {body}"),
            format!("sk-ssh-ed25519@openssh.com {body}"),
        ] {
            assert!(valid_ssh_key(&ok), "{ok}");
        }
        for bad in [
            String::new(),
            body.to_string(),
            format!("ssh-foo {body}"),
            format!("ssh-ed25519 {body} a\nb"),
            format!("ssh-ed25519 {body}; rm -rf /"),
        ] {
            assert!(!valid_ssh_key(&bad), "{bad}");
        }
        for ok in ["web-1", "abc", &format!("a{}", "b".repeat(31))] {
            assert!(valid_name(ok), "{ok}");
        }
    }

    #[test]
    fn one_operation_at_a_time_per_container() {
        let unlock = lock_instance("lock-test", "snapshot").unwrap();
        assert_eq!(busy_op("lock-test").as_deref(), Some("snapshot"));
        let e = lock_instance("lock-test", "delete").err().unwrap();
        assert_eq!((e.status, e.code.as_str()), (409, "busy"));
        assert_eq!(e.message, "Another operation is running (snapshot). Try again in a moment.");
        drop(unlock);
        assert_eq!(busy_op("lock-test"), None);
        drop(lock_instance("lock-test", "delete").unwrap());
    }

    #[test]
    fn public_instance_never_exposes_the_root_password() {
        let _g = db_lock();
        let u = make_user(&unique("shape-inst"), [None; 5], "user");
        let id = add_instance(&u, 1, 512, 5);
        db::with(|c| c.execute("UPDATE instances SET root_password_once = 'secret-once-123' WHERE id = ?", [&id])).unwrap();
        let mut extra = Map::new();
        extra.insert("owner".into(), json!({ "id": 1, "username": "x" }));
        extra.insert("cpu".into(), json!(99));
        let pubi = public_instance(&get_row(&id).unwrap(), extra);
        let text = pubi.to_string();
        assert!(!text.contains("secret-once-123"));
        assert_eq!(pubi["passwordPending"], json!(true));
        assert_eq!(
            pubi["image"],
            json!({ "id": "ubuntu-24.04", "family": "ubuntu", "name": "Ubuntu", "version": "24.04 LTS" })
        );
        let keys: Vec<_> = pubi.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys[4], "cpu"); // `...extra` keeps the position of a key it overrides
        assert_eq!(pubi["cpu"], json!(99));
        assert_eq!(keys.last().unwrap(), "owner");
    }

    async fn wait_for_status(id: &str, status: &str) -> InstanceRow {
        for _ in 0..100 {
            if let Some(row) = get_row(id).filter(|r| r.status == status && busy_op(id).is_none()) {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{id} never became {status}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn jobs_record_lxd_failures_and_recovery_after_a_restart() {
        let (u, a, b, c) = {
            let _g = db_lock();
            let u = make_user(&unique("jobs"), [None; 5], "user");
            let (a, b, c) = (
                add_instance(&u, 1, 512, 5),
                add_instance(&u, 1, 512, 5),
                add_instance(&u, 1, 512, 5),
            );
            update(&a, &[("status", text("failed"))]).unwrap();
            update(&b, &[("status", text("reinstalling"))]).unwrap();
            update(&c, &[("status", text("deleting"))]).unwrap();
            (u, a, b, c)
        };
        // A retry runs the build again; the fake lxc refuses `init`, so it fails with LXD's message.
        retry_provisioning(&get_row(&a).unwrap()).unwrap();
        let failed = wait_for_status(&a, "failed").await;
        assert_eq!(failed.error.as_deref(), Some("fake lxc: no LXD here"));
        assert_eq!(failed.progress, None);
        assert_eq!(
            retry_provisioning(&get_row(&b).unwrap()).unwrap_err().message,
            "Only a failed container can be retried."
        );

        recover_interrupted();
        let b_row = wait_for_status(&b, "failed").await;
        assert_eq!(
            b_row.error.as_deref(),
            Some("The panel restarted during the reinstall. Run it again.")
        );
        for _ in 0..100 {
            if get_row(&c).is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(get_row(&c).is_none(), "an interrupted delete is finished");
        assert_eq!(usage(u.id, None).instances, 2);

        let owner = db::user_by_id(u.id).unwrap();
        let e = power_action(&get_row(&a).unwrap(), "explode", &owner).await.unwrap_err();
        assert_eq!((e.status, e.message.as_str()), (404, "Unknown action."));
        let e = power_action(&get_row(&a).unwrap(), "start", &owner).await.unwrap_err();
        assert_eq!((e.status, e.message.as_str()), (409, "The container is failed."));
        let e = resize(
            &get_row(&a).unwrap(),
            &owner,
            &json!({ "diskGb": 4 }).as_object().unwrap().clone(),
            &owner,
        )
        .await
        .unwrap_err();
        assert_eq!(e.code, "disk_shrink");
        let e = restore_snapshot(&get_row(&a).unwrap(), "../x", &owner).await.unwrap_err();
        assert_eq!(e.message, "Invalid snapshot.");
        let e = reset_root_password(&get_row(&a).unwrap(), &owner).await.unwrap_err();
        assert_eq!(e.message, "Start the container first.");
        let e = create_snapshot(&get_row(&a).unwrap(), &owner, &Value::Null, &owner)
            .await
            .unwrap_err();
        assert_eq!((e.status, e.code.as_str()), (502, "lxd"));
        delete_instance(&get_row(&a).unwrap(), Some(&owner)).await.unwrap();
        assert!(get_row(&a).is_none());
    }

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("a'b"), r#"'a'\''b'"#);
    }
}
