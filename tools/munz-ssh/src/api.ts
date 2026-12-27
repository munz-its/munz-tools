// SPDX-License-Identifier: GPL-3.0-only
import { Channel, invoke } from "@tauri-apps/api/core";

export type AuthMethod = "password" | "key";

export interface VaultStatus {
  initialized: boolean;
  unlocked: boolean;
  hello_supported: boolean;
}

export interface Server {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  auth: AuthMethod;
  has_password: boolean;
  key_id: string | null;
  group_id: string | null;
  tag_ids: string[];
  favorite: boolean;
  notes: string;
  created_at: number;
  last_used: number | null;
  sftp_start_dir: string;
  status_enabled: boolean;
  systemd_units: string[];
  tunnels: Tunnel[];
}

export interface Tunnel {
  id: string;
  name: string;
  kind: "local" | "socks";
  local_port: number;
  remote_host: string;
  remote_port: number;
  auto: boolean;
}

export interface MonData {
  hostname: string;
  os: string;
  cores: number;
  cpu: number | null;
  mem_total: number;
  mem_used: number;
  swap_total: number;
  swap_used: number;
  load: [number, number, number];
  uptime: number;
  disks: { mount: string; size: number; used: number }[];
  pm2: { id: number; name: string; status: string; cpu: number; mem: number; restarts: number; since: number | null }[] | null;
  docker: { id: string; name: string; image: string; state: string; status: string }[] | null;
  docker_error: string | null;
  units: { id: string; active: string; sub: string; description: string; failed_extra: boolean }[];
  systemd: boolean;
}

export interface MonEvent {
  server_id: string;
  state: "connecting" | "ok" | "error";
  error: string | null;
  data: MonData | null;
  ts: number;
}

export interface TunnelEvent {
  tunnel_id: string;
  server_id: string;
  state: "starting" | "running" | "error" | "stopped";
  error: string | null;
  connections: number;
}

export interface Group {
  id: string;
  name: string;
  order: number;
}

export interface Tag {
  id: string;
  name: string;
  color: string;
}

export interface SshKey {
  id: string;
  name: string;
  public_key: string;
  fingerprint: string;
  algorithm: string;
  has_passphrase: boolean;
  created_at: number;
}

export interface KnownHost {
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  public_key: string;
  added_at: number;
}

export interface Activity {
  ts: number;
  kind: "terminal" | "sftp" | "upload" | "download" | "edit" | "hostkey" | string;
  server_id: string | null;
  text: string;
}

export interface SnippetScope {
  all: boolean;
  group_ids: string[];
  server_ids: string[];
}

export interface Snippet {
  id: string;
  name: string;
  command: string;
  description: string;
  scope: SnippetScope;
  created_at: number;
  last_used: number | null;
  /** Server-ID oder "*" zu Platzhalter und Wert */
  values: Record<string, Record<string, string>>;
}

export interface ExecEvent {
  run_id: string;
  server_id: string;
  state: "connecting" | "hostkey" | "authenticating" | "running" | "done" | "failed";
  output: string | null;
  exit_code: number | null;
  error: string | null;
  ms: number;
}

export interface LogEvent {
  session_id: string;
  path: string | null;
  active: boolean;
}

export interface Library {
  servers: Server[];
  groups: Group[];
  tags: Tag[];
  keys: SshKey[];
  known_hosts: KnownHost[];
  activity: Activity[];
  snippets: Snippet[];
  syncs: SyncDef[];
}

export interface ExportParts {
  servers: boolean;
  passwords: boolean;
  keys: boolean;
  snippets: boolean;
  syncs: boolean;
  known_hosts: boolean;
  settings: boolean;
}

export interface ExportCounts {
  servers: number;
  passwords: number;
  keys: number;
  snippets: number;
  syncs: number;
  known_hosts: number;
}

export interface ImportCounts {
  servers: number;
  keys: number;
  snippets: number;
  syncs: number;
  known_hosts: number;
}

export interface ImportDup {
  key: string;
  kind: "server" | "snippet" | "sync" | "known_host";
  name: string;
  detail: string;
  both: boolean;
}

export interface ImportPreview {
  token: string;
  created_at: number;
  app_version: string;
  counts: ImportCounts;
  same: ImportCounts;
  has_settings: boolean;
  has_passwords: boolean;
  dups: ImportDup[];
}

export interface ImportReport {
  added: number;
  replaced: number;
  skipped: number;
  notes: string[];
}

