# Entwicklung

## Voraussetzungen (macOS, Apple Silicon)

- Xcode Command Line Tools: `xcode-select --install`
- Rust (stable): `brew install rust` oder über rustup
- Node.js 22 oder neuer
- Go (für den rclone-Sidecar): `brew install go`
- Für die Lizenzen: `cargo install cargo-deny --locked`,
  `cargo install cargo-about --locked --features cli` und
  `go install github.com/google/go-licenses/v2@v2.0.1`
- Für die Test-Nextcloud: Docker, z. B. Colima, siehe
  [testumgebung.md](testumgebung.md)

## Starten

```sh
npm install
scripts/build-rclone.sh   # einmalig, danach baut dev/build es bei Bedarf neu
scripts/dev.sh
```

`scripts/build-rclone.sh` baut rclone aus `sidecar/rclone/` nach
`src-tauri/binaries/` (nicht im Git). Auch `cargo test` und `cargo clippy`
brauchen die Datei, weil `tauri-build` `bundle.externalBin` beim Bauen
prüft. `beforeDevCommand` und `beforeBuildCommand` rufen das Skript selbst
auf; es baut nur neu, wenn sich `go.mod`, `go.sum` oder `main.go` geändert
haben. Mehr in [build.md](build.md#rclone-sidecar).

`scripts/dev.sh` startet `npm run tauri dev` mit einem Konfig-Overlay, damit
Fenster, Dock und ⌘-Tab „Umzug (dev)“ zeigen. So lässt sich der Dev-Build
nie mit der installierten App verwechseln, die daneben laufen darf. Das
Overlay ersetzt das `windows`-Array als Ganzes; das Skript übernimmt deshalb
das Hauptfenster aus `tauri.conf.json` bzw. `tauri.macos.conf.json` und
ändert nur den Titel. Menüpunkte („Über Umzug“, „Umzug beenden“) zeigen
weiter den echten Namen (`APP_NAME` in `menu.rs`).

**Dev-Build beenden:** über den Pfad, nicht über den Namen.
`pgrep -x umzug` findet auch `/Applications/Umzug.app`:

```sh
pgrep -f target/debug/umzug   # nur der Dev-Build
ps -o lstart,comm -p <pid>     # vor dem kill prüfen
```

Hot Reload gilt für die Oberfläche; Änderungen am Rust-Code starten die App
neu.

## Prüfen

```sh
npm test                    # Unit-Tests der Oberfläche (vitest)
npm run check               # Svelte- und TypeScript-Prüfung
cd src-tauri && cargo test  # Rust-Tests
cargo clippy --all-targets  # Rust-Lints (in src-tauri)
scripts/check-licenses.sh   # alle Abhängigkeiten MIT-kompatibel?
scripts/test-e2e.sh         # Ende-zu-Ende gegen Test-Nextcloud (Docker) und OneDrive-Testkonto
```

Tests laufen nur gegen Testdaten. Test-Nextcloud, Testdateien, OneDrive-
Testkonto und der Schutz in den Tests: [testumgebung.md](testumgebung.md).

Tests prüfen auch die Texte: gleiche Schlüssel in `de.json` und `en.json`,
keine Ausrufezeichen, keine Großbuchstaben als Gestaltung, Auslassungspunkte
nach [sprache.md](sprache.md).

Von Hand prüfen, was Tests nicht sehen: hell und dunkel, Deutsch und
Englisch, Tastatur (Tab, Fokusring), VoiceOver für neue Statusmeldungen.

## Build

`.dmg`, Signatur, Lizenzhinweise, Updates und Release: siehe
[build.md](build.md).

## Aufbau

```text
src/                     Oberfläche (SvelteKit, nur Client, kein SSR)
  app.html               lädt theme-init.js vor dem ersten Zeichnen
  routes/+layout.svelte  lädt Styles, Einstellungen, Theme, Sprache, Menüsprache
  routes/+page.svelte    Hauptfenster: Seitenleiste (Vibrancy) und Inhalt
  routes/settings/       Einstellungsfenster (eigenes natives Fenster)
  routes/about/          „Über Umzug“: Icon, Version, Links, Lizenz, Drittlizenzen
  lib/links.ts           Adressen außerhalb der App (GitHub, Website, Releases)
  lib/update/            Updates: suchen, laden, neu starten
  lib/i18n/              Texte de/en, t()
  lib/format.ts          Zahlen, Prozente, Größen je Sprache
  lib/announcer.svelte.ts Ansagen für Screenreader (Live-Region im Layout)
  lib/accounts.svelte.ts Speicherorte: Liste, Ordner hinzufügen, entfernen
  lib/nextcloud.svelte.ts Nextcloud verbinden: Adresse, Warnung, Anmeldung im Browser
  lib/onedrive.svelte.ts OneDrive verbinden: Anmeldung bei Microsoft im Browser
  lib/wizard.svelte.ts   Schritte des Umzugs (Seitenleiste: StepList)
  lib/choose.svelte.ts   Was wohin: Quelle, Ziel, Ordner durchsuchen (FolderPicker)
  lib/preview.svelte.ts  Vorschau: Umfang, Platz, Problemarten und die Wahl je Art
  lib/copy.svelte.ts     Kopieren und Prüfen: Fortschritt, Pause, Ergebnis
  lib/lastmove.svelte.ts letzten Umzug beim Start zeigen (LastMoveCard)
  lib/settings.svelte.ts Einstellungen (tauri-plugin-store, fensterübergreifend)
  lib/theme.ts           hell/dunkel nach dem System oder nach Wahl
  lib/platform.ts        Plattform-Erkennung und Verhaltensunterschiede
  lib/styles/            tokens.css, base.css, settings.css, platform/<os>.css
  lib/components/        Svelte-Komponenten (PlacesList: „Deine Speicherorte“)
static/theme-init.js     setzt Theme, Plattform und Sprache vor dem ersten Zeichnen
src-tauri/               Rust-Kern
  src/lib.rs             Fenster, Plugins, Befehle
  src/menu.rs            natives Menü, übersetzt
  src/update.rs          Updates, die sich beim Beenden selbst installieren
  src/http.rs            HTTP-Client für eigene Aufrufe (Zertifikate von macOS)
  src/nextcloud.rs       Nextcloud finden, Login Flow v2, Konto und Regeln abfragen
  src/onedrive.rs        OneDrive: Anmeldung über rclone, Graph nur lesend
  src/run.rs             Lauf: Plan prüfen, Journal in runs/<id>/ (state.json), Ordner auflisten, run::go (fortsetzen)
  src/preview.rs         Vorschau: beide Seiten lesen, Namensregeln, Umbenennen, Auftrag
  src/copy.rs            Kopieren: Auftrag ausführen, Fortschritt, Pause, Warten aufs Netz
  src/verify.rs          Prüfen: jede Datei mit der Quelle vergleichen (drei Stufen)
  src/report.rs          Bericht aus dem Journal: Markdown und CSV, de/en, was zu tun ist
  src/rclone/            rclone-Sidecar: Start, rc-Aufrufe, Allowlist, Anmeldung über rclone (login.rs)
  tests/rclone_daemon.rs echtes rclone gegen Temp-Ordner: kopieren, prüfen, ablehnen
  tests/e2e_local.rs     Ende-zu-Ende Ordner → Ordner mit den Testdateien
  tests/e2e_nextcloud.rs Ende-zu-Ende gegen die Test-Nextcloud (#[ignore])
  tests/e2e_onedrive.rs  Ende-zu-Ende gegen das OneDrive-Testkonto (#[ignore])
  examples/onedrive_test_login.rs  Token des OneDrive-Testkontos holen, über rclones Anmeldung (onedrive-test-login.sh)
  tests/common/          Helfer und Schutz: nur Test-Schlüsselbund, nur Test-Server
  tauri.conf.json        gemeinsame Konfiguration
  tauri.macos.conf.json  macOS: Overlay-Titelleiste, Transparenz für Vibrancy
  Entitlements.plist     Hardened Runtime, Ausnahmen
  capabilities/          Rechte der Fenster
  deny.toml, about.toml  Lizenz-Allowlist (cargo-deny, cargo-about)
scripts/                 dev.sh, release.sh, build-rclone.sh, test-e2e.sh, onedrive-test-login.sh, make-fixtures.sh, Lizenzen, Icons, Cask
test/nextcloud/          Test-Nextcloud per Docker (siehe testumgebung.md)
sidecar/rclone/          Go-Modul des mitgelieferten rclone (siehe build.md)
packaging/homebrew/      Vorlage des Homebrew-Casks
```

**Fenster:** Das Hauptfenster steht in `tauri.conf.json` mit `"create":
false` und wird in `setup` über `create_main_window` gebaut, damit Rust die
Vibrancy (`NSVisualEffectMaterial::Sidebar`) anlegen kann. Einstellungen und
„Über“ öffnet Rust (`open_settings`, `open_about`); den übersetzten Titel
gibt die Oberfläche mit. Auf dem Mac steht er nicht in der Titelleiste
(`hidden_title`), nur im Menü „Fenster“ und für VoiceOver. Kommt der Befehl
aus dem nativen Menü, schickt Rust `menu://open-settings` bzw.
`menu://open-about` ans Hauptfenster, das dann mit Titel öffnet. Neue
Fenster brauchen ihr Label in `capabilities/default.json`.

**Befehle und Hauptthread:**
- Ein `#[tauri::command]` ohne `async` läuft auf dem Hauptthread, und solange
  er läuft, zeichnet das Fenster nicht.
- Befehle mit Platten-, Netz-, Prozess- oder Schlüsselbundzugriff sind
  deshalb `async`.
- Was länger dauern kann, läuft zusätzlich über `blocking(…)` in `lib.rs`,
  also auf dem Blocking-Pool.
- Synchron bleiben nur Fenster- und Menübefehle, reine Berechnungen und
  `cancel_*`.
- Weil Befehle so gleichzeitig laufen können: Dateien atomar schreiben
  (Temp-Datei mit eindeutigem Namen, dann umbenennen).

**Beenden:** Native Bibliotheken mit statischen Aufräumroutinen (Metal,
ONNX …) können beim Beenden abstürzen, wenn noch ein Thread in ihnen
arbeitet. Dann bei `RunEvent::Exit` erst freigeben bzw. kurz warten. Beim
Neustart nach einem Update (`ExitRequested` mit `RESTART_EXIT_CODE`) startet
Tauri erst nach dem `Exit`-Ereignis neu.

## Gestaltung

- Komponenten verwenden nur die semantischen Variablen aus
  `src/lib/styles/tokens.css` (`--surface`, `--text`, `--accent`,
  `--space-*` …), nie feste Werte.
- Akzentfarbe: `--accent` nur für Flächen mit `--accent-text` darauf
  (abgedunkelt für weiße Schrift), `--accent-ink` für Text, Links und Linien
  auf Fenster und Flächen (im Dunkelmodus aufgehellt). Auf macOS folgt sie
  der Systemakzentfarbe (`AccentColor`).
- Kontrast: Text mindestens 4,5:1, Rahmen und Fokus mindestens 3:1. Auch
  `prefers-contrast: more` und `prefers-reduced-motion` sind abgedeckt.
- Jede Plattform hat eine eigene Theme-Datei mit hell und dunkel:
  `platform/macos.css` jetzt, `windows.css` und `linux.css` später.
  `data-platform` und `data-theme` am `<html>` wählen die Werte aus.
- Das Hauptfenster ist auf macOS transparent; die Seitenleiste malt nichts
  (`--sidebar: transparent`), der Inhalt eine deckende `--surface`. Oben
  hält `.titlebar` mit `data-tauri-drag-region` Platz für die Ampel frei
  (`--titlebar-height`).
- Verhalten, das sich je Plattform unterscheidet (⌘ vs. Strg, Reihenfolge
  der Dialog-Buttons), steht in `src/lib/platform.ts`.
- Keine Mac-exklusiven APIs ohne Ersatz. Mac-Spezifisches in Rust steht
  hinter `#[cfg(target_os = "macos")]`.
- Button-Beschriftungen brechen nie um; wird es eng, bricht die Reihe.
- Jeder Status hat ein Wort und eine Ansage (`announce()`), nie nur Farbe
  oder Spinner.
- Texte: siehe [sprache.md](sprache.md).

## Einstellungen

Gespeichert in `settings.json` im App-Datenordner über `tauri-plugin-store`,
für alle Fenster gemeinsam: Ändert ein Fenster einen Wert, bekommen die
anderen ihn über `onKeyChange`. Jeder gelesene Wert wird geprüft
(`validators`); ein ungültiger behält den Standard. Veraltete Schlüssel
kommen nach `REMOVED` und werden beim Start gelöscht.

Das Fenster (`routes/settings/+page.svelte`) hat links die Bereiche (ARIA-
Tabs, ↑/↓, Pos1, Ende), rechts nur den gewählten. `open_settings` nimmt
optional `section`: Ein neues Fenster öffnet `settings?section=…`, ein
offenes bekommt das Event `settings://section`. Neue Bereiche in
`SECTIONS` (Svelte) und `SETTINGS_SECTIONS` (`lib.rs`) eintragen.

**Ein Umzug für alle Bereiche:** Jeder Bereich ist aufgebaut wie die
macOS-Systemeinstellungen: Titel, Einleitung, dann Gruppen aus Zeilen. Die
Klassen stehen in `src/lib/styles/settings.css` (nur unter `.settings`):
`.pane`, `.rows-group` mit `.rows__title` und `.rows__note`, `.rows` als
Kasten, `.row` als Zeile (Beschriftung links, Bedienelement rechts),
`.row__text` mit `.row__label` und `.row__hint`, `.row__actions` für
Buttons. Gibt es zu einem Eintrag Details, wird die Zeile ein `.row--link`
mit `.chevron` und öffnet eine Unterseite. Keine eigenen Kästen und
Innenränder in den Bereichen.

**Switch oder Checkbox:** Eine Einstellung, die etwas ein- oder
ausschaltet, ist ein Switch wie in den macOS-Systemeinstellungen:
`<input type="checkbox" class="switch" role="switch">`, Stil in `base.css`.
Es bleibt eine native Checkbox, also gehen Leertaste, `checked` und
VoiceOver („Schalter, ein“) wie gewohnt. Checkboxen bleiben für eine
Auswahl aus mehreren und für Dialoge.

**Farbschema und Sprache:** `colourScheme` (`system`/`light`/`dark`) und
`uiLanguage` (`system`/`de`/`en`), Standard jeweils „System“. `theme.ts`
setzt `data-theme` und das native Fenster-Theme (`setTheme`, `null` =
System) und folgt bei „System“ `prefers-color-scheme` live. Während des
Wechsels sind Übergänge abgeschaltet (`data-theme-switching`), sonst
bleiben Buttons in Fenstern im Hintergrund sekundenlang in der alten Farbe.
Die Systemsprache meldet Rust (`system_locale`), weil `navigator.language`
im Webview der Sprache des App-Bundles folgt. Das Menü baut Rust beim Start
in der Systemsprache; weicht die gewählte Sprache ab, baut das Hauptfenster
es über `set_menu_language` neu. Für das erste Zeichnen spiegelt
`settings.svelte.ts` `colourScheme` und `uiLanguage`, das Layout die
Systemsprache in `localStorage`, weil `theme-init.js` synchron laufen muss.

**Updates:** `checkForUpdates` (Standard an). `lib/update/updater.svelte.ts`
hält den Zustand (`idle`, `checking`, `current`, `available`, `downloading`,
`ready`, `failed`). Das Hauptfenster sucht einmal nach dem Laden der
Einstellungen, still und nicht im Dev-Modus; ein Fehler (offline) zeigt
nichts. Der Hinweis steht unten in der Seitenleiste (`UpdateNotice`). Vor
dem Neustart fragt `install()` nach, wenn `updater.busy()` `running` oder
`unsaved` meldet, und ruft `updater.beforeRestart()`: beides setzt das
Hauptfenster, sobald die App etwas zu verlieren hat. Fehler werden nach
Ursache erklärt (aus der `.dmg` gestartet, fehlende Rechte, Signatur). „Jetzt
suchen“ in den Einstellungen schickt bei einem Fund `update://found`,
„Installieren“ schickt `update://install` ans Hauptfenster (es kommt nach
vorn und installiert mit derselben Nachfrage) und schließt die
Einstellungen.

Mit `installUpdates` (Standard an, wirkt nur zusammen mit `checkForUpdates`)
installieren sich Updates selbst: Die stille Suche im Hauptfenster gibt den
Fund an `update_prepare` (`update.rs`), das ihn im Hintergrund lädt, prüft und
im Speicher hält (Zustände `preparing`, `prepared`). `install_prepared` ersetzt
die App bei `RunEvent::Exit`, als Letztes nach dem eigenen Aufräumen der App;
„Jetzt neu starten“ löst nur den Neustart aus. Es kommt nie ein Passwortdialog:
Darf die App sich nicht selbst ersetzen, bleibt es beim Hinweis mit
„Installieren“. Scheitert das Installieren beim Beenden, steht die Version in
`update-failed.txt` im Datenordner und wird nur noch von Hand angeboten.
Ausschalten verwirft das Geladene (`update_discard`). Nur macOS. Will eine App
einen anderen Zeitpunkt, ruft sie `install_prepared` bzw. den Neustart dort auf.

Schlüssel, `latest.json` und Release: siehe
[build.md](build.md#updates).

## rclone steuern

`src-tauri/src/rclone/` startet den Sidecar und spricht mit ihm.
`Rclone::start` läuft beim App-Start im Hintergrund (`RcloneState` in
`lib.rs`); Befehle holen sich die Instanz mit `state.get()`.

- **Start:** `rclone rcd --config "" --rc-addr unix://…/run/rc-<app-pid>.sock
  --rc-no-auth --cache-dir …/cache` mit leerer Umgebung (nur `HOME` auf den
  App-Datenordner). Keine `rclone.conf`, Konten nur im Speicher. Der Ordner
  `run/` hat die Rechte `0700`; über den Socket umgeht rclone seine
  Anmeldung, `--rc-no-auth` braucht es trotzdem für `config/*`. Ist der
  Socket-Pfad länger als 103 Byte, liegt er unter `$TMPDIR/umzug-rc/`.
- **Aufrufe:** `Rclone::call(pfad, params)` prüft erst die Allowlist
  (`allowlist.rs`), dann geht der Aufruf als HTTP über den Socket
  (`client.rs`, ohne Abhängigkeiten). Langes läuft als Job:
  `call_async` und `wait_job`. Parameter und Antworten werden nie geloggt;
  Fehler enthalten nur rclones Meldung, nie das Echo der Eingabe.
- **Allowlist:** nur kopieren, prüfen, lesen, Konten im Speicher, Jobs,
  Zustand. Jeder Ort muss ein Konto `umzug_<name>:` sein, `_config` und
  `_filter` nur mit bekannten Schlüsseln, eine als Quelle markierte
  (`mark_source`) Verbindung ist nie Ziel. `sync/copy` und
  `operations/copyfile` nur mit `_config.IgnoreExisting = true`, außer das
  Ziel ist für den Lauf freigegeben (`allow_overwrite`, nur nach der Wahl
  „Überschreiben“). Parameter von `config/create` sind je Anbieter
  gelistet (`BACKEND_PARAMS`); OneDrive-Konten bekommen
  `expose_onenote_files`, damit OneNote-Notizbücher in Listen erscheinen
  (#10, freigegeben). Neue rc-Befehle nur hier, mit
  Test und Freigabe (Regel 3 in `CLAUDE.md`).
- **Ende:** Beim Beenden der App (`RunEvent::Exit`, z. B. ⌘Q) `core/quit`,
  nach 2 s wird der Prozess beendet. macOS beendet Kinder nicht mit dem
  Elternprozess; darum startet `Daemon::start` neben rclone einen Wächter
  (`/bin/sh -c 'read _; …' umzug-watch <rclone-pid> <binary>`). Seine
  stdin ist eine Pipe, deren anderes Ende nur die App hält. Stirbt die App,
  auch per `kill -9`, schließt das System die Pipe, und der Wächter beendet
  rclone, wenn die PID noch den Sidecar ausführt. `Daemon::stop` beendet
  zuerst den Wächter, dann rclone. Als Rückfall beendet der nächste Start
  ein übrig gebliebenes rclone über `run/rclone-<app-pid>.pid`, ebenfalls
  nur, wenn der Prozess wirklich der Sidecar ist. Test:
  `rclone_ends_when_the_app_is_killed` (ein Hilfsprozess spielt die App). Dev-Build und installierte App
  stören sich nicht, weil alle Dateien die PID der App im Namen tragen.
- **Ausgaben:** rclones stderr liegt nur im Speicher (letzte 200 Zeilen,
  `log_tail`), für Fehlermeldungen, dazu die `ERROR :`-Zeilen für die
  Fehler je Datei (`take_errors`). Keine Logdatei.

## Nextcloud verbinden

`src-tauri/src/nextcloud.rs` spricht direkt mit der Nextcloud. Das geht
nicht über rclone: `reqwest` blocking mit rustls (ring), Zertifikate prüft
macOS (`rustls-platform-verifier`); der Client steht in `src/http.rs`.

1. `nextcloud_check(address)`: `normalize` (https ergänzen, Pfade in die
   Oberfläche abschneiden, http nur im Heimnetz), dann `probe`
   (`status.php`). Das Ergebnis `Address { base, host, encrypted }`. Ist
   `encrypted` falsch, warnt die Oberfläche vorher.
2. `nextcloud_login_start(address)`: `POST /index.php/login/v2`, die Login-Seite
   öffnet sich im Browser (Opener). Ein Thread fragt alle 2 s den
   Poll-Endpunkt, höchstens 20 min. Das Poll-Token kommt in den Redactor.
   `nextcloud_login_reopen` öffnet die Seite noch einmal,
   `nextcloud_login_cancel` bricht ab.
3. Fertig: `describe` liest `ocs/v1.php/cloud/user` (Benutzer-ID für die
   WebDAV-Adresse, Kontingent) und `ocs/v2.php/cloud/capabilities`
   (Version, verbotene Namen). `Accounts::add_nextcloud` legt das Konto an
   oder ersetzt bei derselben WebDAV-Adresse nur das App-Passwort. Danach
   kommt das Event `nextcloud://login` mit `{ state: "done", place }` oder
   `{ state: "failed", error }`.

Fehler sind Schlüssel (`NcError`, in der Oberfläche `nextcloud.error.*`),
nie Server-Antworten. Oberfläche: `src/lib/nextcloud.svelte.ts` und
`NextcloudConnect.svelte`. Bekannte Anbieter (`nextcloud::provider`) mit
Hinweistext `places.provider.*`.

## OneDrive verbinden

Die Anmeldung führt rclone selbst durch, mit seiner eigenen
App-Registrierung bei Microsoft (Entscheidung vom 23.12.2026, siehe
`docs/plaene/umzug-1.md`). Client-ID und Client-Geheimnis bleiben in
rclone. `src-tauri/src/rclone/login.rs` steuert rclones
Konfigurationsfragen über die rc-API und taugt für jeden Anbieter mit
OAuth (`LoginSpec`). Genutzt wird es bisher nur für OneDrive.

1. `onedrive_login_start(lang)` startet `login::run` mit
   `onedrive::login_spec(lang)` im Hintergrund:
   - `config/create` für das vorläufige Konto `umzug_login`, mit
     `tenant = consumers` (nur private Konten) und `access_scopes =
     "Files.Read.All User.Read offline_access"` (nur lesen). rclone fragt
     `config_is_local`.
   - Die Antwort `true` geht per `config/update` mit Opt `continue`,
     `state` und `result` als Job. Sie trägt die Seite für den Rückweg
     (`config_template`, de/en) und `config_auth_no_browser`. rclone
     merkt sich `config_*` nur für diesen einen Aufruf. Der Job läuft, bis
     der Browser zurück ist: rclone hört auf `127.0.0.1:53682`.
   - `config/oauthstatus` nennt die Adresse
     `http://127.0.0.1:53682/auth?state=…`. Umzug öffnet sie über das
     Opener-Plugin. `onedrive_login_reopen` öffnet sie noch einmal.
   - Endet der Job erfolgreich (rclone fragt dann nach dem Laufwerkstyp),
     liest Umzug das Token mit `config/get`. Es kommt mit seinen Teilen in
     den Redactor, danach entfernt `config/delete` das vorläufige Konto.
   - `onedrive_login_cancel` und die 10 Minuten Wartezeit beenden die
     Anmeldung mit `config/oauthstop`. Ist der Port belegt, kommt `busy`.
   - Manche Browser (Brave) kommen zweimal gleichzeitig zurück. rclone
     beantwortete nur die erste Anfrage und schloss den Port sofort, der
     Browser zeigte dann „refused to connect“ (#37). Der Patch in
     `sidecar/rclone/patches/` beantwortet jede Anfrage mit derselben
     Seite und hält den Port danach noch 2 Sekunden offen. Danach holt
     `come_forward` das Hauptfenster nach vorn, bei OneDrive wie bei
     Nextcloud, auch nach einem Fehler.
2. `describe` fragt Graph (`/me`, `/me/drive`). Ist das Laufwerk nicht
   `personal`, endet die Anmeldung mit `business`.
3. `Accounts::add_onedrive` legt das Konto an: eins je `drive_id`, eine
   erneute Anmeldung ersetzt nur das Token. Danach kommt `onedrive://login`
   wie bei Nextcloud.

Für rclone bekommt das Konto `drive_id`, `drive_type`, das Token und fest
`access_scopes = "Files.Read.All offline_access"` und `tenant = consumers`
(`Kind::fixed_params`). Es bekommt keine `client_id`, rclone nimmt also
seine eigene. Das Token erneuert nur rclone; braucht Umzug ein frisches
für Graph, löst ein `operations/about` auf das Konto die Erneuerung aus.
Erneuerte Tokens schreibt `sync_tokens` zurück. `Graph` kennt nur GET.
Fehler sind Schlüssel (`OdError`, in der Oberfläche `onedrive.error.*`).

## Ablauf und Auswahl

Das Hauptfenster führt in Schritten (`wizard.svelte.ts`): Speicherorte →
Was wohin → Vorschau → Kopieren → Bericht. Die Seitenleiste zeigt sie
(`StepList.svelte`); frühere Schritte lassen sich dort wieder öffnen,
spätere nur über „Weiter“. Solange kopiert wird (`copying.status`), sind
die Schritte vor „Kopieren“ gesperrt, mit Hinweis in der Seitenleiste.
Schritt 5 ohne Lauf (`choice.plan` leer) zeigt einen Satz und den Weg zu
den Speicherorten.

**Was wohin** (`ChooseStep.svelte`, `src-tauri/src/run.rs`):

- `folders_list(account, folder)` listet die Ordner direkt in einem Ordner
  (`operations/list` mit `dirsOnly`), nur lesend. Das Konto wird dafür
  bei Bedarf an rclone gegeben (`Accounts::ensure_active`). Fehler sind
  `run::Reach`-Schlüssel (`picker.error.*`).
- Standard-Ziel ist ein neuer Ordner oben im Ziel, „Aus OneDrive“ bzw.
  „From OneDrive“ in der Sprache der Oberfläche, nummeriert, falls es ihn
  schon gibt (`freeName`). rclone legt ihn erst beim Kopieren an.
- Das Ziel wählt `choice.destKind`: `new` (neuer Ordner, Standard), `top`
  (direkt auf die oberste Ebene, Ordner `""`, 1:1 wie in der Quelle) oder
  `own` (ein gewählter Ordner; „Weiter“ erst mit einem Ordner). Wer im
  Ordnerdialog oben bleibt, landet bei `top`. Ein letzter Plan mit `""`
  wählt beim nächsten Mal wieder `top`. Was im Ziel schon liegt, zeigt die
  Vorschau wie sonst auch.
- `run_create(source, dest)` prüft mit `run::check`: Beide Konten gibt es,
  Ordnernamen sind schlicht (kein `..`), und keine Seite liegt in der
  anderen. Verglichen wird je Speicher: dieselbe Nextcloud-Adresse,
  dieselbe `drive_id` oder, bei Ordnern auf dem Mac, der aufgelöste Pfad
  über Kontogrenzen hinweg. Der Plan liegt dann in
  `runs/<id>/plan.json`; `run_latest` füllt die Auswahl beim nächsten Mal
  wieder aus.

## Vorschau

`src-tauri/src/preview.rs`, nur lesend auf beiden Seiten:

- `preview_build(run)` markiert die Quelle als Quelle, listet beide Seiten
  (`preview::list`: `operations/list` als Jobs, damit große Laufwerke nicht
  ins Zeitlimit laufen; fehlt der Zielordner, ist er leer) und fragt den
  freien Platz (`operations/about`). Bei Nextcloud holt sie die
  Namensregeln aus den Capabilities (`nextcloud::describe` mit dem
  App-Passwort aus dem Schlüsselbund, `Accounts::nextcloud_credentials`);
  ein Ordner auf dem Mac erlaubt alles bis 255 Byte. Symbolische Links in
  einer Quelle auf dem Mac findet `symlinks`. Das Ergebnis liegt in
  `runs/<id>/preview.json`; die Oberfläche bekommt je Gruppe die ersten
  200 Einträge.
- **Nicht lesbare Ordner:** `preview::list` listet zuerst die oberste
  Ebene, dann jeden Ordner darin für sich. rclone listet an einem Ordner,
  den es nicht lesen kann, vorbei, lässt aber den ganzen Job scheitern;
  so bleibt der Rest. Ein gescheiterter Ordner kommt mit seiner Art in
  `Listing::unreadable`: `vault` (OneDrive-Tresor, `invalidResourceId`),
  `sharedUnreadable` (geteilter Ordner, „drive id … malformed“) oder
  `unreadable`. Ein Ordner auf dem Mac ohne Leserecht erscheint bei rclone
  leer, mit der Fehlerzeile „failed to open directory“; auch er zählt als
  `unreadable`. Die Vorschau zeigt sie als Gruppen, `preview::job` legt
  Filterregeln in `Job::leave_out` (`- /<Ordner>/**`), die Kopieren und
  Prüfen anwenden, und führt sie unter „übersprungen“. Ein nicht lesbarer
  Ordner im Ziel lässt die Vorschau scheitern (`dest.failed`).
- **OneDrive-Sonderfälle** (Quelle OneDrive, `preview::OneDrive` mit der
  eigenen `drive_id`): gelistet wird mit `metadata`. Einträge mit
  `package-type = oneNote` sind Notizbücher (`Listing::notebooks`, Gruppe
  `oneNote`): nicht in den Dateien, in `Job::exclude` und unter
  „übersprungen“. Ordner der obersten Ebene, deren `ID`
  (`<laufwerk>#<eintrag>`) ein fremdes Laufwerk nennt, sind geteilte
  Ordner, die die Person zu „Meine Dateien“ hinzugefügt hat (Gruppe
  `shortcut`, gezählt werden ihre neuen Dateien). `Decisions::shortcuts`
  (Standard: mitkopieren) lässt sie sonst per Filter weg. „Für mich
  freigegeben“ kann rclone nicht; die Vorschau sagt es bei jeder
  OneDrive-Quelle in einem Satz (`Preview::onedrive`).
- **Vergleich:** Namen in NFC (`nfc`, `icu_normalizer` aus dem Baum).
  Gleich groß und höchstens eine Sekunde Unterschied im Datum heißt
  „schon da“. Eine umbenannte Datei gilt unter beiden möglichen neuen
  Namen als schon da.
- **Gruppen:** `existing` (im Ziel anders), `forbidden` (Zeichen, Leerzeichen
  oder Punkt am Ende), `reserved` (`CON`, `aux.txt`, `.htaccess`, `.part`),
  `tooLong` (über 250 Byte bei Nextcloud), `symlink` (nur Hinweis).
- **Umbenennen** (`Rules::rename`): Ersatzzeichen wie bei rclone für
  OneDrive (Vollbreite U+FF01–FF5E, `␠` und `．` am Ende, Steuerzeichen
  U+2400 ff.) oder `_`; reservierte Namen bekommen `_` hinter den
  Grundnamen (`aux_.txt`) oder ans Ende (`.htaccess_`, `CON_`). Passt der
  neue Name nicht, wird die Datei übersprungen.
- `preview_decide(run, decisions)` rechnet aus, wie viel kopiert wird und
  ob es passt; `preview_confirm` speichert `decisions.json` und
  `job.json` (`preview::Job`): Ausschlussregeln für das große `sync/copy`
  (Glob-Zeichen maskiert, `glob_escape`), die einzeln umbenannt zu
  kopierenden Dateien und die übersprungenen mit Grund. Passt es nicht,
  lehnt sie ab (`noSpace`).

## Kopieren

`src-tauri/src/copy.rs` führt `runs/<id>/job.json` aus, nur mit `sync/copy`
und `operations/copyfile`:

- **Überschreiben:** Die Allowlist lehnt beide ab, wenn
  `_config.IgnoreExisting` nicht `true` ist. Nur wenn in der Vorschau
  „Überschreiben“ gewählt wurde, gibt `copy::run` das Ziel für diesen Lauf
  frei (`Rclone::allow_overwrite`, wieder entzogen beim Ende). `copyfile`
  hält sich an `IgnoreExisting` (Test
  `copying_one_file_keeps_what_the_destination_has`).
- **Ablauf:** erst ein `sync/copy` als Job mit `_group = <run-id>`, den
  Ausschlussregeln des Auftrags und `_config` {`Transfers` 4, `Checkers` 8,
  `Retries` 3, `LowLevelRetries` 10, `RetriesInterval` 10s, `TPSLimit` 8
  sobald OneDrive beteiligt ist}. Danach die gescheiterten Dateien noch
  einmal (siehe unten), dann jede umbenannte Datei mit `copyfile` und dem
  Namen aus der Vorschau.
- **Wiederholen:** `Retries` wirkt bei rclone nur auf der Kommandozeile,
  nicht bei `sync/copy` über rc. Deshalb versucht `copy::run` jede
  gescheiterte Datei bis zu zweimal mit `copyfile` (gleiches
  `IgnoreExisting`, `Options::retry_wait` 10 s Pause davor). Erst was dann
  noch fehlt, steht im Bericht. Anlass: ein HTTP/2-GOAWAY der Nextcloud
  mitten im Hochladen beim ersten echten Umzug (#39). Tests
  `a_file_that_failed_once_is_tried_again`,
  `a_file_that_keeps_failing_is_reported` in `tests/resume.rs`.
- **Fortschritt:** `core/stats {group}` jede Sekunde, als Event
  `copy://progress` (`copy::Progress`: Phase, Bytes, Dateien, Tempo,
  Restzeit, Fehler). Bewegt sich 30 s nichts, ist `slow` gesetzt; die
  Oberfläche sagt dann, dass es gerade langsam geht und von selbst
  weitergeht. Drosselung (429) schreibt rclone nur im Debug-Log, daher
  keine genaue Wartezeit.
- **Fehler je Datei:** aus den `ERROR :`-Zeilen des rclone-Logs
  (`Rclone::take_errors`, geschwärzt; Folgezeilen ohne Zeitstempel, z. B.
  eine HTML-Fehlerseite, gehören zur Zeile davor). `parse_failure` macht
  daraus Pfad und Grund ohne HTML. `core/transferred` taugt dafür nicht:
  rclone behält nur die letzten 100.
- **Pause:** `job/stopgroup`; `copy://end` meldet `paused`. **Weitermachen**
  startet denselben Lauf neu, `IgnoreExisting` überspringt Fertiges.
- **Netz weg:** Scheitert ein Job und antwortet eine Seite nicht
  (`operations/about`), wartet der Lauf (30 s, verdoppelt bis 5 min,
  Phase `waiting` mit Sekunden bis zum nächsten Versuch) und startet neu.
- **Ruhezustand:** Solange ein Lauf kopiert, läuft
  `/usr/bin/caffeinate -i -w <PID von Umzug>`; es endet mit dem Lauf oder
  spätestens mit der App.
- **Befehle:** `copy_start(run)` (`busy`, wenn ein anderer Lauf kopiert),
  `copy_pause`, `copy_status` (für ein neu geöffnetes Fenster). Am Ende
  liegen die Fehler in `runs/<id>/copied.json`, danach werden erneuerte
  Tokens in den Schlüsselbund geschrieben.
- **Bandbreite:** `_config.BwLimit` wirkt bei rclone nicht je Aufruf; Tests
  bremsen mit `core/bwlimit` (global für den Prozess). Für #18 zu beachten.

## Fortsetzen

Ein Lauf geht dort weiter, wo er stand, nach Pause, Absturz, Neustart oder
Ruhezustand. `run::go` führt Kopieren und Prüfen aus und hält das Journal
in `runs/<id>/` aktuell:

| Datei | Inhalt |
|---|---|
| `plan.json` | Quelle und Ziel |
| `preview.json`, `decisions.json`, `job.json` | Vorschau, Wahl, Auftrag |
| `state.json` | `stage` (`confirmed`, `copying`, `verifying`, `paused`, `done`), Zeiten, bisher kopierte Bytes und Dateien |
| `copied.json` | Ende des Kopierens mit den Fehlern je Datei |
| `results.jsonl` | jede gelesene Prüfsumme sofort als eine Zeile (Seite, Pfad, Größe, Datum, Art) |
| `verified.json` | Ergebnis der Prüfung |
| `bericht.md`, `bericht.csv` | Bericht des letzten Endes (siehe Bericht) |

- `preview_confirm` beginnt den Lauf neu (`Runs::confirm`: `copied.json`,
  `verified.json`, `results.jsonl` weg, `stage` `confirmed`).
- `copy_start` ruft `run::go`: Fehlt `copied.json`, wird kopiert
  (`IgnoreExisting` überspringt Fertiges), sonst gleich geprüft.
  `state.json` hält höchstens jede Sekunde die Bytes ganz kopierter
  Dateien (`Progress::done_bytes`: `bytes` aus `core/stats` ohne die von
  `transferring`). Damit rechnet die Anzeige nach einem Neustart weiter
  (`core/stats-reset` zu Beginn). Eine angebrochene Datei beginnt beim
  Fortsetzen von vorn und zählt darum erst, wenn sie fertig ist; so zählt
  nach mehreren Unterbrechungen nichts doppelt.
- Die Prüfung nimmt Prüfsummen aus `results.jsonl` (`verify::Checkpoint`,
  Schlüssel Seite + Pfad in NFC + Größe + Datum + Art) und liest nur den
  Rest. Eine angebrochene letzte Zeile wird übergangen. Am Ende wird die
  Datei gelöscht.
- **rclone stürzt ab:** `Rclone::alive` merkt es; ein Lauf endet dann mit
  `CopyError`/`VerifyError::Interrupted`, auch wenn rclone erst im Lauf
  wegfiel (dann wäre die Fehlerliste unvollständig). `RcloneState::get`
  startet rclone neu (`Rclone::start_again`: dieselben Dateien, derselbe
  Redactor; der tote Prozess entfernt den neuen Socket nicht mehr).
  `Accounts::ensure_active` gibt die Konten dem neuen Prozess (Merker je
  PID). Der Kopier-Thread macht bis zu 3-mal von selbst weiter, danach
  meldet `copy://end` den Fehler `interrupted`.
- **Beim Start** fragt die Oberfläche `run_last`: der neueste Lauf, der
  schon gestartet war (jede Stufe außer `confirmed`), mit Plan, bisher
  kopierten Bytes und, wenn fertig, der Zahl der Probleme (aus
  `verified.json`, sonst `copied.json`). `LastMoveCard` bietet bei einem
  unterbrochenen oder pausierten Lauf „Weitermachen“ (öffnet Schritt 4,
  der den Lauf startet) oder „Später“, bei einem fertigen „Bericht
  ansehen“ (öffnet Schritt 5 für diesen Lauf) oder „Neuen Umzug
  beginnen“. Beides blendet die Karte bis zum nächsten Start aus.
- **Ruhezustand:** kein eigener Code. `caffeinate` verhindert das
  Einschlafen bei Untätigkeit; klappt der Deckel zu, scheitern die
  Übertragungen, und das Warten aufs Netz greift.
- **Reste:** Ein Ordner auf dem Mac als Ziel bekommt zuerst
  `name.<crc>.partial`; der Name ist stabil, beim Fortsetzen wird dieselbe
  Datei fertig geschrieben und umbenannt. Umzug löscht keine Reste.
- Test: `tests/resume.rs` (rclone per `kill -9` mitten im Kopieren beenden,
  App neu aufbauen, fortsetzen: nichts doppelt, kein `.partial`, Quelle
  unverändert; Prüfung pausieren und nur den Rest lesen).

## Prüfen

`src-tauri/src/verify.rs` läuft im selben Hintergrund-Thread direkt nach
einem fertigen Kopieren (Phase `verifying` in `copy://progress`), nur
lesend: `operations/list`, `operations/fsinfo`, `operations/hashsum`. Die
Stufe steht in `decisions.json` (`verify`, Standard `thorough`).

- **Schnell:** Größe und Datum (höchstens 1 s Unterschied) aus den Listen.
- **Gründlich:** Größe und Prüfsumme. `hash_plan` wählt die Art: eine, die
  beide Seiten kennen (`sha1` vor `md5`), sonst die der Quelle, und das Ziel
  wird gelesen (OneDrive → Nextcloud: QuickXorHash). Ein Ordner auf dem Mac
  kennt jede Art (rclone rechnet sie beim Lesen der lokalen Datei). Fehlt
  einer Datei die Prüfsumme in der Liste (Nextcloud hat sie nicht immer),
  wird nur diese Datei gelesen.
- **Byte für Byte:** beide Seiten werden ganz gelesen und per MD5
  verglichen. Statt `check download=true`, weil so auch umbenannte Dateien
  ihr Gegenstück finden.
- **Lesen:** `hashsum download=true` Ordner für Ordner, je Aufruf höchstens
  400 Namen als Filterregeln (`+ /name`, dann `- **`), damit nur Dateien
  des Laufs gelesen werden, nie der Rest des Ziels.
- **Ergebnis je Datei** (`verify::Checked`): gleich, anders, fehlt,
  übersprungen (mit Grund aus der Vorschau), fehlgeschlagen (mit Grund aus
  `copied.json`). Namen werden in NFC verglichen. Alles liegt in
  `runs/<id>/verified.json`, die Zahlen kommen mit `copy://end`
  (`verified`).
- **Pause** während der Prüfung: `copy://end` mit `paused`;
  „Weitermachen“ prüft weiter und liest nur, was noch fehlt (siehe
  Fortsetzen).

## Bericht

`src-tauri/src/report.rs` baut den Bericht nur aus dem Journal, nie aus
rclone, und lässt sich daher jederzeit neu bauen:

- **Kategorien** (`report::Status`, zugleich die Schlüssel in der CSV):
  `failed`, `differs`, `missing`, `skipped`, `unchecked`, `copied`,
  `existing`. „War schon da“ kommt aus `preview.json` (`done`, die Pfade
  gleicher Dateien), alles andere aus `verified.json`. Fehlt die Prüfung,
  nennt der Bericht, was er kennt (übersprungen, fehlgeschlagen, schon da),
  und zählt den Rest als `unchecked`.
- **Grund und was zu tun ist:** `kind` ordnet den Fehlertext von rclone
  einer `Kind` zu (413, 507 oder Quota, 423, 401/403, Verbindung kurz
  abgebrochen wie GOAWAY, Reset, Broken Pipe, EOF, nicht erreichbar, sonst
  unbekannt). `cause` und `advice` geben dazu den Grund in Alltagssprache
  und den Rat (`Texts::failures`). App und Markdown zeigen nur diese; der
  rohe Text (redigiert) steht als `Line::detail` nur in der CSV-Spalte
  `fehlertext`, für Helfende (#40). Jede Gruppe der Vorschau hat ihren
  Grund und Hinweis.
- **Texte** de/en in Rust (`menu::Lang`), weil der Bericht auch ohne Fenster
  entsteht. `copy_start` bekommt dafür `lang`.
- **Markdown:** Von, Nach, Zeitraum (Ortszeit über `libc::localtime_r`),
  Prüfstufe, Zahlen, dann jede Datei außer denen, die schon da waren
  (die zählt nur die Zusammenfassung, die CSV listet sie): Probleme zuerst,
  dann Übersprungenes, nicht Geprüftes und Kopiertes. Ohne Obergrenze.
  Pfade in Backticks, lang genug für Backticks im Namen.
- **CSV:** Spalten `quelle,ziel,groesse_bytes,geaendert,status,grund,
  was_tun,geprueft_mit,fehlertext`. BOM, Komma, CRLF, RFC-4180-Anführungszeichen, Datum ISO 8601
  UTC. Felder mit `=`, `+`, `-`, `@`, Tab oder CR am Anfang bekommen ein
  `'` davor (keine Formeln in Tabellen).
- **Geheimnisse:** Gründe gehen beim Bauen und jeder Text beim Schreiben
  noch einmal durch den Redactor (Test
  `sorts_each_file_from_the_journal`).
- **Wann:** am Ende jedes Laufs, der nicht pausiert wurde, auch wenn die
  Prüfung scheiterte, nach `runs/<id>/bericht.*`. `report_view(run, lang)`
  liefert der Oberfläche die Zahlen und je Kategorie 200 Einträge;
  `report_save(run, path, replace, lang)` schreibt `.md` und die `.csv`
  daneben. Eine vorhandene CSV ersetzt es nur mit `replace` (sonst
  `csvExists`, die Oberfläche fragt), weil der Sichern-Dialog nur nach der
  `.md` fragt.
- **Im Ziel:** Ist der Lauf fertig (nicht pausiert, kein Fehler), legt
  `report::put_in_dest` beide Dateien als `Umzug-Bericht <Datum> <HH-MM>`
  (Ortszeit des Endes, ohne `:`) in den Zielordner des Laufs. Dafür ein
  vorläufiges lokales Konto `umzug_report` auf `runs/<id>/`, als Quelle
  markiert, dann `operations/copyfile` mit `IgnoreExisting`, danach
  `config/delete`. Keine Erweiterung der Allowlist (Test
  `the_report_goes_to_the_destination_like_a_file`). Scheitert es, meldet
  `copy://end` `reportInDestFailed`, der Lauf gilt trotzdem als fertig.

## Teilen und Beenden

- **Bericht weitergeben** (`share.rs`, nur macOS): `report_share(run, lang,
  anchor)` schreibt den Bericht als `Umzug-Bericht <Datum> <HH-MM>.md` und
  `.csv` nach `runs/<id>/teilen/` und zeigt einen
  `NSSharingServicePicker` mit beiden Dateien, unter dem Knopf (`anchor` in
  CSS-Pixeln; der `WKWebView` aus `with_webview` ist gespiegelt, also
  passen sie direkt). `objc2`, `objc2-foundation` und `objc2-app-kit` sind
  dafür direkte Abhängigkeiten, schon im Baum durch Tauri. Der Picker wird
  bis zum nächsten gehalten (AppKit hält ihn nicht selbst).
- **Beenden während des Kopierens:** ⌘Q und „Beenden“ im Menü sind ein
  eigener Menüpunkt (`menu::QUIT_ID`), denn der vorgegebene beendet sofort,
  ohne `ExitRequested`. Solange `CopyState` einen Lauf hat, schickt er
  `app://quit-requested` ans Hauptfenster (ebenso `RunEvent::ExitRequested`
  für andere Wege); die rote Taste hält `onCloseRequested` an. Beides fragt
  (`quit.svelte.ts`). „Pausieren und beenden“: `copy_pause`, bis 5 s auf
  `copy://end` warten, dann `app_quit` (setzt `QuitAllowed`, `app.exit(0)`).
  Der Updater fragt ebenso (`updater.busy`) und pausiert vor dem Neustart.

## Zugangsdaten

Passwörter und Tokens liegen nur im Schlüsselbund (Regel 6 in `CLAUDE.md`).

- **Speichern** (`src-tauri/src/secrets.rs`): ein generisches Passwort pro
  Konto, Dienst `com.martin-gude.umzug.account`, Account = Kontoname
  (`umzug_<id>`), Inhalt ein JSON-Objekt mit den geheimen Feldern
  (OneDrive `token`, Nextcloud `pass`). Nicht über iCloud synchronisiert.
  Werte stecken in `Secret`, das in `Debug` und `Display` nur `***` zeigt;
  `expose()` nur dort, wo der Wert zu rclone muss.
- **Konten** (`src-tauri/src/accounts.rs`): `accounts.json` im
  App-Datenordner enthält nur, was nicht geheim ist (Art, Name, Server,
  Anmeldename, Laufwerk). Welche Felder geheim sind, legt `Kind::secret_keys`
  fest; `Accounts::add` lehnt ein geheimes Feld in `params` ab.
- **Ordner auf dem Mac** (`Accounts::add_folder`): ein `local`-Konto ohne
  Geheimnis. Der Ordner steht als echter Pfad (Links aufgelöst) in
  `params.path`, geht aber nicht als Option an rclone, sondern in den
  fs-String (`Accounts::fs`). Abgelehnt werden `/` und der App-Datenordner;
  derselbe Ordner wird nicht doppelt angelegt. Die Oberfläche bekommt nur
  `Place` (`lib.rs`): Name, Art, Pfad, ob der Ordner noch da ist; Fehler
  als Text-Schlüssel (`places.error.*`).
- **Zu rclone:** `Accounts::activate` liest den Schlüsselbund und legt das
  Konto mit `config/create` im Speicher von rclone an, über den Socket
  (`obscure`, `nonInteractive`). Nie als Datei, Argument oder Umgebung.
- **Erneuerte Tokens:** `Accounts::sync_tokens` vergleicht rclones Token
  (`config/get`) mit dem Schlüsselbund und schreibt nur Änderungen: alle
  10 Minuten (`lib.rs`), beim Beenden und nach jedem Job (ab #11/#12).
- **Schwärzen** (`src-tauri/src/rclone/redact.rs`): Jedes Geheimnis, das
  zu rclone geht, auch in rclones obskurierter Form, wird registriert und
  in rclones stderr und in jedem Fehlertext durch `***` ersetzt; dazu
  Muster wie `access_token`, `pass=`, `Bearer`.
- **Test:** `tests/secrets_leak.rs` legt Testkonten unter dem Dienst
  `com.martin-gude.umzug.test` an (werden am Ende gelöscht, auch wenn der
  Test scheitert) und sucht die erfundenen Geheimnisse in rclones
  Argumenten, Umgebung, Ausgabe, Fehlern und allen Dateien. Nie echte
  Zugangsdaten in Tests.
- **Dev-Build:** ad hoc signiert. Für Einträge, die eine frühere Version
  angelegt hat, fragt macOS nach jedem Neubau einmal nach dem Zugriff
  (Grund in [build.md](build.md#signatur)). Mit dem Zertifikat „Apple
  Development“ fragt es nicht mehr.

