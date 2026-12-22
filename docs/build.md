# Build: `.dmg` für Apple Silicon

## Voraussetzungen

Wie in [entwicklung.md](entwicklung.md): Xcode Command Line Tools, Rust
(stable), Node.js 22+, `cargo-deny` und `cargo-about`. Einmalig
`npm install`.

## Lizenzhinweise

`THIRD_PARTY_NOTICES.md` im Repo-Wurzelordner listet alles, was die App
ausliefert: Rust-Crates (cargo-about, `src-tauri/about.toml`,
`about.hbs`), npm-Pakete (nur `dependencies`) und feste Einträge in
`scripts/make-notices.mjs` (Sidecar-Programme, mitgelieferte Bibliotheken,
Modelle, die die App lädt). Die Datei ist eingecheckt und wird gebündelt.

```sh
scripts/make-notices.sh
```

Nach jeder Änderung an Abhängigkeiten neu erzeugen. `scripts/check-licenses.sh`
warnt, wenn sich `package-lock.json` oder `Cargo.lock` seither geändert
haben (Fingerabdruck im Kommentar oben in der Datei).

## Bauen

```sh
scripts/check-licenses.sh
npm run tauri build -- --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

Ohne `--config` will der Build das Update-Archiv signieren und bricht ohne
Schlüssel ab (siehe „Updates“). `scripts/release.sh` baut mit Schlüssel.

Ergebnis in `src-tauri/target/release/bundle/`:

- `macos/Muster.app`
- `dmg/Muster_<version>_aarch64.dmg`
- mit Schlüssel: `macos/Muster.app.tar.gz` und `.tar.gz.sig` (Update)

**Im Bundle** (`Contents/`): `MacOS/` die App, `Resources/` mit `LICENSE`
und `THIRD_PARTY_NOTICES.md`.

**Lizenzpflichten:** GPL/AGPL/LGPL-Code nie in die App linken. Ein
LGPL-Programm (z. B. ffmpeg ohne GPL-Teile) darf nur als eigenes
Sidecar-Programm (`bundle.externalBin`) mitkommen, mit Quelle, Version,
Build-Konfiguration und Lizenztext unter `Resources/licenses/`. Modelle und
Werkzeuge, die die App nachlädt, mit fester SHA-256 prüfen.

„Über Muster“ (App-Menü) zeigt Icon (`static/app-icon.png`, Kopie von
`src-tauri/icons/128x128@2x.png`, erzeugt von `scripts/make-icons.sh`),
Version, Links zu GitHub und martin-gude.com (`src/lib/links.ts`, öffnen im
Browser) sowie Lizenz und Drittlizenzen aus `Resources/` (Befehl
`licence_text`).

## Signatur

Auf Apple Silicon muss jede App signiert sein. Notarisiert ist Muster
nicht (kein bezahltes Apple-Developer-Programm); für Gatekeeper gilt die App
in jedem Fall als nicht notarisiert, siehe „Erster Start auf einem anderen
Mac“.

- **Entwicklung:** ad hoc (`bundle.macOS.signingIdentity: "-"` in
  `tauri.conf.json`). Damit baut jede:r ohne Einrichtung.
- **Releases:** mit einem kostenlosen Zertifikat „Apple Development“.
  `scripts/release.sh` sucht es im Schlüsselbund, setzt
  `APPLE_SIGNING_IDENTITY` und prüft danach, dass die App eine Team-ID hat.
  Mehrere solche Zertifikate: `MUSTER_SIGNING_IDENTITY="Apple Development:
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
codesign --verify --deep --strict --verbose=2 src-tauri/target/release/bundle/macos/Muster.app
codesign -d --entitlements - src-tauri/target/release/bundle/macos/Muster.app
codesign -dv src-tauri/target/release/bundle/macos/Muster.app 2>&1 | grep TeamIdentifier   # Release: gesetzt
```

## Erster Start auf einem anderen Mac

Eine heruntergeladene `.dmg` trägt das Quarantäne-Flag, Gatekeeper blockiert
die App beim ersten Öffnen:

1. Im Hinweis „Fertig“ wählen.
2. Systemeinstellungen → Datenschutz & Sicherheit, nach unten scrollen,
   bei Muster „Dennoch öffnen“ wählen und mit dem Passwort bestätigen.

Seit macOS 15 reicht Rechtsklick → Öffnen dafür nicht mehr. Auf dem
Build-Rechner selbst gibt es kein Quarantäne-Flag; zum Testen setzen:

```sh
xattr -w com.apple.quarantine "0081;$(printf %x $(date +%s));Safari;" /Applications/Muster.app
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
     `Muster_X.Y.Z_aarch64.app.tar.gz`, seiner `.sig` und `latest.json`;
     an die Notes hängt es Installation und SHA-256,
   - die `.dmg` wieder laden und die SHA-256 vergleichen,
   - prüfen, dass `releases/latest/download/latest.json` die neue Version
     nennt (sonst nur eine Warnung),
   - `scripts/update-cask.sh` schreibt den Cask in den Tap und pusht.
