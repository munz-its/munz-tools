# Munz Tools: Ecosystem

Binding rules for all Munz Tools. As of 2026-12-02 (DCO instead of CLA, Konsole theme). Applies to every existing and new tool. If a tool deviates, the tool is changed, not the rule. Changes to this document require Mert's approval. The German version (`docs/OEKOSYSTEM.md`) is authoritative.


## 1. Brand and promise

- **Munz Tools** is the sub-brand of Munz IT Service for free tools
- Every tool promises: **free, open source, no account, data stays local, no telemetry**. The only outbound connection is the update check to tools.munz-its.de (server in the EU)
- License: **GPL-3.0-only** for all tool code. Copyright holder: Munz IT Service. Header in code files: `SPDX-License-Identifier: GPL-3.0-only`
- Names and logos ("Munz Tools", "Munz SSH", "Munz Design" etc., logo pack) are excluded from the license. See `TRADEMARKS.md`. Forks may use the code but must not appear under these names or logos
- Deliberate difference from the company design: Munz Tools uses graphite and the bracket logos instead of blue `#1F5EFF` and the pixel M
- Logo: brackets with tool-specific content (Munz SSH: prompt, Munz Design: crosshair or pixel grid). Only original files from the logo pack

## 2. Naming scheme

Everything derives from the short name `<id>` (e.g. `ssh`, `design`):

| What | Scheme | Example |
|---|---|---|
| Display name | Munz X | Munz Design |
| Repo folder | `tools/munz-<id>/` | `tools/munz-design/` |
| Executable | `munz-<id>.exe` | `munz-design.exe` |
| Installer | `munz-<id>-<version>-setup.exe` | `munz-design-0.1.0-setup.exe` |
| Identifier | `de.munzits.munz<id>` | `de.munzits.munzdesign` |
| Data folder | `%APPDATA%\de.munzits.munz<id>\` | |
| Output folder | `<Known folder>\Munz X\` | `Pictures\Munz Design\` |
| Release tag | `munz-<id>-v<version>` | `munz-design-v0.1.0` |
| Release workflow | `release-munz-<id>.yml`, named "Release Munz X" | |
| Branch prefix | `munz-<id>/` | `munz-design/shortcuts` |
| Updater secrets | `TAURI_SIGNING_PRIVATE_KEY_MUNZ_<ID>` and `..._PASSWORD` | |
| Website page | `/munz-<id>` | `/munz-design` |
| Downloads | `/downloads/munz-<id>/` | |
| Update file | `/updates/munz-<id>/latest.json` | |
| Deep link (optional) | `munz-<id>://` | |

## 3. Repositories

### Public: `munz-its/munz-tools`

Starts completely empty, without old Git history.

```
munz-tools/
  README.md              German and English
  LICENSE                GPL-3.0-only
  TRADEMARKS.md          names and logos
  CONTRIBUTING.md        contribution process, DCO (Signed-off-by)
  SECURITY.md            report vulnerabilities to support@munz-its.de, not publicly
  CODE_SIGNING.md        once code signing is active
  docs/
    OEKOSYSTEM.md        German version
    ECOSYSTEM.md         this document
    DESIGN.md            themes, colors, controls
    brand/               logo pack
  shared/                later: shared core
  tools/
    munz-ssh/
    munz-design/
  .github/
    workflows/ci.yml
    workflows/release-munz-<id>.yml
    ISSUE_TEMPLATE/, PULL_REQUEST_TEMPLATE.md, dependabot.yml
```

### Private: website repo

Website tools.munz-its.de and its deployment. The website source stays private and contains no tool sources. Its name and setup are not part of the public repo; the release workflow only knows the target through the repository variable `WEBSITE_REPO`.

### Shared core

Until `shared/` exists, the core (themes, controls, settings, shortcuts, language, updater) is copied between tools. Copies stay identical: if one tool changes a core file, the change goes into all tools in the same pull request.

## 4. Git workflow

- Branch, review, approval by Mert, merge into `main`. Never commit directly to `main`
- Branch names: `munz-<id>/<topic>`, cross-cutting work `docs/<topic>` or `shared/<topic>`
- Commit messages with prefix: `munz-ssh: Tastenkürzel anpassbar`. German within the team, external contributors may also write in English
- One pull request, one topic
- External contributions: every commit carries a `Signed-off-by` line under the Developer Certificate of Origin (DCO, `git commit -s`), checked by CI. There is no CLA, every contribution stays GPL-3.0-only. Workflows from external pull requests only run after approval and never see secrets

