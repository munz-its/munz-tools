// SPDX-License-Identifier: GPL-3.0-only
// Eigener Icon-Satz für Munz SSH: 24er Raster, 1,25 px Strich, runde Enden.
const PATHS = {
  server: '<rect x="3.5" y="4.5" width="17" height="6.5" rx="1.5"/><rect x="3.5" y="13" width="17" height="6.5" rx="1.5"/><path d="M7 7.75h.01M7 16.25h.01"/>',
  key: '<circle cx="8" cy="15.5" r="3.5"/><path d="M10.5 13 19 4.5M16 7.5l2.5 2.5M13.8 9.7l1.6 1.6"/>',
  shield: '<path d="M12 3.5 19 6v5.4c0 4.2-2.9 7.7-7 9.1-4.1-1.4-7-4.9-7-9.1V6z"/><path d="m9.2 12.2 2 2 3.8-4"/>',
  sliders: '<path d="M4 7.5h8.5M16.5 7.5H20M4 16.5h3.5M11.5 16.5H20"/><circle cx="14.5" cy="7.5" r="2"/><circle cx="9.5" cy="16.5" r="2"/>',
  lock: '<rect x="5" y="10.5" width="14" height="10" rx="2"/><path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5"/>',
  search: '<circle cx="10.5" cy="10.5" r="6"/><path d="m19.5 19.5-4.6-4.6"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  terminal: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="m7.5 9.5 3 2.5-3 2.5M12.5 15h4"/>',
  folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.8l2 2h7.2a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  file: '<path d="M6.5 3.5h7l4 4v13h-11z"/><path d="M13.5 3.5v4h4"/>',
  upload: '<path d="M12 15V4.5M7.5 9 12 4.5 16.5 9M5 19.5h14"/>',
  download: '<path d="M12 4.5V15M7.5 10.5 12 15l4.5-4.5M5 19.5h14"/>',
  refresh: '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5V8.5h-4"/>',
  sync: '<path d="M4.5 10a7.5 7.5 0 0 1 13.2-3.8M19.5 4v4h-4M19.5 14a7.5 7.5 0 0 1-13.2 3.8M4.5 20v-4h4"/>',
  arrowUp: '<path d="M12 19V5M6 11l6-6 6 6"/>',
  arrowDown: '<path d="M12 5v14M6 13l6 6 6-6"/>',
  up: '<path d="m6.5 14.5 5.5-5.5 5.5 5.5"/>',
  down: '<path d="m6.5 9.5 5.5 5.5 5.5-5.5"/>',
  right: '<path d="m9.5 6.5 5.5 5.5-5.5 5.5"/>',
  x: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
  star: '<path d="m12 4 2.4 5 5.4.6-4 3.7 1.1 5.4L12 16l-4.9 2.7 1.1-5.4-4-3.7 5.4-.6z"/>',
  pencil: '<path d="M5 19l1-4.3 9.6-9.6a2 2 0 0 1 2.8 2.8L8.8 17.5z"/><path d="M13.8 6.9l2.8 2.8"/>',
  trash: '<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.9 13h9.2l.9-13"/>',
  eye: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.6"/>',
  home: '<path d="M4 11.5 12 4.8l8 6.7M6.3 9.6V19.5h11.4V9.6"/>',
  drive: '<rect x="3.5" y="13.5" width="17" height="6" rx="1.5"/><path d="M5.2 13.5 7.6 5.5h8.8l2.4 8M16.5 16.5h.01"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="1.5"/><path d="M15.5 8.5V6a1.5 1.5 0 0 0-1.5-1.5H6A1.5 1.5 0 0 0 4.5 6v8A1.5 1.5 0 0 0 6 15.5h2.5"/>',
  more: '<path d="M6 12h.01M12 12h.01M18 12h.01"/>',
  check: '<path d="m5.5 12.5 4 4 9-9"/>',
  alert: '<path d="M12 4.5 20.5 19.5h-17z"/><path d="M12 10v4M12 16.8h.01"/>',
  finger: '<path d="M8.2 19.2c1.4-1.9 2.3-4.3 2.3-7.2a1.5 1.5 0 0 1 3 0c0 1.3-.1 2.6-.4 3.8M5.6 16.5c.8-1.4 1.3-2.9 1.3-4.5a5.1 5.1 0 0 1 10.2 0c0 2.8-.6 5.5-1.7 7.8M5 9a7.4 7.4 0 0 1 14.2 1.2"/>',
  tag: '<path d="M3.8 11.6V4.8a1 1 0 0 1 1-1h6.8l8.6 8.6a1 1 0 0 1 0 1.4l-6.8 6.8a1 1 0 0 1-1.4 0z"/><path d="M8 8h.01"/>',
  arrow: '<path d="M4.5 12h15M14 6.5l5.5 5.5-5.5 5.5"/>',
  split: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M12 4.5v15"/>',
  link: '<path d="M10 14a3.5 3.5 0 0 0 5 0l3-3a3.5 3.5 0 0 0-5-5l-1 1M14 10a3.5 3.5 0 0 0-5 0l-3 3a3.5 3.5 0 0 0 5 5l1-1"/>',
  eyeOff: '<path d="M3.5 3.5l17 17"/><path d="M10.4 6.1A9.6 9.6 0 0 1 12 6c6 0 9.5 6 9.5 6a16.8 16.8 0 0 1-3.1 3.7M6.6 7.3C4 9 2.5 12 2.5 12S6 18.5 12 18.5c1.6 0 3-.4 4.3-1"/><path d="M9.9 10a2.6 2.6 0 0 0 3.8 3.7"/>',
  filePlus: '<path d="M6.5 3.5h7l4 4v13h-11z"/><path d="M13.5 3.5v4h4M12 11v6M9 14h6"/>',
  folderPlus: '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.8l2 2h7.2a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/><path d="M12 10.5v6M9 13.5h6"/>',
  code: '<path d="m8.5 7.5-4.5 4.5 4.5 4.5M15.5 7.5l4.5 4.5-4.5 4.5"/>',
  info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  monitor: '<rect x="3.5" y="4.5" width="17" height="11.5" rx="1.5"/><path d="M9 20h6M12 16v4"/>',
  pin: '<path d="M12 20.5s-6.5-5.8-6.5-10.8a6.5 6.5 0 0 1 13 0c0 5-6.5 10.8-6.5 10.8z"/><circle cx="12" cy="9.7" r="2.3"/>',
  left: '<path d="m14.5 6.5-5.5 5.5 5.5 5.5"/>',
  group: '<path d="M3.5 7.5a2 2 0 0 1 2-2h3.8l2 2h7.2a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/><path d="M3.5 10.5h17"/>',
  splitRow: '<rect x="3.5" y="4.5" width="17" height="15" rx="1.5"/><path d="M12 4.5v15"/>',
  splitCol: '<rect x="3.5" y="4.5" width="17" height="15" rx="1.5"/><path d="M3.5 12h17"/>',
  broadcast: '<circle cx="12" cy="12" r="1.6"/><path d="M8.6 8.6a4.8 4.8 0 0 0 0 6.8M15.4 8.6a4.8 4.8 0 0 1 0 6.8M5.8 5.8a8.8 8.8 0 0 0 0 12.4M18.2 5.8a8.8 8.8 0 0 1 0 12.4"/>',
  record: '<circle cx="12" cy="12" r="7.5"/><circle cx="12" cy="12" r="3" fill="currentColor" stroke="none"/>',
  play: '<path d="M8.5 5.8v12.4l10-6.2z"/>',
  activity: '<path d="M3.5 12h4l2.5-6.5 4 13 2.5-6.5h4"/>',
  tunnel: '<path d="M3.5 19.5V12a8.5 8.5 0 0 1 17 0v7.5M7.5 19.5V12a4.5 4.5 0 0 1 9 0v7.5M3.5 19.5h4M16.5 19.5h4"/>',
  stop: '<rect x="7" y="7" width="10" height="10" rx="1.5"/>',
  list: '<path d="M8.5 7h11M8.5 12h11M8.5 17h11M4.5 7h.01M4.5 12h.01M4.5 17h.01"/>',
} as const;

export type IconName = keyof typeof PATHS;

export function Icon(props: { name: IconName; size?: number; className?: string; title?: string }) {
  const size = props.size ?? 16;
  return (
    <svg
      className={`i ${props.className ?? ""}`}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={props.name === "more" ? 2.4 : 1.25}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden={props.title ? undefined : true}
      role={props.title ? "img" : undefined}
      aria-label={props.title}
      data-tip={props.title}
      dangerouslySetInnerHTML={{ __html: PATHS[props.name] }}
    />
  );
}
