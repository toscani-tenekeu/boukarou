# Changelog

Notable changes to Boukarou. Dates are YYYY-MM-DD. Versions before 4.0.0 are described in their [GitHub releases](https://github.com/toscani-tenekeu/boukarou/releases).

## 4.0.0 (2026-12-14)

Boukarou is now a Rust server and a SolidJS interface, released under the AGPL-3.0. The API, the database and the settings stay the same, so existing accounts, passwords, sessions and containers keep working.

### Changed
- The server is rewritten in Rust (axum, tokio, rusqlite), replacing the Bun/TypeScript server, with the same routes, responses, error messages and `boukarou` commands ([#34](https://github.com/toscani-tenekeu/boukarou/pull/34))
- The web interface is rewritten in SolidJS (Vite, TypeScript, Kobalte, Tailwind CSS), replacing the Vue app ([#34](https://github.com/toscani-tenekeu/boukarou/pull/34))
- Boukarou is now licensed under the GNU AGPL-3.0-or-later instead of MIT ([#34](https://github.com/toscani-tenekeu/boukarou/pull/34))
- The installer and `boukarou update` install a prebuilt release (x86_64 or aarch64, checked by SHA-256) instead of cloning the code and building it with Bun; Bun and git are no longer installed on the server ([#34](https://github.com/toscani-tenekeu/boukarou/pull/34))
- `boukarou update` goes back to the previous version if the new one does not start, and `boukarou update X.Y.Z` installs a given version ([#34](https://github.com/toscani-tenekeu/boukarou/pull/34))
- Releases follow the version in `VERSION`, sized to each change, with notes from this file ([#34](https://github.com/toscani-tenekeu/boukarou/pull/34))

### Upgrading
From 3.x, run the installer once more: `curl -fsSL https://raw.githubusercontent.com/toscani-tenekeu/boukarou/main/deploy/install.sh | sudo bash`. It replaces `/opt/boukarou` and keeps `/var/lib/boukarou`. The 3.x `boukarou update` cannot install 4.0.
