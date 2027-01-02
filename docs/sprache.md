# Sprache und Texte

Alle Texte der App (Oberfläche, Menü, Fehlermeldungen, Dateien, die sie schreibt) folgen dem
[Writing-Guide von Dessau](https://dessau.ma6.me/libs/dessau/reference/writing.html).
Diese Datei fasst die Regeln für dieses Projekt zusammen und legt fest, was
Dessau dem Produkt überlässt (Ebene 3: Produkt-Stimme).

Die Texte liegen in [`src/lib/i18n/de.json`](../src/lib/i18n/de.json) und
[`src/lib/i18n/en.json`](../src/lib/i18n/en.json). Die Texte des nativen Menüs
stehen in [`src-tauri/src/menu.rs`](../src-tauri/src/menu.rs).

Die Projektdoku in `docs/` ist deutsch. Ausnahme ist die
[`README.md`](../README.md): Sie ist englisch, weil sie die einzige Info für
Nutzende ist. Sie nutzt die englischen Begriffe aus dem Glossar und
`en.json` genau so, wie sie in der App stehen.

## Produkt-Stimme (Festlegungen für dieses Projekt)

- **Anrede:** „Du“, kollegial. Auf Englisch knapp und direkt mit „you“.
  Die Anrede wird nie gemischt.
- **Ton:** ruhig und sachlich. Keine Ausrufezeichen, keine Alarmwörter,
  kein „leider“, keine Schuldzuweisung.
- **Sprachen:** Deutsch und Englisch. Jeder Text existiert in beiden
  Dateien, ein Test prüft das.
- **Englisch ist britisch:** -ise (recognise, minimise), colour, licence
  als Nomen, license als Verb. Das gilt für App, Menü, README und
  Release-Notizen. Ausnahme sind maschinenlesbare Kennungen in Dateiformaten.

## Regeln aus Dessau, kurz

1. Klar statt originell: ein Gedanke pro Satz, aktiv, konkret.
2. Nur so viel Text, wie die Entscheidung braucht.
3. Ein Begriff pro Konzept (siehe Glossar unten), keine Synonyme zur
   Abwechslung.
4. Beschreiben, was die Person tut oder erlebt, nicht was das System tut.
   „Deine Datei ist gespeichert“, nicht „Das System hat … persistiert“.
5. Sagen, was als Nächstes zu tun ist, besonders bei Fehlern und leeren
   Zuständen.
6. Keine Großbuchstaben als Gestaltungsmittel.
7. Geschlechtergerecht: neutrale Begriffe („Nutzende“, „wer eine Datei
   öffnet …“). Kein generisches Maskulinum.
   Gendersternchen nur als Notlösung. Englisch: singular „they“.

## Elemente

| Element | Regel | Beispiel |
|---|---|---|
| Button | Verb, das die Handlung nennt. Kein „OK“, „Ja“, „Bestätigen“. | „Datei speichern“ |
| Button mit Folgeschritt | endet mit „…“ | „Einstellungen …“, „Datei auswählen …“ |
| Auslassungspunkte | Deutsch: vor „…“ steht ein schmales geschütztes Leerzeichen (U+202F), nie ein normales: Abstand wie im Duden, aber kein Umbruch davor. Englisch: „…“ direkt am Wort, nur nach einem Doppelpunkt als Platzhalter mit Leerzeichen („Name: …“). Tests in `i18n.test.ts` und in `menu.rs` prüfen das. | „Öffnen …“ / „Open…“ |
| Großschreibung, Englisch | Title Case (Chicago, wie Apple) für Menüpunkte, Buttons, Einträge in Kontextmenüs, Fenstertitel und Titel eigener Dialoge: kleine Wörter (a, an, the, and, or, to, of, in, on, for, as, at, by, from, with) klein, außer am Anfang. Satzschreibung für Fragen und Sätze in Rückfragen, Überschriften im Inhalt, Beschriftungen, Optionen, Hinweise, Status und Fließtext. Zugängliche Namen folgen dem sichtbaren Text. | „Check Now“, „Show Third-Party Licences“ / „Colour scheme“, „Checking for updates…“ |
| Umbruch in Buttons | Beschriftungen brechen nie um (`white-space: nowrap` in `base.css`); wird es eng, bricht die Reihe der Buttons als Ganzes um | |
| Beschriftung | Nomen, keine Frage, nie nur Platzhalter | „Farbschema“ |
| Pflichtfeld | in Worten markieren: „(erforderlich)“ | |
| Hinweis | Regel oder Format vorher nennen, nicht die Beschriftung wiederholen | „„System“ folgt der Einstellung deines Betriebssystems.“ |
| Fehler | erst was nicht geht, dann was zu tun ist; sagen, ob Eingaben erhalten bleiben | „Umzug konnte nicht nach Updates suchen. Prüf deine Internetverbindung und versuch es noch einmal.“ |
| Laden | sagen, was passiert, und in der Live-Region ansagen (`announce()`) | „Suche nach Updates …“ |
| Leerer Zustand | Zweck erklären und erste Handlung anbieten | |
| Löschen | kein „Sind Sie sicher?“; Umfang und Folge nennen; Abbrechen sagt, was stattdessen passiert | „Eintrag löschen“ / „Eintrag behalten“ |
| Erfolg | bestätigen, was passiert ist und wo das Ergebnis liegt | „Gespeichert in Dokumente/Bericht.md“ |

## Zahlen, Zeiten, Größen

Immer über [`src/lib/format.ts`](../src/lib/format.ts), nie von Hand:

- Zahlen und Prozente mit den Trennzeichen der Sprache.
- Zwischen Zahl und Einheit steht ein schmales geschütztes Leerzeichen
  (U+202F). Nicht „aufräumen“.
- 24-Stunden-Zeit in beiden Sprachen.
- In Dateien, die Maschinen lesen, stehen maschinenlesbare Werte
  (ISO-Datum, Anteil als Bruch), nicht formatierte.

## Barrierefreiheit in Texten

- Linktext sagt, wohin der Link führt. Nie „hier klicken“.
- Der zugängliche Name enthält die sichtbare Beschriftung.
- Steuerelemente nur mit Symbol brauchen einen zugänglichen Namen.
- Jeder Status hat ein Wort, nie nur eine Farbe oder einen Punkt.
- Keine Verweise auf Positionen („der Kasten rechts“).
- Fachbegriffe beim ersten Auftreten erklären.

Zwei Tests in `src/lib/i18n/i18n.test.ts` halten das fest:

- **Keine Fachbegriffe:** rclone, Remote, Chunk, Token, WebDAV, OAuth, API,
  Job, Backend, JSON, sync/synchron kommen in keinem Text vor. Einzige
  Ausnahme sind `onedrive.intro.rclone`, `onedrive.browser.rclone` und
  `onedrive.error.denied` (siehe Glossar).
- **Fehler sagen, was zu tun ist:** Jeder Text unter `*.error.*` und
  `*Error.*` hat mindestens zwei Sätze.

## Beispieldaten

Erfundene Namen mit Umlauten und Sonderzeichen, etwa „Søren Kühn“ oder
„Łucja Wiśniewska“. Nie echte Personen, auch nicht in Tests, Screenshots oder
Commit-Nachrichten. Kein Lorem ipsum.

## Glossar

Ein Begriff pro Konzept. Neue Begriffe hier eintragen, bevor sie in der App
auftauchen.

| Deutsch | Englisch | Bedeutung |
|---|---|---|
| Umzug | Umzug | Name der App, in allen Sprachen gleich, wird nicht übersetzt |
| Einstellungen | Settings | eigenes Fenster, ⌘, |
| Datei (Menü) | File | Menü mit Fenster- und Dateibefehlen; heißt im heutigen macOS „Datei“, nicht mehr „Ablage“ |
| Darstellung | appearance | Bereich der Einstellungen (Farbschema, Sprache); Menü „Darstellung“ |
| Farbschema | colour scheme | System, Hell oder Dunkel |
| Sprache der Oberfläche | interface language | die Sprache der App selbst; Standard „System“ |
| Update | update | eine neue Version der App, die sie selbst lädt und installiert |
| Nach Updates suchen | check for updates | bei GitHub nach einer neuen Version fragen; beim Start oder mit „Jetzt suchen“ |
| Updates automatisch installieren | install updates automatically | im Hintergrund laden, beim Beenden installieren |
| Neuerungen | what’s new | die Release-Notes einer Version auf GitHub |
| Drittlizenzen | third-party licences | Lizenzen aller mitgelieferten Software, im Fenster „Über“ |
| Cloud-Speicher | cloud storage provider | ein Anbieter wie OneDrive, Nextcloud, Dropbox oder Google Drive |
| Konto | account | ein verbundenes Konto bei einem Anbieter; mehrere pro Anbieter möglich |
| Quelle | source | Konto und Ordner, aus dem kopiert wird; wird nur gelesen |
| Ziel | destination | Konto und Ordner, in den kopiert wird |
| Ordner auf deinem Mac | folder on your Mac | lokaler Ordner als Quelle oder Ziel |
| Adresse (Nextcloud) | address | so, wie man die Nextcloud im Browser aufruft; nie „URL“ oder „Server“ |
| Verbinden | connect | ein Konto zu Umzug hinzufügen, immer über die Anmeldung im Browser |
| Im Browser anmelden | sign in in your browser | Anmeldung bei der Nextcloud selbst; Umzug sieht das Passwort nie |
| Was wohin | what goes where | Schritt 2: Quelle („Von“) und Ziel („Nach“) wählen |
| Oberste Ebene | top level | der Anfang eines Speicherorts, ohne Unterordner; als Auswahl der Quelle „Alles“ |
| Aus OneDrive | from OneDrive | Name des neuen Zielordners, Standard; nummeriert, falls es ihn gibt |
| Vorschau | preview | Schritt 3: was kopiert wird, was schon da ist, was nicht geht; nichts startet ohne „Kopieren starten“ |
| Überspringen | skip | nicht kopieren; im Ziel bleibt alles, wie es ist |
| Ähnliche Zeichen | similar characters | Ersatz für Zeichen, die das Ziel nicht erlaubt, z. B. „：“ statt „:“ |
| Bei Microsoft anmelden | sign in with Microsoft | Anmeldung für OneDrive im Browser; Umzug bittet nur ums Lesen |
| rclone | rclone | nur rund um die Anmeldung bei einem Anbieter, weil dessen Zustimmungsdialog „rclone“ nennt: Erklärung davor, Erinnerung währenddessen, Fehler „abgelehnt“; sonst nie |
| Privates Microsoft-Konto | personal Microsoft account | Outlook.com, Hotmail, Live; nicht das Konto einer Firma, Schule oder Uni |
| Speicherort | location | ein Konto oder ein Ordner auf deinem Mac, zwischen denen Umzug kopiert; Liste „Deine Speicherorte“ |
| Entfernen (Speicherort) | remove | nimmt den Eintrag aus Umzug; der Ordner, das Konto und alle Dateien bleiben |
| Vorschau | preview | Übersicht vor dem Kopieren: Anzahl, Größe, Platz im Ziel, Probleme |
| Kopieren | copy | der eigentliche Lauf; nie „synchronisieren“ |
| Direkt in „<Name>“ | straight into “<name>” | Ziel ist die oberste Ebene eines Speicherorts, 1:1 auf derselben Ebene; nie „Root“ oder „oberste Ebene“ in der Oberfläche |
| Gründlich / Schnell / Byte für Byte | thorough / quick / byte for byte | Stufen der Prüfung nach dem Kopieren; „Gründlich“ ist empfohlen |
| Prüfsumme | checksum | Fingerabdruck einer Datei; gleiche Prüfsumme heißt gleicher Inhalt |
| Pausieren / Weitermachen | pause / continue copying | hält den Lauf an / setzt ihn fort; Fertiges wird nicht noch einmal übertragen |
| Prüfen | check | Vergleich jeder kopierten Datei mit der Quelle (Größe, Prüfsumme) |
| Prüfsumme | checksum | Fingerabdruck des Inhalts einer Datei |
| Bericht | report | Ergebnis eines Laufs: kopiert, übersprungen, fehlgeschlagen |
| Persönlicher Tresor | Personal Vault | der gesperrte Bereich in OneDrive; Umzug kann ihn nicht lesen, nie „Vault“ im deutschen Text |
| OneNote-Notizbuch | OneNote notebook | gibt OneDrive nicht als Datei heraus; Rat: in OneNote exportieren |
| Ordner, die jemand mit dir geteilt hat / Mitkopieren / Weglassen | folders someone shared with you / copy as well / leave out | geteilte Ordner, die die Person zu „Meine Dateien“ hinzugefügt hat; nie „Verknüpfung“ oder „Shortcut“ (Verknüpfung heißt bei Umzug der symbolische Link auf dem Mac) |
| Bericht weitergeben | share report | öffnet das Teilen-Menü von macOS mit dem Bericht, um jemanden um Hilfe zu bitten |
| Pausieren und beenden / Weiterkopieren | pause and quit / keep copying | die Knöpfe der Nachfrage, wenn man Umzug während des Kopierens beendet |
| Bericht sichern | save report | speichert den Bericht als Markdown und CSV an einem Ort, den die Person wählt |
| Kopiert und geprüft / War schon da / Übersprungen / Nicht kopiert / Im Ziel anders / Fehlt im Ziel / Nicht geprüft | copied and checked / already there / skipped / not copied / different in the destination / missing in the destination / not checked | die Kategorien im Bericht, Probleme zuerst |
| Fortsetzen | resume | einen unterbrochenen Lauf weiterführen, ohne Kopiertes erneut zu übertragen |
| unterbrochen | interrupted | ein Umzug, der vor dem Ende stehen blieb, ohne dass die Person pausiert hat: Umzug beendet oder abgestürzt, Mac neu gestartet; beim nächsten Start „Weitermachen“ anbieten, nie „abgebrochen“ oder „Absturz“ |
