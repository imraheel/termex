// Typed wrappers over the Rust commands (src-tauri/src/commands.rs, config.rs).
import { Channel, invoke } from '@tauri-apps/api/core';
import type { Settings } from './settings.svelte';

export type SessionId = string;

export type SessionEvent =
  | { type: 'exited'; code: number | null; message: string | null }
  | { type: 'prompt'; id: number; request: PromptRequest };

export type AuthMethod = 'auto' | 'agent' | 'public_key' | 'password' | 'keyboard_interactive';

/** Where an SSH pane connects (as typed; ~/.ssh/config fills in the rest). */
export interface SshTarget {
  host: string;
  port?: number | null;
  user?: string | null;
  identity_file?: string | null;
  /** Jump hosts in order; unset = ProxyJump from ~/.ssh/config. */
  jump?: SshTarget[] | null;
  auth?: AuthMethod;
  keepalive?: number | null;
}

// Saved connections (crates/config/src/profiles.rs)

export interface ProfileGroup {
  id: string;
  name: string;
  collapsed?: boolean;
}

export interface Profile {
  id: string;
  name: string;
  group?: string | null;
  host: string;
  port?: number | null;
  user?: string | null;
  identity_file?: string | null;
  auth?: AuthMethod;
  /** Profile ids or inline `user@host:port`, in connection order. */
  jump_hosts?: string[];
  keepalive_interval?: number | null;
  color?: string | null;
  favorite?: boolean;
  imported_from?: string | null;
}

export interface ProfilesFile {
  schema_version: number;
  groups: ProfileGroup[];
  profiles: Profile[];
}

export const profilesGet = () =>
  invoke<{ profiles: ProfilesFile; warning: string | null }>('profiles_get');
export const profilesSave = (profiles: ProfilesFile) => invoke<ProfilesFile>('profiles_save', { profiles });
export const profileTarget = (id: string) =>
  invoke<{ target: SshTarget; summary: string }>('profile_target', { id });
export const profilePreview = (profile: Profile) =>
  invoke<{ target: SshTarget; summary: string; password_saved: boolean }>('profile_preview', { profile });
/** Save the password for the host `profile` connects to in the Keychain; `null` forgets it. */
export const profilePassword = (profile: Profile, password: string | null) =>
  invoke<void>('profile_password', { profile, password });

/** Log in without a shell; prompts arrive through `onPrompt`. Resolves to progress lines.
 *  `password`: typed but not saved yet, tried before asking. */
export function sshTest(
  target: SshTarget,
  password: string | null,
  onPrompt: (id: number, request: PromptRequest) => void,
) {
  const events = new Channel<SessionEvent>();
  events.onmessage = (e) => {
    if (e.type === 'prompt') onPrompt(e.id, e.request);
  };
  return invoke<string[]>('ssh_test', { target, password, events });
}

export interface KeyboardPrompt {
  text: string;
  echo: boolean;
}

/** Questions from an SSH connection (crates/ssh/src/lib.rs `PromptRequest`). */
export type PromptRequest =
  | { kind: 'host_key_unknown'; host: string; port: number; key_type: string; fingerprint: string }
  | {
      kind: 'host_key_changed';
      host: string;
      port: number;
      key_type: string;
      fingerprint: string;
      known_hosts: string;
      line: number;
    }
  | { kind: 'password'; user: string; host: string; attempt: number; saved_rejected: boolean; can_save: boolean }
  | { kind: 'passphrase'; key_path: string; attempt: number; saved_rejected: boolean; can_save: boolean }
  | {
      kind: 'keyboard_interactive';
      user: string;
      host: string;
      name: string;
      instructions: string;
      prompts: KeyboardPrompt[];
      can_save: boolean;
    };

export type PromptResponse =
  | { kind: 'accept_host_key'; save: boolean }
  | { kind: 'secret'; value: string; save?: boolean }
  | { kind: 'answers'; values: string[]; save?: boolean }
  | { kind: 'cancel' };

export interface SessionHandlers {
  onOutput(data: Uint8Array): void;
  onEvent(event: SessionEvent): void;
}

