# Ticket-Prozess, Plan-Modus & Commit/Push-Workflow

So wird in diesem Projekt gearbeitet. Eingebunden über `CLAUDE.md`.

Ablauf: **Ticket → Plan-Modus → Freigabe → Umsetzung → Commit/Push → Deploy**

---

## 1. Kein Code ohne Ticket (Issue-first)

Jede Arbeit beginnt mit einem GitHub-Issue — **bevor** die erste Zeile Code
geschrieben wird.

1. Prüfen, ob es schon ein Ticket gibt:
   ```sh
   gh issue list
   git log --oneline -20
   ```
2. Falls nicht: anlegen, formuliert als User Story:
   ```sh
   gh issue create \
     --title "Kurzer, konkreter Titel" \
     --body "Als <Rolle> möchte ich <Ziel>, damit <Nutzen>.

   ## Akzeptanzkriterien
   - [ ] …
   - [ ] …"
   ```
3. Die Issue-Nummer (`#N`) ist ab jetzt der Anker für jeden Commit dieser
   Arbeit.

Ein Ticket = ein Anliegen. Taucht unterwegs etwas Neues auf, bekommt es ein
eigenes Ticket, statt das laufende aufzublähen.

Reine Fragen und Analysen ohne Änderung brauchen weder Ticket noch Plan.
Ergibt sich daraus etwas zu tun, wird es ein Ticket.

---

## 2. Plan-Modus: erst planen, dann bauen

Vor der Umsetzung wird im **Plan-Modus** von Claude Code geplant. Dort
kann Claude nur lesen, nichts ändern. Erst nach meiner Freigabe wird
gebaut.

### Einstieg

- **Shift+Tab** (ggf. mehrmals), bis „plan mode“ angezeigt wird, oder
- Claude wechselt selbst hinein (`EnterPlanMode`), sobald eine Aufgabe
  ein Ticket braucht, oder
- Session direkt im Plan-Modus starten: `claude --permission-mode plan`.

### Im Plan-Modus erlaubt

- Code, Doku, Git-Historie, Issues und externe Systeme **lesen**
- Ticket suchen oder anlegen (`gh issue list`, `gh issue create`)

**Nicht** erlaubt: Dateien ändern, committen, pushen, deployen.

### Inhalt des Plans

1. **Aufgabe** — in eigenen Worten, was ich möchte
2. **Ticket** — Nummer, Titel, User Story, Akzeptanzkriterien
3. **Änderungen** — betroffene Dateien/Komponenten und was sich ändert
4. **Vorgehen** — Reihenfolge der Schritte, geplante Commits
5. **Test** — wie geprüft wird, dass es funktioniert
6. **Doku** — welche Dateien in `docs/` mitgezogen werden
7. **Deploy** — ob danach etwas auszuliefern ist
8. **Offene Fragen** — was ich entscheiden muss

### Freigabe

- Claude legt den Plan per **`ExitPlanMode`** vor.
- **Freigegeben** → Plan-Modus endet, Umsetzung beginnt.
- **Abgelehnt oder ergänzt** → Claude bleibt im Plan-Modus, überarbeitet
  und legt erneut vor.
- Größere Pläne (mehrere Tickets oder Tage) zusätzlich unter
  `docs/plaene/<thema>.md` ablegen und im Ticket verlinken.

Die Plan-Freigabe ist **keine** Zustimmung zum Deploy — dafür wird
separat gefragt (Abschnitt 7).

### Abweichungen während der Umsetzung

- Umgesetzt wird, was freigegeben ist.
- Wesentliche Abweichung (anderer Ansatz, mehr Umfang, weitere
  Komponenten) → anhalten, zurück in den Plan-Modus, neu vorlegen.
- Kleine Korrekturen innerhalb des Tickets (Tippfehler, vergessener
  Import) brauchen keinen neuen Plan.

---

## 3. Commit-Format

```
[#N] type(scope): Zusammenfassung im Imperativ, klein, ohne Punkt

Optionaler Body: warum, nicht was. Was der Diff nicht selbst erzählt.

Closes #N
```

- **Jeder** Commit nennt sein Ticket im Betreff: `[#N]`.
- **Nur der Commit, der das Ticket abschließt**, endet mit `Closes #N`.
  Zwischenschritte lassen das weg — GitHub schließt das Issue sonst zu früh.
- Mehrere Commits pro Ticket sind normal und erwünscht (kleine, in sich
  stimmige Schritte).

### Types (Conventional Commits)

| type       | wofür                                                   |
|------------|---------------------------------------------------------|
| `feat`     | neue Funktion                                           |
| `fix`      | Fehlerbehebung                                          |
| `docs`     | nur Dokumentation                                       |
| `refactor` | Umbau ohne Verhaltensänderung                           |
| `style`    | Formatierung, kein Logik-Effekt                         |
| `perf`     | Performance                                             |
| `test`     | Tests                                                   |
| `chore`    | Build, Abhängigkeiten, Tooling, Housekeeping            |
| `ci`       | CI/CD-Konfiguration                                     |

`scope` ist der betroffene Bereich (`security`, `editor`, `deps`, …) — frei,
aber innerhalb eines Projekts einheitlich.

