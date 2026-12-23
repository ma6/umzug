#!/usr/bin/env bash
# Ende-zu-Ende-Tests gegen die Test-Nextcloud und, falls angemeldet, das
# OneDrive-Testkonto (docs/testumgebung.md).
# Richtet sie ein, falls sie nicht läuft, und startet alle ignorierten
# Rust-Tests. Weitere Argumente gehen an cargo test.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"

docker info >/dev/null 2>&1 || { echo "test-e2e.sh: Docker läuft nicht (z. B. 'colima start')." >&2; exit 1; }

up() { curl -fsS "http://127.0.0.1:$1/status.php" 2>/dev/null | grep -q '"installed":true'; }
has() { security find-generic-password -s com.martin-gude.umzug.test -a "$1" >/dev/null 2>&1; }

if ! up 8081 || ! up 8082 || ! up 8083 || ! has nextcloud-a-lucja || ! has nextcloud-a-soeren || ! has nextcloud-b-lucja; then
  "$root/test/nextcloud/setup.sh" --zwei --grenzen
fi

# OneDrive nur, wenn das Testkonto angemeldet ist (scripts/onedrive-test-login.sh).
skip=()
if ! has onedrive-token; then
  echo "test-e2e.sh: kein onedrive-token im Test-Schlüsselbund, OneDrive-Tests werden übersprungen." >&2
  skip=(--skip onedrive)
fi

"$root/scripts/build-rclone.sh"
cd "$root/src-tauri"
cargo test "$@" -- --ignored ${skip[@]+"${skip[@]}"}
