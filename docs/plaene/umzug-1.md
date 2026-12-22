# Umzug, erster Ausbau

## Ziel

Umzug kopiert alle Dateien eines Cloud-Speichers vollständig und 1:1 zu
einem anderen, als Mac-Oberfläche über rclone. Der erste Ausbau macht den
Hauptweg **OneDrive → Nextcloud** vollständig: gebaut, gegen Testkonten
getestet, dokumentiert. Das Grundprinzip in [`CLAUDE.md`](../../CLAUDE.md)
gilt für jede Entscheidung hier.

## Architektur (kurz)

```text
Svelte-UI ──invoke──▶ Rust-Kern (Tauri) ──HTTP über Unix-Socket──▶ rclone rcd (Sidecar)
                          │                                          │
                     Schlüsselbund                          OneDrive / Nextcloud / lokal
                     Lauf-Journal (SQLite, ohne Geheimnisse)
```

- **Rust-Kern** besitzt alles Sicherheitsrelevante: Start und Ende von
  `rclone rcd`, die rc-Allowlist, Schlüsselbund, OAuth- und Login-Flows,
  Vorschau-Analyse, Lauf-Journal, Bericht. Die UI sieht nie ein Token.
- **Anbieter als Trait** (`Provider`: verbinden, Konto-Config für rclone
  bauen, Fähigkeiten wie Hash-Typen, verbotene Namen, Größenlimit,
  Sonderinhalte). OneDrive, Nextcloud, lokal zuerst; jedes weitere Paar ist
  nur ein weiterer Provider, kein Sonderweg.
- **Lauf** = Quelle (Konto + Ordner) + Ziel + Entscheidungen je Problemart.
  Wird im Journal gespeichert, damit er fortgesetzt und erneut laufen kann.

## Entscheidungen

### rclone steuern, ohne dass Geheimnisse sichtbar werden

- Start: `rclone rcd --config "" --rc-addr unix://<App-Daten>/rc.sock`
  (Socket-Ordner `0700`). Unix-Socket umgeht die rc-Anmeldung, Schutz über
  Dateirechte, also auch kein `--rc-pass` in der Prozessliste. Keine
  `RCLONE_*`-Variablen mit Inhalt; die Umgebung des Sidecars wird
  ausdrücklich geleert.
- Konten entstehen zur Laufzeit per `config/create` im Speicher (Body der
  HTTP-Anfrage, nicht argv). `--config ""` = nur im Speicher, keine
  `rclone.conf`. Spike prüft, dass das mit rc-Jobs in 1.76 sauber läuft
  (Forum meldet ältere Probleme); Rückfall: verschlüsselte Config mit
  `--password-command`, das ein Hilfsprogramm der App aufruft, das den
  Schlüssel aus dem Schlüsselbund auf stdout gibt.
- Erneuerte Microsoft-Tokens: rclone erneuert im Speicher; der Kern liest
  nach jedem Job und alle 10 min `config/get`, vergleicht und schreibt bei
  Änderung in den Schlüsselbund. Antworten von `config/*` werden nie geloggt.
- **Allowlist im Rust-Kern** (mit Test): nur `sync/copy`, `operations/copyfile`
  (= copyto), `operations/check`, `operations/hashsum`, `operations/list`,
  `operations/about`, `operations/fsinfo`, `config/create|get|delete` (nur
  die In-Memory-Konten), `job/*`, `core/stats`, `core/bwlimit`, `core/quit`.
  Alles andere, insbesondere `sync/sync`, `sync/move`, `sync/bisync`,
  `operations/delete*`, `purge`, `rmdir*`, `movefile`, `cleanup`, wird
  abgelehnt, bevor es den Socket erreicht.
- Log-Filter: rclone-Logs laufen durch eine Schwärzung (Token-, Passwort-,
  `Authorization`-Muster); nie `--dump`.

### rclone-Binary

- Version **1.76.1** (aktuell, Dezember 2026), festgehalten in
  `scripts/rclone.version` mit SHA-256 des Quell-Archivs.
- **Selbst bauen** statt herunterladen: kleines Go-Modul `rclone/` im Repo
  mit eigenem `main.go`, das nur `cmd/rcd` und die benötigten Backends
  importiert (onedrive, webdav, local; später dropbox, drive …). Kleiner,
  weniger Angriffsfläche, genaue Modulliste für Lizenzen.
  `scripts/build-rclone.sh`: `go build -trimpath` für `aarch64-apple-darwin`,
  Ergebnis nach `src-tauri/binaries/rclone-aarch64-apple-darwin`
  (`externalBin`, gitignored).
