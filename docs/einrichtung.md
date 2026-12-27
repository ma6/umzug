# Einrichtung aus der Vorlage

Einmalig, nachdem ein neues Repo aus `ma6/tauri-mac-template` entstanden ist.
Was erledigt ist, abhaken; danach darf die Datei bleiben (sie erklärt, woher
die Struktur kommt).

## 1. Umbenennen

```sh
scripts/init.sh "<Name>" [<slug>] ["<Beschreibung, englisch, ein Satz>"]
npm install
```

Das Skript ersetzt den Platzhalternamen der Vorlage in allen Dateien (Name, Slug,
Rust-Crate, Kennung `com.martin-gude.<slug>`, Repo `ma6/<slug>`, Cask,
Schlüsselbund-Einträge `<slug>-updater-key`/`-password`,
`<SLUG>_SIGNING_IDENTITY`), gibt der App einen eigenen Dev-Port (damit
zwei Apps gleichzeitig in `tauri dev` laufen können), benennt Dateien um, setzt `README.app.md` als
`README.md` ein, merkt sich in `.vorlage` den Stand der Vorlage
(`docs/workflow.md`, Abschnitt 8) und löscht sich selbst.

**Die Kennung (`identifier`) vor dem ersten Release festlegen:** Sie
bestimmt, wo Einstellungen und Daten liegen. Später ändern heißt Ordner
umziehen (Migration beim Start).

## 2. Prüfen

```sh
npm test && npm run check
(cd src-tauri && cargo test && cargo clippy --all-targets)
scripts/check-licenses.sh
scripts/make-notices.sh
scripts/dev.sh            # startet als „<Name> (dev)“
```

Dann committen (`chore: set up from template`) und pushen.

## 3. Inhalt

- [x] `CLAUDE.md`: zwei, drei Sätze, was die App tut und was nicht
- [x] `README.md`: Beschreibung, Requirements, Privacy an die App anpassen
- [x] Texte in `src/lib/i18n/de.json` und `en.json`: `about.tagline`,
      `home.*`; Glossar in `docs/sprache.md` erweitern
- [x] Icon: `src-tauri/icons/source/<slug>.svg` (mit macOS-Rand) und
      `<slug>-full.svg` (randlos) gestalten, dann `scripts/make-icons.sh`
- [x] `docs/plaene/`: erster Plan, erste Tickets mit `prio-a/b/c`

## 4. GitHub

```sh
gh label create prio-a --color B60205 --description "zuerst"
gh label create prio-b --color FBCA04 --description "danach"
gh label create prio-c --color 0E8A16 --description "irgendwann"
gh label create später --color C5DEF5 --description "bewusst zurückgestellt"
```

- [x] Repo-Einstellungen: Wiki und Projects aus, Pull Requests aus,
      Issues nur für Collaborators (siehe `CONTRIBUTING.md`)
- [x] Security → Private vulnerability reporting an (siehe `SECURITY.md`)
- [x] Vor dem ersten Release: Repo öffentlich, sonst können installierte
      Apps `latest.json` nicht laden und Homebrew die `.dmg` nicht

## 5. Signatur und Updates (vor dem ersten Release)

Ausführlich in [build.md](build.md):

- [x] Zertifikat „Apple Development“ im Schlüsselbund (kostenlos, eine
      Apple-ID reicht; vorhandenes aus anderen Apps kann bleiben)
- [x] Update-Schlüssel erzeugen und in den Schlüsselbund legen (jede Zeile
      einzeln, fragt nach dem Passwort):
      ```sh
      npm run tauri signer generate -- -w ~/.tauri/<slug>.key
      security add-generic-password -U -a "$USER" -s <slug>-updater-key -w "$(cat ~/.tauri/<slug>.key)"
      security add-generic-password -U -a "$USER" -s <slug>-updater-password -w
      ```
- [x] Inhalt von `~/.tauri/<slug>.key.pub` in `tauri.conf.json` unter
      `plugins.updater.pubkey` statt `REPLACE_WITH_UPDATER_PUBKEY`
- [x] Schlüssel und Passwort im Passwortmanager sichern, dann
      `~/.tauri/<slug>.key` löschen
- [x] Homebrew: Der Cask landet beim ersten Release in `ma6/homebrew-tap`
      (`scripts/update-cask.sh`); `zap`-Pfade im Template prüfen
