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

## Ende-zu-Ende-Tests

```sh
scripts/test-e2e.sh          # richtet die Test-Nextcloud ein (--zwei --grenzen), falls nötig
```

Das Skript startet alle Rust-Tests mit `#[ignore]`. Ein normales
`cargo test` lässt sie aus und braucht kein Docker.

`tests/e2e_nextcloud.rs` geht über das echte rclone, die Kontoverwaltung und
die Allowlist:

- **Kopieren:** die Testdateien von einem Ordner auf dem Mac nach `nc-a`
  (Konto `lucja`). Geprüft werden Name, Größe und Änderungsdatum jeder
  Datei, der leere Ordner und dass die Quelle danach unverändert ist.
- **Abgelehnte Namen:** Jeder Name, den `nc-a` ablehnt, muss mit dem Grund
  des Servers als Fehler auftauchen. Die übrigen Dateien müssen trotzdem
  ankommen.
- **Upload-Grenze:** Über `grenzen` scheitert eine 2-MB-Datei mit 413.
- **Volles Konto:** Bei `soeren` scheitert eine 60-MB-Datei am Kontingent.
- **Nextcloud verbinden:** Adresse prüfen und Login Flow v2 starten (die
  Anmeldung im Browser lässt sich nicht automatisieren). Dann folgen Konto
  und Regeln mit dem App-Passwort aus dem Test-Schlüsselbund: `nc-a`
  meldet Windows-taugliche Namen, `nc-b` nicht. Das angelegte Konto
  kopiert eine Datei.

`tests/e2e_local.rs` (Ordner → Ordner) braucht keinen Server und läuft bei
jedem `cargo test`.

Jeder Test legt im Ziel einen eigenen Ordner an. Er löscht ihn am Ende über
WebDAV, an rclone vorbei (rclone darf nicht löschen). Auch seine
Schlüsselbund-Einträge löscht er wieder.

### Schutz in den Tests

`src-tauri/tests/common/mod.rs` hält Integrationstests auf Testdaten:

- **`test_secret(name)`** liest nur aus dem Dienst
  `com.martin-gude.umzug.test`, und nur Einträge `nextcloud-*` oder
  `onedrive-*`. Den Dienst der App (`com.martin-gude.umzug.account`) liest
  kein Test.
- **`guard_nextcloud(url)`** lässt nur `http://127.0.0.1:8081` bis `8083`
  zu.
- **`guard_onedrive(konto)`** lässt nur das Konto zu, das unter
  `onedrive-allowed-user` eingetragen ist. Fehlt der Eintrag, bricht der
  Test ab.
- Jeder neue Test gegen einen Server nimmt sich Adresse und Zugang über
  diese Helfer, nie direkt. `tests/guards.rs` prüft die Helfer selbst.

## OneDrive-Testkonto