function toBytes(msg: unknown): Uint8Array {
  if (msg instanceof ArrayBuffer) return new Uint8Array(msg);
  if (msg instanceof Uint8Array) return msg;
  // Fallback if raw bodies ever arrive JSON-encoded.
  return Uint8Array.from(msg as number[]);
}

export async function openLocalSession(
  cols: number,
  rows: number,
  cwd: string | null,
  handlers: SessionHandlers,
): Promise<SessionId> {
  const output = new Channel<ArrayBuffer>();
  output.onmessage = (msg) => handlers.onOutput(toBytes(msg));
  const events = new Channel<SessionEvent>();
  events.onmessage = handlers.onEvent;
  return invoke<SessionId>('session_open_local', { cols, rows, cwd, output, events });
}

export async function openSshSession(
  target: SshTarget,
  /** A live session whose connection to reuse (no second login), if any. */
  shareWith: SessionId | null,
  cols: number,
  rows: number,
  handlers: SessionHandlers,
): Promise<SessionId> {
  const output = new Channel<ArrayBuffer>();
  output.onmessage = (msg) => handlers.onOutput(toBytes(msg));
  const events = new Channel<SessionEvent>();
  events.onmessage = handlers.onEvent;
  return invoke<SessionId>('session_open_ssh', { target, shareWith, cols, rows, output, events });
}

export const sshPromptReply = (id: number, response: PromptResponse) =>
  invoke<void>('ssh_prompt_reply', { id, response });

export const sshParseTarget = (input: string) =>
  invoke<{ target: SshTarget; summary: string }>('ssh_parse_target', { input });

export const sshConfigHosts = () => invoke<string[]>('ssh_config_hosts');

/** Same destination as typed (unset fields count as equal only to unset). */
export function sameTarget(a: SshTarget, b: SshTarget): boolean {
  const jumps = (t: SshTarget) => (t.jump ? t.jump.map(targetLabel).join(',') : null);
  return (
    a.host === b.host &&
    (a.port ?? null) === (b.port ?? null) &&
    (a.user ?? null) === (b.user ?? null) &&
    (a.identity_file ?? null) === (b.identity_file ?? null) &&
    (a.auth ?? 'auto') === (b.auth ?? 'auto') &&
    jumps(a) === jumps(b)
  );
}

/** `user@host:port` as typed, for titles and recents. */
export function targetLabel(t: SshTarget): string {
  const host = t.host.includes(':') ? `[${t.host}]` : t.host;
  return `${t.user ? `${t.user}@` : ''}${t.port ? `${host}:${t.port}` : t.host}`;
}

export const writeSession = (id: SessionId, data: string, binary = false) =>
  invoke<void>('session_write', { id, data, binary });

export const resizeSession = (id: SessionId, cols: number, rows: number) =>
  invoke<void>('session_resize', { id, cols, rows });

export const ackSession = (id: SessionId, bytes: number) => invoke<void>('session_ack', { id, bytes });

export interface PaneInfo {
  cwd: string | null;
  cwd_display: string | null;
  shell: string | null;
  /** A program other than the shell is in the foreground (e.g. `vim`). */
  foreground: string | null;
  /** Fixed title for remote sessions (`user@host`). */
  title: string | null;
}
export const sessionInfo = (id: SessionId) => invoke<PaneInfo>('session_info', { id });

export const closeSession = (id: SessionId) => invoke<void>('session_close', { id });

export const closeAllSessions = () => invoke<number>('session_close_all');

export const appQuit = () => invoke<void>('app_quit');

// Settings & workspace layout

export const settingsGet = () => invoke<{ settings: Settings; warning: string | null }>('settings_get');
export const settingsSave = (settings: Settings) => invoke<Settings>('settings_save', { settings });

export type PersistNode =
  | { kind: 'split'; dir: 'row' | 'column'; ratio: number; a: PersistNode; b: PersistNode }
  | {
      kind: 'pane';
      cwd?: string | null;
      ssh?: SshTarget | null;
      profile?: string | null;
      session_id?: string | null;
    };

