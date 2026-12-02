# Munz Tools: Ökosystem

Verbindliche Regeln für alle Munz Tools. Stand: 02.12.2026 (DCO statt CLA, Design Konsole). Gilt für jedes bestehende und neue Tool. Weicht ein Tool ab, wird es angepasst, nicht die Regel. Änderungen an diesem Dokument nur mit Freigabe von Mert.

Englische Fassung: `docs/ECOSYSTEM.md`. Bei Abweichungen gilt diese deutsche Fassung.

## 1. Marke und Versprechen

- **Munz Tools** ist die Untermarke von Munz IT Service für kostenlose Werkzeuge
- Versprechen jedes Tools: **kostenlos, Open Source, kein Konto, Daten bleiben lokal, keine Telemetrie**. Einzige Verbindung nach außen ist der Update-Check zu tools.munz-its.de (Server in der EU)
- Lizenz: **GPL-3.0-only** für den gesamten Code der Tools. Rechteinhaber: Munz IT Service. Kopfzeile in Code-Dateien: `SPDX-License-Identifier: GPL-3.0-only`
- Name und Logos ("Munz Tools", "Munz SSH", "Munz Design" usw., Logo-Paket) sind von der Lizenz ausgenommen. Regeln dazu in `TRADEMARKS.md`. Forks dürfen den Code nutzen, aber nicht unter diesen Namen oder Logos erscheinen
- Bewusste Abweichung vom Firmen-Design: Munz Tools nutzt Graphit und die Klammern aus dem Logo-Paket statt Blau `#1F5EFF` und Pixel-M
- Logo: Klammern mit eigenem Inhalt je Tool (Munz SSH: Prompt, Munz Design: Fadenkreuz oder Pixelraster). Nur Original-Dateien aus dem Logo-Paket verwenden

## 2. Namensschema

Aus dem Kurznamen `<id>` (z. B. `ssh`, `design`) ergibt sich alles andere:

| Was | Schema | Beispiel |
|---|---|---|
| Anzeigename | Munz X | Munz Design |
| Ordner im Repo | `tools/munz-<id>/` | `tools/munz-design/` |
| Programmdatei | `munz-<id>.exe` | `munz-design.exe` |
| Installer | `munz-<id>-<version>-setup.exe` | `munz-design-0.1.0-setup.exe` |
| Identifier | `de.munzits.munz<id>` | `de.munzits.munzdesign` |
| Datenordner | `%APPDATA%\de.munzits.munz<id>\` | |
| Ergebnisordner | `<Bekannter Ordner>\Munz X\` | `Bilder\Munz Design\` |
| Release-Tag | `munz-<id>-v<version>` | `munz-design-v0.1.0` |
| Release-Workflow | `release-munz-<id>.yml`, Name "Release Munz X" | |
| Branch-Präfix | `munz-<id>/` | `munz-design/tastenkuerzel` |
| Updater-Secrets | `TAURI_SIGNING_PRIVATE_KEY_MUNZ_<ID>` und `..._PASSWORD` | |
| Website-Seite | `/munz-<id>` | `/munz-design` |
| Downloads | `/downloads/munz-<id>/` | |
| Update-Datei | `/updates/munz-<id>/latest.json` | |
| Deep Link (optional) | `munz-<id>://` | |

## 3. Repos

### Öffentlich: `munz-its/munz-tools`

Startet vollständig leer und frisch, ohne alten Git-Verlauf.

```
munz-tools/
  README.md              Deutsch und Englisch
  LICENSE                GPL-3.0-only
  TRADEMARKS.md          Name und Logos
  CONTRIBUTING.md        Ablauf für Beiträge, DCO (Signed-off-by)
  SECURITY.md            Lücken an support@munz-its.de, nicht öffentlich
  CODE_SIGNING.md        sobald Code-Signierung aktiv ist
  docs/
    OEKOSYSTEM.md        dieses Dokument
    ECOSYSTEM.md         englische Fassung
    DESIGN.md            Designs, Farben, Bedienelemente
    brand/               Logo-Paket
  shared/                später: gemeinsamer Kern
  tools/
    munz-ssh/
    munz-design/
  .github/
    workflows/ci.yml
    workflows/release-munz-<id>.yml
    ISSUE_TEMPLATE/, PULL_REQUEST_TEMPLATE.md, dependabot.yml
```

### Privat: Website-Repo

Website tools.munz-its.de und deren Deploy. Der Website-Quellcode bleibt privat und enthält keine Tool-Quellen. Name und Aufbau stehen nicht im öffentlichen Repo; der Release-Workflow kennt das Ziel nur über die Repo-Variable `WEBSITE_REPO`.

