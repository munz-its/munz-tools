# Munz SSH: Plan und Entscheidungen

SSH- und SFTP-Client für Windows von Munz Tools, der Untermarke von Munz IT Service für kostenlose Dev-Tools. Kostenlos, Open Source (GPL-3.0-only), ohne Konto. Regeln für alle Tools: [docs/OEKOSYSTEM.md](../../../docs/OEKOSYSTEM.md).
Name seit 0.6.2: Munz SSH (vorher Arbeitstitel `mits-ssh`).

## Munz Tools als Ökosystem

- Alle Munz-Tools sind gleich aufgebaut und haben dieselben Designs, Farben, Schriften und Bedienelemente
- Standard ist das graue Design der Website tools.munz-its.de: Graphit `#17181B` oder Fast-Weiß `#FCFCFD`, keine Akzentfarbe, im Tool IBM Plex Sans und JetBrains Mono
- Logo und Icons aus dem Logo-Paket Munz Tools, App-Icon mit Klammern und Inhalt je Tool (Munz SSH: Prompt)
- Versprechen jedes Tools: kostenlos, Open Source, kein Konto, Daten lokal, keine Telemetrie, nur Update-Checks

## Feste Entscheidungen

- Stack: Tauri 2, Rust, React mit TypeScript
- Auslieferung: bis 1.0.0 portable .exe. Ab 1.1.0 NSIS-Installer pro Nutzer ohne Adminrechte mit signierten Updates, nur Windows x64
- Oberfläche: Deutsch, Englisch vorbereitet (ab 1.1.0 über src/i18n)
- Daten: `%APPDATA%\de.munzits.munzssh\` (Tresor `vault.json`, Sicherung `vault.bak.json`, `settings.json`). Bis 0.6.1 `de.munzits.sshtool`, die App zieht den alten Ordner beim ersten Start um (`migrate.rs`)
- Update-Check: ab 1.1.0 zu tools.munz-its.de/updates/munz-ssh/latest.json, beim Start und alle 6 Stunden, abschaltbar
- Login: Passwort und OpenSSH-Key (kein PuTTY-.ppk, keine 2FA)
- Tresor: verschlüsselt, Entsperren per Windows Hello, Notfall per Wiederherstellungsschlüssel
- Keys werden in den Tresor importiert, die Originaldatei wird danach nicht mehr gebraucht
- Sperre: nach Inaktivität (einstellbar, Standard 15 Minuten) und sofort bei Windows-Sperre. SSH-Sitzungen laufen während der Sperre weiter
- Mehrere PCs: verschlüsselte Export/Import-Datei (Phase 5), kein Cloud-Sync
- Design: sieben Designs mit eigenem Aufbau, sofort umschaltbar in den Einstellungen: Basalt (Standard, Farben der Website), Werkbank, Leitstand, Konsole, Liquid Glass, Windows 11 nativ, Hell (seit 0.7.0)

## Phasen

1. Tresor mit Windows Hello, Serverliste (Gruppen, Tags, Favoriten, Suche), Terminal mit Tabs, Login, Host-Key-Prüfung. Fertig.
2. SFTP in zwei Spalten (links lokal, rechts Server), Dateien in VS Code öffnen und beim Speichern automatisch hochladen. Fertig.
Zwischenschritt 0.3.0: komplette Überarbeitung der Oberfläche (siehe "Oberfläche"). Fertig.

3. Split-View, Suche im Terminal, Mitschnitt als Log-Datei, Broadcast an mehrere Server, Snippets pro Server mit Platzhaltern, auch auf mehreren Servern. Jede Ausführung auf mehreren Servern muss bestätigt werden. Fertig (0.4.0).
4. Server-Status live (CPU, RAM, Speicher, PM2, Docker, systemd) per SSH-Befehl ohne Agent auf dem Server. Port-Forwarding, pro Tunnel automatisch oder per Knopf. Fertig (0.5.0).
5. Ordner-Sync in beide Richtungen (pro Sync per Knopf oder automatisch, Löschungen immer mit Rückfrage), Export/Import, vier weitere Designs. Fertig: Sync (0.6.0), Export/Import (0.6.1), Designs (0.7.0).

## SFTP (Phase 2)

- Eigener Tab pro Server ("Name (Dateien)"), links dieser PC, rechts der Server
- Startordner: Server pro Server einstellbar (sonst Home), lokal der zuletzt genutzte Ordner
- Versteckte Dateien sichtbar, per Knopf ausblendbar
- Übertragen: Ziehen zwischen den Spalten, Ziehen aus dem Windows-Explorer auf die Server-Spalte, Strg+C/Strg+V, Doppelklick, Enter, F5, Knöpfe
- Ordner: bei jedem Ordner fragen ("Mit Unterordnern" oder "Nur Dateien")
- Konflikte: jedes Mal fragen (Überschreiben, Überspringen, Beide behalten), mit "Für alle übernehmen"
- Aktionen: Umbenennen (F2), Löschen (Entf, lokal in den Papierkorb, Server endgültig), Neuer Ordner (F7), Neue Datei (Umschalt+F4), Rechte ändern, Pfad kopieren
- VS Code (F4): Temp-Kopie, automatisches Hochladen beim Speichern, Warnung falls die Datei auf dem Server inzwischen geändert wurde, Rechte bleiben erhalten. Kopien werden beim Schließen des Tabs gelöscht

### Parallele Übertragung

- Pro SFTP-Tab ein Pool mit bis zu 16 Verbindungen. Automatik (Standard seit 2.1.0): Start mit 4, alle 4 s eine Stufe (+2) mehr probieren, behalten bei mindestens 10 % mehr Tempo, sonst zurück und 20 s warten. Lehnt der Server eine weitere Verbindung ab, gilt die aktuelle Zahl als Obergrenze. Manuell 1 bis 16. Jede Verbindung überträgt bis zu 32 kleine Dateien gleichzeitig, solange ihr Rest ins Byte-Budget passt. Teilung in der Automatik ab 64 MB, etwa 2 Teile pro möglicher Verbindung, 16 MB bis 1 GB pro Teil. Erst nach erfolgreichem Login der ersten Verbindung öffnen sich weitere, höchstens 2 gleichzeitig im Aufbau (MaxStartups 10:30:100, fail2ban). Host-Key der Zusatzverbindungen ist auf den der ersten festgelegt. Leerlauf 60 Sekunden, dann schließen sie
- Pro Verbindung ein Byte-Budget für gleichzeitige Anfragen statt einer festen Zahl: gemessenes Tempo × 4 s, zwischen 256 KB und 8 MB (seit 2.1.0). Blockgröße bis 256 KB nach den Grenzen des Servers (limits@openssh.com) und dem Budget, SSH-Fenster 8 MB
- Hängen: Fehler erst, wenn 60 s lang keine Antwort kommt. Das Zeitlimit der Bibliothek pro Anfrage (180 s) ist nur ein Sicherheitsnetz
- Kleine Dateien am Stück, bis zu 8 gleichzeitig. Ab 64 MB (einstellbar) in Stücke von 16 MB (einstellbar). Ab 16 MB auch darunter, wenn sonst Verbindungen frei blieben. Die Stückgröße wird pro Auftrag festgehalten
- Stücke belegen höchstens die Hälfte der Verbindungen, solange ganze Dateien warten. Ein Worker überträgt weitere Stücke derselben Datei ohne Pause über dasselbe Handle
- Jede Datei zuerst als Temp-Datei (`.name.munz-part` auf dem Server, `name.munz-part` lokal), Größe prüfen, bei geteilten Dateien SHA-256 (lokal und per `sha256sum` auf dem Server, Zeitlimit nach Größe, Eingabe sofort geschlossen), dann atomar umbenennen (posix-rename@openssh.com). Ist `sha256sum` nicht möglich, nur Hinweis
- Beim Überschreiben bleiben die Rechte der Server-Datei erhalten (z. B. 0600, 0755), Änderungszeit wird übernommen. Ungeteilte Uploads setzen beides über das offene Handle
- Fehler: vorübergehende (Leitung, Verbindung) bis 6 Versuche mit Pause 1, 2, 4, 8, 16 s, Fortsetzen an der bestätigten Stelle, ein Versuch mit Fortschritt zählt nicht. Endgültige (Rechte, fehlt, voll) sofort. Abbrechen räumt die Temp-Datei weg
- Tresor: Während Übertragungen, Syncs und Befehlsläufen sperrt die App nicht automatisch, danach sofort. Bei manueller Sperre pausiert die Warteschlange

## Oberfläche (0.3.0)

- Drei Designs mit eigenem Aufbau, nicht nur eigenen Farben:
  - Basalt: schmale Leiste mit Symbol und Text, runde Tabs, Serverliste in Gruppen, rechts der Verlauf "Zuletzt", einfarbig mit hellem Hauptknopf
  - Werkbank: Seitenleiste mit Navigation und Gruppen als Filter, Tabs mit Unterstrich, Tabelle, Bernstein als Akzent
  - Leitstand: Befehlsleiste oben (öffnet die Schnellsuche), Kasten-Tabs, Spalten Filter, Liste und Detailansicht, Kupfer als Akzent
- Umschalten in den Einstellungen mit kleiner Vorschau oder über die Schnellsuche (Strg+K), laufende Sitzungen bleiben offen. Terminal-Farben passen sich an
- Eigener Symbolsatz (24er Raster, 1,25 px Strich), Lucide entfernt. Schriften IBM Plex Sans und JetBrains Mono, nur latin und latin-ext
- Bewegung: 120 bis 240 ms, weiches Abbremsen, kein Nachfedern, Ausblenden für Panels, Dialoge, Menüs und Meldungen. Bei "Bewegung reduzieren" in Windows aus
- Gegen AI-Slop: keine Verläufe, kein Leuchten, keine Glas-Effekte, keine Symbol-Kästen über Überschriften, keine Großbuchstaben-Labels, keine Initialen-Kacheln, keine Schritt-Kreise, ein Hauptknopf pro Bereich, Dialoge nur für Entscheidungen
- Direkt in der Liste statt Dialog: Gruppen anlegen und umbenennen, Keys umbenennen, im SFTP neuer Ordner, neue Datei und Umbenennen. Server, Keys und Tags in einem Panel von rechts
- Weniger Meldungen: Erfolg zeigt sich an der Stelle selbst (z. B. "Kopiert"), Meldungen nur für Fehler und für Dinge außerhalb des Blickfelds
- Prüfliste mit 20 Punkten (Animationsprinzipien und UX-Gesetze) aus Voxely angewendet, z. B. Postel: Adresse "root@host:2222" oder "ssh -p 2222 root@host" wird zerlegt
- Verlauf "Zuletzt" im Tresor (höchstens 200 Einträge): Terminal, Dateien, Übertragungen, VS-Code-Bearbeitung, Host-Key
- Ladezeit: Fenster bleibt unsichtbar, bis das erste Bild steht (nach 3 Sekunden zeigt Rust es auf jeden Fall). Terminal (xterm) und SFTP laden erst beim ersten Tab. Windows-Hello-Prüfung läuft beim Start im Hintergrund
- Messung (Linux-Testumgebung, Debug-Build, je 8 Starts im Wechsel): Start bis sichtbare Oberfläche 1094 ms vorher, 533 ms nachher. DOMContentLoaded 133 ms vorher, 62 ms nachher. Start-JavaScript 827 KB vorher, 329 KB nachher

## Sieben Designs (0.7.0)

- Basalt: Farben der Website (Graphit `#17181B`, Flächen `#1E2024`, Linien `#2C2F35`, Text `#ECEDEF`), Standard aller Munz-Tools
- Konsole: Tabs ganz oben mit "Tresor", Seitenleiste mit Tresor-Kopf, große Suchleiste mit "Verbinden" (erster Treffer, sonst neuer Server mit der eingegebenen Adresse), Gruppen und Server als Karten, Blau `#6B9BF2`
- Liquid Glass: schwebende Glasflächen (Seitenleiste, Tab-Leiste, Gruppen, Zuletzt), runde Knöpfe, Filter als Segmente. Unter Windows 11 Acryl
- Windows 11 nativ: Tabs oben wie Windows Terminal, Navigation mit Akzent-Strich, Befehlsleiste, Gruppen als aufklappbare Bereiche, Blau `#60CDFF`. Unter Windows 11 Mica
- Hell: helle Website-Farben, Navigation oben als Text, Tabs mit Unterstrich, große Überschrift, Haarlinien. Titelleiste von Windows wird hell
- Schrift in allen Designs IBM Plex Sans und JetBrains Mono
- `effects.rs`: Befehl `window_effect` setzt Mica oder Acryl nur ab Windows-Build 22000 (Registry `CurrentBuildNumber`), sonst deckende Farbe. Fenster ist dafür `transparent`, die Farbe setzt Rust. Die Oberfläche bekommt die Klasse `fx`, wenn der Effekt aktiv ist
- Gemeinsame Regeln: Regeln für Basalt gelten auch für Konsole, Liquid Glass und Hell, Regeln für Werkbank auch für Windows 11 nativ
- Vorschaubilder in den Einstellungen sind echte Aufnahmen (`src/assets/designs/`)

