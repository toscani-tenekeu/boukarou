//! The `boukarou` command line (src/cli.rs) against its own throw-away data directory (port of
//! tests/unit/cli.test.ts). The binary runs the panel when it has no argument, so the usage is checked
//! through an unknown command.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use regex::Regex;
use rusqlite::Connection;

struct Cli {
    data_dir: PathBuf,
}

struct Out {
    code: i32,
    out: String,
}

impl Cli {
    fn new() -> Cli {
        let data_dir = std::env::temp_dir().join(format!("boukarou-cli-{}-{}", std::process::id(), rand::random::<u32>()));
        std::fs::create_dir_all(&data_dir).unwrap();
        Cli { data_dir }
    }

    fn run(&self, args: &[&str]) -> Out {
        let o = Command::new(env!("CARGO_BIN_EXE_boukarou-server"))
            .args(args)
            .env("NODE_ENV", "production")
            .env("BOUKAROU_DATA_DIR", &self.data_dir)
            .env("BOUKAROU_LXC_BINARY", "/bin/false")
            .env("BOUKAROU_PROJECT", "boukarou-cli-test")
            .env("BOUKAROU_NETWORK", "bkclibr0")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
        }
    }

    fn db(&self) -> Connection {
        Connection::open(self.data_dir.join("panel.db")).unwrap()
    }

    fn admin_hash(&self) -> String {
        self.db()
            .query_row("SELECT password_hash FROM users WHERE role = 'admin'", [], |r| r.get(0))
            .unwrap()
    }
}

fn password_from(out: &str) -> String {
    Regex::new(r"password: (\S+)")
        .unwrap()
        .captures(out)
        .map(|c| c[1].to_string())
        .unwrap_or_default()
}

fn verify(password: &str, hash: &str) -> bool {
    boukarou::auth::verify_password_sync(password, Some(hash))
}

#[test]
fn usage_and_unknown_commands_exit_1() {
    let cli = Cli::new();
    for args in [&["no-such-command"][..], &["help"][..]] {
        let r = cli.run(args);
        assert_eq!(r.code, 1);
        assert!(r.out.starts_with("Usage: boukarou <command>\n\n"));
        for c in [
            "reset-admin-password",
            "reset-password",
            "users",
            "set-public-host",
            "info",
            "doctor",
            "update",
            "logs",
            "uninstall",
        ] {
            assert!(r.out.contains(c), "{c}");
        }
    }
}