### GitHub settings (public repo)

- `main` protected: pull requests only, checks must pass
- Actions: approval required for workflows from external contributors
- Environment `release` with Mert as required reviewer. Signing keys live only there
- Private vulnerability reporting on, Dependabot on
- Two-factor authentication for everyone with write access

## 5. Technology

- Tauri 2, Rust, React 19 with TypeScript, zustand
- Target: Windows 10 and 11, x64
- Fonts in tools: IBM Plex Sans and JetBrains Mono, latin and latin-ext only, bundled
- No content loaded from the internet at runtime (no CDNs, no external web fonts)

### Tool layout

```
tools/munz-<id>/
  README.md, CHANGELOG.md, package.json
  src/
    App.tsx, boot.ts, theme.ts, motion.ts, store.ts
    i18n/            de.json, en.json, helper t()
    shell/           frames for all themes
    ui/              Select, NumberField, GlobalUi, menus
    overlays/        Modal, Drawer, Palette
    settings/        settings pages
    <module>/        tool-specific
  src-tauri/
    src/             main.rs, lib.rs, effects.rs, settings.rs, shortcuts.rs, logging.rs, updater.rs
    capabilities/    least privilege
    icons/
    tauri.conf.json
  e2e/
  docs/PLAN.md
```

## 6. Required building blocks

- **All seven themes**: Basalt (default), Werkbank, Leitstand, Konsole, Liquid Glass, Windows 11 native, Hell. Same ids (`basalt`, `werkbank`, `leitstand`, `konsole`, `glass`, `win11`, `hell`). Themes never carry names of other products. Each theme is fully built per tool, with its own frame and start page, not just different colors
- **Command palette** on Ctrl+K
- **Settings** in fixed order: General, tool-specific pages, Theme, Shortcuts, Windows, Updates, About
- **About page**: version, startup time, license GPL-3.0-only, source link, third-party licenses, trademark notice, contact support@munz-its.de, "Open logs" button
- **Single instance**: a second launch brings the running window to the front
- **Tray and autostart** only if the tool must work in the background (e.g. global shortcuts). Then autostart on by default, can be turned off, starts in tray. Otherwise no tray, no autostart
- **Window** stays hidden until the first frame is ready, shown after 3 seconds at the latest

## 7. Design and interaction

- Details in `docs/DESIGN.md`
- Anti AI-slop rules: no gradients, no glow, no glass effects (except Liquid Glass), no icon boxes above headings, no all-caps labels, no initial tiles, no step circles, one primary button per area, dialogs only for decisions
- Success shows in place. Notifications only for errors and things out of view
- Motion 120 to 240 ms, smooth ease-out, no overshoot. Off when Windows "reduce motion" is set
- Custom controls instead of Windows defaults (selects, checkboxes, number fields, tooltips, context menu in text fields)
- Esc always closes the innermost open layer first

### Accessibility

- Fully keyboard operable, focus ring visible when using the keyboard
- Text contrast at least WCAG AA in all themes
- Icon buttons have labels for screen readers

## 8. Language

- UI in German. English is prepared from the start
- No hard-coded text. All strings via keys in `src/i18n/de.json` and `en.json`, including strings from Rust (tray, notifications, dialogs)
- Setting under General: Automatic (system language), Deutsch, English. English is only offered once the translation is complete
- CI check: both files have the same keys

## 9. Keyboard shortcuts

- Every shortcut has a default and can be changed, disabled and reset (single and all) under Settings → Shortcuts
- Change: click the field, press the combination, Esc cancels
- Conflict check: duplicates within the tool, known Windows shortcuts, and for global shortcuts whether Windows rejects the registration. Conflicts shown at the field
- No defaults with Ctrl+Alt plus keys that produce AltGr characters on German keyboards (Q, E, M, 2, 3, 7, 8, 9, 0, ß, +, <)
- No global defaults that are common in other apps (e.g. Ctrl+Shift+S)
- Ctrl+K is the command palette in all tools
- Stored in `settings.json`

## 10. Storage