## Bedienelemente im Design (0.5.2)

- Keine Windows-Standardelemente mehr: eigene Auswahlliste (`src/ui/Select.tsx`, Pfeiltasten, Enter, Esc, Tippen springt zum Eintrag, öffnet nach oben, wenn unten kein Platz ist), eigene Checkboxen per CSS, Zahlenfelder mit eigenen Pfeilen (`src/ui/NumberField.tsx`, gedrückt halten zählt weiter)
- Eigene Hinweise statt Windows-Tooltips (`src/ui/GlobalUi.tsx`): jedes `title` wird zu `data-tip`, Hinweis nach 450 ms, danach ohne Wartezeit beim Weiterfahren
- Rechtsklick in Textfeldern zeigt ein eigenes Menü (Rückgängig, Ausschneiden, Kopieren, Einfügen, Alles auswählen). Sonst kein Browser-Menü mehr
- Ausgeblendet: Windows-Auge im Passwortfeld, Autofill-Farbe. Eigene Textauswahl-Farbe, `color-scheme: dark`
- Esc schließt immer zuerst eine offene Liste oder ein Menü, erst dann Panel oder Dialog

## Terminal-Werkzeuge (Phase 3)

- Split-View: ein Tab frei teilbar, bis 4 Bereiche, jeder Bereich mit eigenem Server und eigener Sitzung. Alt+Umschalt+Plus teilt nach rechts, Minus nach unten (gleicher Server). Mit anderem Server über Strg+K "Rechts teilen mit anderem Server". Alt+Pfeil wechselt den Bereich, Trennlinie ziehen ändert die Größe, Doppelklick teilt gleich auf, Strg+Umschalt+W schließt den Bereich
- Suche: Strg+Umschalt+F im Bereich mit Fokus, Treffer "2 von 9", Groß/klein, ganzes Wort, regulärer Ausdruck, Enter und Umschalt+Enter springen
- Mitschnitt: per Knopf in der Statusleiste, pro Bereich. Text ohne Farb- und Steuercodes, jede Zeile mit Uhrzeit, Rücktaste und \r wirken wie im Terminal. Ordner Dokumente\Munz SSH\Logs (einstellbar), Datei `Server_JJJJ-MM-TT_HH-MM-SS.log`. Endet mit der Sitzung
- Broadcast: eigene Eingabezeile, Ziele frei wählbar aus allen verbundenen Terminals, vorausgewählt die Bereiche des aktuellen Tabs. Bei mehr als einem Ziel Rückfrage mit Befehl und Liste. Verlauf mit Pfeiltasten
- Snippets: eigener Bereich, im Tresor gespeichert. Ein Snippet gilt für alle Server, für Gruppen oder einzelne Server. Platzhalter `{{name}}` oder `{{name:standard}}`, eingebaut `{{host}}`, `{{user}}`, `{{port}}`, `{{server}}`, `{{datum}}`, `{{uhrzeit}}`, `{{zeitstempel}}`. Vor dem Start ein Formular, vorbelegt mit dem letzten Wert pro Server oder dem Standardwert
- Snippets im Terminal (Strg+K oder Statusleiste): Befehl läuft sichtbar im Terminal. Ziele wie bei Broadcast frei wählbar aus allen verbundenen Terminals, auch aus anderen Tabs, vorausgewählt die Bereiche des aktuellen Tabs. Nur ein Ziel ohne Rückfrage, mehrere mit Rückfrage (0.4.1)
- Snippets auf mehreren Servern: im Hintergrund über eigene Verbindungen (höchstens 8 gleichzeitig), Rückfrage mit Serverliste, Ergebnis je Server mit Ausgabe, Exit-Code und Dauer, Abbrechen und "Fehlgeschlagene erneut". Ausgabe höchstens 512 KB pro Server

