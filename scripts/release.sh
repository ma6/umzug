#!/usr/bin/env bash
# Builds, publishes and verifies a release, then updates the Homebrew cask.
# Runs locally on a Mac with Apple Silicon; see docs/build.md.
#
#   scripts/release.sh <version>
#
# Nothing leaves this Mac before the question "veröffentlichen?".
set -euo pipefail
cd "$(dirname "$0")/.."

version="${1:?Version fehlt, z. B. 0.2.0}"
tag="v$version"
notes="docs/releases/$version.md"
dmg="src-tauri/target/release/bundle/dmg/Umzug_${version}_aarch64.dmg"
app="src-tauri/target/release/bundle/macos/Umzug.app"
# Updates: the signed archive of the app and its signature.
archive="$app.tar.gz"
endpoint="https://github.com/ma6/umzug/releases/latest/download/latest.json"
# Signed with a free "Apple Development" certificate: its team ID gives the
# keychain a partition that stays the same across updates, so "Always Allow"
# for keychain items lasts. See docs/build.md, "Signatur".

fail() {
  echo "$1" >&2
  exit 1
}

# --- Checks ---------------------------------------------------------------

[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Version muss X.Y.Z sein: $version"
[[ "$(uname -m)" == "arm64" ]] || fail "Nur auf Apple Silicon bauen."
[[ "$(git branch --show-current)" == "main" ]] || fail "Nicht auf main."
[[ -z "$(git status --porcelain)" ]] || fail "Es gibt ungesicherte Änderungen."
git fetch --quiet origin
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || fail "main ist nicht gleich origin/main."
git rev-parse -q --verify "refs/tags/$tag" >/dev/null && fail "Tag $tag gibt es schon."
gh release view "$tag" >/dev/null 2>&1 && fail "Release $tag gibt es schon."
[[ -f "$notes" ]] || fail "Release-Notes fehlen: $notes"
identities="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | sort -u)"
if [[ -n "${UMZUG_SIGNING_IDENTITY:-}" ]]; then
  identity="$UMZUG_SIGNING_IDENTITY"
  grep -qxF "$identity" <<<"$identities" || fail "Zertifikat „$identity“ fehlt oder ist ungültig."
else
  [[ -n "$identities" ]] ||
    fail "Kein gültiges Zertifikat „Apple Development“. In Xcode anlegen, siehe docs/build.md (Signatur)."
  [[ "$(wc -l <<<"$identities")" -eq 1 ]] ||
    fail "Mehrere Zertifikate „Apple Development“, wähle eins mit UMZUG_SIGNING_IDENTITY: $identities"
  identity="$identities"
fi
expires="$(security find-certificate -c "$identity" -p | openssl x509 -noout -enddate | cut -d= -f2)"
if ! security find-certificate -c "$identity" -p | openssl x509 -noout -checkend $((30 * 24 * 3600)) >/dev/null; then
  echo "Achtung: Das Zertifikat „$identity“ läuft am $expires ab. In Xcode erneuern, siehe docs/build.md." >&2
fi
# The README is all users get: its version has to be the new one.
grep -qF "Version $version is out" README.md || fail "README: „Status“ nennt nicht Version $version."

conf="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' src-tauri/tauri.conf.json)"
cargo="$(sed -n 's/^version = "\(.*\)"$/\1/p' src-tauri/Cargo.toml | head -1)"
npm="$(node -p 'require("./package.json").version')"
for found in "$conf" "$cargo" "$npm"; do
  [[ "$found" == "$version" ]] || fail "Versionen passen nicht: tauri.conf.json $conf, Cargo.toml $cargo, package.json $npm"
done

scripts/check-licenses.sh

work="$(mktemp -d)"
keys="$(mktemp -d)"
trap 'rm -rf "$work" "$keys"' EXIT

# The update key stays in the Keychain. The build gets it as a file only it
# can read, not as an environment variable: the environment of
# a running process shows up in process listings of the same user.
chmod 700 "$keys"
signing_key="$keys/update.key"
# printf is a builtin: the key never appears in an argument list either.
(umask 077 && printf '%s' "$(security find-generic-password -s umzug-updater-key -w 2>/dev/null)" > "$signing_key") &&
  [[ -s "$signing_key" ]] ||
  fail "Update-Schlüssel fehlt im Schlüsselbund (umzug-updater-key), siehe docs/build.md."
signing_password="$(security find-generic-password -s umzug-updater-password -w 2>/dev/null)" ||
  fail "Passwort des Update-Schlüssels fehlt im Schlüsselbund (umzug-updater-password), siehe docs/build.md."

# --- Build ----------------------------------------------------------------

APPLE_SIGNING_IDENTITY="$identity" \
  TAURI_SIGNING_PRIVATE_KEY="$signing_key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$signing_password" npm run tauri build
rm -rf "$keys"
unset signing_key signing_password
codesign --verify --deep --strict "$app"
# Read into variables first: with pipefail, `grep -q` ending the pipe early
# lets codesign die of SIGPIPE, and the check fails although it matches.
details="$(codesign -dv "$app" 2>&1)"
grep -q '^TeamIdentifier=[A-Z0-9]\{10\}$' <<<"$details" ||
  fail "Die App hat keine Team-ID, der Schlüsselbund würde nach dem Update wieder fragen."
requirement="$(codesign -d -r- "$app" 2>&1)"
grep -q cdhash <<<"$requirement" &&
  fail "Die App ist an ihre Prüfsumme gebunden statt an das Zertifikat."
# The rclone sidecar: signed by the same team, and the version we pinned.
rclone="$app/Contents/MacOS/rclone"
[[ -x "$rclone" ]] || fail "rclone fehlt im Bundle: $rclone"
codesign --verify --strict "$rclone" || fail "Die Signatur von rclone ist ungültig."
app_team="$(sed -n 's/^TeamIdentifier=//p' <<<"$details")"
rclone_details="$(codesign -dv "$rclone" 2>&1)"
[[ "$(sed -n 's/^TeamIdentifier=//p' <<<"$rclone_details")" == "$app_team" ]] ||
  fail "rclone ist nicht mit demselben Zertifikat signiert wie die App."
rclone_want="$(cd sidecar/rclone && go list -m -f '{{.Version}}' github.com/rclone/rclone)-umzug"
[[ "$("$rclone" version | head -1)" == "rclone $rclone_want" ]] ||
  fail "rclone im Bundle ist nicht $rclone_want."
[[ -f "$dmg" ]] || fail "Keine .dmg: $dmg"
[[ -f "$archive" && -f "$archive.sig" ]] || fail "Kein signiertes Update-Archiv: $archive"
sha="$(shasum -a 256 "$dmg" | cut -d ' ' -f 1)"

body="$work/body.md"

# The update archive under a name with version, and latest.json for the app.
update="$work/Umzug_${version}_aarch64.app.tar.gz"
cp "$archive" "$update"
cp "$archive.sig" "$update.sig"
latest="$work/latest.json"
VERSION="$version" NOTES="$notes" SIG="$update.sig" \
  URL="https://github.com/ma6/umzug/releases/download/$tag/$(basename "$update")" \
  node -e '
    const fs = require("fs");
    const env = process.env;
    const manifest = {
      version: env.VERSION,
      notes: fs.readFileSync(env.NOTES, "utf8").trim(),
      pub_date: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
      platforms: {
        "darwin-aarch64": { signature: fs.readFileSync(env.SIG, "utf8").trim(), url: env.URL },
      },
    };
    process.stdout.write(JSON.stringify(manifest, null, 2) + "\n");
  ' > "$latest"
cat "$notes" > "$body"
cat >> "$body" <<EOF

## Install

With [Homebrew](https://brew.sh):

\`\`\`sh
brew install --cask ma6/tap/umzug
\`\`\`

Or download \`Umzug_${version}_aarch64.dmg\` below, open it and drag Umzug into Applications.

From then on, Umzug checks for new versions at launch, downloads them in the background and installs them when you quit. You can turn this off under **Settings → Updates**.

Umzug is not notarised by Apple. The Homebrew cask removes the quarantine flag, so Umzug opens without asking. With the \`.dmg\`, macOS blocks it the first time: click **Done**, then open **System Settings → Privacy & Security**, scroll down and click **Open Anyway** next to Umzug.

SHA-256 of the \`.dmg\`:

\`\`\`
$sha
\`\`\`

Licences of all included software and models: **Umzug → About Umzug** or \`THIRD_PARTY_NOTICES.md\`.
EOF

echo
echo "Gebaut: $dmg"
echo "SHA-256: $sha"
echo "Update: $(basename "$update") mit Signatur und latest.json"
read -r -p "Release $tag veröffentlichen (Tag, GitHub-Release, Update, Cask)? [j/N] " answer
[[ "$answer" == "j" || "$answer" == "J" ]] || fail "Abgebrochen, nichts veröffentlicht."

# --- Publish --------------------------------------------------------------

git tag -a "$tag" -m "Umzug $version"
git push --quiet origin "$tag"
gh release create "$tag" "$dmg" "$update" "$update.sig" "$latest" \
  --title "Umzug $version" --notes-file "$body" --verify-tag

check="$work/check"
mkdir "$check"
gh release download "$tag" --pattern "$(basename "$dmg")" --dir "$check"
downloaded="$(shasum -a 256 "$check/$(basename "$dmg")" | cut -d ' ' -f 1)"
[[ "$downloaded" == "$sha" ]] || fail "Die geladene .dmg hat eine andere SHA-256: $downloaded"

# What installed apps will see: the endpoint must name this version.
# A warning only: the release is out, the cask still needs its update.
served="$(curl -fsSL "$endpoint" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).version))' || true)"
[[ "$served" == "$version" ]] || echo "Warnung: $endpoint nennt Version ${served:-keine} statt $version. Später noch einmal prüfen." >&2

scripts/update-cask.sh "$version" "$sha"
echo "Fertig: Umzug $version."
