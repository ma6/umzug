#!/usr/bin/env bash
# Erzeugt Testdateien mit allem, was beim Kopieren schiefgehen kann.
#
#   scripts/make-fixtures.sh [ziel] [--gross]
#
#   ziel     Ordner, der neu angelegt wird (Standard: testdata/fixtures).
#            Muss leer sein oder fehlen.
#   --gross  zusätzlich 30 MB (größer als ein Upload-Stück) und 300 MB,
#            als Dateien ohne belegten Platz auf der Platte
#
# Inhalt und Änderungsdatum sind bei jedem Aufruf gleich. Namen über
# 255 Byte kann macOS nicht anlegen: Die kommen nur aus OneDrive.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dst=""
big=0
for arg in "$@"; do
  case $arg in
    --gross) big=1 ;;
    -h|--help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "make-fixtures.sh: unbekannte Option: $arg" >&2; exit 1 ;;
    *) dst=$arg ;;
  esac
done
dst=${dst:-$root/testdata/fixtures}

if [[ -e $dst ]] && [[ -n $(ls -A "$dst") ]]; then
  echo "make-fixtures.sh: $dst ist nicht leer." >&2
  exit 1
fi
mkdir -p "$dst"
cd "$dst"

# Datei mit festem Inhalt (ihr eigener Name) und festem Änderungsdatum.
f() {
  mkdir -p "$(dirname "$1")"
  printf 'Testdatei für Umzug: %s\n' "$1" > "$1"
  touch -t "${2:-202001021504.05}" "$1"
}

# Namen und Schriften. NFC und NFD mit verschiedenen Namen, weil macOS
# beide Formen als gleich ansieht.
f "Namen/Grüße aus Köln – Größe ß.txt"
f "Namen/$(printf 'Mu\xcc\x88ller zerlegt (NFD).txt')"
f "Namen/Ελληνικά.txt"
f "Namen/日本語のファイル.txt"
f "Namen/עברית.txt"
f "Namen/Umzug 🚚📦.txt"
f "Namen/  zwei Leerzeichen vorn.txt"
f "Namen/Klammern [1] {2} (3) & Prozent %20 #.txt"
f "Namen/back\\slash.txt"
f "Namen/$(printf 'u%.0s' $(seq 200)).txt"
f "Namen/$(printf 'ü%.0s' $(seq 125))a.txt"   # 255 Byte, Nextcloud erlaubt 250

# Zeichen und Namen, die Nextcloud (Windows-tauglich) oder OneDrive
# ablehnen.
f 'Verboten/Doppel:punkt.txt'
f 'Verboten/Stern*.txt'
f 'Verboten/Frage?.txt'
f 'Verboten/"Zitat".txt'
f 'Verboten/<spitz>.txt'
f 'Verboten/Pipe|Strich.txt'
f 'Verboten/Leerzeichen am Ende '
f 'Verboten/Punkt am Ende.'
f 'Verboten/CON'
f 'Verboten/aux.txt'
f 'Verboten/desktop.ini'
f 'Verboten/.htaccess'
f 'Verboten/Teil.part'

# Besondere Dateien und Ordner
f ".versteckt"
f "Ordner/.versteckt im Ordner"
: > "leer.txt"
touch -t 202001021504.05 "leer.txt"
mkdir -p "Leerer Ordner"
ln -s "Namen/Ελληνικά.txt" "Verknüpfung"

# Tiefer Pfad mit über 400 Zeichen
deep="Tief"
for i in 1 2 3 4 5 6 7 8; do
  deep="$deep/Ordner Nummer $i mit einem recht langen Namen zum Testen"
done
f "$deep/Ganz unten.txt"

# Änderungsdaten weit zurück und mit Sekunden
f "Alt/1975.txt" 197501010000.00
f "Alt/1999 Silvester.txt" 199912312359.59
touch -t 200001011200.00 "Alt"

# Inhalte: binär, eine Prüfsumme lohnt sich
mkdir -p Inhalt
head -c 65536 /dev/zero | LC_ALL=C tr '\0' 'x' > "Inhalt/64 KB x.txt"
printf '\x00\x01\x02\xff\xfe' > "Inhalt/binär.bin"
touch -t 202001021504.05 Inhalt/*

if [[ $big == 1 ]]; then
  mkdir -p Gross
  # Ohne belegten Platz: Länge setzen, nichts schreiben.
  dd if=/dev/null of="Gross/30 MB.bin" bs=1 count=0 seek=30m 2>/dev/null
  dd if=/dev/null of="Gross/300 MB.bin" bs=1 count=0 seek=300m 2>/dev/null
  touch -t 202001021504.05 Gross/*
fi

echo "Testdateien in $dst: $(find . -type f | wc -l | tr -d ' ') Dateien, $(du -sh . | cut -f1) auf der Platte"
