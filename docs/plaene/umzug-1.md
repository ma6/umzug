# Umzug, erster Ausbau

## Ziel

Umzug kopiert alle Dateien eines Cloud-Speichers vollständig und 1:1 zu
einem anderen, als Mac-Oberfläche über rclone. Gedacht ist es für private
Konten und für Menschen ohne technisches Wissen, die den Umzug allein
schaffen sollen. Kern sind OneDrive (privat) und Nextcloud (eigener Server
oder Anbieter), auf einem Mac mit Apple Silicon und macOS 13 oder neuer.

Der erste Ausbau macht den Hauptweg **OneDrive → Nextcloud** vollständig:
gebaut, gegen Testkonten getestet, dokumentiert und als erste Version
ausgeliefert. Direkt danach kommen **Nextcloud → Nextcloud** und
**Nextcloud → OneDrive**. OneDrive Business, SharePoint und weitere
Anbieter sind nicht geplant. Das Grundprinzip in [`CLAUDE.md`](../../CLAUDE.md)
gilt für jede Entscheidung hier.

## Architektur (kurz)

```text
Svelte-UI ──invoke──▶ Rust-Kern (Tauri) ──HTTP über Unix-Socket──▶ rclone rcd (Sidecar)
                          │                                          │
                     Schlüsselbund                          OneDrive / Nextcloud / lokal
                     Lauf-Journal (JSON, ohne Geheimnisse)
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
  `rclone.conf`. **Spike erledigt (#2):** Mit rclone 1.76.1 laufen
  `config/create`, `sync/copy` als Job und `operations/check` sauber ohne
  Config-Datei; der Integrationstest prüft, dass keine `rclone.conf`
  entsteht. Über den Socket braucht `config/*` trotzdem `--rc-no-auth`;
  geschützt ist der Socket durch den `0700`-Ordner.
- Grenze (#2): Nach einem harten Absturz oder `kill` der App läuft rclone
  weiter, bis Umzug das nächste Mal startet und es beendet (macOS beendet
  Kindprozesse nicht mit dem Elternprozess). Ein laufender Job kopiert dabei
  höchstens weiter, er löscht nichts.
- Erneuerte Microsoft-Tokens: rclone erneuert im Speicher; der Kern liest
  nach jedem Job, alle 10 min und beim Beenden `config/get`, vergleicht und
  schreibt bei Änderung in den Schlüsselbund. Antworten von `config/*`
  werden nie geloggt. **Umgesetzt (#3):** ein Schlüsselbund-Eintrag pro
  Konto (Dienst `com.martin-gude.umzug.account`, JSON mit den geheimen
  Feldern), `accounts.json` nur mit dem Rest. Bekannte Geheimnisse, auch in
  rclones obskurierter Form, werden in rclones Ausgabe und in jedem
  Fehlertext geschwärzt. Befund: `config/create` für OneDrive antwortet mit
  `nonInteractive` mit einer Rückfrage (Laufwerkstyp); #7 muss sie
  beantworten oder `drive_id`/`drive_type` vorher setzen.
- **Allowlist im Rust-Kern** (`src-tauri/src/rclone/allowlist.rs`, mit
  Test): nur `sync/copy`, `operations/copyfile` (= copyto),
  `operations/check`, `operations/hashsum`, lesende `operations/*`,
  `config/*` für Konten `umzug_*` im Speicher, `job/*` und Zustand
  (`core/stats`, `core/bwlimit`, `core/quit` u. a.). Jeder Ort muss ein
  Konto `umzug_<name>:` sein; `_config`/`_filter` nur mit bekannten
  Schlüsseln; eine Quelle ist nie `dstFs`.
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

### Prüfung je Richtung

Drei Stufen, wählbar, mit Empfehlung in der App:

1. *Schnell*: Größe und Änderungsdatum (rclone-Standard). Empfohlen für den
   zweiten Lauf.
2. *Gründlich* (empfohlen für den ersten Lauf): zusätzlich eine Prüfsumme
   je Datei, wie in der Tabelle.
3. *Byte für Byte*: `check --download`, lädt beide Seiten. Nur für
   Misstrauische.

| Richtung | Gründlich heißt |
|---|---|
| OneDrive → Nextcloud | keine gemeinsame Prüfsumme: `operations/hashsum` mit `hashType=quickxor, download=true` **auf dem Ziel**, verglichen mit dem QuickXorHash, den OneDrive meldet. Halber Datenverkehr im Vergleich zu `check --download` |
| Nextcloud → Nextcloud | SHA1 oder MD5, wenn beide Seiten sie für die Datei kennen (Nextcloud hat sie nicht immer); sonst Prüfsumme durch Laden des Ziels, verglichen mit der Quelle |
| Nextcloud → OneDrive | QuickXorHash der Quelle durch Laden aus Nextcloud, verglichen mit dem Wert, den OneDrive nach dem Upload speichert |

Umgesetzt in #12 (`verify.rs`) mit zwei Abweichungen: Ohne gemeinsame Art
nimmt „Gründlich“ die Art der Quelle und liest das Ziel (bei Nextcloud →
OneDrive also SHA1, OneDrive wird gelesen; gleicher Datenverkehr). „Byte für
Byte“ vergleicht MD5 beider ganz gelesenen Seiten statt `check
download=true`, damit umbenannte Dateien ihr Gegenstück finden.

### OneDrive anmelden

- Nur private Microsoft-Konten. Wer sich mit einem Firmenkonto anmeldet,
  bekommt einen verständlichen Hinweis, dass das nicht unterstützt wird.
- **Anmeldung über rclones eigene App-Registrierung** (Entscheidung vom
  23.12.2026). Ursprünglich war eine eigene Registrierung „Umzug“ geplant,
  aber sie ließ sich mit einem privaten Microsoft-Konto nicht anlegen
  (dafür braucht es ein Verzeichnis, also ein Azure-Konto). Martin hat
  sich deshalb für rclones Registrierung entschieden und nimmt bewusst in
  Kauf:
  - Im Zustimmungsdialog steht „rclone“. Die App erklärt das vorher.
  - Das Kontingent bei Microsoft teilt sich Umzug mit allen
    rclone-Nutzenden.
  - Das rclone-Team kann die ID ändern.
  Derselbe Weg (`rclone/login.rs`) taugt für Google Drive, Dropbox und
  andere Anbieter ohne eigene Registrierung (#19, #20). Wichtig ist, das
  in README und App ordentlich zu erklären.
- Getrennte Rechte je Rolle: Als Quelle nur `Files.Read.All
  offline_access`, damit „Quelle nur lesen“ auch vom Token erzwungen wird.
  Als Ziel (#23) eine eigene Zustimmung zu `Files.ReadWrite.All`, als
  eigener Token im Schlüsselbund.
- **Umsetzung in #7** (`src-tauri/src/onedrive.rs`):
  - Erst gebaut als OAuth im Rust-Kern mit eigener Client-ID (PKCE).
    Seit dem 23.12. führt rclone die Anmeldung über seine
    Konfigurationsfragen selbst durch. Umzug steuert sie über die rc-API
    (`config/create`, `config/update` mit `continue`,
    `config/oauthstatus`, `config/oauthstop`; Allowlist-Erweiterung von
    Martin freigegeben). Der Mandant ist `consumers`.
  - Firmenkonten scheitern schon bei Microsoft; was durchkommt, prüft
    `/me/drive` (`driveType` muss `personal` sein).
  - rclone bekommt `drive_id`, `drive_type`, das Token sowie
    `access_scopes` (nur lesen) und `tenant = consumers`. Die Rückfrage
    von `config/create` (Befund aus #3) stört damit nicht mehr: Das Konto
    ist vollständig, bevor rclone fragen würde.
  - Die Allowlist lässt je Backend nur bekannte Konto-Optionen zu
    (`BACKEND_PARAMS`), z. B. kein `expose_onenote_files`, `encoding` oder
    `links`.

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
- **Spike (23.12.2026, #10)**, aus rclone 1.76.1 (`backend/onedrive`,
  `fs/walk`) und `docs/content/onedrive.md`, ohne echtes Konto:
  - OneNote: rclone blendet Notizbücher aus (`itemToDirEntry`); mit
    `expose_onenote_files` erscheinen sie als je eine Datei mit
    Metadaten `package-type = oneNote`, lesen geht nicht.
  - Tresor: eine Verknüpfung, deren Auflisten mit `invalidResourceId:
    ObjectHandle is Invalid` scheitert. Verknüpfte geteilte Ordner listet
    rclone wie normale Ordner (die `ID` trägt dann das fremde Laufwerk:
    `<laufwerk>#<eintrag>`); manche scheitern mit `invalidRequest: … drive
    id appears to be malformed`.
  - Ein rekursives Auflisten ohne `--fast-list` listet an so einem Ordner
    vorbei weiter, meldet aber am Ende einen Fehler (`walk.listRwalk`).
    Die Vorschau scheiterte damit ganz. Filter auf den Ordner vermeiden
    den Fehler.
  - „Für mich freigegeben“ kann rclone nicht (Issue #4062).
  - Entscheidung: kein eigener Graph-Aufruf. Auflisten je Ordner der
    obersten Ebene, nicht lesbare Ordner auslassen und nennen;
    `expose_onenote_files` für OneDrive-Konten (Allowlist, freigegeben).

### Nextcloud

- Verbinden: Login Flow v2 (`POST /index.php/login/v2`, Browser öffnen,
  Poll-Endpunkt abfragen) → `loginName` + App-Passwort direkt in den
  Schlüsselbund. rclone-Config: `webdav`, `vendor=nextcloud`.
- Vorab-Prüfung über `ocs/v2.php/cloud/capabilities` und PROPFIND:
  Version, Chunking verfügbar, `forbidden_filenames`/-Zeichen (NC 30+),
  Kontingent (`quota-available-bytes`).
- Chunking von rclone (`nextcloud_chunk_size`, Standard 10 MiB) bleibt an;
  Änderungsdatum erhält rclone über `X-OC-Mtime`.
- **Eigener Server:** Was einzustellen ist, steht in der README unter „If you run your own Nextcloud“ (Proxy
  `client_max_body_size` ≥ Chunk-Größe, PHP-Timeouts, Dateisystem mit
  255-Byte-Namen).
- **Anbieter** (z. B. Hetzner Storage Share, IONOS, Magenta): Dort lässt
  sich nichts einstellen. Die App erkennt bekannte Grenzen (Upload-Größe,
  Zeitlimits) und erklärt konkret, was das für den Umzug heißt. **Keine
  Probedatei** (Martins Entscheidung, 23.12.2026): Unbekannte
  Upload-Grenzen lernt Umzug aus dem ersten Fehler; die Datei und der
  Grund stehen im Bericht, mit dem, was zu tun ist.
- **Umsetzung in #6** (`src-tauri/src/nextcloud.rs`):
  - Die Adresse wird normalisiert: `https://` ergänzt, Pfade in die
    Oberfläche abgeschnitten, Unterordner bleiben.
  - http nur im Heimnetz (private IPs, `.local`, dieser Mac), nach einer
    Warnung. Martins Entscheidung.
  - https nur mit gültigem Zertifikat, geprüft von macOS.
  - Die WebDAV-Adresse nutzt die Benutzer-ID aus `ocs/v1.php/cloud/user`,
    nicht den Anmeldenamen.
- **Bekannte Anbieter** (`nextcloud::provider`, Stand Dezember 2026). Die
  App nennt sie und erklärt, dass sich Grenzen dort nicht einstellen lassen.
  Zahlen trägt sie erst ein, wenn sie gemessen sind (Vorschau, #9).

  | Anbieter | Erkannt an |
  |---|---|
  | Hetzner Storage Share | `*.your-storageshare.de` |
  | MagentaCLOUD (Telekom) | `magentacloud.de` |

  IONOS fehlt noch: Die Adressen der Nextcloud-Angebote dort sind nicht
  einheitlich. Das kommt nach, sobald ein Beispiel vorliegt.

### Nextcloud als Quelle (#29)

- Das App-Passwort aus dem Login Flow hat volle Rechte; Nextcloud kennt
  keine Nur-Lese-App-Passwörter. „Quelle nur lesen“ sichert hier allein die
  Allowlist im Rust-Kern, nicht das Token. Deshalb gilt für die Allowlist:
  Test für jede Richtung, und die Quelle wird nie als `dstFs` übergeben.
- Zwei Nextcloud-Konten (auch auf demselben Server) gleichzeitig als
  Quelle und Ziel.

### Namen, Konflikte, Grenzen

- Namen, die das Ziel nicht erlaubt: rclone kodiert sie für OneDrive still
  mit Unicode-Ersatzzeichen, für Nextcloud gar nicht (die Datei scheitert,
  Befund aus #4). Das verletzt „1:1“ ohne Wissen, also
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
- Lauf-Journal als JSON-Dateien in `runs/<id>/` im App-Datenordner (Martins
  Entscheidung, 23.12.2026, statt SQLite: kein neues Crate): `plan.json`,
  `decisions.json`, `state.json` (atomar geschrieben) und `results.jsonl`
  (eine Zeile je Datei, nur angehängt). Nach Absturz oder Neustart bietet die App „Lauf
  fortsetzen“ an.
- Pause = Job stoppen, Weiter = Lauf neu starten.
- Kein Einschlafen: IOKit-Power-Assertion `PreventUserIdleSystemSleep`,
  solange ein Lauf aktiv ist. Umgesetzt (#11) mit
  `/usr/bin/caffeinate -i -w <PID>`, das dieselbe Assertion setzt, ohne
  Crate, und mit der App endet.
- Befunde aus #11:
  - `operations/copyfile` beachtet `IgnoreExisting`; eine Prüfung per
    `operations/stat` vorher ist nicht nötig.
  - `core/transferred` führt auch Prüfungen (`checked: true`) und nur die
    letzten 100 Einträge; Fehler je Datei kommen daher aus dem Log.
  - Drosselung (429) steht nur im Debug-Log. Statt „bremst, weiter in N
    Sekunden“ zeigt die App „geht gerade langsam“, wenn sich 30 s nichts
    bewegt.
  - `Retries` 3 statt 5: Jede Wiederholung prüft den ganzen Lauf noch einmal
    und wartet `RetriesInterval`; bei einer Datei, die nie passt (413),
    kostet das nur Zeit.
- Umgesetzt in #13 (`run::go`, `verify::Checkpoint`), Befunde:
  - `results.jsonl` hält nur gelesene Prüfsummen (Seite, Pfad, Größe, Datum,
    Art), nicht jede Datei: Was kopiert ist, weiß rclone selbst
    (`IgnoreExisting`), und Listen kommen schnell.
  - `state.json` schreibt die kopierten Bytes jede Sekunde statt alle 5 s:
    Die Datei ist klein, und nach einem Absturz stimmt die Anzeige besser.
  - Nach `kill -9` von rclone entfernte der tote Prozess beim Aufräumen den
    Socket des neuen; `Daemon::stop` räumt deshalb nur beim ersten Aufruf
    auf.
  - `_config.BwLimit` wirkt nicht je Aufruf, nur `core/bwlimit` (global).
    Wichtig für #18.

### Bericht

- Quelle der Wahrheit: rclone-Stats je Datei plus abschließendes
  `operations/check` mit `combined` (=, +, *, !, -). Daraus: kopiert,
  bereits vorhanden, übersprungen (Grund aus der Vorschau-Wahl),
  fehlgeschlagen (Fehlertext geschwärzt). Ausgabe in der App, als
  `Umzug-Bericht-<datum>.md` und `.csv` (maschinenlesbar, ISO-Datum).

### Testumgebung

Gebaut in #4, beschrieben in [testumgebung.md](../testumgebung.md):

- **Test-Nextcloud:** `test/nextcloud/` mit `nc-a` (Windows-taugliche Namen
  erzwungen), `nc-b` (zweite Instanz) und `grenzen` (nginx mit 1 MB je
  Anfrage). Je Instanz ein Konto mit 50 MB Kontingent und eins ohne Grenze.
- **Testdateien:** `scripts/make-fixtures.sh` erzeugt tückische Namen und
  Größen.
- **Ende-zu-Ende-Tests:** `tests/e2e_nextcloud.rs` kopiert lokal →
  Docker-Nextcloud. Die Tests sind `#[ignore]` und laufen mit
  `scripts/test-e2e.sh`, ohne Internet.
- **Schutz:** Test-Zugangsdaten liegen nur unter dem Dienst
  `com.martin-gude.umzug.test`. `tests/common` liest nur Einträge
  `nextcloud-*`/`onedrive-*` daraus und lässt nur `127.0.0.1:8081`–`8083`
  und das eingetragene OneDrive-Testkonto zu.
- **OneDrive:** ein eigenes, privates Microsoft-Testkonto, nach Anleitung
  befüllt.

Befunde aus #4 (Nextcloud 32, rclone 1.76), wichtig für #9 und #11:

- **Verbotene Namen:** Für Nextcloud kodiert rclone verbotene Namen nicht
  um. Jede betroffene Datei scheitert einzeln mit dem Grund des Servers,
  der Rest wird kopiert. Die Vorschau muss die Regeln des Servers kennen.
  Die Capabilities der Nextcloud (OCS) nennen sie.
- **Lange Namen:** Nextcloud lehnt Namen über 250 Byte ab.
- **Unicode-Form:** Nextcloud speichert Namen in NFC. Eine NFD-Datei vom Mac
  kommt mit anderer Byte-Folge an. `check` und der Bericht müssen das als
  gleich erkennen.
- **Symbolische Links:** Sie werden nicht verfolgt (rclone meldet das als
  NOTICE). Die Vorschau muss sie zeigen.
- **Grenzen:** Kontingent voll ergibt 507, die Upload-Grenze eines Proxys
  413. Beides scheitert je Datei.
- **Sperren (#6):** Legen zwei Uploads gleichzeitig denselben Ordner an,
  antwortet Nextcloud manchmal mit 423 Locked. Nach einem 413 am Proxy kann
  der Ordner eine Weile gesperrt bleiben. #11 braucht Wiederholungen mit
  Pause.

## Tickets

Die User Stories und Akzeptanzkriterien stehen in den Issues. Die
Reihenfolge der Tabellen ist die Bau-Reihenfolge: erst das Fundament (#1
bis #4), dann der lokale Ordner als erster Ende-zu-Ende-Weg, dann die
Anbieter, dann Vorschau, Kopieren, Prüfen, Fortsetzen, Bericht, der
geführte Ablauf und die erste Version. Danach die anderen Richtungen.

### prio-a

| Ticket | Titel |
|---|---|
| [#1](https://github.com/ma6/umzug/issues/1) | rclone als signierter Sidecar mit Lizenzen |
| [#2](https://github.com/ma6/umzug/issues/2) | rclone sicher steuern: rcd über Unix-Socket mit Allowlist |
| [#3](https://github.com/ma6/umzug/issues/3) | Zugangsdaten nur im Schlüsselbund |
| [#4](https://github.com/ma6/umzug/issues/4) | Testumgebung: Testkonten, Test-Nextcloud, lokale Fixtures |
| [#5](https://github.com/ma6/umzug/issues/5) | Ordner auf deinem Mac als Quelle oder Ziel |
| [#6](https://github.com/ma6/umzug/issues/6) | Nextcloud verbinden über Login Flow v2 |
| [#7](https://github.com/ma6/umzug/issues/7) | OneDrive verbinden |
| [#8](https://github.com/ma6/umzug/issues/8) | Quelle und Ziel wählen |
| [#9](https://github.com/ma6/umzug/issues/9) | Vorschau: Umfang, Platz und Probleme |
| [#10](https://github.com/ma6/umzug/issues/10) | Vorschau: OneDrive-Sonderfälle |
| [#11](https://github.com/ma6/umzug/issues/11) | Kopieren mit Fortschritt und Pause |
| [#12](https://github.com/ma6/umzug/issues/12) | Jede kopierte Datei prüfen |
| [#13](https://github.com/ma6/umzug/issues/13) | Fortsetzen nach Abbruch, Absturz, Neustart oder Ruhezustand |
| [#14](https://github.com/ma6/umzug/issues/14) | Bericht in der App, als Markdown und CSV |
| [#27](https://github.com/ma6/umzug/issues/27) | Geführter Ablauf für Menschen ohne Technikwissen |
| [#15](https://github.com/ma6/umzug/issues/15) | Hauptweg OneDrive → Nextcloud fertig und dokumentiert |
| [#28](https://github.com/ma6/umzug/issues/28) | Erste Version veröffentlichen |

### prio-b

| Ticket | Titel |
|---|---|
| [#29](https://github.com/ma6/umzug/issues/29) | Nextcloud → Nextcloud: Nextcloud als Quelle |
| [#23](https://github.com/ma6/umzug/issues/23) | Nextcloud → OneDrive: OneDrive als Ziel |
| [#16](https://github.com/ma6/umzug/issues/16) | Zweiter Lauf nur mit Änderungen |
| [#17](https://github.com/ma6/umzug/issues/17) | Ordner ausschließen |
| [#18](https://github.com/ma6/umzug/issues/18) | Bandbreite begrenzen |

### später

Zurückgestellt, weil Umzug für private Konten mit OneDrive und Nextcloud
gedacht ist. Die Tickets bleiben offen, damit die Ideen nicht verloren gehen.

| Ticket | Titel |
|---|---|
| [#19](https://github.com/ma6/umzug/issues/19) | Dropbox verbinden |
| [#20](https://github.com/ma6/umzug/issues/20) | Google Drive über rclones Anmeldung |
| [#21](https://github.com/ma6/umzug/issues/21) | Google-Dokumente umwandeln |
| [#22](https://github.com/ma6/umzug/issues/22) | WebDAV allgemein verbinden |
| [#24](https://github.com/ma6/umzug/issues/24) | Weitere rclone-Anbieter auf Nachfrage |
| [#25](https://github.com/ma6/umzug/issues/25) | Freigaben als Liste im Bericht |

## Entscheidungen vom 23.12.2026

- **Keine Probedatei** im Ziel (siehe Nextcloud).
- **Lauf-Journal als JSON-Dateien**, nicht SQLite (siehe Fortsetzen).
- **Ziel standardmäßig ein neuer Ordner** oben im Ziel, z. B. „Aus
  OneDrive“; ein anderer Ordner oder die oberste Ebene ist wählbar (#8).
- Erweiterungen der Allowlist, mit Test: Überschreiben nur nach Wahl
  (`IgnoreExisting` erzwungen, außer das Ziel ist für den Lauf freigegeben),
  `RetriesInterval`, Konto-Optionen je Backend.

## Offene Fragen

Keine.
