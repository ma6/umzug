#!/usr/bin/env bash
# Writes THIRD_PARTY_NOTICES.md: the licences of everything the app ships.
# Rust crates via cargo-about (src-tauri/about.toml, about.hbs), npm packages
# via license-checker (production only), the Go modules in the rclone sidecar
# via go-licenses (the linked graph for darwin/arm64) plus the Go standard
# library. Fixed entries (sidecars, models,
# vendored libraries) go into scripts/make-notices.mjs. The file is checked
# in and bundled; scripts/check-licenses.sh warns when the lock files changed.
#
# Needs: cargo-about (cargo install cargo-about --locked --features cli) and
# go-licenses (go install github.com/google/go-licenses/v2@v2.0.1).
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

echo "Go-Module des rclone-Sidecars …"
GO_LICENSES="$(command -v go-licenses || echo "$(go env GOPATH 2>/dev/null)/bin/go-licenses")"
if [[ ! -x "$GO_LICENSES" ]]; then
  echo "go-licenses fehlt. Installiere es mit: go install github.com/google/go-licenses/v2@v2.0.1" >&2
  exit 1
fi
(
  cd sidecar/rclone
  export GOOS=darwin GOARCH=arm64 CGO_ENABLED=0
  "$GO_LICENSES" report . --ignore github.com/ma6/umzug > "$WORK/go.csv" 2>/dev/null
  "$GO_LICENSES" save . --ignore github.com/ma6/umzug --save_path "$WORK/go" 2>/dev/null
  go list -m -f '{{.Path}} {{.Version}}' all > "$WORK/go-versions.txt"
  # Homebrew keeps Go's LICENSE one level above GOROOT.
  goroot="$(go env GOROOT)"
  licence="$goroot/LICENSE"; [[ -f "$licence" ]] || licence="$goroot/../LICENSE"
  [[ -f "$licence" ]] || { echo "Lizenz der Go-Standardbibliothek nicht gefunden." >&2; exit 1; }
  cat "$licence" > "$WORK/go-stdlib-LICENSE"
  go env GOVERSION > "$WORK/go-stdlib-version.txt"
)

node scripts/make-notices.mjs "$WORK/rust.md" "$WORK/npm.json" "$WORK" > THIRD_PARTY_NOTICES.md
echo "Geschrieben: THIRD_PARTY_NOTICES.md ($(wc -c < THIRD_PARTY_NOTICES.md | tr -d ' ') Bytes)"