// Umstiegshilfe
export interface MigrateServerItem {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  has_password: boolean;
  password_locked: boolean;
  uses_key: boolean;
  group: string | null;
  tunnels: number;
  duplicate: boolean;
}
export interface MigrateKeyItem {
  id: string;
  label: string;
  encrypted: boolean;
}
export interface MigrateKnownHostItem {
  id: string;
  host: string;
  port: number;
  duplicate: boolean;
}
export interface MigrateSource {
  source: string;
  servers: MigrateServerItem[];
  keys: MigrateKeyItem[];
  known_hosts: MigrateKnownHostItem[];
  skipped: string[];
}
export interface MigratePreview {
  token: string;
  sources: MigrateSource[];
  needs_master_password: boolean;
}
export interface MigrateSelection {
  token: string;
  ids: string[];
  master_password: string | null;
  passphrases: Record<string, string>;
  save_passphrases: string[];
}
export interface MigrateReport {
  servers: number;
  keys: number;
  groups: number;
  known_hosts: number;
  duplicates: number;
  notes: string[];
}

export type SyncDirection = "both" | "up" | "down";

export interface SyncDef {
  id: string;
  name: string;
  server_id: string;
  local_dir: string;
  remote_dir: string;
  direction: SyncDirection;
  auto: boolean;
  interval_secs: number;
  excludes: string[];
  created_at: number;
}

export interface SyncInput {
  id: string | null;
  name: string;
  server_id: string;
  local_dir: string;
  remote_dir: string;
  direction: SyncDirection;
  auto: boolean;
  interval_secs: number;
  excludes: string[];
}

export interface SyncMeta {
  size: number;
  mtime: number;
}

export interface SyncPending {
  key: string;
  kind: "delete" | "conflict";
  path: string;
  is_dir: boolean;
  side: "local" | "remote" | "";
  files: number;
  local: SyncMeta | null;
  remote: SyncMeta | null;
  reason: string;
}

export interface SyncResult {
  uploaded: number;
  downloaded: number;
  deleted: number;
  equal: number;
  errors: string[];
}

export interface SyncStatus {
  sync_id: string;
  state: "idle" | "connecting" | "scanning" | "syncing" | "error";
  error: string | null;
  done: number;
  total: number;
  current: string;
  last_run: number | null;
  last: SyncResult | null;
  pending: SyncPending[];
  auto_active: boolean;
}

export interface ServerInput {
  id: string | null;
  name: string;
  host: string;
  port: number;
  username: string;
  auth: AuthMethod;
  password: string | null;
  key_id: string | null;
  group_id: string | null;
  tag_ids: string[];
  favorite: boolean;
  notes: string;
  sftp_start_dir: string;
  status_enabled: boolean;
  systemd_units: string[];
  tunnels: Tunnel[];
}

export interface Settings {
  lock_minutes: number;
  theme: string;
  terminal_font_size: number;
  terminal_scrollback: number;
  cursor_style: "block" | "bar" | "underline";
  cursor_blink: boolean;
  copy_on_select: boolean;
  right_click_paste: boolean;
  confirm_close_tab: boolean;
  transfer_auto: boolean;
  transfer_connections: number;
  transfer_split_mb: number;
  transfer_chunk_mb: number;
  sftp_show_hidden: boolean;
  local_last_dir: string;
  vscode_path: string;
  log_dir: string;
  status_interval: number;
  /** "auto", "de" oder "en" */
  language: "auto" | "de" | "en";
  /** Eigene Tastenkürzel. Fehlt ein Eintrag, gilt der Standard. "" = abgeschaltet */
  shortcuts: Record<string, string>;
  /** Beim Start und alle 6 Stunden nach Updates suchen */
  update_check: boolean;
  /** Vor dem Schließen fragen, wenn Verbindungen, Tunnel oder Syncs laufen */
  confirm_quit: boolean;
  /** Bewegung: "system" folgt Windows, sonst "on" oder "off" */
  motion: "system" | "on" | "off";
}

export interface RemoteEntry {
  name: string;
  kind: "dir" | "file" | "link";
  link_dir: boolean;
  size: number;
  mtime: number | null;
  mode: number | null;
  owner: string | null;
}

export interface LocalEntry {
  name: string;
  kind: "dir" | "file" | "link";
  size: number;
  mtime: number | null;
  hidden: boolean;
}

export interface LocalListing {
  path: string;
  parent: string | null;
  entries: LocalEntry[];
}

