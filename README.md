<p align="center"><img src="docs/logo.svg" width="120" alt="Boukarou"></p>

<h1 align="center">Boukarou</h1>

<p align="center"><strong>A free, self-hosted control panel for LXC containers on your own Ubuntu server.</strong></p>

<p align="center">
  <a href="https://github.com/toscani-tenekeu/boukarou/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/toscani-tenekeu/boukarou/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/toscani-tenekeu/boukarou/actions/workflows/e2e.yml"><img alt="E2E" src="https://github.com/toscani-tenekeu/boukarou/actions/workflows/e2e.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-blue?style=flat-square"></a>
  <img alt="Ubuntu 22.04 | 24.04 | 26.04" src="https://img.shields.io/badge/ubuntu-22.04%20%7C%2024.04%20%7C%2026.04-E95420?style=flat-square&logo=ubuntu&logoColor=white">
  <img alt="LXD 5.21" src="https://img.shields.io/badge/LXD-5.21-333333?style=flat-square">
  <img alt="Rust" src="https://img.shields.io/badge/server-Rust-000000?style=flat-square&logo=rust&logoColor=white">
  <img alt="SolidJS" src="https://img.shields.io/badge/web-SolidJS-2C4F7C?style=flat-square&logo=solid&logoColor=white">
</p>

## Overview

Boukarou puts LXC containers behind a simple web panel. You install it on a server you own, create accounts for the people you trust, give each one the limits you want, and they run their own Linux systems: root over SSH, a root console in the browser, snapshots, metrics and custom domains with HTTPS.