3. Testen: `brew update`, `brew install --cask ma6/tap/muster` (oder
   `brew upgrade --cask muster`). Muster muss ohne Rückfrage starten.

### Homebrew-Tap

- Repo `ma6/homebrew-tap`, Cask `Casks/muster.rb`. Installiert wird mit
  `brew install --cask ma6/tap/muster`.
- Die Vorlage liegt hier in `packaging/homebrew/muster.rb.template`
  (`@VERSION@`, `@SHA256@`). Änderungen am Cask nur dort, dann
  `scripts/update-cask.sh X.Y.Z <sha256>` mit der aktuellen Version, um ihn
  neu zu schreiben.
- Prüfen ohne Push:
  ```sh
  scripts/update-cask.sh --dry-run /tmp/tap X.Y.Z <sha256>
  brew style /tmp/tap/Casks/muster.rb
  ```
  Nach einer Release zusätzlich `brew audit --cask --online ma6/tap/muster`.
  Seit Homebrew 7 lädt `brew info` oder `brew audit` Casks aus fremden Taps
  erst nach `brew trust ma6/tap`. `brew install --cask ma6/tap/muster`
  vertraut dem Cask selbst, Nutzende brauchen den Schritt nicht.
- Der Cask entfernt im `postflight` das Quarantäne-Flag
  (`xattr -dr com.apple.quarantine`), sonst müsste man nach jeder
  Installation und jedem Update „Dennoch öffnen“ wählen. Wer den Tap
  installiert, hat sich für die Quelle entschieden; die Prüfsumme im Cask
  sichert den Download. `caveats` und README sagen es offen. Die `.dmg` von
  Hand behält das Flag. In `homebrew/cask` käme so ein Cask nicht, das
  bräuchte ohnehin Notarisierung.
- `zap` löscht Einstellungen und Daten der App
  (`~/Library/Application Support/com.martin-gude.muster` und Co.), nie
  Dateien der Nutzenden.

- `auto_updates true`: Muster aktualisiert sich selbst, `brew upgrade`
  überspringt den Cask (außer mit `--greedy`).

Notarisierung bräuchte das bezahlte Apple-Developer-Programm und ist
ausdrücklich nicht geplant.

### Updates

Muster aktualisiert sich selbst (`tauri-plugin-updater`).
Die App lädt beim Start
`https://github.com/ma6/muster/releases/latest/download/latest.json`,
vergleicht die Version und installiert auf Klick das Archiv daraus. Das
Plugin prüft die Signatur mit dem öffentlichen Schlüssel in
`tauri.conf.json` (`plugins.updater.pubkey`).

**Schlüssel einmal anlegen:**

Jede Zeile einzeln ausführen (zsh nimmt `#` in der Shell nicht als
Kommentar). Die erste fragt nach einem Passwort für den Schlüssel, die
letzte fragt es noch einmal ab, um es im Schlüsselbund abzulegen:

```sh
npm run tauri signer generate -- -w ~/.tauri/muster.key
security add-generic-password -U -a "$USER" -s muster-updater-key -w "$(cat ~/.tauri/muster.key)"
security add-generic-password -U -a "$USER" -s muster-updater-password -w
```

- Den Inhalt von `~/.tauri/muster.key.pub` in `tauri.conf.json` unter
  `plugins.updater.pubkey` eintragen und committen.
- Schlüsseldatei und Passwort zusätzlich im Passwortmanager sichern, dann
  `~/.tauri/muster.key` löschen. Der private Schlüssel kommt nie ins Repo.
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
   `npm run tauri signer generate -- -w ~/.tauri/muster-2.key`
2. Den Inhalt von `~/.tauri/muster-2.key.pub` in `tauri.conf.json`
   eintragen und dieses Release noch mit dem **alten** Schlüssel bauen.
   Installierte Versionen nehmen es an und kennen danach den neuen.
3. Erst nach der Veröffentlichung den neuen Schlüssel ablegen (überschreibt
   den alten, jede Zeile einzeln):
   ```sh
   security add-generic-password -U -a "$USER" -s muster-updater-key -w "$(cat ~/.tauri/muster-2.key)"
   security add-generic-password -U -a "$USER" -s muster-updater-password -w
   ```
   Im Passwortmanager den neuen sichern, den alten löschen, dann
   `~/.tauri/muster-2.key` löschen. Ab dem nächsten Release ist der alte
   Schlüssel wertlos (bis auf Installationen, die das Übergangs-Release
   ausgelassen haben).

**Schlüssel verloren:** Ohne ihn lässt sich kein Update mehr signieren, das
installierte Muster nimmt keins mehr an. Dann einen neuen Schlüssel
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

Die 0.3.9 starten, im Hinweis „Installieren“ wählen: Sie lädt, prüft,
ersetzt sich und startet als 0.4.0.
