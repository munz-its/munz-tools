# Changelog Munz SSH

Neueste Version oben. Jede Version hat einen deutschen und einen englischen Teil.
Newest version first. Every version has a German and an English part.

## 2.1.0

### Deutsch

Übertragungen: stabiler
- Langsame Leitungen: Übertragungen brechen nicht mehr mit „Zeitüberschreitung bei der SFTP-Anfrage“ ab. Wie viele Daten pro Verbindung gleichzeitig angefragt sind, richtet sich jetzt nach dem gemessenen Tempo. Getestet mit einer nachgebildeten 2-Mbit/s-Leitung: 2.0.1 brach einen 20-MB-Download nach knapp 4 Minuten ab und schickte dabei das Dreifache der Datei über die Leitung, 2.1.0 ist nach 81 Sekunden fertig
- Hängende Verbindungen erkennt die App daran, dass 60 Sekunden lang gar keine Antwort kommt, nicht mehr an einem starren Limit pro Anfrage
- Nach einem Verbindungsabbruch geht es an der bestätigten Stelle weiter statt wieder bei Byte 0
- Vorübergehende Fehler (Leitung, Verbindung) werden bis zu 6-mal mit steigender Pause wiederholt, ein Versuch mit Fortschritt zählt nicht mit. Endgültige Fehler (keine Berechtigung, Datei fehlt, Speicher voll) werden sofort gemeldet
- Große Dateien bleiben auch nach einem Fehler geteilt und laufen nicht mehr über eine einzige Verbindung weiter
- Tresor: Während Übertragungen, Syncs oder Befehlsläufen sperrt die App nicht automatisch, weder nach Inaktivität noch bei Windows-Sperre. Die Sperre folgt direkt nach dem Ende der Aufgabe. Wird der Tresor von Hand gesperrt, pausiert die Warteschlange und läuft nach dem Entsperren weiter
- SHA-256-Prüfung: Zeitlimit nach Dateigröße und kein Hängen mehr bei Servern, die nur SFTP erlauben. Ist die Prüfung dort nicht möglich, bleibt die Datei erhalten (Größe geprüft) und die Liste zeigt einen Hinweis
- Behoben: Wurde die Stückgröße während einer laufenden Übertragung geändert, konnte ein Download unvollständig gespeichert werden
- Ordner-Sync: Bricht die Verbindung mitten im Lauf ab, verbindet der Sync neu und läuft einmal erneut, statt jede weitere Datei als Fehler zu melden

Übertragungen: schneller
- Neuer Automatikmodus (Standard, in den Einstellungen abschaltbar): Munz SSH startet mit 4 Verbindungen und nimmt weitere dazu, solange das gemessene Tempo steigt, bis höchstens 16. Bringt eine Stufe nichts, geht es zurück. Lehnt der Server weitere Verbindungen ab, bleibt es bei der aktuellen Zahl
- Viele kleine Dateien: Jede Verbindung überträgt bis zu 32 Dateien gleichzeitig statt nacheinander. Getestet mit 300 kleinen Dateien bei 60 ms Ping und 2 Verbindungen: Upload 2,9 statt 49 Sekunden, Download 0,7 statt 19 Sekunden
- Teilung im Automatikmodus nach der Zahl möglicher Verbindungen: etwa 2 Teile pro Verbindung, 16 MB bis 1 GB pro Teil. Eine 4,5-GB-Datei hat 32 Teile statt 280
- Manuell sind jetzt 1 bis 16 Verbindungen einstellbar
- Dateien, die während einer laufenden Übertragung dazukommen, bekommen freie Verbindungen sofort
- Eine große Datei belegt höchstens die Hälfte der Verbindungen, solange kleine Dateien warten
- Dateien ab 16 MB werden auch unter der Teilungsgrenze geteilt, wenn sonst Verbindungen frei blieben
- Stücke einer Datei laufen über dieselbe Verbindung ohne Pause weiter, statt die Datei für jedes Stück neu zu öffnen
- Kleine Dateien beim Upload: rund 5 statt 8 Anfragen nacheinander. Anlegen, Rechte und Zeit laufen über ein Handle
- Größere Blöcke bis 256 KB, wenn der Server es erlaubt
- Ordnerbäume: Einlesen und Anlegen der Ordner laufen parallel
- Verschlüsselung: AES-GCM wird vor ChaCha20 bevorzugt, auf PCs mit AES-Befehlen im Prozessor deutlich schneller. SSH, SFTP und Prüfsumme im Release-Build auf Tempo optimiert