### Gemeinsamer Kern

Bis `shared/` existiert, wird der Kern (Designs, Bedienelemente, Einstellungen, Tastenkürzel, Sprache, Updater) zwischen den Tools kopiert. Kopien bleiben identisch: Ändert ein Tool eine Kern-Datei, wird die Änderung im selben Pull Request in alle Tools übernommen.

## 4. Git-Ablauf

- Branch, Prüfung, Freigabe durch Mert, Merge nach `main`. Nie direkt auf `main`
- Branch-Namen: `munz-<id>/<thema>`, für Übergreifendes `docs/<thema>` oder `shared/<thema>`
- Commit-Nachrichten mit Präfix: `munz-ssh: Tastenkürzel anpassbar`. Im Team auf Deutsch, Beitragende von außen dürfen auch Englisch schreiben
- Ein Pull Request betrifft ein Thema
- Beiträge von außen: Jeder Commit trägt ein `Signed-off-by` nach dem Developer Certificate of Origin (DCO, `git commit -s`). Die CI prüft das. Es gibt keine CLA, jeder Beitrag bleibt GPL-3.0-only. Workflows aus fremden Pull Requests laufen erst nach Freigabe und sehen keine Secrets

### GitHub-Einstellungen (öffentliches Repo)

- `main` geschützt: nur über Pull Request, Prüfungen müssen grün sein
- Actions: Freigabe für Workflows von externen Beitragenden
- Environment `release` mit Mert als Pflicht-Prüfer. Signier-Schlüssel liegen nur dort
- Private Vulnerability Reporting an, Dependabot an
- Zwei-Faktor-Anmeldung für alle mit Schreibrecht

## 5. Technik

- Tauri 2, Rust, React 19 mit TypeScript, zustand
- Zielsystem: Windows 10 und 11, x64
- Schriften im Tool: IBM Plex Sans und JetBrains Mono, nur latin und latin-ext, selbst eingebunden
- Keine Inhalte aus dem Netz zur Laufzeit (keine CDNs, keine Webfonts von außen)

### Aufbau eines Tools

```
tools/munz-<id>/
  README.md, CHANGELOG.md, package.json
  src/
    App.tsx, boot.ts, theme.ts, motion.ts, store.ts
    i18n/            de.json, en.json, Hilfsfunktion t()
    shell/           Rahmen aller Designs
    ui/              Select, NumberField, GlobalUi, Menüs
    overlays/        Modal, Drawer, Palette
    settings/        Einstellungsseiten
    <module>/        tool-spezifisch
  src-tauri/
    src/             main.rs, lib.rs, effects.rs, settings.rs, shortcuts.rs, logging.rs, updater.rs
    capabilities/    so wenig Rechte wie möglich
    icons/
    tauri.conf.json
  e2e/
  docs/PLAN.md
```

## 6. Pflicht-Bausteine in jedem Tool

- **Alle sieben Designs**: Basalt (Standard), Werkbank, Leitstand, Konsole, Liquid Glass, Windows 11 nativ, Hell. Gleiche Ids (`basalt`, `werkbank`, `leitstand`, `konsole`, `glass`, `win11`, `hell`). Designs tragen keine Namen fremder Produkte. Jedes Design wird pro Tool vollständig eingebaut, mit eigenem Rahmen und eigener Startseite, nicht nur mit anderen Farben
- **Kommandopalette** mit Strg+K
- **Einstellungen** in fester Reihenfolge: Allgemein, tool-spezifische Seiten, Design, Tastenkürzel, Windows, Updates, Info
- **Info-Seite**: Version, Startzeit, Lizenz GPL-3.0-only, Link zum Quellcode, Lizenzen der Drittanbieter, Markenhinweis, Kontakt support@munz-its.de, Knopf "Logs öffnen"
- **Single-Instance**: Ein zweiter Start holt das laufende Fenster nach vorn
- **Tray und Autostart** nur, wenn das Tool im Hintergrund arbeiten muss (z. B. globale Tastenkürzel). Dann: Autostart Standard an, abschaltbar, Start im Tray. Sonst kein Tray, kein Autostart
- **Fenster** bleibt unsichtbar, bis das erste Bild steht, nach 3 Sekunden wird es auf jeden Fall gezeigt

## 7. Design und Bedienung