## Status und Tunnel (Phase 4)

- Status-Übersicht: eigener Bereich "Status". Zeigt die Server mit "In der Status-Übersicht" (Schalter im Server-Editor oder "Server auswählen"), Filter nach Gruppe. Pro Server eine Zeile mit CPU, RAM, voller Platte, Last, Laufzeit und Hinweisen
- Abfrage: eine eigene SSH-Verbindung pro Server, ein Shell-Skript pro Runde (/proc, df, `pm2 jlist`, `docker ps -a`, `systemctl`). Kein Agent auf dem Server. Alle 5 Sekunden (einstellbar 2 bis 60), nur solange die Seite offen und das Fenster sichtbar ist. Ohne Abfrage schließen die Verbindungen nach einer Minute
- Hinweise: CPU ab 90 %, RAM und Platte ab 90 % (rot ab 97 %), Last über 1,5 pro Kern, fehlgeschlagene Dienste, gewählte Dienste nicht aktiv, PM2 nicht online, Container unhealthy, ständig neu startend oder mit Fehler beendet
- Detail per Klick: PM2-Prozesse, Container, gewählte systemd-Dienste plus alle fehlgeschlagenen. Starten ohne Rückfrage, Stoppen und Neu starten mit Rückfrage und Befehl. systemd als Nicht-root mit `sudo -n`, verlangt sudo ein Passwort, kommt eine Meldung mit dem Befehl fürs Terminal
- Logs: Panel mit den letzten 200 Zeilen (`pm2 logs`, `docker logs`, `journalctl`), Suche mit Trefferzahl, "Live folgen" lädt alle 2 Sekunden neu und bleibt unten
- Tunnel: lokal (127.0.0.1:Port nach Ziel aus Sicht des Servers) und SOCKS5 (nur CONNECT, ohne Anmeldung). Nur auf 127.0.0.1, nie im Netz. Jeder Tunnel hat eine eigene SSH-Verbindung, nicht die des Terminals. So bleibt er stabil, wenn ein Terminal neu verbindet
- Automatische Tunnel starten mit dem ersten verbundenen Terminal zum Server und enden mit dem letzten. Der Schließen-Dialog sagt, welche Tunnel enden. Per Knopf gestartete Tunnel laufen weiter, bis man sie beendet
- Verwaltung im Server-Editor (Abschnitt Tunnel) und im eigenen Bereich "Tunnel" mit Status, Verbindungen, Starten/Beenden und Adresse kopieren. Ein lokaler Port darf nur einmal vorkommen. Belegter Port wird sofort gemeldet. Laufende Tunnel aus dem Bereich Tunnel starten beim Speichern mit den neuen Werten neu
- Statusleiste im Terminal zeigt aktive Tunnel des Servers
- Aus der Übersicht entfernen: X in der Zeile beim Überfahren und "Aus Status entfernen" im Detail, ohne Rückfrage. Abfrage und Verbindung enden sofort (0.5.1)

