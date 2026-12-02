# Munz Tools: Design

Gilt für alle Munz Tools. Übergeordnete Regeln stehen in [OEKOSYSTEM.md](OEKOSYSTEM.md). Vorlage im Code: `tools/munz-ssh/src/theme.ts` und `tools/munz-ssh/src/styles.css`.

## Marke

- Munz Tools ist eine Untermarke von Munz IT Service mit eigenem Design: Graphit und die Klammern aus dem Logo-Paket, nicht das Firmen-Blau und nicht das Pixel-M
- Logo und App-Icons nur aus dem Logo-Paket in `docs/brand/`. Gleiche Klammern, Inhalt je Tool
- Namen und Logos sind von der Code-Lizenz ausgenommen, siehe [TRADEMARKS.md](../TRADEMARKS.md)

## Grundfarben

| Name | Wert |
|---|---|
| Graphit (Hintergrund dunkel) | `#17181B` |
| Fläche | `#1E2024` |
| Linie | `#2C2F35` |
| Text hell | `#ECEDEF` |
| Text gedämpft | `#A0A4AC` |
| Fast-Weiß (Hintergrund hell) | `#FCFCFD` |
| Text dunkel | `#16181C` |

Keine Akzentfarbe im Standard-Design Basalt. Die anderen Designs haben je eine eigene, ruhige Akzentfarbe.

## Schriften

- Tools: IBM Plex Sans für Text, JetBrains Mono für Daten (Adressen, Pfade, Terminal)
- Nur latin und latin-ext, im Tool selbst eingebunden. Keine Schriften aus dem Netz

## Die sieben Designs

Jedes Design hat einen eigenen Rahmen und eine eigene Startseite, nicht nur andere Farben. Ids sind in allen Tools gleich.

| Id | Name | Aufbau | Fenster unter Windows 11 |
|---|---|---|---|
| `basalt` | Basalt (Standard) | schmale Leiste mit Symbol und Text, runde Tabs, ruhige Liste | normal |
| `werkbank` | Werkbank | Seitenleiste mit Gruppen, Tabelle, Bernstein | normal |
| `leitstand` | Leitstand | Befehlsleiste oben, Liste mit Detailansicht, Kupfer | normal |
| `konsole` | Konsole | Tabs ganz oben, große Suchleiste, Einträge als Karten, Blau | normal |
| `glass` | Liquid Glass | schwebende Glasflächen | Acryl |
| `win11` | Windows 11 nativ | Tabs oben, Navigation wie Windows | Mica |
| `hell` | Hell | helle Farben, Navigation oben als Text | normal, helle Titelleiste |

Designs tragen keine Namen fremder Produkte.

## Bedienelemente

- Eigene Elemente statt Windows-Standard: Auswahllisten, Checkboxen, Zahlenfelder, Hinweise (Tooltips), Rechtsklick-Menü in Textfeldern
- Ein Hauptknopf pro Bereich
- Dialoge nur für Entscheidungen. Bearbeiten in Schubladen (Drawer) oder direkt in der Liste
- Erfolg zeigt sich an der Stelle selbst. Meldungen (Toasts) nur für Fehler und für Dinge außerhalb des Blickfelds
- Esc schließt immer zuerst die innerste offene Ebene

## Bewegung

- 120 bis 240 ms, weiches Abbremsen (ease-out), kein Nachfedern
- Aus, wenn in Windows "Animationen anzeigen" ausgeschaltet ist

## Regeln gegen AI-Slop

Keine Verläufe, kein Leuchten, keine Glas-Effekte außer in Liquid Glass, keine Symbol-Kästen über Überschriften, keine Großbuchstaben-Labels, keine Initialen-Kacheln, keine Schritt-Kreise.

## Barrierefreiheit

- Alles per Tastatur bedienbar, Fokusrahmen sichtbar bei Tastaturbedienung
- Textkontrast mindestens WCAG AA in allen Designs
- Symbol-Knöpfe haben eine Beschriftung für Screenreader (`aria-label`)
