# Build: `.dmg` für Apple Silicon

## Voraussetzungen

Wie in [entwicklung.md](entwicklung.md): Xcode Command Line Tools, Rust
(stable), Node.js 22+, Go, `cargo-deny`, `cargo-about` und `go-licenses`. Einmalig
`npm install`.

## Lizenzhinweise

`THIRD_PARTY_NOTICES.md` im Repo-Wurzelordner listet alles, was die App
ausliefert: Rust-Crates (cargo-about, `src-tauri/about.toml`,
`about.hbs`), npm-Pakete (nur `dependencies`), die Go-Module im
rclone-Sidecar samt Go-Standardbibliothek (go-licenses) und feste Einträge in
`scripts/make-notices.mjs` (Sidecar-Programme, mitgelieferte Bibliotheken,
Modelle, die die App lädt). Die Datei ist eingecheckt und wird gebündelt.

```sh
scripts/make-notices.sh
```

Nach jeder Änderung an Abhängigkeiten neu erzeugen. `scripts/check-licenses.sh`
warnt, wenn sich `package-lock.json`, `Cargo.lock` oder
`sidecar/rclone/go.sum` seither geändert haben (Fingerabdruck im Kommentar oben in der Datei).

## Bauen

```sh
scripts/check-licenses.sh
npm run tauri build -- --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

Ohne `--config` will der Build das Update-Archiv signieren und bricht ohne
Schlüssel ab (siehe „Updates“). `scripts/release.sh` baut mit Schlüssel.

Ergebnis in `src-tauri/target/release/bundle/`:

- `macos/Umzug.app`
- `dmg/Umzug_<version>_aarch64.dmg`
- mit Schlüssel: `macos/Umzug.app.tar.gz` und `.tar.gz.sig` (Update)

**Im Bundle** (`Contents/`): `MacOS/` die App und `rclone`, `Resources/`
mit `LICENSE` und `THIRD_PARTY_NOTICES.md`.

## rclone-Sidecar

Umzug bringt sein eigenes rclone mit (`Contents/MacOS/rclone`) und nutzt nie
eins, das auf dem Mac installiert ist.

- **Quelle:** `sidecar/rclone/` ist ein kleines Go-Modul. `main.go` ruft wie
  das `main.go` von rclone `cmd.Main()` auf, bindet aber nur `rcd`,
  `version` und die Backends `local`, `onedrive` und `webdav` ein. `crypt`
  kommt über `fs/operations` mit (für `cryptcheck`), Umzug nutzt es nicht.
  Alles andere (weitere Backends, `mount`, `serve`, Web-Oberfläche) ist
  nicht im Binary.
- **Version und Prüfsummen:** `go.mod` legt die rclone-Version fest,
  `go.sum` die Prüfsumme jedes Moduls; Go prüft sie gegen die öffentliche
  Prüfsummen-Datenbank. Das Binary meldet sich als `v<version>-umzug`, damit
  es nie mit einem offiziellen Build verwechselt wird.
- **Bauen:** `scripts/build-rclone.sh` baut für `darwin/arm64` nach
  `src-tauri/binaries/rclone-aarch64-apple-darwin` (nicht im Git; Tauri
  hängt das Ziel-Triple an `bundle.externalBin` an). `beforeDevCommand` und
  `beforeBuildCommand` rufen es auf; es baut nur neu, wenn `go.mod`,
  `go.sum`, `main.go` oder ein Patch neuer sind. `--verify` prüft Version, Plattform,
  Backends und dass die rc-Befehle da sind, die Umzug braucht (startet dazu
  kurz `rclone rcd` auf `127.0.0.1`, ohne Konten).
- **Patches:** `sidecar/rclone/patches/*.patch` sind Fehlerbehebungen,
  die rclone selbst noch nicht hat. `build-rclone.sh` kopiert das
  rclone-Modul aus dem Go-Modul-Cache in einen temporären Ordner, wendet
  jeden Patch an (`patch -p1`) und baut mit einer temporären `-modfile`
  (`go.mod` plus `replace` auf die Kopie). `go.mod` und `go.sum` im Repo
  bleiben unverändert, die Version heißt weiter `v<version>-umzug`. Passt
  ein Patch nach einem rclone-Update nicht mehr, bricht der Bau ab: Ist der
  Fehler in rclone behoben, den Patch löschen, sonst neu erzeugen. Jeder
  Patch hat einen Test in `src-tauri/tests/rclone_daemon.rs`.
  - `oauth-second-request.patch` (#37): Der Anmelde-Server beantwortet
    jede Rückkehr des Browsers mit der Seite und bleibt danach noch
    2 Sekunden offen. Ohne ihn zeigt Brave nach der OneDrive-Anmeldung
    „refused to connect“.
- **Signatur:** Tauri signiert den Sidecar beim Bundle mit derselben
  Identität und dem Hardened Runtime wie die App. `scripts/release.sh`
  prüft danach Signatur, Team-ID und Version von `Contents/MacOS/rclone`.
- **Version anheben** (rclone-Updates kommen nur mit App-Updates):

  ```sh
  cd sidecar/rclone
  go get github.com/rclone/rclone@vX.Y.Z && go mod tidy
  cd ../..
  scripts/build-rclone.sh --verify
  scripts/check-licenses.sh && scripts/make-notices.sh
  ```

  Die Release-Notes nennen die neue rclone-Version.

**Lizenzpflichten:** GPL/AGPL/LGPL-Code nie in die App linken. Ein
LGPL-Programm (z. B. ffmpeg ohne GPL-Teile) darf nur als eigenes
Sidecar-Programm (`bundle.externalBin`) mitkommen, mit Quelle, Version,
Build-Konfiguration und Lizenztext unter `Resources/licenses/`. Modelle und
Werkzeuge, die die App nachlädt, mit fester SHA-256 prüfen.

„Über Umzug“ (App-Menü) zeigt Icon (`static/app-icon.png`, Kopie von
`src-tauri/icons/128x128@2x.png`, erzeugt von `scripts/make-icons.sh`),
Version, Links zu GitHub und martin-gude.com (`src/lib/links.ts`, öffnen im
Browser) sowie Lizenz und Drittlizenzen aus `Resources/` (Befehl
`licence_text`).

## Signatur

Auf Apple Silicon muss jede App signiert sein. Notarisiert ist Umzug
nicht (kein bezahltes Apple-Developer-Programm); für Gatekeeper gilt die App
in jedem Fall als nicht notarisiert, siehe „Erster Start auf einem anderen
Mac“.

- **Entwicklung:** ad hoc (`bundle.macOS.signingIdentity: "-"` in
  `tauri.conf.json`). Damit baut jede:r ohne Einrichtung.
- **Releases:** mit einem kostenlosen Zertifikat „Apple Development“.
  `scripts/release.sh` sucht es im Schlüsselbund, setzt
  `APPLE_SIGNING_IDENTITY` und prüft danach, dass die App eine Team-ID hat.
  Mehrere solche Zertifikate: `UMZUG_SIGNING_IDENTITY="Apple Development:
  …"` setzen. Läuft es in weniger als 30 Tagen ab, warnt das Skript.

**Warum nicht ad hoc oder selbst ausgestellt:** Sobald die App etwas im
Schlüsselbund ablegt (Tokens, Passwörter), zählt die Signatur. Jeder Eintrag hat eine App-Liste und eine
Partitionsliste; „Immer erlauben“ trägt die App in beide ein. Ohne Team-ID
ist die Partition `cdhash:<Prüfsumme des Builds>`, also fragt macOS nach
jedem Update einmal pro Eintrag. Ein selbst ausgestelltes Zertifikat hilft
nicht: Die Team-ID übernimmt macOS nur aus Zertifikaten von Apple (geprüft
mit einem Zertifikat mit gesetztem OU), die Partition bleibt `cdhash:…`. Mit
„Apple Development“ heißt sie `teamid:<ID>` und bleibt über Updates und
Erneuerungen gleich.

**Zertifikat anlegen** (einmal, ohne Kosten):

1. Xcode aus dem App Store installieren und einmal starten.
2. Xcode → Settings → Accounts: mit der Apple-ID anmelden (Personal Team),
   dann **Manage Certificates…** → **+** → **Apple Development**.
3. Prüfen: `security find-identity -v -p codesigning` zeigt
   `Apple Development: <Name> (<ID>)`. Steht es nur ohne `-v` da (ungültig),
   fehlt Apples Zwischenzertifikat „WWDR G3“ (Xcode bringt es nicht immer
   mit):
   `curl -fLO https://www.apple.com/certificateauthority/AppleWWDRCAG3.cer`,
   `security verify-cert -c AppleWWDRCAG3.cer` (muss auf „Apple Root CA“
   enden), dann `security import AppleWWDRCAG3.cer -k
   ~/Library/Keychains/login.keychain-db`.

Xcode kann danach wieder weg. Das Zertifikat gilt ein Jahr; zum Erneuern
Schritt 2 wiederholen. Die Team-ID bleibt dieselbe, Installationen fragen
nicht erneut. Der Name aus dem Zertifikat steht in der Signatur jeder
veröffentlichten App (`codesign -dv`).

Tauri signiert zusätzlich mit Hardened Runtime. Deren Library Validation
lädt nur Bibliotheken mit derselben Team-ID wie die App, und ad hoc gibt es
keine. Liefert die App eine dynamische Bibliothek mit
(`bundle.macOS.frameworks`), scheitert sie deshalb im Bundle mit „different
Team IDs“, in der Entwicklung fällt das nicht auf. Dann in
`src-tauri/Entitlements.plist` `com.apple.security.cs.disable-library-validation`
setzen und in `scripts/release.sh` prüfen, dass das Entitlement da ist.

Prüfen:

```sh
codesign --verify --deep --strict --verbose=2 src-tauri/target/release/bundle/macos/Umzug.app
codesign -d --entitlements - src-tauri/target/release/bundle/macos/Umzug.app
codesign -dv src-tauri/target/release/bundle/macos/Umzug.app 2>&1 | grep TeamIdentifier   # Release: gesetzt
```

## Erster Start auf einem anderen Mac

Eine heruntergeladene `.dmg` trägt das Quarantäne-Flag, Gatekeeper blockiert
die App beim ersten Öffnen:

1. Im Hinweis „Fertig“ wählen.
2. Systemeinstellungen → Datenschutz & Sicherheit, nach unten scrollen,
   bei Umzug „Dennoch öffnen“ wählen und mit dem Passwort bestätigen.

Seit macOS 15 reicht Rechtsklick → Öffnen dafür nicht mehr. Auf dem
Build-Rechner selbst gibt es kein Quarantäne-Flag; zum Testen setzen:

```sh
xattr -w com.apple.quarantine "0081;$(printf %x $(date +%s));Safari;" /Applications/Umzug.app
```

## Ausliefern

Releases gibt es auf GitHub, installiert wird über die `.dmg` oder den
Homebrew-Tap `ma6/homebrew-tap`. Eine Release entsteht lokal mit
einem Skript und nur nach ausdrücklicher Zustimmung:

1. Version gleich setzen in `src-tauri/tauri.conf.json`,
   `src-tauri/Cargo.toml` und `package.json` (mit `Cargo.lock` und
   `package-lock.json`), dazu Release-Notes `docs/releases/X.Y.Z.md`
   (englisch, britisch, nur die Neuerungen) und im README „Status“
   (`Version X.Y.Z is out`).
   Committen und pushen.
2. ```sh
   scripts/release.sh X.Y.Z
   ```
   Das Skript prüft zuerst: `main` sauber und gleich `origin/main`, Tag und
   Release gibt es noch nicht, Versionen gleich, Notes vorhanden, README
   nennt die Version,
   `scripts/check-licenses.sh`. Dann baut es, prüft die Signatur und bildet
   die SHA-256. Erst nach der Rückfrage „veröffentlichen? [j/N]“:
   - Tag `vX.Y.Z` setzen und pushen,
   - Release mit der `.dmg`, dem Update-Archiv
     `Umzug_X.Y.Z_aarch64.app.tar.gz`, seiner `.sig` und `latest.json`;
     an die Notes hängt es Installation und SHA-256,
   - die `.dmg` wieder laden und die SHA-256 vergleichen,
   - prüfen, dass `releases/latest/download/latest.json` die neue Version
     nennt (sonst nur eine Warnung),
   - `scripts/update-cask.sh` schreibt den Cask in den Tap und pusht.
3. Testen: `brew update`, `brew install --cask ma6/tap/umzug` (oder
   `brew upgrade --cask umzug`). Umzug muss ohne Rückfrage starten.

### Homebrew-Tap

- Repo `ma6/homebrew-tap`, Cask `Casks/umzug.rb`. Installiert wird mit
  `brew install --cask ma6/tap/umzug`.
- Die Vorlage liegt hier in `packaging/homebrew/umzug.rb.template`
  (`@VERSION@`, `@SHA256@`). Änderungen am Cask nur dort, dann
  `scripts/update-cask.sh X.Y.Z <sha256>` mit der aktuellen Version, um ihn
  neu zu schreiben.
- Prüfen ohne Push:
  ```sh
  scripts/update-cask.sh --dry-run /tmp/tap X.Y.Z <sha256>
  brew style /tmp/tap/Casks/umzug.rb
  ```
  Nach einer Release zusätzlich `brew audit --cask --online ma6/tap/umzug`.
  Seit Homebrew 7 lädt `brew info` oder `brew audit` Casks aus fremden Taps
  erst nach `brew trust ma6/tap`. `brew install --cask ma6/tap/umzug`
  vertraut dem Cask selbst, Nutzende brauchen den Schritt nicht.
- Der Cask entfernt im `postflight` das Quarantäne-Flag
  (`xattr -dr com.apple.quarantine`), sonst müsste man nach jeder
  Installation und jedem Update „Dennoch öffnen“ wählen. Wer den Tap
  installiert, hat sich für die Quelle entschieden; die Prüfsumme im Cask
  sichert den Download. `caveats` und README sagen es offen. Die `.dmg` von
  Hand behält das Flag. In `homebrew/cask` käme so ein Cask nicht, das
  bräuchte ohnehin Notarisierung.
- `zap` löscht Einstellungen und Daten der App
  (`~/Library/Application Support/com.martin-gude.umzug` und Co.), nie
  Dateien der Nutzenden.

- `auto_updates true`: Umzug aktualisiert sich selbst, `brew upgrade`
  überspringt den Cask (außer mit `--greedy`).

Notarisierung bräuchte das bezahlte Apple-Developer-Programm und ist
ausdrücklich nicht geplant.

### Updates

Umzug aktualisiert sich selbst (`tauri-plugin-updater`).
Die App lädt beim Start
`https://github.com/ma6/umzug/releases/latest/download/latest.json`,
vergleicht die Version, lädt das Archiv im Hintergrund und installiert es beim
Beenden; ist das automatische Installieren aus, erst auf Klick. Das
Plugin prüft die Signatur mit dem öffentlichen Schlüssel in
`tauri.conf.json` (`plugins.updater.pubkey`).

**Schlüssel einmal anlegen:**

Jede Zeile einzeln ausführen (zsh nimmt `#` in der Shell nicht als
Kommentar). Die erste fragt nach einem Passwort für den Schlüssel, die
letzte fragt es noch einmal ab, um es im Schlüsselbund abzulegen:

```sh
npm run tauri signer generate -- -w ~/.tauri/umzug.key
security add-generic-password -U -a "$USER" -s umzug-updater-key -w "$(cat ~/.tauri/umzug.key)"
security add-generic-password -U -a "$USER" -s umzug-updater-password -w
```

- Den Inhalt von `~/.tauri/umzug.key.pub` in `tauri.conf.json` unter
  `plugins.updater.pubkey` eintragen und committen.
- Schlüsseldatei und Passwort zusätzlich im Passwortmanager sichern, dann
  `~/.tauri/umzug.key` löschen. Der private Schlüssel kommt nie ins Repo.
- `scripts/release.sh` liest beides aus dem Schlüsselbund und gibt es nur
  dem Build: den Schlüssel als Datei in einem temporären Ordner (nur für
  Dich lesbar, nach dem Build gelöscht), deren Pfad in
  `TAURI_SIGNING_PRIVATE_KEY` steht; das Passwort in
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (dafür gibt es keine Datei-Variante).
  Die Umgebung eines laufenden Prozesses sehen Prozesse desselben Benutzers:
  während des Builds keine Prozesslisten mit Umgebung ausgeben (auch nicht
  von Claude Code), sie landen sonst in Logs oder Chats.

**Schlüssel wechseln** (z. B. wenn er oder das Passwort irgendwo sichtbar
war). In zwei Releases, damit niemand von Hand neu installieren muss:

1. Neuen Schlüssel erzeugen, noch nicht in den Schlüsselbund:
   `npm run tauri signer generate -- -w ~/.tauri/umzug-2.key`
2. Den Inhalt von `~/.tauri/umzug-2.key.pub` in `tauri.conf.json`
   eintragen und dieses Release noch mit dem **alten** Schlüssel bauen.
   Installierte Versionen nehmen es an und kennen danach den neuen.
3. Erst nach der Veröffentlichung den neuen Schlüssel ablegen (überschreibt
   den alten, jede Zeile einzeln):
   ```sh
   security add-generic-password -U -a "$USER" -s umzug-updater-key -w "$(cat ~/.tauri/umzug-2.key)"
   security add-generic-password -U -a "$USER" -s umzug-updater-password -w
   ```
   Im Passwortmanager den neuen sichern, den alten löschen, dann
   `~/.tauri/umzug-2.key` löschen. Ab dem nächsten Release ist der alte
   Schlüssel wertlos (bis auf Installationen, die das Übergangs-Release
   ausgelassen haben).

**Schlüssel verloren:** Ohne ihn lässt sich kein Update mehr signieren, das
installierte Umzug nimmt keins mehr an. Dann einen neuen Schlüssel
anlegen und eine Version mit dem neuen öffentlichen Schlüssel ausliefern;
alle müssen sie einmal von Hand installieren.

**Ad hoc signiert:** Jedes Update hat eine neue Signatur. macOS kann daher
nach einem Update erneut nach dem Zugriff auf Ordner fragen. Das Archiv,
das die App selbst lädt, hat kein Quarantäne-Flag, Gatekeeper fragt nicht.

**Lokal testen** (ohne GitHub): einen Wegwerf-Schlüssel erzeugen, eine
ältere Version bauen und installieren, eine neuere bauen und mit
`latest.json` über einen lokalen Server anbieten:

```sh
npm run tauri signer generate -- --ci -p test -w /tmp/upd/test.key
# pubkey in tauri.conf.json vorübergehend auf /tmp/upd/test.key.pub (nicht committen)
export TAURI_SIGNING_PRIVATE_KEY="$(cat /tmp/upd/test.key)" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test
local='"plugins":{"updater":{"endpoints":["http://127.0.0.1:8765/latest.json"],"dangerousInsecureTransportProtocol":true}}'
npm run tauri build -- --bundles app --config "{\"version\":\"0.3.9\",$local}"   # nach /Applications kopieren
npm run tauri build -- --bundles app --config "{\"version\":\"0.4.0\",$local}"   # Archiv + .sig nach /tmp/upd, latest.json dazu
python3 -m http.server 8765 -d /tmp/upd
```

Die 0.3.9 starten: Sie lädt im Hintergrund, der Hinweis sagt „wird beim
Beenden installiert“. Beenden, neu starten: Es ist die 0.4.0. Ohne
„Updates automatisch installieren“ im Hinweis „Installieren“ wählen: Sie lädt,
prüft, ersetzt sich und startet als 0.4.0.