- Details in `docs/DESIGN.md`
- Regeln gegen AI-Slop: keine Verläufe, kein Leuchten, keine Glas-Effekte (Ausnahme: Liquid Glass), keine Symbol-Kästen über Überschriften, keine Großbuchstaben-Labels, keine Initialen-Kacheln, keine Schritt-Kreise, ein Hauptknopf pro Bereich, Dialoge nur für Entscheidungen
- Erfolg zeigt sich an der Stelle selbst. Meldungen nur für Fehler und Dinge außerhalb des Blickfelds
- Bewegung 120 bis 240 ms, weiches Abbremsen, kein Nachfedern. Bei "Bewegung reduzieren" in Windows aus
- Eigene Bedienelemente statt Windows-Standard (Auswahllisten, Checkboxen, Zahlenfelder, Hinweise, Rechtsklick-Menü in Textfeldern)
- Esc schließt immer zuerst die innerste offene Ebene

### Barrierefreiheit

- Alles per Tastatur bedienbar, Fokusrahmen sichtbar bei Tastaturbedienung
- Textkontrast mindestens WCAG AA in allen Designs
- Symbol-Knöpfe haben eine Beschriftung für Screenreader

## 8. Sprache

- Oberfläche Deutsch mit korrekten Umlauten. Englisch ist von Anfang an vorbereitet
- Keine festen Texte im Code. Alle Texte über Schlüssel in `src/i18n/de.json` und `en.json`, auch Texte aus Rust (Tray, Benachrichtigungen, Dialoge)
- Einstellung unter Allgemein: Automatisch (Systemsprache), Deutsch, English. Englisch wird erst angeboten, wenn die Übersetzung vollständig ist
- Prüfung in CI: Beide Dateien haben dieselben Schlüssel

## 9. Tastenkürzel

- Jedes Kürzel hat einen Standard und ist unter Einstellungen → Tastenkürzel änderbar, abschaltbar und zurücksetzbar (einzeln und alle)
- Ändern: Feld anklicken, Kombination drücken, Esc bricht ab
- Konfliktprüfung: doppelt im Tool, bekannte Windows-Kürzel und bei globalen Kürzeln, ob Windows die Registrierung ablehnt. Konflikt direkt am Feld
- Keine Standards mit Strg+Alt plus Zeichen, die auf deutscher Tastatur AltGr-Zeichen erzeugen (Q, E, M, 2, 3, 7, 8, 9, 0, ß, +, <)
- Keine globalen Standards, die in vielen Apps belegt sind (z. B. Strg+Umschalt+S)
- Strg+K ist in allen Tools die Kommandopalette
- Gespeichert in `settings.json`

## 10. Speicherorte

