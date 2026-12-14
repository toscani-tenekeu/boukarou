#!/usr/bin/env bash
# Builds the release tarball that deploy/install.sh and `boukarou update` install:
#   boukarou-linux-<arch>.tar.gz
#     boukarou/bin/boukarou-server   the Rust server and CLI (release build)
#     boukarou/web/dist/             the SolidJS interface
#     boukarou/deploy/               the service unit, the `boukarou` command and uninstall.sh
#     boukarou/VERSION
#   scripts/package.sh [output directory]   (default: dist/)
# Needs cargo and bun. Run it on the oldest Ubuntu you support (22.04): the binary links to its glibc.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=$(realpath -m "${1:-dist}")
ARCH=$(uname -m)
v=$(tr -d '[:space:]' < VERSION)

(cd web && bun install --frozen-lockfile && bun run build)
(cd server && cargo build --release --locked)

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
root="$stage/boukarou"
install -d "$root/bin" "$root/web" "$root/deploy"
install -m 755 server/target/release/boukarou-server "$root/bin/"
cp -r web/dist "$root/web/dist"
install -m 644 deploy/boukarou.service "$root/deploy/"
install -m 755 deploy/boukarou deploy/uninstall.sh deploy/install.sh "$root/deploy/"
install -m 644 VERSION LICENSE "$root/"

mkdir -p "$OUT"
tar -C "$stage" -czf "$OUT/boukarou-linux-$ARCH.tar.gz" boukarou
(cd "$OUT" && sha256sum "boukarou-linux-$ARCH.tar.gz" > "boukarou-linux-$ARCH.tar.gz.sha256")
echo "Built $OUT/boukarou-linux-$ARCH.tar.gz (Boukarou $v)"