- Signatur: Tauri signiert Sidecars beim Bundle mit derselben
  `APPLE_SIGNING_IDENTITY`; `release.sh` prüft zusätzlich
  `codesign --verify` für `Contents/MacOS/rclone` und ob die Version stimmt.
- Updates von rclone nur über App-Updates: Version anheben = neues Release,
  Release-Notes nennen es.

### Lizenzen der Go-Abhängigkeiten

- `scripts/check-licenses.sh` bekommt einen dritten Teil: `go-licenses check`
  (oder `go-licenses report`) über das `rclone/`-Modul mit derselben
  `ALLOW`-Liste; fehlt das Werkzeug, klare Meldung wie bei cargo-deny.
- `scripts/make-notices.mjs` hängt einen Abschnitt „rclone und seine
  Go-Module“ an (Lizenztexte aus `go-licenses save`); Fingerabdruck nimmt
  `rclone/go.sum` mit auf.

### Prüfung OneDrive → Nextcloud (keine gemeinsame Prüfsumme)

- Wählbar, drei Stufen:
  1. *Schnell*: Größe + Änderungsdatum (rclone-Standard).
  2. *Gründlich (empfohlen für den Umzug)*: zusätzlich nach dem Kopieren
     `operations/hashsum` mit `hashType=quickxor, download=true` **auf dem
     Ziel**: Nextcloud-Dateien werden einmal geladen, QuickXorHash lokal
     berechnet und mit dem von OneDrive gemeldeten Wert verglichen. Halber
     Datenverkehr im Vergleich zu `check --download` (das beide Seiten lädt).
  3. *Byte für Byte*: `check --download`, nur für Misstrauische.
- Empfehlung in der App: „Gründlich“; „Schnell“ für den zweiten Lauf.

### OneDrive Business und Anmeldung

- **Eigene App-Registrierung „Umzug“** bei Microsoft (öffentlicher Client,
  PKCE, Loopback-Redirect), nicht die Client-ID von rclone. Gründe: eigene
  Scopes, eigener Name im Zustimmungsdialog, kein geteiltes Kontingent.
- Quelle bekommt nur Lese-Scopes (`Files.Read.All offline_access`,
  `Sites.Read.All` nur wenn SharePoint gewählt): Das Grundprinzip „Quelle
  nur lesen“ wird damit auch vom Token erzwungen. Ziel-OneDrive (prio-b)
  bekommt Schreib-Scopes getrennt.
- Viele Firmen verbieten Nutzerzustimmung für Fremd-Apps: Fehler
  `AADSTS65001`, `AADSTS90094` (Admin-Zustimmung nötig) und unverifizierter
  Herausgeber werden erkannt und als eigene Seite erklärt, mit einem
  kopierbaren Text für die IT (App-Name, Client-ID, benötigte Rechte, Link
  zur Admin-Zustimmung). Publisher-Verifizierung (braucht MPN-ID) ist eine
  offene Frage.
- Nach der Anmeldung: Laufwerke über Graph (`/me/drives`, SharePoint-Suche
  `/sites?search=`), Auswahl in der UI, `drive_id`/`drive_type` in die
  rclone-Config.

### OneDrive-Inhalte, die keine Dateien sind

- Der Kern listet die Quelle zusätzlich direkt über Graph (Lese-Token) und
  erkennt: `package.type == "oneNote"` (rclone blendet OneNote ohne
  `expose_onenote_files` aus), den persönlichen Tresor (`specialFolder`
  vault, per API gesperrt), `remoteItem` (Verknüpfungen „Zu Meine Dateien
  hinzufügen“), „Für mich freigegeben“ (nicht im Laufwerk, nur Hinweis).
- Vorschau zeigt jede Art mit Anzahl und Erklärung; Wahl z. B. OneNote:
  überspringen (Standard) und im Bericht auflisten, mit Hinweis auf den
  Export über OneNote; Verknüpfungen: mitkopieren oder überspringen.
  Spike klärt, was rclone 1.76 bei `remoteItem` und Tresor genau tut.

### Nextcloud

- Verbinden: Login Flow v2 (`POST /index.php/login/v2`, Browser öffnen,
  Poll-Endpunkt abfragen) → `loginName` + App-Passwort direkt in den
  Schlüsselbund. rclone-Config: `webdav`, `vendor=nextcloud`.
