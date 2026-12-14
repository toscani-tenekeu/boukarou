# Contributing to Boukarou

Thanks for helping. Small, focused pull requests are the easiest to review.

## Before you start

- Open an issue first for anything bigger than a bug fix, so we can agree on the approach.
- One change per pull request. Link the issue with `Closes #N`.
- Give the pull request a [Conventional Commits](https://www.conventionalcommits.org) title, such as `fix(server): refuse empty names`. CI checks it.

## Development

Boukarou is a Rust server (`server/`) and a SolidJS interface (`web/`). You need [Rust](https://rustup.rs) (stable) and [Bun](https://bun.sh) for the web tooling.

```sh
cd server && cargo run                  # API on :1974, using ./data and the local LXD
cd web && bun install && bun run dev    # Vite dev server, proxies /api to :1974
```

Before opening a pull request, make sure these pass:

```sh
cd server && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd web && bun run typecheck && bun run build && bun run i18n
```

## Rules for changes

- Never expose host access to users: every container action goes through the `boukarou` LXD project and bridge.
- Keep the HTTP API and the SQLite schema compatible with existing installations. A change that breaks them is a major version.
- Keep English and French in step: API errors in `server/src/i18n.rs` (a test fails when one is missing), interface strings in `web/src/lib/fr.ts` (`bun run i18n`).
- Build interface pieces from the primitives in `web/src/components/ui` (Kobalte and Tailwind CSS).
- Keep user-facing text short and plain.

## Versions and releases

Boukarou uses [semantic versioning](https://semver.org): `MAJOR.MINOR.PATCH`, sized to what the change does for people who run it.

| Change | Bump | Example |
| --- | --- | --- |
| Fixes and small tweaks | patch | 4.0.0 → 4.0.1 |
| New features, nothing breaks | minor | 4.0.1 → 4.1.0 |
| Breaking changes (API, database, installation) | major | 4.1.0 → 5.0.0 |

A pull request that should ship runs `./scripts/bump.sh patch|minor|major` and fills in the new `CHANGELOG.md` section it adds (Added, Changed, Fixed, with the pull request number). The script writes the version to `VERSION`, `server/Cargo.toml`, `server/Cargo.lock` and `web/package.json`. Several small fixes can share one patch. A pull request that only touches docs, CI or tests can leave the version as it is.

When a new version reaches `main`, [the release workflow](.github/workflows/release.yml) builds the x86_64 and aarch64 tarballs, tags `vX.Y.Z` and publishes the release "Boukarou X.Y.Z" with that `CHANGELOG.md` section as its notes. Installations pick it up with `sudo boukarou update`. CI checks on every pull request that a changed version goes up, matches everywhere, and has its section.

## Pull requests

- Describe what changed and how you tested it.
- Screenshots help for interface changes.

By contributing, you agree that your work is released under the [AGPL-3.0-or-later](LICENSE).
