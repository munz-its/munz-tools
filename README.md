# Munz Tools

Kostenlose Werkzeuge für Windows von Munz IT Service. Open Source, kein Konto, Daten bleiben lokal, keine Telemetrie.

[Deutsch](#deutsch) · [English](#english)

## Deutsch

### Tools

| Tool | Beschreibung | Download |
|---|---|---|
| [Munz SSH](tools/munz-ssh/) | SSH- und SFTP-Client mit Tresor, Terminal, Dateien, Status, Tunneln und Sync | [tools.munz-its.de/munz-ssh](https://tools.munz-its.de/munz-ssh) |

### Versprechen

- Kostenlos und Open Source (GPL-3.0-only)
- Kein Konto, keine Werbung, keine Telemetrie
- Deine Daten bleiben auf deinem Rechner. Die einzige Verbindung nach außen ist der Update-Check zu tools.munz-its.de (Server in der EU)

### Bauen

Voraussetzungen: Windows 10 oder 11, Node.js 22, Rust (stable), [Tauri-Voraussetzungen](https://tauri.app/start/prerequisites/).

```
cd tools/munz-ssh
npm ci
npm run build:installer
```

Ergebnis: Installer unter `tools/munz-ssh/src-tauri/target/release/bundle/nsis/`. Solche eigenen Builds haben keine Update-Signatur, Updates kommen nur bei offiziellen Releases.

### Mitmachen

Beiträge sind willkommen. Bitte lies vorher [CONTRIBUTING.md](CONTRIBUTING.md). Sicherheitslücken bitte nicht öffentlich melden, sondern wie in [SECURITY.md](SECURITY.md) beschrieben.

### Lizenz

Der Code steht unter der [GNU General Public License v3.0 only](LICENSE). Copyright (C) 2026 Munz IT Service.

Die Namen "Munz Tools", "Munz SSH" und weitere Tool-Namen sowie die Logos sind davon ausgenommen. Details in [TRADEMARKS.md](TRADEMARKS.md).

Regeln für alle Tools: [docs/OEKOSYSTEM.md](docs/OEKOSYSTEM.md), Design: [docs/DESIGN.md](docs/DESIGN.md).

## English

### Tools

| Tool | Description | Download |
|---|---|---|
| [Munz SSH](tools/munz-ssh/) | SSH and SFTP client with vault, terminal, files, status, tunnels and sync | [tools.munz-its.de/munz-ssh](https://tools.munz-its.de/munz-ssh) |

### Promise

- Free and open source (GPL-3.0-only)
- No account, no ads, no telemetry
- Your data stays on your computer. The only outbound connection is the update check to tools.munz-its.de (server in the EU)

### Build

Requirements: Windows 10 or 11, Node.js 22, Rust (stable), [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```
cd tools/munz-ssh
npm ci
npm run build:installer
```

Result: installer in `tools/munz-ssh/src-tauri/target/release/bundle/nsis/`. Your own builds have no update signature, updates only come with official releases.

### Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first. Do not report vulnerabilities publicly, follow [SECURITY.md](SECURITY.md).

### License

The code is licensed under the [GNU General Public License v3.0 only](LICENSE). Copyright (C) 2026 Munz IT Service.

The names "Munz Tools", "Munz SSH" and other tool names as well as the logos are excluded. See [TRADEMARKS.md](TRADEMARKS.md).

Rules for all tools: [docs/ECOSYSTEM.md](docs/ECOSYSTEM.md) (German original: [docs/OEKOSYSTEM.md](docs/OEKOSYSTEM.md)), design: [docs/DESIGN.md](docs/DESIGN.md).