export interface PersistTab {
  custom_title?: string | null;
  color?: string | null;
  focused_index: number;
  layout: PersistNode;
}

export interface WorkspaceStateDto {
  version: number;
  active_tab: number;
  tabs: PersistTab[];
}

export const stateLoad = () => invoke<WorkspaceStateDto | null>('state_load');
export const stateSave = (state: WorkspaceStateDto) => invoke<void>('state_save', { state });

// Dev / Phase 0 measurement hooks

export interface BenchConfig {
  autorun: boolean;
}
export const devBenchConfig = () => invoke<BenchConfig>('dev_bench_config');
export const devBenchReport = (report: unknown) => invoke<void>('dev_bench_report', { report });
export const devMark = (name: string) => invoke<void>('dev_mark', { name });

// ---- Vault (encrypted store for saved passwords; see src-tauri/src/vault.rs)

export interface VaultStatus {
  enabled: boolean;
  unlocked: boolean;
  remembered: boolean;
}

export const vaultStatus = () => invoke<VaultStatus>('vault_status');
export const vaultCreate = (password: string, rememberPassword: boolean) =>
  invoke<void>('vault_create', { password, rememberPassword });
export const vaultUnlock = (password: string, rememberPassword: boolean) =>
  invoke<void>('vault_unlock', { password, rememberPassword });
export const vaultUnlockRemembered = () => invoke<boolean>('vault_unlock_remembered');
export const vaultLock = () => invoke<void>('vault_lock');
export const vaultChangePassword = (oldPassword: string, newPassword: string) =>
  invoke<void>('vault_change_password', { oldPassword, newPassword });
export const vaultDisable = (password: string) => invoke<void>('vault_disable', { password });
export const vaultSetRemembered = (password: string | null) => invoke<void>('vault_set_remembered', { password });
export const vaultEntries = () => invoke<string[]>('vault_entries');
export const vaultReveal = (key: string) => invoke<string>('vault_reveal', { key });
export const vaultDelete = (key: string) => invoke<void>('vault_delete', { key });

// ---- Sync through a GitHub Gist (src-tauri/src/sync.rs)

export type SyncPhase = 'off' | 'idle' | 'syncing' | 'error' | 'passphrase' | 'token';

export interface SyncConflict {
  key: string;
  label: string;
  /** Device whose version was kept. */
  keptFrom: string;
  keptDeletion: boolean;
}

export interface SyncReport {
  received: number;
  sent: number;
  conflicts: SyncConflict[];
  items: number;
  /** Milliseconds since the epoch. */
  at: number;
}

export interface SyncStatus {
  phase: SyncPhase;
  login: string | null;
  gistId: string | null;
  device: string;
  includeSecrets: boolean;
  lastSync: number | null;
  error: string | null;
  report: SyncReport | null;
}

export interface SyncTokenCheck {
  login: string;
  /** Sync data already in this account (set up on another Mac). */
  existing: { id: string; updated_at: string } | null;
}

export const syncStatus = () => invoke<SyncStatus>('sync_status');
export const syncOpenTokenPage = () => invoke<void>('sync_open_token_page');
export const syncCheckToken = (token: string) => invoke<SyncTokenCheck>('sync_check_token', { token });
export const syncSetup = (token: string, passphrase: string, gistId: string | null, includeSecrets: boolean) =>
  invoke<SyncStatus>('sync_setup', { token, passphrase, gistId, includeSecrets });
export const syncUnlock = (passphrase: string) => invoke<SyncStatus>('sync_unlock', { passphrase });
export const syncSetToken = (token: string) => invoke<SyncStatus>('sync_set_token', { token });
export const syncNow = () => invoke<SyncStatus>('sync_now');
export const syncSetOptions = (device: string, includeSecrets: boolean) =>
  invoke<SyncStatus>('sync_set_options', { device, includeSecrets });
export const syncChangePassphrase = (passphrase: string) => invoke<SyncStatus>('sync_change_passphrase', { passphrase });
export const syncDisconnect = (deleteRemote: boolean) => invoke<SyncStatus>('sync_disconnect', { deleteRemote });

// ---- Import from ~/.ssh/config (src-tauri/src/import.rs)

