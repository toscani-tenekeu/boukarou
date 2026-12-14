//! Port of `server/config.ts`: the settings read from the environment once, on first use.

use std::os::unix::fs::{DirBuilderExt, FileTypeExt};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct Config {
    pub dev: bool,
    pub port: u16,
    pub host: String,
    pub data_dir: PathBuf,
    /// BOUKAROU_LXC_BINARY or "".
    pub lxc_binary: String,
    pub lxd_socket: PathBuf,
    pub project: String,
    pub network: String,
    pub pool: String,
    pub manage_ufw: bool,
    pub nginx_sites_available: PathBuf,
    pub nginx_sites_enabled: PathBuf,
    /// Names that must never be attached to a container, such as the panel's own domain.
    pub reserved_domains: Vec<String>,
    pub web_dist: PathBuf,
    pub acme_root: PathBuf,
    pub db_file: PathBuf,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// The configuration, read from the environment on first use. Creates the data directory (0700).
pub fn config() -> &'static Config {
    CONFIG.get_or_init(|| {
        let c = Config::load(&env_var);
        if !c.data_dir.exists() {
            let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&c.data_dir);
        }
        c
    })
}

#[cfg(not(test))]
fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// Unit tests never touch a real LXD or the real data directory: like tests/unit/setup.ts, they get a
/// throw-away data directory and an `lxc` that always fails, without changing the process environment.
#[cfg(test)]
fn env_var(key: &str) -> Option<String> {
    match key {
        "BOUKAROU_DATA_DIR" => Some(test_data_dir().to_string_lossy().into_owned()),
        "BOUKAROU_LXC_BINARY" => Some(test_data_dir().join("lxc").to_string_lossy().into_owned()),
        "BOUKAROU_MANAGE_UFW" => Some("false".into()),
        "BOUKAROU_PROJECT" => Some("boukarou-unit".into()),
        "BOUKAROU_NETWORK" => Some("bkunitbr0".into()),
        "BOUKAROU_WEB_DIST" => Some(test_data_dir().join("dist").to_string_lossy().into_owned()),
        _ => std::env::var(key).ok(),
    }
}

#[cfg(test)]
pub(crate) fn test_data_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("boukarou-unit-{}-{}", std::process::id(), rand::random::<u32>()));
        std::fs::create_dir_all(&dir).expect("temp data dir");
        // A stand-in for `lxc`: every LXD call fails, except `exec`, which runs its command locally.
        let fake = dir.join("lxc");
        std::fs::write(
            &fake,
            "#!/bin/sh\n[ \"$1\" = exec ] || { echo \"Error: fake lxc: no LXD here\" >&2; exit 1; }\nwhile [ $# -gt 0 ] && [ \"$1\" != \"--\" ]; do shift; done\nshift\ncd \"${TMPDIR:-/tmp}\" && exec \"$@\"\n",
        )
        .expect("fake lxc");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("fake lxc mode");
        dir
    })
}

