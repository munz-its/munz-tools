# Mitmachen / Contributing

## Deutsch

Danke, dass du Munz Tools verbessern willst.

### Ablauf

1. Für größere Änderungen zuerst ein Issue öffnen und die Idee kurz beschreiben
2. Fork anlegen, Branch nach dem Schema `munz-<id>/<thema>`, z. B. `munz-ssh/tastenkuerzel`
3. Ein Pull Request pro Thema. Tests und Typprüfung müssen grün sein
4. Commit-Nachrichten mit Präfix, auf Deutsch oder Englisch, z. B. `munz-ssh: Tastenkürzel anpassbar`
5. Nach Prüfung und Freigabe wird gemergt

Die Regeln für alle Tools stehen in [docs/OEKOSYSTEM.md](docs/OEKOSYSTEM.md), das Design in [docs/DESIGN.md](docs/DESIGN.md).

### Developer Certificate of Origin (DCO)

Wir nutzen keine CLA. Stattdessen bestätigst du mit jedem Commit das [Developer Certificate of Origin 1.1](https://developercertificate.org/): Du hast das Recht, den Beitrag unter der Lizenz des Projekts (GPL-3.0-only) einzureichen.

Dazu trägt jeder Commit diese Zeile mit deinem echten Namen:

```
Signed-off-by: Vorname Nachname <mail@example.com>
```

Am einfachsten mit `git commit -s`. Fehlt die Zeile, schlägt die Prüfung im Pull Request fehl. Nachträglich ergänzen: `git commit --amend -s` oder `git rebase --signoff main`.

### Sicherheit

Sicherheitslücken nicht als Issue melden, siehe [SECURITY.md](SECURITY.md).

## English

Thanks for helping to improve Munz Tools.

### Process

1. For larger changes, open an issue first and describe the idea briefly
2. Fork, branch named `munz-<id>/<topic>`, e.g. `munz-ssh/shortcuts`
3. One pull request per topic. Tests and type checks must pass
4. Commit messages in German or English with prefix, e.g. `munz-ssh: customizable shortcuts`
5. Merged after review and approval

Rules for all tools: [docs/ECOSYSTEM.md](docs/ECOSYSTEM.md), design: [docs/DESIGN.md](docs/DESIGN.md).

### Developer Certificate of Origin (DCO)

We do not use a CLA. Instead, every commit certifies the [Developer Certificate of Origin 1.1](https://developercertificate.org/): you have the right to submit the contribution under the project's license (GPL-3.0-only).

Every commit carries this line with your real name:

```
Signed-off-by: First Last <mail@example.com>
```

Easiest with `git commit -s`. Without it the pull request check fails. To add it later: `git commit --amend -s` or `git rebase --signoff main`.

### Security

Do not report vulnerabilities as issues, see [SECURITY.md](SECURITY.md).