## Ordner-Sync (Phase 5, 0.6.0)

- Eigener Bereich "Sync" mit allen Syncs, Status, Fortschritt und offenen Punkten. Im SFTP-Fenster legt der Sync-Knopf über der Server-Liste einen Sync für die gerade offenen Ordner an (oder öffnet den vorhandenen)
- Pro Sync: Richtung (beide, nur hoch, nur runter), per Knopf oder automatisch, Ausnahmen (vorbelegt: node_modules, .git, .DS_Store, Thumbs.db, *.log). Ein Name gilt in jedem Unterordner, ein Pfad mit / ab dem Sync-Ordner, * und ? erlaubt
- Abgleich über den Stand vom letzten Lauf (`%APPDATA%\de.munzits.munzssh\sync\<id>.json`, Größe und Zeit beider Seiten pro Datei). Gleiche Größe mit anderer Zeit: SHA-256 auf beiden Seiten entscheidet. Nach jeder Übertragung haben beide Seiten dieselbe Änderungszeit
- Übertragung über eine Temp-Datei (`.name.munz-sync`), erst danach ersetzt sie das Ziel. Rechte einer vorhandenen Datei auf dem Server bleiben
- Löschungen und Konflikte passieren nie von selbst, auch nicht automatisch. Sie werden gesammelt und im Panel "Prüfen" entschieden: löschen, wiederherstellen, PC gewinnt, Server gewinnt, beide behalten (Server-Fassung lokal als "name (Server Datum Zeit).ext"). Ganze Ordner erscheinen als ein Punkt. Vor dem Löschen kommt eine Rückfrage. Lokal geht alles in den Papierkorb
- Hat sich eine Datei zwischen Prüfen und Anwenden geändert, bleibt sie offen
- Automatisch: lokale Änderungen nach 2 Sekunden Ruhe, der Server alle 2 Minuten (30 Sekunden bis 1 Stunde). Eigene SSH-Verbindung pro Sync. Läuft, solange die App offen ist, auch bei gesperrtem Tresor
- Andere Ordner oder anderer Server im Editor: der Stand wird verworfen, der nächste Lauf ist wie der erste

