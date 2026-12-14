#!/usr/bin/env bash
# Bump the version in a pull request, sized to the change (semver):
#   ./scripts/bump.sh patch   fixes and small tweaks            4.0.0 -> 4.0.1
#   ./scripts/bump.sh minor   new features, nothing breaks      4.0.1 -> 4.1.0
#   ./scripts/bump.sh major   breaking changes (API, data, setup) 4.1.0 -> 5.0.0
#   ./scripts/bump.sh X.Y.Z   an exact version
# Writes the version to VERSION, server/Cargo.toml, server/Cargo.lock and web/package.json, and adds
# a "## X.Y.Z (date)" section to CHANGELOG.md for you to fill in. Commit it with the change: once the
# pull request is merged, .github/workflows/release.yml tags vX.Y.Z and publishes the release.
set -euo pipefail
cd "$(dirname "$0")/.."

CURRENT=$(tr -d '[:space:]' < VERSION)
[[ $CURRENT =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]] || { echo "VERSION is not X.Y.Z: '$CURRENT'" >&2; exit 1; }
MA=${BASH_REMATCH[1]} MI=${BASH_REMATCH[2]} PA=${BASH_REMATCH[3]}
case "${1:-}" in
  major) NEXT="$((MA + 1)).0.0" ;;
  minor) NEXT="$MA.$((MI + 1)).0" ;;
  patch) NEXT="$MA.$MI.$((PA + 1))" ;;
  [0-9]*.[0-9]*.[0-9]*) NEXT=$1 ;;
  *) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac

echo "$NEXT" > VERSION
sed -i -E "0,/\"version\": *\"[^\"]*\"/s//\"version\": \"$NEXT\"/" web/package.json
sed -i -E "0,/^version = \"[^\"]*\"/s//version = \"$NEXT\"/" server/Cargo.toml
sed -i -E "/^name = \"boukarou-server\"$/{n;s/^version = \"[^\"]*\"/version = \"$NEXT\"/}" server/Cargo.lock
if ! { grep -q "\"version\": \"$NEXT\"" web/package.json && grep -q "^version = \"$NEXT\"" server/Cargo.toml \
  && grep -A1 '^name = "boukarou-server"$' server/Cargo.lock | grep -q "^version = \"$NEXT\""; }; then
  echo "Error: could not write $NEXT everywhere" >&2
  exit 1
fi

if ! grep -qE "^## $NEXT( |$)" CHANGELOG.md; then
  awk -v head="## $NEXT ($(date +%F))" '
    !done && /^## / { print head; print ""; print "### Fixed"; print "- Describe the change (#PR)"; print ""; done = 1 }
    { print }' CHANGELOG.md > CHANGELOG.md.new && mv CHANGELOG.md.new CHANGELOG.md
fi
echo "Version $CURRENT -> $NEXT. Fill in the $NEXT section of CHANGELOG.md, then commit."