Anzeige
- Die Transferliste zeigt Wiederholungen und den Hinweis „Pausiert: Tresor entsperren, um fortzusetzen“
- „Verbindungen“ zählt nur Verbindungen, die gerade übertragen. Das Tempo springt beim Start nicht mehr kurz nach oben
- Die Liste behält höchstens 2000 fertige Einträge und zeichnet nur sichtbare Zeilen
- Wiederholungen und Fehler stehen im Protokoll

### English

Transfers: more reliable
- Slow lines: transfers no longer abort with “SFTP request timed out”. How much data is requested at once per connection now follows the measured speed. Tested with a simulated 2 Mbit/s line: 2.0.1 aborted a 20 MB download after almost 4 minutes and sent three times the file over the line, 2.1.0 finishes in 81 seconds
- A hanging connection is detected when no answer at all arrives for 60 seconds, no longer by a fixed limit per request
- After a connection drop, the transfer continues from the confirmed position instead of starting again at byte 0
- Temporary errors (line, connection) are retried up to 6 times with increasing pauses, an attempt that made progress does not count. Permanent errors (permission denied, file missing, disk full) are reported immediately
- Large files stay split after an error and no longer continue over a single connection
- Vault: while transfers, syncs or command runs are active, the app does not lock automatically, neither after inactivity nor when Windows locks. It locks right after the task ends. If the vault is locked manually, the queue pauses and continues after unlocking
- SHA-256 check: timeout based on file size and no more hanging on SFTP-only servers. If the check is not possible there, the file is kept (size checked) and the list shows a note
- Fixed: changing the chunk size during a running transfer could store a download incompletely
- Folder sync: if the connection drops during a run, the sync reconnects and runs once more instead of reporting every further file as an error

Transfers: faster
- New automatic mode (default, can be turned off in the settings): Munz SSH starts with 4 connections and adds more while the measured speed rises, up to 16. If a step brings nothing, it goes back. If the server refuses more connections, it stays at the current number
- Many small files: each connection sends up to 32 files at the same time instead of one after another. Tested with 300 small files at 60 ms ping and 2 connections: upload 2.9 instead of 49 seconds, download 0.7 instead of 19 seconds
- Splitting in automatic mode follows the possible number of connections: about 2 parts per connection, 16 MB to 1 GB per part. A 4.5 GB file has 32 parts instead of 280
- Manual mode now allows 1 to 16 connections
- Files added during a running transfer get free connections immediately
- A large file uses at most half of the connections while small files are waiting
- Files from 16 MB are split even below the split threshold if connections would otherwise stay idle
- Chunks of a file continue over the same connection without a pause instead of reopening the file for every chunk
- Small file uploads: about 5 instead of 8 requests in sequence. Create, permissions and time go through one handle
- Larger blocks up to 256 KB if the server allows it
- Folder trees: reading and creating folders run in parallel
- Encryption: AES-GCM is preferred over ChaCha20, much faster on PCs with AES instructions. SSH, SFTP and checksums optimized for speed in the release build

Display
- The transfer list shows retries and the note “Paused: unlock the vault to continue”
- “Connections” only counts connections that are transferring. The speed no longer jumps up briefly at the start
- The list keeps at most 2000 finished entries and only draws visible rows
- Retries and errors are written to the log

## 2.0.1

### Deutsch

Sicherheit
- Mitschnitt: Ein Server konnte mit einer einzigen Steuersequenz die App zum Absturz bringen, solange ein Mitschnitt lief. Zeilen sind jetzt begrenzt und werden umbrochen
- Tunnel: „Stoppen“ beendet jetzt auch alle offenen Verbindungen sofort. Höchstens 256 gleichzeitige Verbindungen pro Tunnel, SOCKS5-Handshake mit Zeitlimit
- Sync: Ein bestätigtes „Ordner löschen“ greift nur noch, wenn der Ordner unverändert ist. Neue oder geänderte Dateien darin bleiben erhalten
- Sync, Download und Bearbeiten schreiben nicht mehr durch Verknüpfungen (Symlinks, Junctions) im Zielordner
- Host-Keys: Fragen zwei Verbindungen gleichzeitig nach demselben Server, überschreibt eine veraltete Bestätigung keinen neueren Schlüssel mehr
- SSH-Aufbau mit Zeitlimit, auch wenn ein Server nach der TCP-Verbindung schweigt. Die Zeit für die Host-Key-Rückfrage zählt nicht mit
- Import: Export-Dateien höchstens 32 MiB, Argon2-Werte aus fremden Dateien enger begrenzt
- Hinweis beim Start eines Mitschnitts, dass er Klartext speichert

