#!/usr/bin/env bash
# Builds the rclone sidecar from sidecar/rclone (version and checksums in its
# go.mod and go.sum) into src-tauri/binaries/, where Tauri picks it up as
# bundle.externalBin. Skips the build when the binary is newer than its
# sources, so dev and build can call it every time.
#
#   scripts/build-rclone.sh            build if needed
#   scripts/build-rclone.sh --verify   build if needed, then smoke-test it
#
# The smoke test runs rclone rcd on 127.0.0.1 without any accounts, asks
# which rc calls exist and quits it again: no credentials, no data.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/sidecar/rclone"
OUT="$ROOT/src-tauri/binaries/rclone-aarch64-apple-darwin"

fail() { echo "build-rclone: $*" >&2; exit 1; }

command -v go >/dev/null 2>&1 || fail "Go fehlt. Installiere es mit: brew install go"

# rclone calls builds from source "-DEV"; ours says what it is instead.
want="$(cd "$SRC" && go list -m -f '{{.Version}}' github.com/rclone/rclone)-umzug"

if [[ ! -x "$OUT" || "$SRC/go.mod" -nt "$OUT" || "$SRC/go.sum" -nt "$OUT" || "$SRC/main.go" -nt "$OUT" ]]; then
  echo "rclone bauen …"
  mkdir -p "$(dirname "$OUT")"
  (cd "$SRC" && CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 GOFLAGS=-mod=readonly \
    go build -trimpath -buildvcs=false -ldflags "-s -w -X github.com/rclone/rclone/fs.VersionSuffix=umzug" -o "$OUT" .)
fi

[[ "${1:-}" == "--verify" ]] || exit 0

version="$("$OUT" version)"
grep -q "^rclone $want\$" <<<"$version" || fail "Version passt nicht, erwartet $want: $(head -1 <<<"$version")"
grep -q "os/type: darwin" <<<"$version" && grep -q "os/arch: arm64" <<<"$version" || fail "Nicht für darwin/arm64 gebaut."

backends="$("$OUT" help backends | awk '/^  [a-z0-9]+  +[A-Z]/ {print $1}' | sort | tr '\n' ' ')"
# crypt comes in through fs/operations (for cryptcheck); Umzug never uses it.
[[ "$backends" == "crypt local onedrive webdav " ]] || fail "Unerwartete Backends: $backends"

port="$(( 20000 + RANDOM % 20000 ))"
"$OUT" rcd --config "" --rc-addr "127.0.0.1:$port" --rc-no-auth >/dev/null 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
list=""
for _ in $(seq 1 50); do
  list="$(curl -fsS -X POST "http://127.0.0.1:$port/rc/list" 2>/dev/null)" && break
  sleep 0.1
done
[[ -n "$list" ]] || fail "rclone rcd antwortet nicht."
for call in sync/copy operations/copyfile operations/check operations/hashsum config/create job/status core/stats; do
  grep -q "\"Path\": \"$call\"" <<<"$list" || fail "rc-Befehl fehlt: $call"
done
curl -fsS -X POST "http://127.0.0.1:$port/core/quit" >/dev/null 2>&1 || true
wait "$pid" 2>/dev/null || true
trap - EXIT

echo "rclone $want geprüft: darwin/arm64, Backends ${backends% }, rc-Befehle vorhanden."