export interface RemoteListing {
  path: string;
  entries: RemoteEntry[];
}

export interface LocalPlaces {
  home: string;
  drives: string[];
  downloads: string;
  desktop: string;
}

export type Direction = "up" | "down";

export interface SourceSpec {
  path: string;
  recursive: boolean;
}

export interface Conflict {
  file_id: string;
  name: string;
  dst: string;
  src_size: number;
  src_mtime: number | null;
  dst_size: number;
  dst_mtime: number | null;
  dst_is_dir: boolean;
}

export interface PlanSummary {
  batch_id: string;
  files: number;
  bytes: number;
  dirs: number;
  conflicts: Conflict[];
  /** Dateien mit unzulässigem Namen vom Server, übersprungen */
  skipped: string[];
}

export type JobState = "queued" | "running" | "verifying" | "done" | "failed" | "canceled";

export interface JobView {
  id: string;
  batch: string;
  dir: Direction;
  name: string;
  src: string;
  dst: string;
  size: number;
  bytes: number;
  state: JobState;
  error: string | null;
  note: string | null;
  chunks: number;
  /** Zahl der Wiederholungen nach Leitungs- oder Verbindungsfehlern */
  retries: number;
  seconds: number;
}

export interface TransferProgress {
  tab_id: string;
  jobs: JobView[];
  total_bytes: number;
  done_bytes: number;
  speed: number;
  running: number;
  queued: number;
  done: number;
  failed: number;
  canceled: number;
  connections: number;
  /** Tresor gesperrt: Warteschlange wartet auf das Entsperren */
  paused: boolean;
}

export interface SftpStatusEvent {
  tab_id: string;
  state: "connecting" | "hostkey" | "authenticating" | "connected" | "error" | "closed";
  message: string | null;
}

export interface EditEvent {
  tab_id: string;
  kind: "uploaded" | "error" | "conflict";
  remote: string;
  message: string | null;
  request_id: string | null;
}

export type SessionState = "connecting" | "hostkey" | "authenticating" | "connected" | "closed" | "error";

export interface StatusEvent {
  session_id: string;
  state: SessionState;
  message: string | null;
}

export interface HostKeyPrompt {
  request_id: string;
  session_id: string;
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  kind: "new" | "changed";
  old_fingerprint: string | null;
}

/** Ausgehandelter Schlüsseltausch einer Terminal-Sitzung */
export interface KexEvent {
  session_id: string;
  kex: string;
  cipher: string;
  host_key: string;
  pqc: boolean;
}

/** Einmalige Warnung bei klassischem Schlüsseltausch */
export interface PqcWarning {
  host: string;
  port: number;
  kex: string;
  /** classic: Server kann nur klassisch. downgrade: Server konnte schon PQC */
  kind: "classic" | "downgrade";
}

/** Stand des Schlüsseltauschs pro Server */
export interface KexHost {
  host: string;
  port: number;
  kex: string;
  pqc: boolean;
  last_seen: number;
  warning_ack: number | null;
}

export interface LockEvent {
  reason: "inactivity" | "windows" | "manual";
}

export interface AppInfo {
  version: string;
  data_dir: string;
}

