// Sync status in the UI, and reloading what another Mac changed.
import { listen } from '@tauri-apps/api/event';
import * as ipc from '../ipc';
import { profiles } from '../profiles/profiles.svelte';
import { customSchemes } from '../schemes.svelte';
import { settings } from '../settings.svelte';
import { shortcuts } from '../shortcuts.svelte';

const OFF: ipc.SyncStatus = {
  phase: 'off',
  login: null,
  gistId: null,
  device: '',
  includeSecrets: false,
  lastSync: null,
  error: null,
  report: null,
};

/** "just now", "5 minutes ago", "yesterday", or a date. */
export function ago(at: number, now = Date.now()): string {
  const s = Math.max(0, Math.round((now - at) / 1000));
  if (s < 45) return 'just now';
  const m = Math.round(s / 60);
  if (m < 60) return m === 1 ? '1 minute ago' : `${m} minutes ago`;
  const h = Math.round(m / 60);
  if (h < 24) return h === 1 ? '1 hour ago' : `${h} hours ago`;
  const d = Math.round(h / 24);
  if (d === 1) return 'yesterday';
  if (d < 7) return `${d} days ago`;
  return new Date(at).toLocaleDateString();
}

/** One line about the last round, or null when nothing moved. */
export function reportSummary(r: ipc.SyncReport | null): string | null {
  if (!r || (r.received === 0 && r.sent === 0)) return null;
  const n = (k: number, what: string) => `${k} ${what}${k === 1 ? '' : 's'}`;
  const parts = [];
  if (r.received) parts.push(`received ${n(r.received, 'change')}`);
  if (r.sent) parts.push(`sent ${n(r.sent, 'change')}`);
  const text = parts.join(', ');
  return text.charAt(0).toUpperCase() + text.slice(1) + '.';
}

class SyncStore {
  status = $state<ipc.SyncStatus>(OFF);
  private listening = false;

  /** Needs the user: shown in the tab bar. */
  get attention(): boolean {
    return ['error', 'passphrase', 'token'].includes(this.status.phase);
  }

  async init() {
    this.status = await ipc.syncStatus();
    if (this.listening) return;
    this.listening = true;
    void listen<ipc.SyncStatus>('sync-status', (e) => (this.status = e.payload));
    void listen<string[]>('sync-applied', (e) => void reload(e.payload));
  }

  set(status: ipc.SyncStatus) {
    this.status = status;
  }
}

async function reload(what: string[]) {
  const jobs: Promise<unknown>[] = [];
  if (what.includes('profiles')) jobs.push(profiles.load());
  if (what.includes('schemes')) jobs.push(customSchemes.load());
  if (what.includes('settings')) jobs.push(settings.load().then(() => shortcuts.load()));
  await Promise.all(jobs.map((j) => j.catch((e) => console.error('reload after sync failed', e))));
}

export const sync = new SyncStore();