Geändert
- Befehle ausführen: höchstens 16 Verbindungen gleichzeitig über alle Ausführungen
- Interne Abläufe gegen Rennen abgesichert (Sync-Worker, Sitzungs- und Ausführungs-IDs, temporäre Dateien)
- Build- und Release-Workflows nutzen fest gepinnte Actions, Oberflächentests sind jetzt Pflicht
- Tauri 2.13 und aktuelle, kompatible Versionen aller Abhängigkeiten

### English

Security
- Recording: a server could crash the app with a single control sequence while a recording was running. Lines are now limited and wrapped
- Tunnels: “Stop” now also closes all open connections immediately. At most 256 concurrent connections per tunnel, SOCKS5 handshake with a timeout
- Sync: a confirmed “delete folder” only applies if the folder is unchanged. New or changed files inside are kept
- Sync, download and edit no longer write through links (symlinks, junctions) in the target folder
- Host keys: if two connections ask about the same server at once, an outdated confirmation no longer overwrites a newer key
- SSH setup has a timeout, even if a server goes silent after the TCP connection. Time spent on the host key prompt does not count
- Import: export files at most 32 MiB, tighter limits for Argon2 values from foreign files
- Notice when a recording starts that it is saved as plain text

Changed
- Run commands: at most 16 concurrent connections across all runs
- Internal flows hardened against races (sync workers, session and run IDs, temporary files)
- Build and release workflows use pinned actions, UI tests are now required
- Tauri 2.13 and current, compatible versions of all dependencies

## 2.0.0

### Deutsch

Neu
- Post-Quanten-Schutz für alle Verbindungen: Munz SSH verhandelt zuerst hybride Post-Quanten-Verfahren. ML-KEM-768 mit X25519 (OpenSSH ab 9.9), sntrup761 mit X25519 (OpenSSH 9.0 bis 9.8) und ML-KEM mit NIST-Kurven. Hybrid heißt: Der Schutz ist nie schwächer als der klassische Teil allein
- Anzeige „PQC“ oder „Klassisch“ in der Statusleiste jedes Terminals, mit Verfahren, Verschlüsselung und Host-Key beim Überfahren
- Einmalige Warnung pro Server, wenn er nur klassischen Schlüsseltausch kann. Nach „Gelesen“ bleibt es still. Verliert ein Server, der schon PQC konnte, den Schutz wieder, warnt Munz SSH erneut
- Server-Editor zeigt unter „Verschlüsselung“ den zuletzt ausgehandelten Schlüsseltausch, die Status-Übersicht einen Hinweis bei Servern ohne Post-Quanten-Schutz
- Windows-Hello-Zugang zum Tresor zusätzlich an die Windows-Anmeldung gebunden (DPAPI). Vorhandene Tresore stellen beim nächsten Entsperren mit Windows Hello automatisch um

Geändert
- Feste Reihenfolge der Schlüsseltausch-Verfahren, Post-Quanten-Verfahren immer zuerst. Die klassischen Verfahren bleiben wie bisher, ältere Router und NAS sind weiter erreichbar
- russh 0.66.1 mit zwei Sicherheitskorrekturen der Bibliothek
- Der Stand des Schlüsseltauschs geht mit den bekannten Hosts in die Export-Datei

Wichtig
- Nach der Umstellung des Windows-Hello-Zugangs öffnen ältere Versionen den Tresor nur noch mit dem Wiederherstellungsschlüssel
- Wird das Windows-Passwort zurückgesetzt (nicht geändert), entsperrt Windows Hello den Tresor nicht mehr. Dann mit dem Wiederherstellungsschlüssel entsperren und Windows Hello neu verknüpfen

### English

New
- Post-quantum protection for all connections: Munz SSH negotiates hybrid post-quantum methods first. ML-KEM-768 with X25519 (OpenSSH 9.9 and later), sntrup761 with X25519 (OpenSSH 9.0 to 9.8) and ML-KEM with NIST curves. Hybrid means the protection is never weaker than the classical part alone
- “PQC” or “Classical” in every terminal's status bar, with method, cipher and host key on hover
- One-time warning per server that only supports a classical key exchange. After “Got it” it stays quiet. If a server that had PQC loses it again, Munz SSH warns again
- The server editor shows the last negotiated key exchange under “Encryption”, the status overview flags servers without post-quantum protection
- The vault's Windows Hello access is now also bound to the Windows sign-in (DPAPI). Existing vaults switch over automatically on the next Windows Hello unlock

Changed
- Fixed order of key exchange methods, post-quantum methods always first. The classical methods stay as before, older routers and NAS remain reachable
- russh 0.66.1 with two security fixes in the library
- The key exchange state is included with known hosts in the export file

