# Munz SSH

SSH- und SFTP-Client für Windows 10 und 11 von Munz Tools. Terminal, Dateien, Serverstatus, Tunnel und Sync in einer App. Zugangsdaten verschlüsselt im Tresor, Entsperren mit Windows Hello.

Kostenlos, Open Source (GPL-3.0-only), kein Konto, Daten bleiben lokal, keine Telemetrie. Download: [tools.munz-its.de/munz-ssh](https://tools.munz-its.de/munz-ssh)

SSH and SFTP client for Windows 10 and 11 by Munz Tools. Free, open source (GPL-3.0-only), no account, data stays local, no telemetry.

## Verschlüsselung / Encryption

- Schlüsseltausch: zuerst hybride Post-Quanten-Verfahren (`mlkem768x25519-sha256`, `sntrup761x25519-sha512`, ML-KEM mit NIST-Kurven), danach klassisch. Die Statusleiste zeigt „PQC“ oder „Klassisch“, bei klassischen Servern kommt einmal eine Warnung. Liste: `KEX_ALGOS` in `src-tauri/src/ssh.rs`
- Host-Keys und Anmeldung: Ed25519, ECDSA, RSA mit SHA-2. Post-Quanten-Signaturen folgen, sobald OpenSSH sie ausliefert
- Tresor: AES-256-GCM, Tresor-Schlüssel 256 Bit. Entsperren mit Windows Hello plus DPAPI oder mit dem Wiederherstellungsschlüssel (Argon2id). Export: Argon2id und AES-256-GCM

Key exchange prefers hybrid post-quantum methods and falls back to classical ones with a one-time warning. Vault: AES-256-GCM, unlocked with Windows Hello plus DPAPI or the recovery key (Argon2id).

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
Oberflächentests in `e2e/` (Linux, tauri-driver, Xvfb, Testdaten mit `scripts/e2e-fixtures.sh`,
für `e2e/pqc.mjs` zusätzlich `scripts/test-sshd-classic.sh`).

Release: Actions, "Release Munz SSH" (siehe `.github/workflows/release-munz-ssh.yml`).

Plan, Entscheidungen und Tests / plan, decisions and tests: [docs/PLAN.md](docs/PLAN.md). Änderungen / changes: [CHANGELOG.md](CHANGELOG.md).
