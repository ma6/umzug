#!/usr/bin/env bash
# Startet die Test-Nextcloud und richtet sie ein. Mehrfach aufrufbar.
#
#   test/nextcloud/setup.sh [--zwei] [--grenzen]
#
#   nc-a     http://127.0.0.1:8081  Windows-taugliche Namen erzwungen
#   nc-b     http://127.0.0.1:8082  mit --zwei, Standard-Regeln
#   grenzen  http://127.0.0.1:8083  mit --grenzen, nc-a hinter 1-MB-Limit
#
# Nutzende je Instanz: soeren (50 MB Kontingent), lucja (ohne Grenze).
# Alle Passwörter sind zufällig und liegen nur im Schlüsselbund unter dem
# Dienst com.martin-gude.umzug.test: nextcloud-admin, nextcloud-a-soeren,
# nextcloud-a-lucja, nextcloud-b-… (App-Passwörter). Siehe
# docs/testumgebung.md.
set -euo pipefail
cd "$(dirname "$0")"

SERVICE=com.martin-gude.umzug.test
USERS=(soeren lucja)

die() { echo "setup.sh: $*" >&2; exit 1; }

profiles=()
instances=(a)
for arg in "$@"; do
  case $arg in
    --zwei) profiles+=(--profile zwei); instances+=(b) ;;
    --grenzen) profiles+=(--profile grenzen) ;;
    -h|--help) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unbekannte Option: $arg" ;;
  esac
done

docker info >/dev/null 2>&1 || die "Docker läuft nicht (z. B. 'colima start')."

# Schreibt in den Schlüsselbund, ohne dass der Wert in einer
# Befehlszeile steht: Der Befehl geht über stdin an `security -i`,
# der Wert hex-kodiert.
keychain_set() {
  local hex
  hex=$(printf '%s' "$2" | xxd -p | tr -d '\n')
  printf 'add-generic-password -U -s %s -a %s -l "Umzug Test: %s" -X %s\n' \
    "$SERVICE" "$1" "$1" "$hex" | security -i >/dev/null
}
keychain_get() { security find-generic-password -s "$SERVICE" -a "$1" -w 2>/dev/null; }
random_pass() { openssl rand -base64 24 | tr -d '/+=' ; }

UMZUG_TEST_ADMIN_PASS=$(keychain_get nextcloud-admin || true)
if [[ -z $UMZUG_TEST_ADMIN_PASS ]]; then
  UMZUG_TEST_ADMIN_PASS=$(random_pass)
  keychain_set nextcloud-admin "$UMZUG_TEST_ADMIN_PASS"
fi
export UMZUG_TEST_ADMIN_PASS

services=()
for i in "${instances[@]}"; do services+=("nc-$i"); done
[[ " ${profiles[*]-} " == *grenzen* ]] && services+=(grenzen)
docker compose ${profiles[@]+"${profiles[@]}"} up -d --quiet-pull "${services[@]}"

port() { case $1 in a) echo 8081 ;; b) echo 8082 ;; esac; }

wait_installed() {
  local url="http://127.0.0.1:$1/status.php"
  for _ in $(seq 150); do
    if curl -fsS "$url" 2>/dev/null | grep -q '"installed":true'; then return 0; fi
    sleep 2
  done
  die "$url antwortet nicht (docker compose logs)."
}

for i in "${instances[@]}"; do
  echo "nc-$i: warte auf die Installation …"
  wait_installed "$(port "$i")"
  occ() { docker compose exec -T -u www-data -e OC_PASS "nc-$i" php occ --no-warnings "$@"; }

  # Neue Konten starten leer, ohne Beispieldateien.
  occ config:system:set skeletondirectory --value='' >/dev/null
  occ config:system:set templatedirectory --value='' >/dev/null
  if [[ $i == a ]]; then
    occ files:windows-compatible-filenames --enable >/dev/null
  fi

  for user in "${USERS[@]}"; do
    OC_PASS=$(random_pass)
    export OC_PASS
    if occ user:info "$user" >/dev/null 2>&1; then
      occ user:resetpassword --password-from-env "$user" >/dev/null
    else
      case $user in
        soeren) display="Søren Kühn" ;;
        lucja) display="Łucja Wiśniewska" ;;
      esac
      occ user:add --password-from-env --display-name "$display" "$user" >/dev/null
    fi
    [[ $user == soeren ]] && occ user:setting "$user" files quota "50 MB"
    token=$(occ user:auth-tokens:add --password-from-env "$user" | tail -n 1)
    unset OC_PASS
    [[ ${#token} -ge 32 ]] || die "nc-$i: kein App-Passwort für $user erhalten."
    keychain_set "nextcloud-$i-$user" "$token"
    unset token
  done
  echo "nc-$i: bereit auf http://127.0.0.1:$(port "$i") (${USERS[*]})"
done

if [[ " ${services[*]} " == *grenzen* ]]; then
  for _ in $(seq 30); do
    curl -fsS http://127.0.0.1:8083/status.php 2>/dev/null | grep -q '"installed":true' && break
    sleep 1
  done
  echo "grenzen: bereit auf http://127.0.0.1:8083 (nc-a mit 1-MB-Limit)"
fi