Important
- After the Windows Hello access has switched over, older versions open the vault only with the recovery key
- If the Windows password is reset (not changed), Windows Hello no longer unlocks the vault. Unlock with the recovery key and link Windows Hello again

## 1.1.0

### Deutsch

Neu
- Open Source unter GPL-3.0-only, Quellcode auf GitHub
- Installer für Windows pro Nutzer, ohne Adminrechte, mit Startmenü-Eintrag und Deinstallation
- Updates in der App: Munz SSH sucht beim Start und alle 6 Stunden, lädt nach Klick, installiert still und startet neu. Abschaltbar unter Einstellungen → Updates
- Umstiegshilfe: Server, Keys und Passwörter aus WinSCP, PuTTY, OpenSSH und FileZilla übernehmen, auch automatisch beim ersten Start
- Englisch als zweite Sprache, Auswahl unter Einstellungen → Allgemein (Automatisch, Deutsch, English)
- Einstellungen als Seiten: Allgemein, Tresor und Sicherheit, Terminal, Dateien, Status, Sicherung, Design, Tastenkürzel, Windows, Updates, Info
- Alle Tastenkürzel lassen sich ändern, abschalten und zurücksetzen, mit Konfliktprüfung. Im Terminal bleiben Shell-Kürzel wie Strg+C, Strg+K und Strg+R bei der Shell
- Info-Seite mit Version, Startzeit, Lizenz, Quellcode, Fremdlizenzen, Kontakt und „Logs öffnen“
- Protokoll unter %APPDATA%\de.munzits.munzssh\logs\ (höchstens 5 Dateien zu 1 MB, ohne Passwörter und Schlüssel, bleibt auf dem Rechner)
- Beim Schließen nachfragen, wenn noch Verbindungen, Tunnel oder Syncs laufen
- Bewegung reduzieren folgt Windows oder lässt sich fest ein- oder ausschalten

Geändert
- Das Design „Termius-Stil“ heißt jetzt „Konsole“. Wer es gewählt hatte, startet einmal mit Basalt
- Bessere Lesbarkeit: gedämpfte Texte in allen sieben Designs mit Kontrast nach WCAG AA
- Symbolknöpfe haben Namen für Screenreader
- Erfolge stehen direkt an der Stelle, an der sie passiert sind
- settings.json und vault.json werden atomar gespeichert, mit Sicherung als .bak.json. Ist eine Datei beschädigt, nimmt Munz SSH die Sicherung
- Strengere Content Security Policy

Behoben
- FileZilla-Import: Namen mit &, < oder > werden richtig übernommen

### English

New
- Open source under GPL-3.0-only, source code on GitHub
- Windows installer per user, without admin rights, with Start menu entry and uninstaller
- In-app updates: Munz SSH checks at start and every 6 hours, downloads after a click, installs silently and restarts. Can be turned off under Settings → Updates
- Import assistant: take over servers, keys and passwords from WinSCP, PuTTY, OpenSSH and FileZilla, also automatically on first start
- English as a second language, chosen under Settings → General (Automatic, Deutsch, English)
- Settings as pages: General, Vault and security, Terminal, Files, Status, Backup, Design, Keyboard shortcuts, Windows, Updates, About
- Every keyboard shortcut can be changed, turned off and reset, with conflict check. In the terminal, shell keys like Ctrl+C, Ctrl+K and Ctrl+R stay with the shell
- About page with version, startup time, licence, source code, third-party licences, contact and "Open logs"
- Log under %APPDATA%\de.munzits.munzssh\logs\ (at most 5 files of 1 MB, without passwords and keys, stays on your computer)
- Ask before closing when connections, tunnels or syncs are still running
- Reduced motion follows Windows or can be turned on or off

Changed
- The design "Termius style" is now called "Console". If you had chosen it, Munz SSH starts once with Basalt
- Better readability: muted texts in all seven designs meet WCAG AA contrast
- Icon buttons have names for screen readers
- Success messages appear right where something happened
- settings.json and vault.json are saved atomically, with a backup as .bak.json. If a file is damaged, Munz SSH uses the backup
- Stricter Content Security Policy

Fixed
- FileZilla import: names with &, < or > are taken over correctly

## 1.0.0

### Deutsch

- Erste Version: SSH-Terminal mit Tabs und geteilten Bereichen, SFTP mit zwei Spalten, Tresor mit Windows Hello, Status-Übersicht, Tunnel, Sync, Snippets, Export und Import, sieben Designs

### English

- First version: SSH terminal with tabs and split panes, two-column SFTP, vault with Windows Hello, status overview, tunnels, sync, snippets, export and import, seven designs