/** Fehlertext aus einem fehlgeschlagenen Aufruf holen. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}

export const api = {
  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  vaultSetup: () => invoke<string>("vault_setup"),
  vaultUnlockHello: () => invoke<void>("vault_unlock_hello"),
  vaultUnlockRecovery: (recoveryKey: string) => invoke<void>("vault_unlock_recovery", { recoveryKey }),
  vaultRebindHello: () => invoke<void>("vault_rebind_hello"),
  vaultRotateRecovery: () => invoke<string>("vault_rotate_recovery"),
  recoveryKeySave: (path: string, key: string) => invoke<void>("recovery_key_save", { path, key }),
  vaultLock: () => invoke<void>("vault_lock"),
  activityPing: () => invoke<void>("activity_ping"),
  activityAdd: (kind: string, serverId: string | null, text: string) =>
    invoke<void>("activity_add", { kind, serverId, text }),
  startupMs: () => invoke<number>("startup_ms"),

  libraryGet: () => invoke<Library>("library_get"),
  serverSave: (input: ServerInput) => invoke<string>("server_save", { input }),
  serverDelete: (id: string) => invoke<void>("server_delete", { id }),
  serverFavorite: (id: string, favorite: boolean) => invoke<void>("server_favorite", { id, favorite }),
  serverDuplicate: (id: string) => invoke<string>("server_duplicate", { id }),
  groupSave: (input: { id: string | null; name: string }) => invoke<string>("group_save", { input }),
  groupDelete: (id: string) => invoke<void>("group_delete", { id }),
  tagSave: (input: { id: string | null; name: string; color: string }) => invoke<string>("tag_save", { input }),
  tagDelete: (id: string) => invoke<void>("tag_delete", { id }),
  keyReadFile: (path: string) => invoke<string>("key_read_file", { path }),
  keyImport: (input: { name: string; private_key: string; passphrase: string | null }) =>
    invoke<string>("key_import", { input }),
  keyRename: (id: string, name: string) => invoke<void>("key_rename", { id, name }),
  keyDelete: (id: string) => invoke<void>("key_delete", { id }),
  knownHostDelete: (host: string, port: number) => invoke<void>("known_host_delete", { host, port }),
  kexHosts: () => invoke<KexHost[]>("kex_hosts"),
  pqcWarningAck: (host: string, port: number) => invoke<void>("pqc_warning_ack", { host, port }),

  sshConnect: (serverId: string, sessionId: string, cols: number, rows: number, onData: Channel<ArrayBuffer>) =>
    invoke<void>("ssh_connect", { serverId, sessionId, cols, rows, onData }),
  sshWrite: (sessionId: string, data: string) => invoke<void>("ssh_write", { sessionId, data }),
  sshResize: (sessionId: string, cols: number, rows: number) => invoke<void>("ssh_resize", { sessionId, cols, rows }),
  sshClose: (sessionId: string) => invoke<void>("ssh_close", { sessionId }),
  hostkeyDecide: (requestId: string, accept: boolean) => invoke<void>("hostkey_decide", { requestId, accept }),

  settingsGet: () => invoke<Settings>("settings_get"),
  settingsSave: (settings: Settings) => invoke<Settings>("settings_save", { settings }),
  appInfo: () => invoke<AppInfo>("app_info"),
  logsOpen: () => invoke<void>("logs_open"),
  appQuit: () => invoke<void>("app_quit"),
  setBusy: (count: number) => invoke<void>("set_busy", { count }),
  logWrite: (level: "warn" | "error", message: string) => invoke<void>("log_write", { level, message }),

  sftpOpen: (tabId: string, serverId: string) => invoke<{ home: string; start: string }>("sftp_open", { tabId, serverId }),
  sftpClose: (tabId: string) => invoke<void>("sftp_close", { tabId }),
  sftpList: (tabId: string, path: string) => invoke<RemoteListing>("sftp_list", { tabId, path }),
  sftpMkdir: (tabId: string, path: string) => invoke<void>("sftp_mkdir", { tabId, path }),
  sftpTouch: (tabId: string, path: string) => invoke<void>("sftp_touch", { tabId, path }),
  sftpRename: (tabId: string, from: string, to: string) => invoke<void>("sftp_rename", { tabId, from, to }),
  sftpDelete: (tabId: string, paths: string[]) => invoke<void>("sftp_delete", { tabId, paths }),
  sftpChmod: (tabId: string, paths: string[], mode: number) => invoke<void>("sftp_chmod", { tabId, paths, mode }),
  localList: (path: string) => invoke<LocalListing>("local_list", { path }),
  localPlaces: () => invoke<LocalPlaces>("local_places"),
  localIsDir: (paths: string[]) => invoke<boolean[]>("local_is_dir", { paths }),
  localMkdir: (path: string) => invoke<void>("local_mkdir", { path }),
  localTouch: (path: string) => invoke<void>("local_touch", { path }),
  localRename: (from: string, to: string) => invoke<void>("local_rename", { from, to }),
  localDelete: (paths: string[]) => invoke<void>("local_delete", { paths }),
  transferPlan: (tabId: string, direction: Direction, sources: SourceSpec[], dest: string) =>
    invoke<PlanSummary>("transfer_plan", { tabId, direction, sources, dest }),
  transferCommit: (tabId: string, batchId: string, decisions: Record<string, string>) =>
    invoke<number>("transfer_commit", { tabId, batchId, decisions }),
  transferDiscard: (tabId: string, batchId: string) => invoke<void>("transfer_discard", { tabId, batchId }),
  transferCancel: (tabId: string, ids: string[]) => invoke<void>("transfer_cancel", { tabId, ids }),
  transferClear: (tabId: string) => invoke<void>("transfer_clear", { tabId }),
  transferBusy: (tabId: string) => invoke<boolean>("transfer_busy", { tabId }),
  sftpEdit: (tabId: string, path: string) => invoke<string>("sftp_edit", { tabId, path }),
  editDecide: (requestId: string, upload: boolean) => invoke<void>("edit_decide", { requestId, upload }),
  vscodeDetect: () => invoke<string | null>("vscode_detect"),

  sshLogStart: (sessionId: string) => invoke<string>("ssh_log_start", { sessionId }),
  sshLogStop: (sessionId: string) => invoke<string | null>("ssh_log_stop", { sessionId }),
  logDirGet: () => invoke<string>("log_dir_get"),
  snippetSave: (input: { id: string | null; name: string; command: string; description: string; scope: SnippetScope }) =>
    invoke<string>("snippet_save", { input }),
  snippetDelete: (id: string) => invoke<void>("snippet_delete", { id }),
  snippetRemember: (id: string, serverIds: string[], values: Record<string, string>) =>
    invoke<void>("snippet_remember", { id, serverIds, values }),
  execRun: (runId: string, jobs: { server_id: string; command: string }[]) => invoke<void>("exec_run", { runId, jobs }),
  execCancel: (runId: string) => invoke<void>("exec_cancel", { runId }),

  monitorStart: (serverIds: string[], intervalSecs: number) => invoke<void>("monitor_start", { serverIds, intervalSecs }),
  monitorStop: () => invoke<void>("monitor_stop"),
  monitorAction: (serverId: string, kind: string, action: string, name: string) =>
    invoke<string>("monitor_action", { serverId, kind, action, name }),
  monitorLogs: (serverId: string, kind: string, name: string, lines: number, auto = false) =>
    invoke<string>("monitor_logs", { serverId, kind, name, lines, auto }),
  tunnelStart: (serverId: string, tunnelId: string) => invoke<void>("tunnel_start", { serverId, tunnelId }),
  tunnelStop: (tunnelId: string) => invoke<void>("tunnel_stop", { tunnelId }),
  exportCounts: () => invoke<ExportCounts>("export_counts"),
  exportWrite: (path: string, password: string, parts: ExportParts) => invoke<void>("export_write", { path, password, parts }),
  importPreview: (path: string, password: string) => invoke<ImportPreview>("import_preview", { path, password }),
  importApply: (token: string, parts: ExportParts, decisions: Record<string, string>) =>
    invoke<ImportReport>("import_apply", { token, parts, decisions }),
  importDiscard: () => invoke<void>("import_discard"),
  migrateBegin: () => invoke<MigratePreview>("migrate_begin"),
  migrateAddFile: (token: string, path: string) => invoke<MigratePreview>("migrate_add_file", { token, path }),
  migrateUnlock: (token: string, masterPassword: string) =>
    invoke<MigratePreview>("migrate_unlock", { token, masterPassword }),
  migrateApply: (selection: MigrateSelection) => invoke<MigrateReport>("migrate_apply", { selection }),
  migrateCancel: (token: string) => invoke<void>("migrate_cancel", { token }),
  syncDefaults: () => invoke<string[]>("sync_defaults"),
  syncSave: (input: SyncInput) => invoke<string>("sync_save", { input }),
  syncDelete: (id: string) => invoke<void>("sync_delete", { id }),
  syncRun: (id: string) => invoke<SyncStatus>("sync_run", { id }),
  syncCancel: (id: string) => invoke<void>("sync_cancel", { id }),
  syncResolve: (id: string, decisions: { key: string; action: string }[]) =>
    invoke<SyncStatus>("sync_resolve", { id, decisions }),
  syncStatus: () => invoke<SyncStatus[]>("sync_status"),
  tunnelActive: () => invoke<{ tunnel_id: string; server_id: string; connections: number }[]>("tunnel_active"),
};

/** Gespeicherten Server als Eingabe zum Speichern, das Passwort bleibt unverändert. */
export function toInput(s: Server): ServerInput {
  return {
    id: s.id,
    name: s.name,
    host: s.host,
    port: s.port,
    username: s.username,
    auth: s.auth,
    password: null,
    key_id: s.key_id,
    group_id: s.group_id,
    tag_ids: s.tag_ids,
    favorite: s.favorite,
    notes: s.notes,
    sftp_start_dir: s.sftp_start_dir ?? "",
    status_enabled: s.status_enabled,
    systemd_units: s.systemd_units,
    tunnels: s.tunnels,
  };
}
