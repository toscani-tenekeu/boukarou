//! Port of `server/cli.ts`: `boukarou <command>`, administration on the server itself. Same commands,
//! output lines and exit codes (the installer and the tests read them).

use std::io::{BufRead, IsTerminal, Write};
use std::sync::LazyLock;

use nix::sys::termios::{LocalFlags, SetArg, tcgetattr, tcsetattr};
use regex::Regex;
use rusqlite::{OptionalExtension, params};

use crate::auth::{generate_password, hash_password_sync};
use crate::bootstrap::{ensure_admin, initial_password_file};
use crate::config::config;
use crate::db::{self, Event, UserRow, get_setting, log_event, set_setting};

pub static HOST_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9.:-]{2,253}$").unwrap());

fn line(s: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{s}");
    let _ = out.flush();
}

/// `prompt()`: one line from stdin, `None` at end of input.
fn read_line() -> Option<String> {
    let mut s = String::new();
    match std::io::stdin().lock().read_line(&mut s) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(s.trim_end_matches(['\n', '\r']).to_string()),
    }
}

/// Asks a question without echoing the answer (stty -echo, as the TypeScript did).
fn ask_hidden(question: &str) -> String {
    print!("{question}");
    let _ = std::io::stdout().flush();
    let stdin = std::io::stdin();
    let saved = if stdin.is_terminal() { tcgetattr(&stdin).ok() } else { None };
    if let Some(saved) = &saved {
        let mut quiet = saved.clone();
        quiet.local_flags.remove(LocalFlags::ECHO);
        let _ = tcsetattr(&stdin, SetArg::TCSANOW, &quiet);
    }
    let answer = read_line().unwrap_or_default();
    if let Some(saved) = &saved {
        let _ = tcsetattr(&stdin, SetArg::TCSANOW, saved);
    }
    line("");
    answer
}

fn revoke_sessions(user_id: i64) {
    let _ = db::with(|c| c.execute("DELETE FROM sessions WHERE user_id = ?", [user_id]));
}

/// Runs one command and returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let cmd = args.first().map(String::as_str);
    let rest = args.get(1..).unwrap_or(&[]);
    let has = |flag: &str| rest.iter().any(|a| a == flag);
    match cmd {
        Some("init") => {
            if let Some(password) = ensure_admin(false) {
                line("Administrator created.");
                line("  username: admin");
                line(&format!("  password: {password}"));
            } else if initial_password_file().exists() {
                line("Administrator already exists.");
                line("  username: admin");
                let saved = std::fs::read_to_string(initial_password_file()).unwrap_or_default();
                line(&format!("  password: {}", saved.trim()));
            } else {
                line("Administrator already exists. Use `boukarou reset-admin-password` if you lost the password.");
            }
            0
        }
        Some("reset-admin-password") => {
            let admin = db::with(|c| {
                c.query_row(
                    "SELECT * FROM users WHERE role = 'admin' ORDER BY id LIMIT 1",
                    [],
                    UserRow::from_row,
                )
                .optional()
            })
            .ok()
            .flatten();
            let Some(admin) = admin else {
                ensure_admin(false);
                line("No administrator existed; one was created. Run this command again to get a fresh password.");
                return 0;
            };
            let password = if has("--prompt") {
                let p = ask_hidden("New administrator password (10+ characters): ");
                if crate::js::len16(&p) < 10 {
                    line("Too short. Nothing changed.");
                    return 1;
                }
                p
            } else {
                generate_password(20)
            };
            let r = db::with(|c| {
                c.execute(
                    "UPDATE users SET password_hash = ?, disabled = 0, totp_enabled = 0, totp_secret = NULL WHERE id = ?",
                    params![hash_password_sync(&password), admin.id],
                )
            });
            if let Err(e) = r {
                eprintln!("{e}");
                return 1;
            }
            revoke_sessions(admin.id);
            let _ = std::fs::remove_file(initial_password_file());
            log_event(Event {
                user_id: Some(admin.id),
                action: "admin.password_reset",
                message: Some("from the command line".into()),
                ..Default::default()
            });
            line("Administrator password reset. Two-factor sign-in was turned off and all sessions were signed out.");
            line(&format!("  username: {}", admin.username));
            if !has("--prompt") {
                line(&format!("  password: {password}"));
            }
            0
        }
        Some("reset-password") => {
            let given = rest.first().filter(|s| !s.is_empty()).cloned();
            let username = given
                .or_else(|| {
                    print!("Username: ");
                    let _ = std::io::stdout().flush();
                    read_line()
                })
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            let Some(user) = db::user_by_name(&username) else {
                line("No such user.");
                return 1;
            };
            let password = generate_password(16);
            let r = db::with(|c| {
                c.execute(
                    "UPDATE users SET password_hash = ?, must_change_password = ? WHERE id = ?",
                    params![hash_password_sync(&password), i64::from(!user.is_admin()), user.id],
                )
            });
            if let Err(e) = r {
                eprintln!("{e}");
                return 1;
            }
            revoke_sessions(user.id);
            line(&format!("New password for {}: {password}", user.username));
            if !user.is_admin() {
                line("They will be asked to choose their own at next sign-in.");
            }
            0
        }
        Some("users") => {
            let rows = db::with(|c| {
                let mut stmt = c.prepare("SELECT username, role, disabled FROM users ORDER BY id")?;
                let rows = stmt.query_map([], |r| {
                    Ok((db::text(r, "username")?, db::text(r, "role")?, db::int(r, "disabled")?))
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap_or_default();
            for (username, role, disabled) in rows {
                line(&format!("{username:<24} {role:<6} {}", if disabled != 0 { "disabled" } else { "" }));
            }
            0
        }
        Some("set-public-host") => {
            let host = rest.first().map(|s| s.trim().to_string()).unwrap_or_default();
            if !HOST_RE.is_match(&host) {
                line("Usage: boukarou set-public-host <ip-or-hostname>");
                return 1;
            }
            set_setting("public_host", &host);
            line(&format!("Public address set to {host}."));
            0
        }
        Some("info") => {
            let c = config();
            line(&format!("data directory : {}", c.data_dir.display()));
            line(&format!("database       : {}", c.db_file.display()));
            line(&format!("LXD project    : {}", c.project));
            line(&format!("LXD network    : {}", c.network));
            line(&format!("storage pool   : {}", c.pool));
            line(&format!("listening on   : {}:{}", c.host, c.port));
            let public = get_setting("public_host");
            line(&format!(
                "public address : {}",
                if public.is_empty() { "(not set)" } else { &public }
            ));
            0
        }
        _ => {
            line("Usage: boukarou <command>");
            line("");
            line("  reset-admin-password [--prompt]  new administrator password (random, or typed with --prompt)");
            line("  reset-password <username>        new random password for a user");
            line("  users                            list accounts");
            line("  set-public-host <ip|host>        address shown in SSH commands and used for domains");
            line("  info                             paths and LXD settings");
            line("  doctor                           check the installation");
            line("  update                           pull the latest version and restart");
            line("  logs                             follow the service logs");
            line("  uninstall                        remove the panel (containers are kept)");
            i32::from(cmd.is_some())
        }
    }
}
