#!/usr/bin/env bash
# Meldet das OneDrive-Testkonto einmal im Browser an und legt das Token
# für die Ende-zu-Ende-Tests im Test-Schlüsselbund ab (docs/testumgebung.md).
# Nur das Konto aus onedrive-allowed-user wird angenommen.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root/src-tauri"
cargo run --quiet --example onedrive_test_login