It is the open-source edition of [KmerHosting LXC VPS Hosting](https://lxc.kmerhosting.com): the same container features, with no billing. Everything is free; the only limits are the ones you set.

> A *boukarou* is the round hut of Cameroon's villages: small, sturdy and self-contained, like a container.

![Container overview](docs/container.png)

## Table of contents

- [Features](#features)
- [Requirements](#requirements)
- [Installation](#installation)
- [Upgrading](#upgrading)
- [Configuration](#configuration)
- [CLI reference](#cli-reference)
- [Usage](#usage)
- [Architecture](#architecture)
- [Development](#development)
- [Testing and CI](#testing-and-ci)
- [Versions and releases](#versions-and-releases)
- [Project structure](#project-structure)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)

## Features

**For users**

- Containers from 35 systems: Ubuntu, Debian, Alpine, Rocky Linux, AlmaLinux, CentOS Stream, Fedora, Amazon Linux, Arch, Gentoo, Oracle Linux, openEuler, openSUSE, Devuan, Linux Mint and ALT Linux.
- vCPU, memory and disk chosen per container, and resized later (CPU and memory change live, disk only grows).
- SSH on a dedicated port per container, with a generated root password (shown once) and an optional SSH public key.
- A root console in the browser.
- Start, stop, restart, freeze, unfreeze, reinstall to a fresh system, and delete.
- Snapshots: take, restore and delete.
- CPU, memory, disk and network charts, and monthly traffic.
- Custom domains with HTTPS (nginx reverse proxy and Let's Encrypt).
- Two-factor sign-in (TOTP), English and French, light and dark themes.

![Containers list](docs/containers.png)

**For the administrator** (`/admin`)

- One administrator account, created at installation; sign-in is by username and password.
- Users with a temporary password; they choose their own at first sign-in.
- Optional per-user limits: containers, total vCPU, memory and disk, snapshots per container, monthly traffic per container, and domains.
- Containers over their monthly traffic are slowed to 1 kbit/s until the next month.
- Every container on the server, the activity log, default limits for new users, and the systems users may install.
- Host health: load, memory, storage pool usage and LXD version.

![Admin overview](docs/admin-overview.png)

## Requirements

- **Ubuntu 22.04, 24.04 or 26.04** (the installer refuses other systems and versions older than 22.04).
- A KVM virtual machine or a dedicated server, with systemd as PID 1. It cannot itself be a container (LXC, OpenVZ).
- Root access.
- At least 25 GB of free disk for containers when LXD is set up for the first time.
- These ports reachable from the Internet:

| Port | Use |
| --- | --- |
| `1974/tcp` | The panel (not needed when it is served on a domain) |
| `2200-2999/tcp` | SSH into containers, one port each (the range can be changed in Settings) |
| `80/tcp`, `443/tcp` | Custom domains and certificates |

When UFW is active, the installer opens these ports. If your provider has its own firewall, open them there too.

## Installation

```bash
curl -fsSL https://raw.githubusercontent.com/toscani-tenekeu/boukarou/main/deploy/install.sh | sudo bash
```

[`deploy/install.sh`](deploy/install.sh) runs without questions and is safe to run again. It:

1. checks the system (Ubuntu 22.04 or newer, systemd, not a container);
2. installs `ca-certificates`, `curl`, `tar`, `snapd` and `btrfs-progs`;
3. installs nginx and certbot for custom domains, unless `BOUKAROU_NO_DOMAINS` is set or port 80 is already taken;
4. installs LXD 5.21 from the snap store unless LXD is already installed (an existing LXD snap is kept as it is) and, when LXD has no storage pool yet, creates a btrfs pool so disk sizes are enforced;
5. downloads the latest release for the server's architecture (x86_64 or aarch64), checks its SHA-256 and unpacks it to `/opt/boukarou`: one `boukarou-server` binary and the built web interface, so nothing is compiled on your server;
6. writes `/etc/boukarou/boukarou.env`, installs the `boukarou` systemd service and the `boukarou` command, and starts the panel on port **1974**;
7. sets the public address shown in SSH commands, and opens the firewall ports when UFW is active;
8. prints the administrator's username (`admin`) and generated password **once**.

Then open `http://SERVER_IP:1974/admin`.

To serve the panel itself on a domain with HTTPS, create the DNS record first, then run:

```bash
curl -fsSL https://raw.githubusercontent.com/toscani-tenekeu/boukarou/main/deploy/install.sh | sudo BOUKAROU_DOMAIN=panel.example.com BOUKAROU_EMAIL=you@example.com bash
```

The installer options are listed under [Configuration](#installer-options).

## Upgrading

```bash
sudo boukarou update
```

This downloads the latest release, replaces `/opt/boukarou` and restarts the service. If the new version does not start, it goes back to the previous one. `sudo boukarou update 4.0.0` installs a given version. Containers keep running, and the database is used as it is.

**From Boukarou 3.x** (the Bun version), run the installer once more instead: `curl -fsSL https://raw.githubusercontent.com/toscani-tenekeu/boukarou/main/deploy/install.sh | sudo bash`. It replaces the old checkout in `/opt/boukarou` with the Rust release and keeps `/var/lib/boukarou`: accounts, passwords, sessions and containers carry over. The 3.x `boukarou update` command can't install 4.0, because it builds with Bun.

## Configuration

### Installer options

Set these in the environment of `install.sh`.

| Variable | Default | Purpose |
| --- | --- | --- |
| `BOUKAROU_PORT` | `1974` | Port of the panel (1024-65535) |
| `BOUKAROU_DOMAIN` | none | Serve the panel on this domain with HTTPS; the panel then listens on 127.0.0.1 only |
| `BOUKAROU_EMAIL` | none | Let's Encrypt contact for the panel's certificate |
| `BOUKAROU_NO_DOMAINS` | none | Skip nginx and certbot; custom domains stay off |
| `BOUKAROU_POOL_SIZE` | 60% of free disk | Size of the btrfs pool, for example `200GB`; only used when LXD is set up for the first time |
| `BOUKAROU_VERSION` | latest release | Version to install, for example `4.0.0` |
| `BOUKAROU_TARBALL` | none | Install a local build made with `scripts/package.sh` instead of downloading one |
| `BOUKAROU_REPO` | `toscani-tenekeu/boukarou` | GitHub repository to download releases from |

### Server environment

The service reads `/etc/boukarou/boukarou.env`. All variables are optional.

| Variable | Default | Purpose |
| --- | --- | --- |
| `NODE_ENV` | | `production` stores data in `/var/lib/boukarou` instead of `./data` |
| `PORT` | `1974` | HTTP port |
| `HOST` | `0.0.0.0` | Address to listen on |
| `BOUKAROU_DATA_DIR` | `/var/lib/boukarou` (production), `./data` (development) | SQLite database and the initial administrator password file |
| `BOUKAROU_PROJECT` | `boukarou` | LXD project that holds every container |
| `BOUKAROU_NETWORK` | `boukaroubr0` | LXD bridge the containers use (created if missing) |
| `BOUKAROU_POOL` | `default` | LXD storage pool |
| `BOUKAROU_MANAGE_UFW` | `true` | Set to `false` so the panel never changes UFW rules |
| `BOUKAROU_LXC_BINARY` | auto | Path of the `lxc` (or `incus`) client |
| `BOUKAROU_LXD_SOCKET` | auto | Path of the LXD unix socket (used to locate container disks for metrics) |
| `BOUKAROU_RESERVED_DOMAINS` | none | Comma-separated names that can never be attached to a container (the panel's own domain is added by the installer) |
| `BOUKAROU_NGINX_SITES_AVAILABLE` | `/etc/nginx/sites-available` | Where custom-domain sites are written |
| `BOUKAROU_NGINX_SITES_ENABLED` | `/etc/nginx/sites-enabled` | Where they are enabled |
| `BOUKAROU_WEB_DIST` | `web/dist` (`/opt/boukarou/web/dist` when installed) | Built web interface |

Panel settings (public address, SSH port range, Let's Encrypt email, default limits for new users, available systems) are changed in **Admin > Settings** and stored in the database.

## CLI reference

Run on the server, as root.

| Command | What it does |
| --- | --- |
| `boukarou doctor` | Checks the service, the HTTP port, the installed version, LXD, the project, the storage pool, nginx and certbot |
| `boukarou reset-admin-password` | Sets a new random administrator password, turns two-factor sign-in off and signs out every session |
| `boukarou reset-admin-password --prompt` | Same, with a password you type |
| `boukarou reset-password <username>` | New temporary password for a user, who must change it at next sign-in |
| `boukarou users` | Lists accounts |
| `boukarou set-public-host <ip or host>` | Address shown in SSH commands and used for custom domains |
| `boukarou info` | Data directory, database, LXD project, network, pool, listen address and public address |
| `boukarou init` | Creates the administrator if none exists and shows the initial password |
| `boukarou update [X.Y.Z]` | Updates to the latest release (or that version) and restarts; goes back if it does not start |
| `boukarou restart` | Restarts the service |
| `boukarou logs` | Follows the service logs |
| `boukarou uninstall [--yes]` | Removes the panel, its database and settings. Containers, snapshots and the LXD project are kept. Without `--yes` it asks you to type `REMOVE` |

The administrator password cannot be changed from the web interface: use `boukarou reset-admin-password`.

## Usage

### Admin console

Sign in as `admin` and open `/admin`. **Overview** shows the host and LXD status, **Users** the accounts, **Containers** every container, **Activity** the log, and **Settings** the public address, SSH port range, default limits and available systems.

### Users and limits

In **Admin > Users > New user**, choose a username and either a password or a generated one; the user picks their own at first sign-in. Each limit is optional (empty means unlimited):

| Limit | Applies to |
| --- | --- |
| Containers | Number of containers |
| vCPU, memory, disk | Total across all their containers |
| Snapshots | Per container |
| Monthly traffic | Per container, in and out |
| Domains | Total across all their containers |

Creating or resizing beyond a limit is refused with a clear message. The administrator has no limits. A user can be disabled (which signs them out), have their password or two-factor sign-in reset, or be deleted with their containers.

### Containers and the console

Users create containers from **New container**: a name, a system, vCPU, memory, disk and an optional SSH key. When the container is ready, the overview shows the SSH command and the root password, revealed once. The **Console** tab opens a root shell in the browser: the server runs `lxc exec` in a pseudo-terminal and streams it over a WebSocket, and only the owner (or the administrator) can open it.

![Browser console](docs/console-dark.png)

### Snapshots

The **Snapshots** tab takes a snapshot of the container, restores it (the container returns to that state) or deletes it. The administrator can cap the number of snapshots per container.

![New container](docs/new-container.png)

## Architecture

- **One process.** A Rust server (`boukarou-server`, [axum](https://github.com/tokio-rs/axum) on tokio, in `server/`) holds the JSON API, the static web interface and the console WebSocket. It runs as the `boukarou` systemd service: `/opt/boukarou/bin/boukarou-server serve`. The same binary is the server-side `boukarou` CLI.
- **Database.** SQLite (bundled through `rusqlite`) stores accounts, sessions, containers, metrics, traffic, domains and activity in `/var/lib/boukarou/panel.db`. No external database. The schema is the one Boukarou 3.x used, so existing databases open as they are.
- **LXD.** Every container lives in one dedicated project (`boukarou`) on one dedicated bridge (`boukaroubr0`), apart from anything else on the host. The panel drives LXD through the `lxc` command line, with argument lists, never a shell. Each container gets a fixed private IPv4 address, and its SSH port is forwarded with an LXD proxy device.
- **Provisioning.** Up to two containers are built at a time; each gets OpenSSH, a generated root password and the user's SSH key.
- **Console.** `lxc exec` in a pseudo-terminal, streamed over a WebSocket.
- **Metrics.** Sampled every minute and kept for 7 days. Traffic is counted per calendar month.
- **Custom domains.** One nginx site per domain (`boukarou-domain-*.conf`) and a Let's Encrypt certificate (webroot).
- **Accounts.** Argon2id password hashes, server-side sessions in an HttpOnly cookie, sign-in throttling, optional TOTP.
- **Web interface.** A SolidJS single-page app, built with Vite and served by the Rust server.

### Tech stack

| Part | Technology |
| --- | --- |
| Server | Rust: axum, tokio, rusqlite (SQLite), argon2, pty-process |
| Containers | LXD 5.21 (snap), btrfs storage pool |
| Web interface | SolidJS, TypeScript, @solidjs/router, Kobalte, Tailwind CSS v4, unovis charts, xterm.js, Vite |
| Reverse proxy and certificates | nginx, certbot (optional) |
| Service | systemd |

## Development

Requirements: [Rust](https://rustup.rs) (stable) for the server and [Bun](https://bun.sh) to install and build the web interface. LXD is only needed to work on containers; run it on a disposable machine or VM.

```bash
cd server && cargo run                    # API and console on :1974, data in ./data, uses the local LXD
cd web && bun install && bun run dev      # Vite dev server; proxies /api and the console to :1974
cd server && cargo clippy --all-targets -- -D warnings && cargo test   # lint, unit, CLI and API tests (no LXD)
cd web && bun run typecheck && bun run build && bun run i18n           # types, build into web/dist, French strings
scripts/package.sh                        # the release tarball, as CI builds it
```

The Playwright smoke test lives in `web/e2e` and needs a browser once: `cd web && bunx playwright install chromium`. Against a server without LXD, run only the tests that don't create containers: `bun run test:ui --grep-invert @lxd` (with the server's `PORT` and `BOUKAROU_DATA_DIR` in the environment).

To run the server without touching the default project, bridge or firewall, give it scratch names and a scratch data directory (this is what the end-to-end tests do):

```bash
(cd web && bun run build) && (cd server && cargo build --release)
NODE_ENV=production PORT=19740 BOUKAROU_WEB_DIST=web/dist \
BOUKAROU_PROJECT=boukarou-dev BOUKAROU_NETWORK=bkdevbr0 \
BOUKAROU_MANAGE_UFW=false BOUKAROU_DATA_DIR=/tmp/boukarou-dev \
server/target/release/boukarou-server
```

The first start creates the administrator and saves the password in `$BOUKAROU_DATA_DIR/initial-admin-password`. Run the CLI against the same data with the same environment, for example `BOUKAROU_DATA_DIR=/tmp/boukarou-dev server/target/release/boukarou-server reset-admin-password`.

French translations live in `web/src/lib/fr.ts` (interface) and `server/src/i18n.rs` (API errors). English is the key.

## Testing and CI

| What | Where | What it proves |
| --- | --- | --- |
| Unit, CLI and API tests | `server/src` (`#[cfg(test)]`), `server/tests`, `cargo test` | Password hashing and verification (including hashes made by Boukarou 3.x), sessions (expiry, revocation, disabled accounts), cookies, sign-in throttling, TOTP against the RFC 6238 vectors, input validation, per-user limits, LXD helpers, domain names, settings, metrics, image catalogue, the `boukarou` CLI, a French translation for every API error, and the HTTP API of a real server process without LXD: sign-in, CSRF header, users and limits, forced password change, two-factor sign-in, settings, static files and path traversal, and the console WebSocket through a stand-in `lxc` |
| LXD end-to-end | `server/tests/e2e_lxd.rs`, `cargo test --release --test e2e_lxd -- --ignored` | On a real LXD: admin bootstrap and wrong-password rejection, a user with limits, Ubuntu 24.04, Debian 12 and Alpine 3.24 containers, power actions, limits on create and resize, SSH with a key and with the generated password, the browser console, snapshots create/restore/delete, metrics and activity, custom domains reported unavailable without nginx, reinstall, delete, sign-out, user deletion and `reset-admin-password` |
| Web interface | `cd web && bun run typecheck && bun run build && bun run i18n` | Types, the production build, and a French translation for every interface string |
| Web interface smoke test | `web/e2e/smoke.spec.ts`, `bun run test:ui` (Playwright, Chromium) | The sign-in page, a wrong password, the admin console, and a user who sees their container on the dashboard and runs a command in the browser console |

The end-to-end and Playwright tests create and delete real containers. They need the server's environment and run on GitHub-hosted runners; don't run them on a server you care about.

GitHub Actions workflows:

| Workflow | Runs on | Jobs |
| --- | --- | --- |
| [`ci.yml`](.github/workflows/ci.yml) | Pull requests and `main` | The version check (a changed version goes up, matches everywhere and has its CHANGELOG section). On Ubuntu 22.04 and 24.04: `cargo fmt --check`, clippy with warnings as errors and `cargo test`. The web interface: type check, build and French strings. `bash -n` and ShellCheck on the shell scripts. Also actionlint, gitleaks and a Conventional Commits check of the pull request title |
| [`e2e.yml`](.github/workflows/e2e.yml) | Pull requests, `main` and on demand | On Ubuntu 22.04 and 24.04 with LXD 5.21: builds the release tarball, starts the server with a scratch project, bridge and data directory, runs the Playwright and LXD end-to-end tests, and checks the scratch project is empty afterwards. The installer job runs `deploy/install.sh` unattended with that tarball, then checks the systemd service on port 1974, signs in with the printed password, runs `boukarou info`, `users`, `doctor`, `set-public-host`, `reset-admin-password` and `update`, runs the installer again and finishes with `boukarou uninstall --yes` |
| [`release.yml`](.github/workflows/release.yml) | A new version reaching `main` | Builds the x86_64 and aarch64 tarballs, tags `vX.Y.Z` and publishes the release "Boukarou X.Y.Z" with them and that version's CHANGELOG section, marked Latest |

## Versions and releases

Boukarou uses [semantic versioning](https://semver.org), sized to what a change does for people who run it: a patch for fixes and small tweaks (4.0.1), a minor version for new features (4.1.0), a major version for breaking changes (5.0.0). A pull request that should ship runs `./scripts/bump.sh patch|minor|major` and fills in the `CHANGELOG.md` section it adds. When the new version reaches `main`, the release is built and published on its own. See [CONTRIBUTING.md](CONTRIBUTING.md#versions-and-releases).

## Project structure

```
boukarou/
├── server/                 Rust server and CLI (crate boukarou-server)
│   ├── src/
│   │   ├── main.rs         serve, or run a CLI command
│   │   ├── server.rs       start-up: administrator, LXD, background jobs, HTTP
│   │   ├── http.rs         request dispatch, guards, static files, security headers
│   │   ├── routes.rs       the JSON API
│   │   ├── auth.rs         passwords, sessions, throttling, TOTP
│   │   ├── instances.rs    containers: create, power, resize, snapshots, limits
│   │   ├── lxd.rs          the lxc command line, project and bridge set-up
│   │   ├── terminal.rs     the browser console (pseudo-terminal over a WebSocket)
│   │   ├── metrics.rs      sampling, traffic quotas, chart series
│   │   ├── domains.rs      custom domains (nginx, certbot)
│   │   ├── db.rs           SQLite schema and settings
│   │   ├── images.rs       systems offered
│   │   ├── i18n.rs         French API errors
│   │   ├── bootstrap.rs    first administrator
│   │   ├── cli.rs          boukarou command (server side)
│   │   └── config.rs       environment
│   └── tests/              CLI, HTTP API and LXD end-to-end tests
├── web/                    SolidJS interface (Kobalte, Tailwind CSS v4)
│   ├── src/
│   │   ├── pages/          containers, container tabs, admin console, account
│   │   ├── components/     app components and ui/ primitives
│   │   └── lib/            API client, i18n, French strings (fr.ts)
│   ├── e2e/                Playwright smoke test
│   └── scripts/            i18n-check.ts (missing French strings)
├── deploy/
│   ├── install.sh          installer
│   ├── boukarou            the boukarou command (installed in /usr/local/bin)
│   ├── boukarou.service    systemd unit
│   └── uninstall.sh        removal
├── scripts/
│   ├── bump.sh             version bump and CHANGELOG section
│   ├── package.sh          release tarball
│   └── ci/                 CI helpers
├── VERSION, CHANGELOG.md
├── docs/                   logo and screenshots
└── .github/workflows/      ci.yml, e2e.yml, release.yml
```

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first.

1. Open an issue describing the bug or the change.
2. Open a pull request that closes it (`Closes #N`), with a [Conventional Commits](https://www.conventionalcommits.org) title such as `fix(server): refuse empty names` or `feat(web): show traffic per day`. CI checks the title.
3. Make sure `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `server/`, and `bun run typecheck`, `bun run build` and `bun run i18n` in `web/`, and keep English and French in step.
4. If the change should ship, bump the version with `./scripts/bump.sh` and fill in its CHANGELOG section.

## Security

Please report vulnerabilities privately through [GitHub security advisories](https://github.com/toscani-tenekeu/boukarou/security/advisories/new), not in public issues. See [SECURITY.md](SECURITY.md).

- The panel controls LXD on the host and runs as root. Only give accounts to people you would trust with a Linux root shell.
- Passwords are hashed with Argon2id. Sign-in is rate-limited, sessions are kept on the server and can be revoked, and two-factor sign-in is available.
- Requests that change something need a custom header, which blocks cross-site attacks. The console only accepts connections from the panel's own page.
- Serve the panel over HTTPS (`BOUKAROU_DOMAIN`) when it is on the Internet.

## License

Boukarou is free software under the [GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later). If you run a modified version for others over a network, you must offer them its source code.

Copyright (C) 2026 KmerHosting LLC.