- Vorab-Prüfung über `ocs/v2.php/cloud/capabilities` und PROPFIND:
  Version, Chunking verfügbar, `forbidden_filenames`/-Zeichen (NC 30+),
  Kontingent (`quota-available-bytes`). Ein Test-Upload von 2 Chunks in
  einen versteckten Ordner `.umzug-probe` erkennt Proxy-Limits und Timeouts
  vorab. Nur mit Zustimmung in der Vorschau; weil Löschen tabu ist, bleibt
  die Probe-Datei liegen und steht im Bericht (siehe offene Fragen).
- Chunking von rclone (`nextcloud_chunk_size`, Standard 10 MiB) bleibt an;
  Änderungsdatum erhält rclone über `X-OC-Mtime`.
- Was am Server zu stellen ist, kommt in die README (Proxy
  `client_max_body_size` ≥ Chunk-Größe, PHP-Timeouts, Dateisystem mit
  255-Byte-Namen): die App erkennt es vorab soweit möglich und sagt es
  konkret.

### Namen, Konflikte, Grenzen

- Namen, die das Ziel nicht erlaubt: rclone würde sie still mit
  Unicode-Ersatzzeichen kodieren. Das verletzt „1:1“ ohne Wissen, also
  zeigt die Vorschau jede betroffene Datei mit dem künftigen Namen; Wahl:
  Ersatzzeichen (Standard), `_`, überspringen.
- Dateien, die es im Ziel schon gibt: Standard überspringen
  (`--ignore-existing` für abweichende), gleiche gelten als erledigt.
  Überschreiben nur nach ausdrücklicher Wahl in der Vorschau.
- Limits: Dateinamen > 255 Byte UTF-8, Pfade > 400 Zeichen, Dateien über
  dem erkannten Upload-Limit werden vorab gelistet.
- Drosselung (429, `Retry-After`): rclones Pacer wartet von selbst; die App
  setzt `--tpslimit` konservativ für OneDrive, zeigt „Microsoft bremst
  gerade, es geht in N Sekunden weiter“ statt eines Fehlers. Netzabbruch,
  Ruhezustand: Job scheitert → App wartet auf Netz/Aufwachen und startet
  den Lauf neu (idempotent).

### Fortsetzen, Pause, Ruhezustand

- `copy` überspringt Dateien mit gleicher Größe und Änderungszeit; ein
  Neustart des Laufs ist daher das Fortsetzen. Nur die Datei, die gerade
  übertragen wurde, beginnt neu (ehrlich in App und README).
- Lauf-Journal (SQLite im App-Datenordner): Lauf-Definition, Status,
  Ergebnisse je Datei. Nach Absturz oder Neustart bietet die App „Lauf
  fortsetzen“ an.
- Pause = Job stoppen, Weiter = Lauf neu starten.
- Kein Einschlafen: IOKit-Power-Assertion `PreventUserIdleSystemSleep`,
  solange ein Lauf aktiv ist.

### Bericht

- Quelle der Wahrheit: rclone-Stats je Datei plus abschließendes
  `operations/check` mit `combined` (=, +, *, !, -). Daraus: kopiert,
  bereits vorhanden, übersprungen (Grund aus der Vorschau-Wahl),
  fehlgeschlagen (Fehlertext geschwärzt). Ausgabe in der App, als
  `Umzug-Bericht-<datum>.md` und `.csv` (maschinenlesbar, ISO-Datum).

### Testumgebung

- `test/nextcloud/compose.yml`: offizielles Nextcloud-Image + SQLite, Skript
  legt Nutzende, Kontingent, verbotene Namen an; zweite Variante mit nginx
  davor und kleinem `client_max_body_size` für Limit-Tests.
- OneDrive: ein eigenes Microsoft-Testkonto (privat) und, falls erreichbar,
  ein Microsoft-365-Entwickler-Tenant für Business/SharePoint. Ein Skript
  befüllt es mit Testdaten (Umlaute, verbotene Zeichen, lange Pfade, große
  Datei); OneNote-Notizbuch und Tresor einmal von Hand.
- Lokale Fixtures (`test/fixtures/`) erzeugen tückische Namen und Größen;
  Ende-zu-Ende lokal → lokal und lokal → Docker-Nextcloud laufen ohne
  Internet in `cargo test` (Integrationstests, Feature `e2e`).
- Schutz: Test-Zugangsdaten liegen unter eigenen Schlüsselbund-Einträgen
  `umzug-test-*`; Integrationstests lesen nur diese und brechen ab, wenn
  das Konto nicht auf der Test-Liste steht.

