# Muster

Desktop-App (Tauri 2 + Svelte 5 + Rust). Fokus macOS (Apple Silicon);
Windows und Linux sind vorgesehen.

<!-- Nach dem Einrichten: hier in zwei, drei Sätzen sagen, was die App tut
     und was ausdrücklich nicht Teil der App ist. -->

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
  danach `scripts/make-notices.sh`
- App zum Testen immer mit `scripts/dev.sh` starten (heißt dann „Muster (dev)“).
  Den Dev-Build über seinen Pfad (`target/debug/muster`) beenden, nie über den
  Namen: `pgrep -x muster` trifft auch die installierte App.
- Während `scripts/release.sh` läuft, keine Prozesslisten mit Umgebung oder
  vollen Argumenten (`pgrep -fl`, `ps eww`): Sie zeigen den Update-Schlüssel.
  Fortschritt nur über das Log.
- Notarisierung nicht vorschlagen: kein bezahltes Apple-Developer-Programm.
  Signiert wird mit dem kostenlosen „Apple Development“-Zertifikat.

## Arbeitsweise

Verbindlich für jede Änderung in diesem Projekt:

@docs/workflow.md