export type ImportStatus = 'new' | 'update' | 'same' | 'duplicate';

export interface ImportCandidate {
  alias: string;
  status: ImportStatus;
  profile: Profile;
  existing: { id: string; name: string } | null;
  changes: string[];
  notes: string[];
}

export interface ImportPreview {
  path: string;
  candidates: ImportCandidate[];
  patterns: string[];
}

export type ImportGroup = { kind: 'none' } | { kind: 'existing'; id: string } | { kind: 'new'; name: string };

export const importSshConfigPreview = () => invoke<ImportPreview>('import_ssh_config_preview');
export const importSshConfigApply = (aliases: string[], group: ImportGroup) =>
  invoke<{ profiles: ProfilesFile; added: number; updated: number }>('import_ssh_config_apply', { aliases, group });

// ---- SFTP

export interface RemoteEntry {
  name: string;
  kind: 'dir' | 'file' | 'link' | 'other';
  size: number;
  /** Seconds since the epoch. */
  modified: number | null;
  /** Permission bits, e.g. 0o755. */
  mode: number | null;
  /** A link to a folder (opens like one). */
  link_to_dir: boolean;
}

export interface TransferUpdate {
  id: number;
  session: string;
  direction: 'upload' | 'download';
  name: string;
  dest: string;
  remote_dir: string | null;
  state: 'running' | 'done' | 'failed' | 'cancelled';
  done: number;
  total: number;
  current: string;
  error: string | null;
}

export const sftpOpen = (session: string, fresh = false) => invoke<{ home: string }>('sftp_open', { session, fresh });
export const sftpClose = (session: string) => invoke<void>('sftp_close', { session });
export const sftpList = (session: string, path: string) => invoke<RemoteEntry[]>('sftp_list', { session, path });
export const sftpMkdir = (session: string, path: string) => invoke<void>('sftp_mkdir', { session, path });
export const sftpRename = (session: string, from: string, to: string) =>
  invoke<void>('sftp_rename', { session, from, to });
export const sftpChmod = (session: string, path: string, mode: number) =>
  invoke<void>('sftp_chmod', { session, path, mode });
export const sftpDelete = (session: string, paths: string[]) => invoke<void>('sftp_delete', { session, paths });
export const sftpResolve = (session: string, path: string) =>
  invoke<string | null>('sftp_resolve', { session, path });
export const sftpDownload = (session: string, remote: string, dest: { localDir?: string; localPath?: string }) =>
  invoke<number>('sftp_download', {
    session,
    remote,
    localDir: dest.localDir ?? null,
    localPath: dest.localPath ?? null,
  });
export const sftpUpload = (session: string, local: string, remoteDir: string) =>
  invoke<number>('sftp_upload', { session, local, remoteDir });
export const sftpCancel = (id: number) => invoke<void>('sftp_cancel', { id });
export const sftpDownloadsDir = () => invoke<string | null>('sftp_downloads_dir');
export const revealPath = (path: string) => invoke<void>('reveal_path', { path });

// ---- keyboard shortcuts

export interface ShortcutCommand {
  id: string;
  label: string;
  group: string;
  default: string | null;
  current: string | null;
}

export const shortcutsList = () => invoke<ShortcutCommand[]>('shortcuts_list');
export const shortcutsRecording = (on: boolean) => invoke<void>('shortcuts_recording', { on });
export const shortcutValidate = (accelerator: string) => invoke<void>('shortcut_validate', { accelerator });

// ---- app

export interface AppInfo {
  version: string;
  /** Release builds know where updates are published; dev builds don't. */
  updates_configured: boolean;
  config_dir: string | null;
}

export const appInfo = () => invoke<AppInfo>('app_info');

// ---- color schemes (imported)

export const colorSchemesLoad = () => invoke<unknown[]>('color_schemes_load');
export const colorSchemesSave = (schemes: unknown[]) => invoke<void>('color_schemes_save', { schemes });
/** Text of a scheme file the user picked (.itermcolors / .json, size-limited). */
export const colorSchemeRead = (path: string) => invoke<string>('color_scheme_read', { path });