### Beispiele

```
[#89] feat(security): add a Content-Security-Policy
[#89] fix(security): loosen CSP to match what WordPress actually does

Closes #89
```

---

## 4. Doku im selben Commit

Ändert sich etwas, das in `docs/` beschrieben ist (Konfiguration,
Deploy-Schritt, externer Dienst, Plugin, Sicherheitseinstellung), wird die
passende Doku **im selben Commit** angepasst — spätestens im direkt
folgenden. Veraltete Doku ist ein Bug, keine spätere Aufgabe.

---

## 5. Branching: direkt auf `main`

- Standard: **direkt auf `main` committen.**
- Branch nur, wenn es wirklich nicht anders geht (z. B. ein Experiment, das
  `main` kaputt machen würde). Parallele Sessions machen herumliegende
  Branches zur Last.
- Ein unvermeidbarer Branch wird gelöscht, **lokal und auf `origin`**,
  sobald er gelandet ist:
  ```sh
  git branch -d <branch>
  git push origin --delete <branch>
  ```
- Lineare Historie: **rebase, keine Merge-Commits.**

---

## 6. Commit → Push

`origin/main` bewegt sich zwischen zwei Arbeitsschritten (andere Sessions,
andere Rechner). Deshalb vor **jedem** Push holen und rebasen:

```sh
git status                       # sauber? nur gewollte Änderungen?
git add <dateien>                # gezielt, kein blindes `git add -A`
git commit                       # Format siehe Abschnitt 3

git fetch origin
git rebase origin/main           # Konflikte lösen, `git rebase --continue`
git push origin main
```

Nie committen: Secrets, `.env`, lokale Zugangsdaten, Build-Artefakte, die
gitignored sein sollten.

Wenn ich „commit push“ bzw. „commit push merge“ sage, heißt das: ohne
Rückfrage durchziehen — fetch, rebase, push, ggf. Branch aufräumen.

---

## 7. Deploy (falls vorhanden)

- Deploy-Workflows laufen **nur manuell** (`workflow_dispatch`), kein
  automatischer Trigger auf Push — Actions-Minuten kosten Geld.
  ```sh
  gh workflow run deploy.yml
  ```
- Deploy **nur nach ausdrücklicher Zustimmung** — die Plan-Freigabe zählt
  nicht dazu.
- Am Ende einer Arbeitssequenz (nicht pro Ticket) einmal anbieten, zu
  deployen, wenn ein Commit den auslieferbaren Teil berührt hat.
- CI-Jobs schlank halten, `timeout-minutes` setzen, keine Polling-Schleifen.

---

## 8. In alle Apps

Die Apps stammen aus der Vorlage `ma6/tauri-mac-template`. Was nichts mit
der Fachlogik einer App zu tun hat (Fenster, Menü, Styles, Skripte, Update,
diese Regeln), gehört in alle. Die Vorlage ist die Drehscheibe, nie direkt
von App zu App:

```
App → Vorlage → alle anderen Apps
```

- **Auslöser:** Ich sage „in alle Apps“. Sonst fragt Claude am Ende eines
  Tickets einmal nach, wenn die Änderung dafür infrage kommt.
- **Ablauf:** Erst hier fertigstellen und committen. Dann im Ordner der
  Vorlage (neben den Apps) `scripts/vorlage.sh nehmen <app> <commit>`,
  prüfen, committen, pushen. Dann je App `scripts/vorlage.sh geben <app>`,
  prüfen, `scripts/vorlage.sh erledigt <app> <commit>`, committen, pushen.
- **Fertig ist es erst, wenn jede App es hat:** `scripts/vorlage.sh status`
  nennt dann für keine App mehr etwas. In der Vorlage liegen lassen zählt
  nicht.
- **Je Repo ein Ticket** und die üblichen Tests. Der Commit in der App nennt
  im Body `Vorlage: ma6/tauri-mac-template@<commit>`.
- `.vorlage` nennt den Stand, bis zu dem die App abgeglichen ist;
  `scripts/vorlage.sh status` zeigt, was fehlt. Bewusst Ausgelassenes wird
  auch abgehakt, mit Grund im Commit.
- Ein Repo mit fremden offenen Änderungen wird ausgelassen und gemeldet.

---

## Kurzfassung

1. `gh issue list` → Ticket da? Sonst `gh issue create` (User Story).
2. Plan-Modus (Shift+Tab): nur lesen, Plan nach Vorlage, Freigabe per
   `ExitPlanMode` abwarten.
3. Nur Freigegebenes umsetzen; bei wesentlicher Abweichung zurück in den
   Plan-Modus.
4. Arbeiten auf `main`, kleine Commits: `[#N] type(scope): …`
5. Doku im selben Commit mitziehen.
6. Letzter Commit des Tickets: Body endet mit `Closes #N`.
7. `git fetch` → `git rebase origin/main` → `git push origin main`.
8. Branch (falls nötig) danach lokal + remote löschen.
9. Am Ende der Sequenz: Deploy einmal anbieten, nur nach Zustimmung.
10. Betrifft es alle Apps: über die Vorlage weitergeben (Abschnitt 8).
