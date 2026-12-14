// Looking for, downloading and installing new versions (GitHub Releases, via the updater
// plugin; downloads are verified against the public key built into the app).
import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import * as ipc from './ipc';
import { settings } from './settings.svelte';

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'none'
  | 'available'
  | 'downloading'
  | 'ready'
  | 'error'
  /** This build doesn't know where updates are published (development builds). */
  | 'unconfigured';

const DAY_MS = 24 * 60 * 60 * 1000;
const FIRST_CHECK_MS = 10_000;

class Updates {
  info = $state<ipc.AppInfo | null>(null);
  status = $state<UpdateStatus>('idle');
  /** The newer version, when one was found. */
  version = $state<string | null>(null);
  notes = $state<string | null>(null);
  error = $state<string | null>(null);
  progress = $state<{ done: number; total: number | null } | null>(null);
  lastChecked = $state<Date | null>(null);

  #update: Update | null = null;
  #started = false;

  async init() {
    if (this.#started) return;
    this.#started = true;
    this.info = await ipc.appInfo();
    if (!this.info.updates_configured) {
      this.status = 'unconfigured';
      return;
    }
    const auto = () => {
      if (settings.current.updates.auto_check && this.status !== 'downloading' && this.status !== 'ready') {
        void this.check();
      }
    };
    setTimeout(auto, FIRST_CHECK_MS);
    setInterval(auto, DAY_MS);
  }

  async check() {
    if (!this.info?.updates_configured) {
      this.status = 'unconfigured';
      return;
    }
    if (this.status === 'checking' || this.status === 'downloading') return;
    this.status = 'checking';
    this.error = null;
    try {
      const update = await check();
      this.lastChecked = new Date();
      this.#update = update;
      if (update) {
        this.version = update.version;
        this.notes = update.body ?? null;
        this.status = 'available';
      } else {
        this.status = 'none';
      }
    } catch (e) {
      this.status = 'error';
      this.error = String(e);
    }
  }

  /** Download and install the update found by `check`; restart afterwards with `restart`. */
  async install() {
    const update = this.#update;
    if (!update || this.status !== 'available') return;
    this.status = 'downloading';
    this.progress = { done: 0, total: null };
    try {
      await update.downloadAndInstall((e) => {
        if (e.event === 'Started') this.progress = { done: 0, total: e.data.contentLength ?? null };
        else if (e.event === 'Progress' && this.progress) this.progress.done += e.data.chunkLength;
      });
      this.status = 'ready';
    } catch (e) {
      this.status = 'error';
      this.error = `Could not install the update: ${e}`;
    } finally {
      this.progress = null;
    }
  }

  restart() {
    void relaunch();
  }
}

export const updates = new Updates();
