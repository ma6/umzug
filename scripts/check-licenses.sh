#!/usr/bin/env bash
# Checks that every dependency we ship has a license compatible with MIT.
# Rust: cargo-deny (policy in src-tauri/deny.toml). npm: production deps only,
# because dev tooling is not shipped. Runs locally, no CI needed.
set -euo pipefail
cd "$(dirname "$0")/.."

ALLOW="MIT;MIT-0;Apache-2.0;BSD-2-Clause;BSD-3-Clause;ISC;Zlib;0BSD;Unlicense;CC0-1.0;MPL-2.0;Python-2.0;BlueOak-1.0.0"

if ! cargo deny --version >/dev/null 2>&1; then
  echo "cargo-deny fehlt. Installiere es mit: cargo install cargo-deny --locked" >&2
  exit 1
fi

echo "Rust-Abhängigkeiten …"
(cd src-tauri && cargo deny check licenses)

echo "npm-Abhängigkeiten (nur die ausgelieferten) …"
npx --yes license-checker-rseidelsohn@4 --production --excludePrivatePackages --onlyAllow "$ALLOW" --summary

# THIRD_PARTY_NOTICES.md notes a fingerprint of the lock files it was made from.
FINGERPRINT="$(cat package-lock.json src-tauri/Cargo.lock | shasum -a 256 | cut -c1-16)"
if ! grep -q "lock files $FINGERPRINT" THIRD_PARTY_NOTICES.md 2>/dev/null; then
  echo "Warnung: THIRD_PARTY_NOTICES.md ist veraltet. Neu erzeugen mit scripts/make-notices.sh" >&2
fi

echo "Alle Lizenzen sind mit MIT vereinbar."
