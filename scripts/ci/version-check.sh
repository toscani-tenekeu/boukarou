#!/usr/bin/env bash
# CI check of a pull request's version: when VERSION changes, it must go up, server/Cargo.toml and
# web/package.json must match it, and CHANGELOG.md must have its section (the release notes).
# When VERSION is unchanged, it notes that merging will not publish a release.
#   scripts/ci/version-check.sh <base ref>   (e.g. origin/main)
set -euo pipefail
BASE=${1:?base ref}
v=$(tr -d '[:space:]' < VERSION)
# A base without VERSION (before 4.0.0) counts as 0.0.0.
old=$( (git show "$BASE:VERSION" 2>/dev/null || echo 0.0.0) | tr -d '[:space:]')
fail=0
err() { echo "::error::$1"; fail=1; }

[[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || err "VERSION is not X.Y.Z: '$v'"
grep -q "^version = \"$v\"" server/Cargo.toml || err "server/Cargo.toml is not at $v (run ./scripts/bump.sh $v)"
grep -q "\"version\": \"$v\"" web/package.json || err "web/package.json is not at $v (run ./scripts/bump.sh $v)"

if [ "$v" = "$old" ]; then
  echo "::notice::VERSION stays $v: merging this will not publish a release. Ship it with ./scripts/bump.sh patch|minor|major."
else
  if [ "$(printf '%s\n%s\n' "$old" "$v" | sort -V | tail -1)" != "$v" ]; then
    err "VERSION goes down: $old -> $v"
  fi
  grep -qE "^## $v( |$)" CHANGELOG.md || err "CHANGELOG.md has no '## $v' section (the release notes)"
  if grep -q "Describe the change (#PR)" CHANGELOG.md; then err "CHANGELOG.md still has the placeholder line from bump.sh"; fi
  echo "Version $old -> $v: merging publishes v$v."
fi
exit $fail