impl Config {
    /// Builds the configuration from an environment lookup (`env.X || default`: an empty value is unset).
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Config {
        let var = |k: &str| get(k).filter(|v| !v.is_empty());
        let dev = get("NODE_ENV").as_deref() != Some("production");
        let root = app_root();
        // `Number(env.PORT || 1974)`; a value that is not a port falls back to the default.
        let port = var("PORT")
            .map(|p| crate::js::string_to_number(&p))
            .filter(|n| crate::js::is_integer(*n) && (0.0..=65535.0).contains(n))
            .map_or(1974, |n| n as u16);
        let data_dir = resolve(&var("BOUKAROU_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
            if dev {
                root.join("data")
            } else {
                PathBuf::from("/var/lib/boukarou")
            }
        }));
        let lxd_socket = var("BOUKAROU_LXD_SOCKET").map(PathBuf::from).unwrap_or_else(|| {
            [
                "/var/snap/lxd/common/lxd/unix.socket",
                "/var/lib/lxd/unix.socket",
                "/var/lib/incus/unix.socket",
            ]
            .iter()
            .map(PathBuf::from)
            .find(|p| std::fs::metadata(p).is_ok_and(|m| m.file_type().is_socket()))
            .unwrap_or_else(|| PathBuf::from("/var/snap/lxd/common/lxd/unix.socket"))
        });
        let reserved_domains = var("BOUKAROU_RESERVED_DOMAINS")
            .unwrap_or_default()
            .split(',')
            .map(|d| d.trim().to_lowercase())
            .filter(|d| !d.is_empty())
            .collect();
        let web_dist = resolve(
            &var("BOUKAROU_WEB_DIST")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.join("web").join("dist")),
        );
        Config {
            dev,
            port,
            host: var("HOST").unwrap_or_else(|| "0.0.0.0".into()),
            acme_root: data_dir.join("acme"),
            db_file: data_dir.join("panel.db"),
            data_dir,
            lxc_binary: var("BOUKAROU_LXC_BINARY").unwrap_or_default(),
            lxd_socket,
            project: var("BOUKAROU_PROJECT").unwrap_or_else(|| "boukarou".into()),
            network: var("BOUKAROU_NETWORK").unwrap_or_else(|| "boukaroubr0".into()),
            pool: var("BOUKAROU_POOL").unwrap_or_else(|| "default".into()),
            manage_ufw: get("BOUKAROU_MANAGE_UFW").as_deref() != Some("false"),
            nginx_sites_available: PathBuf::from(
                var("BOUKAROU_NGINX_SITES_AVAILABLE").unwrap_or_else(|| "/etc/nginx/sites-available".into()),
            ),
            nginx_sites_enabled: PathBuf::from(var("BOUKAROU_NGINX_SITES_ENABLED").unwrap_or_else(|| "/etc/nginx/sites-enabled".into())),
            reserved_domains,
            web_dist,
        }
    }
}

/// The checkout the panel runs from (the TypeScript's `root`, the folder above server/): the first folder
/// holding `web/` above the executable (server/target/release/ in a checkout), else the working directory
/// (the service runs in /opt/boukarou).
pub fn app_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors().skip(1) {
            if dir.join("web").is_dir() && dir.join("server").is_dir() {
                return dir.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// `path.resolve`: absolute, with `.` and `..` worked out.
pub fn resolve(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")).join(p)
    };
    let mut out = PathBuf::from("/");
    for c in abs.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(s) => out.push(s),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_scratch_project_bridge_and_data_directory() {
        let c = config();
        assert_eq!(c.project, "boukarou-unit");
        assert_eq!(c.network, "bkunitbr0");
        assert!(!c.manage_ufw);
        assert_eq!(c.db_file, c.data_dir.join("panel.db"));
        assert!(c.lxc_binary.ends_with("/lxc"));
    }

    #[test]
    fn reads_the_environment_like_the_typescript() {
        let env = |k: &str| match k {
            "NODE_ENV" => Some("production".to_string()),
            "PORT" => Some("8080".to_string()),
            "HOST" => Some(String::new()),
            "BOUKAROU_RESERVED_DOMAINS" => Some(" Panel.Example.com, ,b.example ".to_string()),
            "BOUKAROU_MANAGE_UFW" => Some("no".to_string()),
            _ => None,
        };
        let c = Config::load(&env);
        assert!(!c.dev);
        assert_eq!(c.port, 8080);
        assert_eq!(c.host, "0.0.0.0");
        assert_eq!(c.data_dir, PathBuf::from("/var/lib/boukarou"));
        assert_eq!(c.reserved_domains, vec!["panel.example.com", "b.example"]);
        assert!(c.manage_ufw);
        assert_eq!(c.acme_root, PathBuf::from("/var/lib/boukarou/acme"));
        assert_eq!(resolve(Path::new("/a/b/../c/./d")), PathBuf::from("/a/c/d"));
    }
}