| What | Location |
|---|---|
| Settings | `%APPDATA%\de.munzits.munz<id>\settings.json` |
| Tool data (vault, history etc.) | `%APPDATA%\de.munzits.munz<id>\` |
| Logs | `%APPDATA%\de.munzits.munz<id>\logs\` |
| User output | `<Known folder>\Munz X\<module>\`, configurable |
| Program | installer location (per user, no admin rights) |

- If a location changes, the app migrates the data on first start
- Important files are written atomically (temp file, then rename) and have a `.bak.json` backup
- Logs: at most 5 files of 1 MB, no passwords, keys, tokens or user file contents. No upload. Users can open and share them themselves

### Uninstall

- Removes program, start menu entry and autostart
- Asks whether to delete the data folder too. Default: no
- Output folders are never deleted

## 11. Security and privacy

- No secrets in code or repo. Signing keys and tokens only as GitHub secrets
- Strict CSP, no remote resources, minimal Tauri permissions per window
- No infrastructure details in the public repo (server IP, ports, deploy setup)
- CI checks on every pull request: `cargo audit`, `npm audit`, secret scan (gitleaks), dependency licenses
- Full security review before every 1.0 and every new major version: findings by severity, approval by Mert, then implementation
- Vulnerabilities are reported via `SECURITY.md` to support@munz-its.de, not as public issues

## 12. Versioning

- SemVer per tool, independent of each other
- 0.x during development. 1.0.0 only after the security review
- Version identical in `package.json`, `Cargo.toml` and `tauri.conf.json`. The release workflow fails if they differ
- `CHANGELOG.md` per tool, German and English, newest first. No entry, no release

## 13. Delivery and updates

- Per-user NSIS installer without admin rights. Creates start menu entry and uninstaller, includes the license text
- Updates come only from our own server tools.munz-its.de, not directly from GitHub
- Updates are signed with the Tauri updater. **One key per tool**

### Release process

1. Mert runs "Release Munz X" in the public repo with version and notes (German and English)
2. The workflow runs in the `release` environment and waits for Mert's approval
3. Checks: versions match, changelog entry exists, tests pass, licenses OK
4. Build on `windows-latest`, installer and update signature, later code signing
5. GitHub release with tag `munz-<id>-v<version>`: installer, `.sig`, `SHA256SUMS`
6. The workflow triggers the website deploy in the private website repo (token `WEBSITE_DISPATCH_TOKEN`, scoped to that repo, "Actions" permission only; target from the variable `WEBSITE_REPO`)
7. The website deploy fetches the files from the public release, places them under `/downloads/munz-<id>/` and generates `/updates/munz-<id>/latest.json`. The last two versions are kept
8. Check: download and `latest.json` are reachable

### In the app

- Check on start and every 6 hours, can be turned off under Settings → Updates
- Banner "Version X available", "Check for updates" button under Updates
- Warning when something is running (e.g. open connections, active recording)
- Download with progress, silent install, restart

### Code signing (planned)

- Goal: free signing through the SignPath Foundation to remove the SmartScreen warning
- Conditions as currently known: no proprietary components, fully automated build in GitHub Actions from the public repo, two-factor authentication, code signing policy in the repo, manual approval of every signing, at least one prior release
- Consequence: the certificate names "SignPath Foundation" as publisher, not Munz IT Service
- Until then the FAQ explains the SmartScreen warning

## 14. Website (private)

- One page per tool at `/munz-<id>`: description, download, version, size, SHA-256, link to source and license
- Measurements (startup, RAM, download) are entered by Mert, rounded up, no decimals
- FAQ with SmartScreen notice while unsigned
- Imprint with the c/o address in Hamburg. No private addresses, tax number or bank details
- Privacy policy mentions the update check (fetching `latest.json` and downloads)

## 15. Quality

- Rust tests for logic, e2e tests for all seven themes
- 20-point checklist from Voxely before every release
- Measure startup time, RAM and size before every release
- Results backed by tests or screenshots

## 16. Legal

- GPL-3.0-only notices, trademark notice (`TRADEMARKS.md`) and the DCO rule are reviewed by a lawyer before the first publication
- Legal texts are never described as "legally safe"
- Dependencies only with GPL-3.0 compatible licenses (e.g. MIT, Apache 2.0, BSD, LGPL, MPL 2.0)
- Bundled programs (e.g. ffmpeg) are listed with their license on the About page and in the installer