## Tickets

Die User Stories und Akzeptanzkriterien stehen in den Issues. Innerhalb von
prio-a ist die Reihenfolge der Tabelle die Bau-Reihenfolge: erst das
Fundament (#1 bis #4), dann der lokale Ordner als erster Ende-zu-Ende-Weg,
dann die Anbieter, dann Vorschau, Kopieren, Prüfen, Fortsetzen, Bericht.

### prio-a

| Ticket | Titel |
|---|---|
| [#1](https://github.com/ma6/umzug/issues/1) | rclone als signierter Sidecar mit Lizenzen |
| [#2](https://github.com/ma6/umzug/issues/2) | rclone sicher steuern: rcd über Unix-Socket mit Allowlist |
| [#3](https://github.com/ma6/umzug/issues/3) | Zugangsdaten nur im Schlüsselbund |
| [#4](https://github.com/ma6/umzug/issues/4) | Testumgebung: Testkonten, Test-Nextcloud, lokale Fixtures |
| [#5](https://github.com/ma6/umzug/issues/5) | Ordner auf deinem Mac als Quelle oder Ziel |
| [#6](https://github.com/ma6/umzug/issues/6) | Nextcloud verbinden über Login Flow v2 |
| [#7](https://github.com/ma6/umzug/issues/7) | OneDrive verbinden, privat und Business |
| [#8](https://github.com/ma6/umzug/issues/8) | Quelle und Ziel wählen |
| [#9](https://github.com/ma6/umzug/issues/9) | Vorschau: Umfang, Platz und Probleme |
| [#10](https://github.com/ma6/umzug/issues/10) | Vorschau: OneDrive-Sonderfälle |
| [#11](https://github.com/ma6/umzug/issues/11) | Kopieren mit Fortschritt und Pause |
| [#12](https://github.com/ma6/umzug/issues/12) | Jede kopierte Datei prüfen |
| [#13](https://github.com/ma6/umzug/issues/13) | Fortsetzen nach Abbruch, Absturz, Neustart oder Ruhezustand |
| [#14](https://github.com/ma6/umzug/issues/14) | Bericht in der App, als Markdown und CSV |
| [#15](https://github.com/ma6/umzug/issues/15) | Hauptweg OneDrive → Nextcloud fertig und dokumentiert |

### prio-b

| Ticket | Titel |
|---|---|
| [#16](https://github.com/ma6/umzug/issues/16) | Zweiter Lauf nur mit Änderungen |
| [#17](https://github.com/ma6/umzug/issues/17) | Ordner ausschließen |
| [#18](https://github.com/ma6/umzug/issues/18) | Bandbreite begrenzen |
| [#19](https://github.com/ma6/umzug/issues/19) | Dropbox verbinden |
| [#20](https://github.com/ma6/umzug/issues/20) | Google Drive mit geführter eigener Client-ID |
| [#21](https://github.com/ma6/umzug/issues/21) | Google-Dokumente umwandeln |
| [#22](https://github.com/ma6/umzug/issues/22) | WebDAV allgemein verbinden |
| [#23](https://github.com/ma6/umzug/issues/23) | Andere Richtung: Nextcloud als Quelle, OneDrive als Ziel |

### prio-c

| Ticket | Titel |
|---|---|
| [#24](https://github.com/ma6/umzug/issues/24) | Weitere rclone-Anbieter auf Nachfrage |
| [#25](https://github.com/ma6/umzug/issues/25) | Freigaben als Liste im Bericht |

## Offene Fragen

1. **Microsoft-App-Registrierung**: Legst du sie unter deinem
   Microsoft-Konto an (kostenlos), und willst du die
   Publisher-Verifizierung versuchen (braucht eine MPN-ID)? Ohne sie
   blocken manche Firmen die App, bis die IT zustimmt.
2. **Probe-Upload in Nextcloud**: Darf die Vorschau mit deiner Zustimmung
   eine kleine Datei `.umzug-probe` im Ziel anlegen, die liegen bleibt
   (Löschen ist tabu), oder nur aus Fähigkeiten und Fehlern beim ersten
   großen Upload lernen?
3. **Microsoft-365-Entwickler-Tenant**: Hast du Zugang zu einem
   Business-Testtenant? Sonst lässt sich Business nur mit einem echten
   Firmen-Konto prüfen, und das widerspricht der Testregel.
