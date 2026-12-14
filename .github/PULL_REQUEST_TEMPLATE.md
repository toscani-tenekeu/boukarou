Closes #

**What changed**

**How it was tested**

- [ ] `cd server && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` passes
- [ ] `cd web && bun run typecheck && bun run build && bun run i18n` passes
- [ ] If this should ship: `./scripts/bump.sh patch|minor|major` and the new `CHANGELOG.md` section
