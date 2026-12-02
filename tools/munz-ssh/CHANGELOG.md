# Changelog Munz SSH

Neueste Version oben. Jede Version hat einen deutschen und einen englischen Teil.
Newest version first. Every version has a German and an English part.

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
