#!/usr/bin/env bash
# Writes the Homebrew cask for a release into the tap ma6/homebrew-tap and
# pushes it. Called by scripts/release.sh; also works on its own, e.g.
# to repair the cask.
#
#   scripts/update-cask.sh <version> <sha256>
#   scripts/update-cask.sh --dry-run <folder> <version> <sha256>
#
# --dry-run only writes <folder>/Casks/muster.rb and pushes nothing.
set -euo pipefail
cd "$(dirname "$0")/.."

TAP="ma6/homebrew-tap"
TEMPLATE="packaging/homebrew/muster.rb.template"

dry=""
if [[ "${1:-}" == "--dry-run" ]]; then
  dry="${2:?Ordner für --dry-run fehlt}"
  shift 2
fi
version="${1:?Version fehlt, z. B. 0.2.0}"
sha="${2:?SHA-256 der .dmg fehlt}"

if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Version muss X.Y.Z sein: $version" >&2
  exit 1
fi
if [[ ! "$sha" =~ ^[0-9a-f]{64}$ ]]; then
  echo "SHA-256 muss 64 Hex-Zeichen haben: $sha" >&2
  exit 1
fi

write_cask() {
  mkdir -p "$1/Casks"
  sed -e "s/@VERSION@/$version/" -e "s/@SHA256@/$sha/" "$TEMPLATE" > "$1/Casks/muster.rb"
}

if [[ -n "$dry" ]]; then
  write_cask "$dry"
  echo "Geschrieben: $dry/Casks/muster.rb"
  exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
gh repo clone "$TAP" "$work/tap" -- --quiet
write_cask "$work/tap"
cd "$work/tap"
if git diff --quiet -- Casks/muster.rb && git ls-files --error-unmatch Casks/muster.rb >/dev/null 2>&1; then
  echo "Cask ist schon auf $version."
  exit 0
fi
git add Casks/muster.rb
git commit --quiet -m "muster $version"
git push --quiet origin HEAD
echo "Cask muster $version nach $TAP gepusht."
