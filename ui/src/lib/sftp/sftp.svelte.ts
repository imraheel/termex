// SFTP panels (one per SSH pane), the transfer queue, and drops from Finder.
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import * as ipc from '../ipc';
import { registry } from '../terminal/registry';
import { confirmDialog } from '../ui.svelte';

export interface TransferView extends ipc.TransferUpdate {
  /** Bytes per second, smoothed; null until known. */
  rate: number | null;
  /** Cancel was clicked; waiting for the transfer to stop. */
  cancelling?: boolean;
}

/** Where a drop from Finder lands: a pane's panel, and the folder under the pointer. */
type DropHandler = (paths: string[], dir: string | null) => void;

const DOWNLOAD_DIR_KEY = 'sftp.downloadDir';
const HEIGHT_KEY = 'sftp.height';

class SftpStore {
  /** Panes whose SFTP panel is open. */
  open = $state<Record<string, true>>({});
  /** Panel height, as a fraction of the pane. */
  height = $state(Number(globalThis.localStorage?.getItem(HEIGHT_KEY)) || 0.5);
  transfers = $state<TransferView[]>([]);
  /** The remote shell's current directory, per pane (from OSC 7). */
  cwd = $state<Record<string, string>>({});
  /** Pane whose panel files are being dragged over, and the folder row under the pointer. */
  dragOver = $state<{ paneId: string; dir: string | null } | null>(null);

  #drops = new Map<string, DropHandler>();
  #uploaded = new Set<(session: string, dir: string) => void>();
  #samples = new Map<number, { done: number; at: number }>();
  #started = false;

  init() {
    if (this.#started) return;
    this.#started = true;
    void listen<ipc.TransferUpdate>('sftp-transfer', (e) => this.#update(e.payload));
    void getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === 'leave') {
        this.dragOver = null;
        return;
      }
      const at = this.#dropTarget(p.position.x / devicePixelRatio, p.position.y / devicePixelRatio);
      if (p.type === 'over' || p.type === 'enter') {
        this.dragOver = at;
        return;
      }
      this.dragOver = null;
      if (at && p.paths.length) this.#drops.get(at.paneId)?.(p.paths, at.dir);
    });
  }

  #dropTarget(x: number, y: number): { paneId: string; dir: string | null } | null {
    const el = document.elementFromPoint(x, y);
    const panel = el?.closest<HTMLElement>('[data-sftp-pane]');
    const paneId = panel?.dataset.sftpPane;
    if (!paneId || !this.#drops.has(paneId)) return null;
    return { paneId, dir: el?.closest<HTMLElement>('[data-sftp-dir]')?.dataset.sftpDir ?? null };
  }

  #update(u: ipc.TransferUpdate) {
    const now = performance.now();
    const prev = this.#samples.get(u.id);
    const existing = this.transfers.find((t) => t.id === u.id);
    let rate = existing?.rate ?? null;
    if (prev && now > prev.at) {
      const instant = ((u.done - prev.done) * 1000) / (now - prev.at);
      rate = rate === null ? instant : rate * 0.7 + instant * 0.3;
    }
    this.#samples.set(u.id, { done: u.done, at: now });
    if (u.state !== 'running') {
      this.#samples.delete(u.id);
      rate = null;
    }
    const view = { ...u, rate, cancelling: u.state === 'running' && !!existing?.cancelling };
    if (existing) Object.assign(existing, view);
    else this.transfers.unshift(view);
    if (u.state === 'done' && u.direction === 'upload' && u.remote_dir) {
      for (const fn of this.#uploaded) fn(u.session, u.remote_dir);
    }
  }

  isOpen(paneId: string): boolean {
    return !!this.open[paneId];
  }

  /** Show or hide a pane's panel. Hiding it stops its transfers, after asking. */
  async toggle(paneId: string, show = !this.open[paneId]) {
    if (show) {
      this.open[paneId] = true;
      return;
    }
    if (!this.open[paneId]) return;
    const running = this.#running(paneId);
    if (running.length) {
      const what = running.length === 1 ? `“${running[0].name}” is` : `${running.length} transfers are`;
      const ok = await confirmDialog(
        'Stop transfers?',
        `${what} still running. Closing the SFTP panel stops ${running.length === 1 ? 'it' : 'them'}.`,
        'Stop and Close',
      );
      if (!ok) return;
      for (const t of running) this.cancel(t.id);
    }
    delete this.open[paneId];
    registry.get(paneId)?.focus();
  }

  #running(paneId: string): TransferView[] {
    const session = registry.sessionId(paneId);
    return this.transfers.filter((t) => t.session === session && t.state === 'running');
  }

  cancel(id: number) {
    const t = this.transfers.find((t) => t.id === id);
    if (!t || t.state !== 'running') return;
    t.cancelling = true;
    void ipc.sftpCancel(id).catch((e) => console.error('cancel failed', e));
  }

  setHeight(fraction: number) {
    this.height = Math.min(0.9, Math.max(0.2, fraction));
    localStorage.setItem(HEIGHT_KEY, String(this.height));
  }

  /** The pane is gone: forget its panel and directory. */
  forget(paneId: string) {
    for (const t of this.#running(paneId)) this.cancel(t.id);
    delete this.open[paneId];
    delete this.cwd[paneId];
  }

  /** A panel accepts drops from Finder while registered. Returns the unregister function. */
  acceptDrops(paneId: string, handler: DropHandler): () => void {
    this.#drops.set(paneId, handler);
    return () => {
      if (this.#drops.get(paneId) === handler) this.#drops.delete(paneId);
    };
  }

  /** Called when an upload into a remote folder finishes (to refresh listings). */
  onUploaded(fn: (session: string, dir: string) => void): () => void {
    this.#uploaded.add(fn);
    return () => this.#uploaded.delete(fn);
  }

  clearFinished(session: string) {
    this.transfers = this.transfers.filter((t) => t.session !== session || t.state === 'running');
  }

  get downloadDir(): string | null {
    return localStorage.getItem(DOWNLOAD_DIR_KEY);
  }

  set downloadDir(dir: string | null) {
    if (dir) localStorage.setItem(DOWNLOAD_DIR_KEY, dir);
  }
}

export const sftp = new SftpStore();
