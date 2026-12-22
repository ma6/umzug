#!/usr/bin/env bash
# Turns the template into a new app: replaces the placeholder name
# "Muster" everywhere, renames files, puts the app's README in place and
# removes this script. Run once, right after copying the template.
#
#   scripts/init.sh "<Name>" [<slug>] [<description, English>]
#
#   Name         shown everywhere, e.g. "Wortlaut" (no quotes or slashes)
#   slug         lower case, digits and hyphens; default: Name in lower case.
#                Used for the package, the Rust crate, the GitHub repo
#                ma6/<slug>, the identifier com.martin-gude.<slug>, the cask
#                and the keychain items of the update key.
#   description  one sentence for package.json, Cargo.toml, the cask
set -euo pipefail
cd "$(dirname "$0")/.."

name="${1:?Name fehlt, z. B. scripts/init.sh "Wortlaut"}"
slug="${2:-$(tr '[:upper:]' '[:lower:]' <<<"$name" | tr ' _' '--')}"
desc="${3:-}"

[[ "$name" =~ ^[^\"/\\\&|]+$ ]] || { echo "Name darf keine \" / \\ & | enthalten: $name" >&2; exit 1; }
[[ "$slug" =~ ^[a-z][a-z0-9-]*$ ]] || { echo "Slug nur a-z, 0-9 und -: $slug" >&2; exit 1; }
[[ -f README.app.md ]] || { echo "Schon eingerichtet (README.app.md fehlt)." >&2; exit 1; }

crate="${slug//-/_}"
upper="$(tr '[:lower:]-' '[:upper:]_' <<<"$slug")"

# Text files tracked by git; lock files and images apart.
files=()
while IFS= read -r f; do files+=("$f"); done < <(git ls-files | grep -Ev '(^|/)(package-lock\.json|Cargo\.lock)$|\.(png|icns|ico)$|^scripts/init\.sh$')

for f in "${files[@]}"; do
  [[ -f "$f" ]] || continue
  LC_ALL=C sed -i '' \
    -e "s/muster_lib/${crate}_lib/g" \
    -e "s/MUSTER/${upper}/g" \
    -e "s/Muster/${name}/g" \
    -e "s/muster/${slug}/g" \
    "$f"
done

if [[ -n "$desc" ]]; then
  esc="$(sed 's/[&/\]/\\&/g' <<<"$desc")"
  LC_ALL=C sed -i '' -e "s/${name}: description of the app/${esc}/" -e "s/Description of the app/${esc}/" \
    package.json src-tauri/Cargo.toml src-tauri/tauri.conf.json "packaging/homebrew/muster.rb.template"
fi

git mv -f "packaging/homebrew/muster.rb.template" "packaging/homebrew/${slug}.rb.template"
git mv -f src-tauri/icons/source/muster.svg "src-tauri/icons/source/${slug}.svg"
git mv -f src-tauri/icons/source/muster-full.svg "src-tauri/icons/source/${slug}-full.svg"
git mv -f README.app.md README.md
# Own dev port per app, so two apps can run `tauri dev` side by side
# (Vite fails on a port in use). 1430–1989, even, from the slug.
port=$(( 1430 + ($(cksum <<<"$slug" | cut -d' ' -f1) % 280) * 2 ))
LC_ALL=C sed -i '' -e "s/1421/$((port + 1))/g" -e "s/1420/${port}/g" vite.config.js
LC_ALL=C sed -i '' "s/localhost:1420/localhost:${port}/" src-tauri/tauri.conf.json

# Lock files: only the package's own name, never hashes.
[[ -f package-lock.json ]] && LC_ALL=C sed -i '' "s/\"name\": \"muster\"/\"name\": \"${slug}\"/" package-lock.json
[[ -f src-tauri/Cargo.lock ]] && LC_ALL=C sed -i '' "s/^name = \"muster\"$/name = \"${slug}\"/" src-tauri/Cargo.lock

# Last: bash keeps reading this file while it runs.
git rm -q --cached scripts/init.sh
rm -f scripts/init.sh
echo "Eingerichtet als ${name} (${slug}, com.martin-gude.${slug}, ma6/${slug}, Dev-Port ${port})."
echo "Weiter mit der Checkliste in docs/einrichtung.md."