#[test]
fn the_cli_manages_accounts_and_settings() {
    let cli = Cli::new();
    let file = cli.data_dir.join("initial-admin-password");

    // init creates the single administrator with a random password, once.
    let first = cli.run(&["init"]);
    assert_eq!(first.code, 0);
    assert!(first.out.contains("Administrator created."));
    let password = password_from(&first.out);
    assert_eq!(password.len(), 20);
    assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), password);
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(cli.admin_hash().starts_with("$argon2id$v=19$m=65536,t=2,p=1$"));
    assert!(verify(&password, &cli.admin_hash()));
    let again = cli.run(&["init"]);
    assert!(again.out.contains("Administrator already exists."));
    assert_eq!(password_from(&again.out), password);

    // reset-admin-password sets a new password, removes the initial file and signs everyone out.
    {
        let db = cli.db();
        db.execute(
            "INSERT INTO sessions(id, user_id, created_at, expires_at, last_seen_at) SELECT 'stale', id, 0, 9e15, 9e15 FROM users WHERE role = 'admin'",
            [],
        )
        .unwrap();
        db.execute(
            "UPDATE users SET totp_enabled = 1, totp_secret = 'ABC', disabled = 1 WHERE role = 'admin'",
            [],
        )
        .unwrap();
    }
    let r = cli.run(&["reset-admin-password"]);
    assert_eq!(r.code, 0);
    assert!(r.out.contains("Administrator password reset."));
    assert!(r.out.contains("username: admin"));
    let password = password_from(&r.out);
    assert_eq!(password.len(), 20);
    assert!(verify(&password, &cli.admin_hash()));
    assert!(!Path::new(&file).exists());
    let db = cli.db();
    let stale: i64 = db
        .query_row("SELECT COUNT(*) FROM sessions WHERE id = 'stale'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stale, 0);
    let (totp, secret, disabled): (i64, Option<String>, i64) = db
        .query_row(
            "SELECT totp_enabled, totp_secret, disabled FROM users WHERE role = 'admin'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((totp, secret, disabled), (0, None, 0));
    assert!(
        cli.run(&["init"])
            .out
            .contains("Use `boukarou reset-admin-password` if you lost the password.")
    );

    // --prompt reads the password from stdin (not a terminal here) and does not print it.
    let o = Command::new(env!("CARGO_BIN_EXE_boukarou-server"))
        .args(["reset-admin-password", "--prompt"])
        .env("NODE_ENV", "production")
        .env("BOUKAROU_DATA_DIR", &cli.data_dir)
        .env("BOUKAROU_LXC_BINARY", "/bin/false")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(b"typed-password-123\n")?;
            child.wait_with_output()
        })
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0));
    assert!(out.starts_with("New administrator password (10+ characters): \n"));
    assert!(!out.contains("typed-password-123"));
    assert!(!out.contains("password: "));
    assert!(verify("typed-password-123", &cli.admin_hash()));

    // reset-password gives a user a new password they must change.
    db.execute(
        "INSERT INTO users(username, password_hash, role, created_at) VALUES('carol', 'x', 'user', 0)",
        [],
    )
    .unwrap();
    let r = cli.run(&["reset-password", "Carol"]);
    assert_eq!(r.code, 0);
    let p = Regex::new(r"New password for carol: (\S+)")
        .unwrap()
        .captures(&r.out)
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    assert_eq!(p.len(), 16);
    assert!(r.out.contains("They will be asked to choose their own at next sign-in."));
    let (hash, must): (String, i64) = db
        .query_row(
            "SELECT password_hash, must_change_password FROM users WHERE username = 'carol'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(must, 1);
    assert!(verify(&p, &hash));
    let nobody = cli.run(&["reset-password", "nobody"]);
    assert_eq!(nobody.code, 1);
    assert_eq!(nobody.out, "No such user.\n");

    // users lists the accounts.
    db.execute("UPDATE users SET disabled = 1 WHERE username = 'carol'", []).unwrap();
    let r = cli.run(&["users"]);
    assert_eq!(
        r.out,
        format!("{:<24} {:<6} \n{:<24} {:<6} disabled\n", "admin", "admin", "carol", "user")
    );

    // set-public-host validates and stores the address shown in SSH commands.
    assert_eq!(cli.run(&["set-public-host", "bad host!"]).code, 1);
    let usage = cli.run(&["set-public-host"]);
    assert_eq!(
        (usage.code, usage.out.as_str()),
        (1, "Usage: boukarou set-public-host <ip-or-hostname>\n")
    );
    let r = cli.run(&["set-public-host", " 203.0.113.10 "]);
    assert_eq!((r.code, r.out.as_str()), (0, "Public address set to 203.0.113.10.\n"));

    // info shows the paths and LXD settings in use.
    let r = cli.run(&["info"]);
    assert_eq!(r.code, 0);
    let data = cli.data_dir.display();
    assert_eq!(
        r.out,
        format!(
            "data directory : {data}\ndatabase       : {data}/panel.db\nLXD project    : boukarou-cli-test\nLXD network    : bkclibr0\n\
             storage pool   : default\nlistening on   : 0.0.0.0:1974\npublic address : 203.0.113.10\n"
        )
    );
}

#[test]
fn reset_admin_password_without_an_administrator_creates_one() {
    let cli = Cli::new();
    let r = cli.run(&["reset-admin-password"]);
    assert_eq!(r.code, 0);
    assert_eq!(
        r.out,
        "No administrator existed; one was created. Run this command again to get a fresh password.\n"
    );
    assert!(cli.data_dir.join("initial-admin-password").exists());
}
