# Testumgebung

Umzug wird nur gegen Testdaten entwickelt und getestet (siehe `CLAUDE.md`,
„Tests nur gegen Testdaten“). Dieses Dokument beschreibt die Ziele, gegen die
getestet werden darf, und wie sie eingerichtet werden:

- eine **Test-Nextcloud** lokal per Docker, auf Wunsch zwei, und eine
  Variante mit Upload-Grenze
- **Ordner auf dem Mac** mit erzeugten Testdateien
- ein **OneDrive-Testkonto** (privat), nur für Umzug angelegt

## Test-Nextcloud

Voraussetzung: Docker, z. B. über Colima (`brew install colima docker
docker-compose`, dann `colima start`). Nach den Tests mit `colima stop`
wieder anhalten.

```sh
test/nextcloud/setup.sh                    # nur nc-a
test/nextcloud/setup.sh --zwei --grenzen   # alle drei
test/nextcloud/teardown.sh                 # alles weg, auch die Daten
```

| Instanz | Adresse | Wofür |
|---|---|---|
| `nc-a` | `http://127.0.0.1:8081` | Ziel wie bei einem strengen Anbieter: Windows-taugliche Dateinamen erzwungen (`files:windows-compatible-filenames`) |
| `nc-b` | `http://127.0.0.1:8082` | zweite Instanz für Nextcloud → Nextcloud, Standard-Regeln |
| `grenzen` | `http://127.0.0.1:8083` | `nc-a` hinter nginx: höchstens 1 MB je Anfrage, 5 s Wartezeit |

- Das Image ist `nextcloud:32-apache` mit SQLite. Es lauscht nur auf
  `127.0.0.1`.
- Jede Instanz hat zwei Konten: `soeren` mit 50 MB Kontingent und `lucja`
  ohne Grenze. WebDAV-Adresse:
  `http://127.0.0.1:8081/remote.php/dav/files/<konto>`.
- Neue Konten starten leer (keine Beispieldateien).
- `setup.sh` lässt sich mehrfach aufrufen. Jeder Aufruf setzt neue
  Passwörter und App-Passwörter.

### Zugangsdaten

Alle Passwörter erzeugt `setup.sh` zufällig. Sie liegen nur im Schlüsselbund,
unter dem Dienst `com.martin-gude.umzug.test`:

| Eintrag | Inhalt |
|---|---|
| `nextcloud-admin` | Admin-Passwort, gleich für beide Instanzen (Anmeldung im Browser als `admin`) |
| `nextcloud-a-soeren`, `nextcloud-a-lucja`, `nextcloud-b-…` | App-Passwort des Kontos |

Nachsehen: `security find-generic-password -s com.martin-gude.umzug.test -a
nextcloud-a-lucja -w`.

`setup.sh` schreibt sie über die Standardeingabe von `security -i` in den
Schlüsselbund, sie stehen also nicht in Befehlszeilen. Die Kontopasswörter
gehen nur über die Umgebung von `docker compose exec` an `occ`.

Eine Ausnahme betrifft nur die Testumgebung, nicht die App: Das
Admin-Passwort bekommt der Container bei der Installation als
Umgebungsvariable (`docker inspect` zeigt es). Das ist eine Wegwerf-Instanz
nur auf `127.0.0.1`.

`teardown.sh` löscht Container, Daten und diese Einträge. Den Eintrag
`onedrive-allowed-user` lässt es stehen.

## Testdateien

```sh
scripts/make-fixtures.sh                     # nach testdata/fixtures (nicht im Git)
scripts/make-fixtures.sh /pfad/zum/ordner --gross
```

Das Skript legt einen neuen Ordner an. Inhalt und Änderungsdatum sind bei
jedem Aufruf gleich. Im Ordner liegt alles, was beim Kopieren schiefgehen
kann:

- **Namen:** Umlaute in NFC und NFD, griechische, japanische und hebräische
  Schrift, Emoji, Leerzeichen am Anfang, Sonderzeichen, Backslash, ein Name
  mit 204 Byte und einer mit 255 Byte (Nextcloud erlaubt 250).
- **`Verboten/`:** Namen, die eine Windows-taugliche Nextcloud oder OneDrive
  ablehnen: `: * ? " < > |`, Leerzeichen oder Punkt am Ende, `CON`, `aux`,
  `desktop.ini`, `.htaccess`, `.part`.
- **Besonderes:** versteckte Dateien, eine leere Datei, ein leerer Ordner
  und ein symbolischer Link.
- **Pfad und Datum:** ein Pfad mit über 400 Zeichen und Änderungsdaten von
  1975 und 1999.
- **Inhalte:** binäre Inhalte.
- **`--gross`:** zusätzlich 30 MB (größer als ein Upload-Stück der
  Nextcloud) und 300 MB. Beide belegen keinen Platz auf der Platte.

Namen über 255 Byte kann macOS nicht anlegen. Solche Namen kommen nur aus
OneDrive und werden mit Unit-Tests geprüft (#9).

Für das OneDrive-Testkonto werden dieselben Dateien über onedrive.com
hochgeladen (siehe unten). Namen, die OneDrive ablehnt, fehlen dann dort.
Das ist so gewollt.
