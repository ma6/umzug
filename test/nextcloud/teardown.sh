#!/usr/bin/env bash
# Entfernt die Test-Nextcloud samt Daten und ihre Einträge im
# Schlüsselbund. Den Eintrag onedrive-allowed-user lässt es stehen.
set -euo pipefail
cd "$(dirname "$0")"

SERVICE=com.martin-gude.umzug.test

if docker info >/dev/null 2>&1; then
  UMZUG_TEST_ADMIN_PASS=unbenutzt docker compose --profile zwei --profile grenzen down -v --remove-orphans
else
  echo "teardown.sh: Docker läuft nicht, nur der Schlüsselbund wird aufgeräumt." >&2
fi

for account in nextcloud-admin nextcloud-{a,b}-{soeren,lucja}; do
  security delete-generic-password -s "$SERVICE" -a "$account" >/dev/null 2>&1 || true
done
echo "Test-Nextcloud entfernt."
