# Munz SSH

SSH- und SFTP-Client für Windows 10 und 11 von Munz Tools. Terminal, Dateien, Serverstatus, Tunnel und Sync in einer App. Zugangsdaten verschlüsselt im Tresor, Entsperren mit Windows Hello.

Kostenlos, Open Source (GPL-3.0-only), kein Konto, Daten bleiben lokal, keine Telemetrie. Download: [tools.munz-its.de/munz-ssh](https://tools.munz-its.de/munz-ssh)

SSH and SFTP client for Windows 10 and 11 by Munz Tools. Free, open source (GPL-3.0-only), no account, data stays local, no telemetry.

## Entwicklung / Development

```
npm ci
npm run tauri dev          # App im Entwicklungsmodus / dev mode
npm run lint               # oxlint
npm run check:i18n         # de.json und en.json vollständig / complete
npm run check:licenses     # Lizenzen aller ausgelieferten Pakete / licences of shipped packages
npm run licenses           # Fremdlizenzen der Info-Seite neu erzeugen / regenerate third-party list
npm run build:installer    # Installer ohne Update-Signatur / installer without update signature
```

Tests: `cd src-tauri; cargo test` (SSH-Tests mit `scripts/test-sshd.sh` und `MUNZ_TEST_SSH_PORT=2222`),
Oberflächentests in `e2e/` (Linux, tauri-driver, Xvfb, Testdaten mit `scripts/e2e-fixtures.sh`).

Release: Actions, "Release Munz SSH" (siehe `.github/workflows/release-munz-ssh.yml`).

Plan, Entscheidungen und Tests / plan, decisions and tests: [docs/PLAN.md](docs/PLAN.md). Änderungen / changes: [CHANGELOG.md](CHANGELOG.md).