Für alles mit OneDrive (ab #7) gibt es ein eigenes, privates
Microsoft-Konto, das nur Testdaten enthält. **Nie ein echtes Konto
verwenden, auch nicht zum Lesen.**

1. In einem privaten Browserfenster auf
   [signup.live.com](https://signup.live.com) ein neues, kostenloses Konto
   anlegen, z. B. `umzug-test-<name>@outlook.com`. Das Passwort kommt in den
   Passwort-Manager, nicht ins Repo.
2. Unter [onedrive.live.com](https://onedrive.live.com) anmelden und die
   Testdateien hochladen: `scripts/make-fixtures.sh ~/Desktop/umzug-test
   --gross`, dann den Ordner per Drag-and-drop in den Browser ziehen.
   OneDrive lehnt manche Namen aus `Verboten/` ab. Das ist erwartet.
3. Von Hand anlegen, was kein Skript kann:
   - ein OneNote-Notizbuch mit einer Seite (onenote.com)
   - den persönlichen Tresor öffnen und eine Datei hineinlegen
   - ein Office-Dokument, das online erstellt wurde (Word im Browser)
4. Für „Für mich freigegeben“: ein zweites Testkonto anlegen, dort einen
   Ordner erstellen und für das erste Konto freigeben.
5. Die Adresse des Testkontos für den Schutz eintragen:
   ```sh
   security add-generic-password -s com.martin-gude.umzug.test \
     -a onedrive-allowed-user -w umzug-test-<name>@outlook.com
   ```
   Die Adresse ist kein Geheimnis, deshalb darf sie hier in der
   Befehlszeile stehen.

6. Das Testkonto einmal anmelden, damit die Tests ein Token haben:
   ```sh
   scripts/onedrive-test-login.sh
   ```
   Der Browser öffnet sich; mit dem Testkonto anmelden und den Zugriff
   erlauben. Das Skript nimmt nur das Konto aus `onedrive-allowed-user` an
   und legt das Token unter `onedrive-token` im Test-Dienst ab, sonst
   nirgends. Die Tests erneuern es selbst. `teardown.sh` lässt es stehen;
   löschen mit `security delete-generic-password -s
   com.martin-gude.umzug.test -a onedrive-token`.

Ohne `onedrive-token` überspringt `scripts/test-e2e.sh` die OneDrive-Tests
und sagt das.

## App-Registrierung bei Microsoft

Umzug meldet sich mit einer eigenen App-Registrierung an, nicht mit der von
rclone. Einmalig, mit Martins eigenem Microsoft-Konto (nicht dem
Testkonto, damit die Registrierung bleibt, wenn das Testkonto gelöscht
wird):

1. **Verzeichnis anlegen (Entra-Mandant).** Ein privates Microsoft-Konto
   allein darf meist keine App registrieren: Im Portal landet es sonst im
   Verzeichnis „Microsoft Services“ und bekommt Fehler. Ein eigenes
   Verzeichnis entsteht mit einem kostenlosen Azure-Konto
   ([azure.microsoft.com/free](https://azure.microsoft.com/free)). Microsoft
   fragt dabei nach einer Kreditkarte, nur zur Identitätsprüfung; abgebucht
   wird erst nach einem ausdrücklichen Wechsel zu „Nutzungsbasierte
   Bezahlung“. Umzug braucht keinen Azure-Dienst, die Registrierung bleibt
   auch nach Ablauf des Testguthabens.
2. [entra.microsoft.com](https://entra.microsoft.com) öffnen und mit
   demselben Konto anmelden. Oben rechts prüfen, dass das eigene
   Verzeichnis gewählt ist (Standardverzeichnis), nicht „Microsoft
   Services“.
3. **Anwendungen › App-Registrierungen › Neue Registrierung**:
   - Name: `Umzug`
   - Unterstützte Kontotypen: **Nur persönliche Microsoft-Konten**
   - Umleitungs-URI: Plattform **Öffentlicher Client/nativ (mobil und
     Desktop)**, Adresse `http://localhost`
4. **Registrieren**. Die **Anwendungs-ID (Client-ID)** auf der
   Übersichtsseite kopieren.
5. **Authentifizierung**: „Öffentliche Clientflows zulassen“ auf **Ja**.
6. **API-Berechtigungen › Berechtigung hinzufügen › Microsoft Graph ›
   Delegierte Berechtigungen**: `Files.Read.All`, `offline_access`,
   `User.Read`. Eine Administratorzustimmung ist für private Konten nicht
   nötig; jede Person stimmt bei der Anmeldung selbst zu.
7. Kein geheimer Clientschlüssel: Umzug ist ein öffentlicher Client mit
   PKCE.
8. Die Client-ID an Claude geben oder selbst in `src-tauri/src/onedrive.rs`
   als `CLIENT_ID` eintragen. Sie ist kein Geheimnis und darf ins Repo.

Für OneDrive als Ziel (#23) kommt später `Files.ReadWrite.All` dazu, mit
eigener Zustimmung.