| Was | Ort |
|---|---|
| Einstellungen | `%APPDATA%\de.munzits.munz<id>\settings.json` |
| Tool-Daten (Tresor, Verlauf usw.) | `%APPDATA%\de.munzits.munz<id>\` |
| Logs | `%APPDATA%\de.munzits.munz<id>\logs\` |
| Ergebnisse für den Nutzer | `<Bekannter Ordner>\Munz X\<Modul>\`, in den Einstellungen änderbar |
| Programm | Installationsort des Installers (pro Nutzer, ohne Adminrechte) |

- Ändert sich ein Ort, zieht die App die Daten beim ersten Start selbst um
- Wichtige Dateien werden atomar geschrieben (erst temporär, dann umbenennen) und haben eine Sicherung `.bak.json`
- Logs: höchstens 5 Dateien zu je 1 MB, ohne Passwörter, Schlüssel, Tokens oder Inhalte von Nutzerdateien. Kein Upload. Der Nutzer kann sie öffnen und selbst weitergeben

### Deinstallation

- Entfernt Programm, Startmenü-Eintrag und Autostart
- Fragt, ob auch die Daten im Datenordner gelöscht werden sollen. Standard: nein
- Ergebnisordner werden nie gelöscht

## 11. Sicherheit und Datenschutz

- Keine Geheimnisse im Code oder im Repo. Signier-Schlüssel und Tokens nur als GitHub-Secrets
- Strikte CSP, keine Fernressourcen, Tauri-Rechte pro Fenster minimal
- Keine Infrastruktur-Details im öffentlichen Repo (Server-IP, Ports, Deploy-Aufbau)
- CI prüft bei jedem Pull Request: `cargo audit`, `npm audit`, Geheimnis-Scan (gitleaks), Lizenzen der Abhängigkeiten
- Vollständiger Sicherheitscheck vor jeder 1.0 und jeder neuen Hauptversion: Befunde nach Schwere, Freigabe durch Mert, dann Umsetzung
- Sicherheitslücken werden über `SECURITY.md` an support@munz-its.de gemeldet, nicht öffentlich als Issue

## 12. Versionierung

- SemVer pro Tool, unabhängig voneinander
- 0.x während der Entwicklung. 1.0.0 erst nach dem Sicherheitscheck
- Version steht gleich in `package.json`, `Cargo.toml` und `tauri.conf.json`. Der Release-Workflow bricht ab, wenn sie abweichen
- `CHANGELOG.md` pro Tool, Deutsch und Englisch, neueste Version oben. Ohne Eintrag kein Release

## 13. Auslieferung und Updates

- NSIS-Installer pro Nutzer, ohne Adminrechte. Er legt Startmenü-Eintrag und Deinstallation an und enthält den Lizenztext
- Updates kommen ausschließlich über den eigenen Server tools.munz-its.de, nicht direkt von GitHub
- Updates sind mit dem Tauri-Updater signiert. **Ein eigener Schlüssel pro Tool**

### Release-Ablauf

1. Mert startet im öffentlichen Repo "Release Munz X" mit Version und Notizen (Deutsch und Englisch)
2. Der Workflow läuft im Environment `release` und wartet auf Merts Freigabe
3. Prüfungen: Versionen gleich, Changelog-Eintrag vorhanden, Tests grün, Lizenzen in Ordnung
4. Build auf `windows-latest`, Installer und Update-Signatur, später Code-Signierung
5. GitHub-Release mit Tag `munz-<id>-v<version>`: Installer, `.sig`, `SHA256SUMS`
6. Der Workflow startet den Website-Deploy im privaten Website-Repo (Token `WEBSITE_DISPATCH_TOKEN`, nur für dieses Repo, nur Recht "Actions"; Ziel aus der Variable `WEBSITE_REPO`)
7. Der Website-Deploy holt die Dateien aus dem öffentlichen Release, legt sie unter `/downloads/munz-<id>/` ab und erzeugt `/updates/munz-<id>/latest.json`. Die letzten zwei Versionen bleiben liegen
8. Prüfung: Download und `latest.json` sind erreichbar

### In der App

- Prüfung beim Start und alle 6 Stunden, abschaltbar unter Einstellungen → Updates
- Banner "Version X verfügbar", Knopf "Nach Updates suchen" unter Updates
- Warnung, wenn gerade etwas läuft (z. B. offene Verbindungen, laufende Aufnahme)
- Download mit Fortschritt, stille Installation, Neustart

### Code-Signierung (geplant)

- Ziel: kostenlose Signierung über die SignPath Foundation, damit die SmartScreen-Warnung wegfällt
- Bedingungen nach aktuellem Stand: keine proprietären Bestandteile, Build vollautomatisch in GitHub Actions aus dem öffentlichen Repo, Zwei-Faktor-Anmeldung, Code-Signing-Policy im Repo, Freigabe jeder Signierung von Hand, mindestens ein Release vorher
- Folge: Als Herausgeber steht im Zertifikat "SignPath Foundation", nicht Munz IT Service
- Bis dahin erklärt die FAQ die SmartScreen-Warnung

## 14. Website (privat)

- Eine Seite pro Tool unter `/munz-<id>`: Beschreibung, Download, Version, Größe, SHA-256, Link zu Quellcode und Lizenz
- Messwerte (Start, RAM, Download) trägt Mert selbst ein, aufgerundet, ohne Komma
- FAQ mit SmartScreen-Hinweis, solange nicht signiert
- Impressum mit der c/o-Adresse in Hamburg. Keine privaten Adressen, Steuernummer oder Bankdaten
- Datenschutzerklärung nennt den Update-Check (Abruf von `latest.json` und Download)

## 15. Qualität

- Rust-Tests für Logik, e2e-Tests für alle sieben Designs
- 20-Punkte-Prüfliste aus Voxely vor jedem Release
- Messung von Startzeit, RAM und Größe vor jedem Release
- Ergebnisse werden mit Tests oder Screenshots belegt

## 16. Rechtliches

- GPL-3.0-only-Hinweise, Markenhinweis (`TRADEMARKS.md`) und DCO-Regel werden vor der ersten Veröffentlichung von einem Anwalt geprüft
- Rechtstexte werden nie als "rechtssicher" bezeichnet
- Abhängigkeiten nur mit GPL-3.0-verträglichen Lizenzen (z. B. MIT, Apache 2.0, BSD, LGPL, MPL 2.0)
- Mitgelieferte Programme (z. B. ffmpeg) samt Lizenz in der Info-Seite und im Installer nennen
