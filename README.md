# tauri-mac-template

Vorlage für Mac-Apps mit Tauri 2, Svelte 5 und Rust: alles, was sich bei
[Wortlaut](https://github.com/ma6/wortlaut) bewährt hat, ohne dessen
Fachlogik. Der Platzhaltername der App ist **Muster**; `scripts/init.sh`
ersetzt ihn.

## Neues Projekt anlegen

Diesen Prompt in Claude Code einfügen (Arbeitsordner egal) und die drei
Angaben oben ausfüllen:

```text
Lege ein neues Mac-App-Projekt aus meiner Vorlage ma6/tauri-mac-template an.

Name: <Name der App>
Slug: <slug, klein mit Bindestrichen; leer = Name klein>
Beschreibung (englisch, ein Satz): <…>
Was die App tun soll (und was nicht): <ein paar Sätze>

Vorgehen:
1. In /Users/martin/Documents/GitHub ein privates Repo aus der Vorlage anlegen
   und klonen: gh repo create ma6/<slug> --private --template ma6/tauri-mac-template --clone
2. Im neuen Ordner scripts/init.sh "<Name>" <slug> "<Beschreibung>" ausführen,
   dann npm install.
3. Prüfen wie in docs/einrichtung.md, Abschnitt 2: npm test, npm run check,
   cargo test und cargo clippy in src-tauri, scripts/check-licenses.sh,
   scripts/make-notices.sh. Die App einmal mit scripts/dev.sh starten und
   wieder beenden (über den Pfad target/debug/<slug>, nicht über den Namen).
4. CLAUDE.md und README.md mit meiner Beschreibung füllen, about.tagline und
   home.* in de.json/en.json anpassen (Regeln in docs/sprache.md).
5. Labels prio-a, prio-b, prio-c und später anlegen (Befehle in
   docs/einrichtung.md, Abschnitt 4) und die Repo-Einstellungen von dort
   setzen, soweit gh das kann.
6. Alles als "chore: set up from template" committen und auf main pushen.
7. Aus "Was die App tun soll" einen ersten Plan unter docs/plaene/ und die
   ersten Tickets als User Stories mit prio-Labels vorschlagen: erst im
   Plan-Modus vorlegen, nichts davon bauen.

Schritt 5 aus docs/einrichtung.md (Zertifikat, Update-Schlüssel) mache ich
selbst; sag mir am Ende, was davon noch offen ist.
```

## Was drin ist

- **App-Gerüst:** Hauptfenster mit Seitenleiste auf macOS-Vibrancy und
  Overlay-Titelleiste, Einstellungsfenster im Stil der Systemeinstellungen
  (Darstellung, Updates), Fenster „Über“ mit Version, Links, Lizenz und
  Drittlizenzen, natives Menü auf Deutsch und Englisch.
- **Hell/dunkel und Sprache:** folgt dem System oder der Wahl, ohne
  Aufblitzen beim Start (`static/theme-init.js`), Menü in derselben Sprache.
- **Design-Tokens:** semantische Variablen, macOS-Theme mit
  Systemakzentfarbe, Kontrast nach WCAG, `prefers-contrast` und
  `prefers-reduced-motion`.
- **Texte:** de/en mit Tests (gleiche Schlüssel, Auslassungspunkte, keine
  Ausrufezeichen), Schreibregeln und Glossar in `docs/sprache.md`.
- **Selbst-Update:** `tauri-plugin-updater` mit Hinweis in der Seitenleiste,
  Nachfrage vor dem Neustart, Fehlern nach Ursache, Tests.
- **Release:** `scripts/release.sh` prüft, baut, signiert mit „Apple
  Development“, erzeugt `latest.json`, veröffentlicht auf GitHub, prüft den
  Download und schreibt den Homebrew-Cask. Der Update-Schlüssel bleibt im
  Schlüsselbund und erscheint nie in Argumenten oder Umgebung.
- **Lizenzen:** `scripts/check-licenses.sh` (nur MIT-kompatibel),
  `scripts/make-notices.sh` für `THIRD_PARTY_NOTICES.md` im Bundle.
- **Arbeitsweise:** `CLAUDE.md` und `docs/workflow.md` (Ticket → Plan-Modus
  → Freigabe → Umsetzung → Commit/Push), `scripts/dev.sh` startet den
  Dev-Build als „Muster (dev)“.

Nach `scripts/init.sh` ersetzt `README.app.md` diese Datei als englische
README für Nutzende.

## Die Vorlage selbst pflegen

Lernt ein Projekt etwas, das alle betrifft (Skript, Regel, Fallstrick),
gehört es auch hierher. Ticket und Commit-Format wie in
[docs/workflow.md](docs/workflow.md). Vor dem Push:

```sh
npm install && npm test && npm run check
(cd src-tauri && cargo test && cargo clippy --all-targets)
scripts/check-licenses.sh
```
