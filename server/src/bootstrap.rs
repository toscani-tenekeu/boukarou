//! Port of `server/bootstrap.ts`: the first start creates the single administrator with a random password.

use std::io::{IsTerminal, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use rusqlite::{OptionalExtension, params};

use crate::auth::{generate_password, hash_password_sync};
use crate::config::config;
use crate::db::{self, Event, log_event, now};

/// Where the first administrator password is kept for the installer (mode 0600).
pub fn initial_password_file() -> PathBuf {
    config().data_dir.join("initial-admin-password")
}

/// Creates the administrator when there is none and returns its password; `None` when one exists.
pub fn ensure_admin(announce: bool) -> Option<String> {
    let exists = db::with(|c| c.query_row("SELECT 1 FROM users WHERE role = 'admin'", [], |_| Ok(())).optional()).unwrap_or_else(|e| {
        eprintln!("Cannot read the users: {e}");
        std::process::exit(1)
    });
    if exists.is_some() {
        return None;
    }
    let password = generate_password(20);
    db::with(|c| {
        c.execute(
            "INSERT INTO users(username, password_hash, role, created_at) VALUES('admin', ?, 'admin', ?)",
            params![hash_password_sync(&password), now()],
        )
    })
    .unwrap_or_else(|e| {
        eprintln!("Cannot create the administrator: {e}");
        std::process::exit(1)
    });
    log_event(Event {
        action: "admin.created",
        message: Some("admin".into()),
        ..Default::default()
    });
    let file = initial_password_file();
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&file)
        .and_then(|mut f| f.write_all(format!("{password}\n").as_bytes()));
    if let Err(e) = written {
        eprintln!("Cannot write {}: {e}", file.display());
    }
    // On a terminal (development) the password is printed. Under systemd it would land in
    // the journal, so the installer reads the file instead.
    if announce && std::io::stdout().is_terminal() {
        println!("Administrator account created");
        println!("  username: admin");
        println!("  password: {password}");
        println!("  (also saved to {})", file.display());
    } else if announce {
        println!("Administrator account \"admin\" created. Password saved to {}", file.display());
    }
    Some(password)
}
