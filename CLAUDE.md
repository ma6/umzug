# Umzug

Desktop-App (Tauri 2 + Svelte 5 + Rust). Fokus macOS (Apple Silicon);
Windows und Linux sind vorgesehen.

Umzug kopiert alle Dateien eines Cloud-Speichers vollständig und 1:1 zu
einem anderen: Ordnerstruktur, Dateinamen, Änderungsdatum. Die App ist eine
verständliche Oberfläche für Mac-Nutzende über rclone (mitgeliefert als
signierter Tauri-Sidecar, gesteuert über die Remote-Control-API `rclone rcd`).
Umzug ist für **private Konten** gedacht, und zwar für Menschen ohne
technisches Wissen, die den Umzug allein schaffen sollen: Texte und Abläufe
danach ausrichten (geführt, ohne Fachbegriffe, bei jedem Problem steht, was
zu tun ist). Kern sind OneDrive (privat) und Nextcloud (eigener Server oder
Anbieter). **Hauptweg ist OneDrive → Nextcloud**: Er wird zuerst vollständig
gebaut, getestet und dokumentiert. Danach Nextcloud → Nextcloud und
Nextcloud → OneDrive. Die Architektur bleibt offen für weitere Paare.

Nicht Teil der App: Zwei-Wege-Sync, Backup im Hintergrund, Löschen in der
Quelle, Freigaben und Berechtigungen übertragen (höchstens als Liste im
Bericht), Versionen und Papierkorb der Quelle, E-Mail, Kalender,
Fotos-Mediatheken, OneDrive Business und SharePoint, eine allgemeine
rclone-Oberfläche mit allen Optionen.

## Grundprinzip (verbindlich, wichtiger als jede Funktion)

Jede Änderung muss diese Regeln einhalten. Ein Widerspruch ist ein Fehler,
kein Abwägungsfall; im Zweifel anhalten und fragen.

1. **Die Quelle wird nur gelesen.** Kein Löschen, Verschieben, Umbenennen,
   kein Schreiben von Metadaten.
2. **Im Ziel wird nichts überschrieben oder gelöscht, was die Person nicht
   vorher gesehen und bestätigt hat** (Vorschau, Wahl je Problemart).
3. **Nur `copy`, `copyto` und `check`.** Die App ruft nie `sync`, `move`,
   `moveto`, `delete`, `deletefile`, `purge`, `rmdir(s)`, `cleanup` oder
   `bisync` auf, auch nicht über `operations/*` der rc-API. Das erzwingt die
   Allowlist in `src-tauri/src/rclone/allowlist.rs`: Jeder rc-Aufruf geht
   durch sie, und eine Quelle ist nie Ziel. Jede Erweiterung braucht einen
   Test und Martins Freigabe.
4. **Jede kopierte Datei wird geprüft:** Größe immer, Prüfsumme wo beide
   Anbieter eine gemeinsame haben. Am Ende steht ein Bericht: kopiert,
   übersprungen (mit Grund), fehlgeschlagen.
5. **Abbrechen und Fortsetzen jederzeit**, auch nach Absturz, Neustart oder
   Ruhezustand, ohne bereits Kopiertes erneut zu übertragen.
6. **Zugangsdaten und Tokens nur im Schlüsselbund von macOS.** Nie in
   Dateien, Logs, Berichten, Fehlermeldungen, Befehlszeilen-Argumenten oder
   Umgebungsvariablen. Keine `rclone.conf` im Klartext. Konten werden zur
   Laufzeit über die rc-API angelegt; erneuerte Tokens gehen zurück in den
   Schlüsselbund.
7. **Kein eigener Server, keine Telemetrie.** Die Daten gehen direkt vom
   einen Anbieter über den Mac zum anderen.

## Tests nur gegen Testdaten (verbindlich)

Tests, Probeläufe und Entwicklung laufen nur gegen Testkonten (eigenes
OneDrive-Testkonto), eine Test-Nextcloud (lokal per Docker) oder den lokalen
Ordner, **nie gegen echte Daten von Martin**. Zugangsdaten echter Konten
werden in Tests nie verwendet, auch nicht lesend. Einrichtung und Schutz:
[docs/testumgebung.md](docs/testumgebung.md).

## Projekt

- Plan des ersten Ausbaus: [docs/plaene/](docs/plaene/)
- Einrichtung aus der Vorlage (einmalig): [docs/einrichtung.md](docs/einrichtung.md)
- Setup, Befehle, Aufbau: [docs/entwicklung.md](docs/entwicklung.md)
- `.dmg` bauen, Signatur, Updates, Release, Homebrew: [docs/build.md](docs/build.md)
- Alle Texte (UI, Menü, Fehlermeldungen): [docs/sprache.md](docs/sprache.md), Anrede „Du“
- Pläne größerer Vorhaben: `docs/plaene/<thema>.md`, Release-Notes: `docs/releases/X.Y.Z.md`
- `README.md` ist englisch und die einzige Info für Nutzende (keine Website):
  bei Änderungen an Bedienung, Formaten oder Datenschutz mitziehen
- Styles: nur semantische Variablen aus `src/lib/styles/tokens.css`, Plattform-
  Werte in `src/lib/styles/platform/<os>.css`, hell und dunkel immer beide
- Lizenz MIT: neue Abhängigkeiten müssen `scripts/check-licenses.sh` bestehen,
  danach `scripts/make-notices.sh`. Das gilt auch für die rclone-Binary und
  ihre Go-Abhängigkeiten.
- App zum Testen immer mit `scripts/dev.sh` starten (heißt dann „Umzug (dev)“).
  Den Dev-Build über seinen Pfad (`target/debug/umzug`) beenden, nie über den
  Namen: `pgrep -x umzug` trifft auch die installierte App.
- Während `scripts/release.sh` läuft, keine Prozesslisten mit Umgebung oder
  vollen Argumenten (`pgrep -fl`, `ps eww`): Sie zeigen den Update-Schlüssel.
  Fortschritt nur über das Log.
- Notarisierung nicht vorschlagen: kein bezahltes Apple-Developer-Programm.
  Signiert wird mit dem kostenlosen „Apple Development“-Zertifikat.

## Arbeitsweise

Verbindlich für jede Änderung in diesem Projekt:

@docs/workflow.md