## Export und Import (Phase 5, 0.6.1)

- In den Optionen unter "Sichern und übertragen", dazu in Strg+K
- Datei `.munzssh` (ältere `.mitsx` bleiben importierbar): JSON-Hülle mit Argon2id (64 MiB, 3 Durchläufe) und AES-256-GCM. Der Schlüssel kommt nur aus dem Export-Passwort (mindestens 8 Zeichen, zweimal eingeben, Stärke-Anzeige). Keine Klartexte in der Datei
- Export mit Auswahl: Server mit Gruppen, Tags und Tunneln, Passwörter, SSH-Keys, Snippets, Syncs, bekannte Hosts, Einstellungen. Ohne Keys gehen nur die Fingerabdrücke mit, damit Server am anderen PC vorhandene Keys wiederfinden
- Import: Datei und Passwort, dann Vorschau mit Anzahl pro Teil und "davon schon da". Doppelt heißt gleicher Inhalt: Server gleicher Host, Port und Benutzer, Keys gleicher Fingerabdruck, Snippets, Gruppen und Tags gleicher Name, Syncs gleicher Server und gleiche Ordner, bekannte Hosts gleicher Host und Port. Völlig Gleiches wird still übersprungen, bei Unterschieden fragt die App: hier behalten, ersetzen oder beide behalten (Kopie heißt "Name (Import)")
- Alle IDs werden neu vergeben und Verweise umgeschrieben. Doppelte Tunnel-Ports bekommen den nächsten freien und starten nicht automatisch. Syncs zu fehlenden Ordnern kommen ohne Automatik. Ohne Passwort in der Datei bleibt das vorhandene
- Einstellungen nur mit Häkchen, vorausgewählt aus. Ordnerpfade (Mitschnitt, VS Code, letzter lokaler Ordner) bleiben wie auf diesem PC
- Entschlüsselte Import-Daten liegen nur bis zum Anwenden im Speicher, beim Sperren werden sie verworfen

