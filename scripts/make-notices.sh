#!/usr/bin/env bash
# Writes THIRD_PARTY_NOTICES.md: the licences of everything the app ships.
# Rust crates via cargo-about (src-tauri/about.toml, about.hbs), npm packages
# via license-checker (production only). Fixed entries (sidecars, models,
# vendored libraries) go into scripts/make-notices.mjs. The file is checked
# in and bundled; scripts/check-licenses.sh warns when the lock files changed.
#
# Needs: cargo-about (cargo install cargo-about --locked --features cli).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! cargo about --version >/dev/null 2>&1; then
  echo "cargo-about fehlt. Installiere es mit: cargo install cargo-about --locked --features cli" >&2
  exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "Rust-Crates …"
(cd src-tauri && cargo about generate --offline about.hbs -o "$WORK/rust.md" 2>/dev/null)

echo "npm-Pakete …"
npx --yes license-checker-rseidelsohn@4 --production --excludePrivatePackages --json --out "$WORK/npm.json" >/dev/null

node scripts/make-notices.mjs "$WORK/rust.md" "$WORK/npm.json" > THIRD_PARTY_NOTICES.md
echo "Geschrieben: THIRD_PARTY_NOTICES.md ($(wc -c < THIRD_PARTY_NOTICES.md | tr -d ' ') Bytes)"