## Sicherheit

- Interne Kennungen (`mits-ssh-vault`, AAD- und HKDF-Bezeichner, `mits-ssh-export`, Windows-Hello-Schlüssel `de.munzits.sshtool.vault`) bleiben trotz Umbenennung, sonst ließen sich vorhandene Tresore und Exporte nicht mehr öffnen

- Tresor-Schlüssel: 256 Bit zufällig, Daten mit AES-256-GCM verschlüsselt
- Windows Hello: `KeyCredentialManager` legt einen RSA-Schlüssel im TPM an. Er unterschreibt eine feste Challenge nur nach Fingerabdruck, Gesicht oder PIN. Aus der Signatur (HKDF-SHA256) entsteht der Schlüssel, der den Tresor-Schlüssel verpackt
- Wiederherstellungsschlüssel: 160 Bit, Argon2id (64 MiB, 3 Durchläufe) verpackt den Tresor-Schlüssel ein zweites Mal
- Host-Keys: werden beim ersten Verbinden nach Rückfrage gespeichert. Bei Änderung erscheint eine Warnung, Standard ist Abbruch
- Geheimnisse werden beim Sperren aus dem Speicher gelöscht (zeroize)
- Automatische Sperre: 1 Minute bis 6 Stunden oder "Nie". Bei "Nie" sperrt nur noch die Windows-Sperre (Win+L) und der Knopf Sperren (0.5.1)
- Fokusrahmen nur bei Bedienung mit der Tab-Taste, nie nach Mausklicks (0.5.1)

## Sicherheitscheck 1.0.0 (01.12.2026)

Alle Befunde aus dem Projektdokument "Sicherheitscheck Munz SSH 1.0.0" umgesetzt:

- H1 `safename.rs`: Dateinamen vom Server werden vor jedem lokalen Pfad geprüft (kein `\`, `/`, `:`, `* ? " < > |`, keine Steuerzeichen, nicht `.` oder `..`, keine Windows-Gerätenamen, kein Punkt oder Leerzeichen am Ende). Download, Sync und VS-Code-Bearbeitung überspringen solche Dateien und melden sie. Pfade werden zusätzlich auf den Zielordner geprüft
- M1 Wiederherstellungsschlüssel: kein Kopieren mehr, sondern "Als Datei speichern" (`recovery_key_save`, schreibt nur gültige Schlüssel). Recht `dialog:allow-save` ergänzt
- M2 `creds.rs`: SFTP-Tabs und Tunnel holen Zugangsdaten über `Creds`. Beim Sperren löscht `forget_all` sie. Der Sync speichert keine Zugangsdaten mehr. Laufende Verbindungen bleiben, neuer Aufbau erst nach dem Entsperren
- M3 Export-Passwort: mindestens 12 Zeichen, unter 20 Zeichen drei Zeichenarten, keine Allerweltsmuster (`password_problem`, gleiche Regel im Frontend)
- N1 `monitor_logs(auto)`: "Live folgen" setzt die Sperr-Uhr nicht zurück
- N2 `argon_params_ok`: Argon2-Werte aus Dateien nur 8 MiB bis 1 GiB, 1 bis 10 Durchläufe, 1 bis 8 Threads
- N3 Host-Key-Algorithmen ohne ssh-rsa mit SHA-1
- N4 Signatur von Windows Hello war schon `Zeroizing`. Kopien in Windows-Puffern und in russh (keyboard-interactive) lassen sich von der App nicht löschen
- Startzeit steht in den Einstellungen unter "Info" (Start bis zum sichtbaren Fenster)

## Startmenü-Eintrag (01.12.2026, bleibt 1.0.0)

- `startmenu.rs`: schreibt `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Munz SSH.lnk` auf die laufende exe, damit die Windows-Suche die App findet. Geschrieben über die Windows-Schnittstelle IShellLinkW und IPersistFile (wie Installer). Ein selbst gebautes .lnk-Format hat Windows nicht aufgelöst (Ziel leer, Suche ignoriert den Eintrag). Markierung "v2|" schreibt alte Einträge einmal neu
- Standard an (`start_menu: true`). Schalter unter Einstellungen → Windows. Aus entfernt den Eintrag
- `startmenu.txt` im Datenordner merkt sich das Ziel. Neu geschrieben wird nur, wenn der Eintrag fehlt oder die exe woanders liegt
- Kein Eintrag bei Start aus Temp-Ordnern (ZIP-Vorschau) oder vom Netzlaufwerk. Nur im Release-Build unter Windows

## Umstiegshilfe (1.1.0)

Findet Daten anderer SSH-Programme und übernimmt Server, Keys, Gruppen, bekannte Host-Keys und Tunnel.

- Parser in `src-tauri/src/import/`: openssh (config, Keys, known_hosts), putty (Registry, Port-Weiterleitungen), winscp (ini und Registry, einfache Verschleierung und Master-Passwort als AES-256 im WinZip-AE-Schema über PBKDF2-HMAC-SHA1), filezilla (sitemanager.xml, nur SFTP)
- `session.rs`: Vorschau ohne Klartext-Passwörter, Auswahl, Übernahme in den Tresor mit Dedup (Server über host+port+user, Keys über Fingerprint). Rohdaten bleiben im Backend unter einem Token
- `scan.rs` (nur Windows): sucht Registry und Dateien von OpenSSH, PuTTY/KiTTY, WinSCP, FileZilla. Außerhalb von Windows über MUNZ_MIGRATE_DIR testbar
- Oberfläche `src/overlays/MigrateWizard.tsx`: öffnet beim ersten Start automatisch und unter Einstellungen → Umstiegshilfe. Master-Passwort-Feld, Passphrase-Abfrage je Key (Weiter/Überspringen, speichern ja/nein), Bericht, einmaliger Hinweis
- Befehle: migrate_begin, migrate_add_file (Knopf "Datei auswählen"), migrate_unlock, migrate_apply, migrate_cancel
- Noch offen: MobaXterm, SecureCRT, Xshell; .ppk-Keys werden nicht umgewandelt (Server kommt, Key als Hinweis)

## Tests

- `scripts/test-sshd.sh` startet einen OpenSSH-Testserver auf 127.0.0.1:2222 (Linux, root)
- `MUNZ_TEST_SSH_PORT=2222 cargo test --lib` im Ordner `src-tauri`: Tresor, Manipulation, Passwort-Login, Host-Key neu/bekannt/geändert, ed25519 mit Passphrase, RSA, Key-Reparatur, SFTP-Operationen, paralleler Upload/Download mit 8 Verbindungen und SHA-256, Konflikte, erhaltene Rechte, Abbrechen, VS-Code-Synchronisierung
- `e2e/run.mjs`: kompletter Durchlauf der echten App unter Linux mit tauri-driver (Einrichtung, Server, Verbinden, Sperre, Wiederherstellung, Key-Import). Unter Linux ersetzt ein Entwicklungs-Stub Windows Hello
- `e2e/sftp.mjs`: SFTP-Tab in der echten App (Ordner-Abfrage, 80-MB-Upload in 5 Teilen mit SHA-256, Konflikt-Dialog, chmod, Download per Ziehen, VS-Code-Bearbeitung mit automatischem Upload, neuer Ordner und Umbenennen direkt in der Liste, Aufräumen)
- `e2e/designs.mjs`: alle sieben Designs nacheinander (Serverliste, Terminal, SFTP mit Upload, Schnellsuche, Einstellungen, Sperre). Setzt den Zustand von `run.mjs` voraus
- `e2e/phase3.mjs`: Split-View per Tastatur und Strg+K, Bereich wechseln, Suche, Mitschnitt (Datei ohne Steuerzeichen), Broadcast an 3 Terminals mit Rückfrage, Snippet auf 2 Servern im Hintergrund, Snippet im Terminal mit vorbelegtem Wert, Bereich schließen, Split in allen Designs
- `e2e/phase4.mjs`: Server mit Status, Dienst und Tunnel anlegen, Status-Zeile, Detail, PM2 neu starten/stoppen/starten mit Rückfrage (PM2-Attrappe in /usr/local/bin/pm2), Logs mit Suche und Live folgen, automatischer Tunnel mit Terminal (SSH-Banner über den Tunnel), Ende mit dem letzten Terminal, Tunnel per Knopf, SOCKS5, belegter Port, alle Designs
- `e2e/phase5-sync.mjs`: Sync anlegen, erster Abgleich in beide Richtungen mit Ausnahmen, Konflikt beide behalten, Ordner-Löschung mit Rückfrage, Automatik lädt lokale Änderung hoch, Automatik meldet Löschung statt zu löschen, Wiederherstellen, Knopf im SFTP
- `e2e/phase5-backup.mjs`: Export mit Passwort-Prüfung, keine Klartexte in der Datei, falsches Passwort, erneuter Import ohne Doppelte, Unterschied mit "beide behalten", Import in leeren Tresor
- `src-tauri/src/tests_export.rs`: Verschlüsselung, Auswahl, Umschreiben der IDs, doppelte Einträge, Ports, Passwörter, Einstellungen
- `src-tauri/src/tests_sync.rs`: Planung aller Fälle, Ausnahmen, Live-Sync gegen den Test-Server
- `src-tauri/src/migrate.rs`: Umzug des alten Datenordners, Zusammenführen ohne Überschreiben
- `src-tauri/src/safename.rs`, `tests_sftp::live_malicious_names_are_skipped`: Dateinamen mit Backslash, Laufwerk und Gerätenamen vom echten Testserver
- `e2e/measure.mjs`: Ladezeit mehrerer Builds im Wechsel (`MUNZ_APPS=a,b RUNS=8`)

## Website-Aufnahmen

Die Bilder und das Terminal-Video auf tools.munz-its.de sind echte Aufnahmen der App im Design Basalt.

```
bash scripts/demo-server.sh
rm -rf /root/.local/share/de.munzits.munzssh
DISPLAY=:99 node e2e/website-shots.mjs
```

Ergebnis in `e2e/shots/web-*`. Zuschnitt und WebP in `website/public/img/` (siehe Commit "Website: echte Aufnahmen"). Das Video wird mit ffmpeg aus Xvfb aufgenommen, das Fenster liegt bei 1400x900 mittig auf 40,40.

## Windows-Build unter Linux

```
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin
npx tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle
```

Ergebnis: `src-tauri/target/x86_64-pc-windows-msvc/release/munz-ssh.exe`
