// The vault's state in the UI, and "unlock before connecting".
import { listen } from '@tauri-apps/api/event';
import * as ipc from '../ipc';

/** Label for a stored secret's key (see crates/secrets). */
export function secretLabel(key: string): { kind: string; target: string } {
  if (key.startsWith('ssh-password:')) return { kind: 'Password', target: key.slice('ssh-password:'.length) };
  if (key.startsWith('ssh-passphrase:')) return { kind: 'Key passphrase', target: key.slice('ssh-passphrase:'.length) };
  return { kind: 'Secret', target: key };
}

class VaultStore {
  status = $state<ipc.VaultStatus>({ enabled: false, unlocked: false, remembered: false });
  /** The unlock dialog is open; resolved when it closes (unlocked or skipped). */
  prompt = $state<{ reason: string; resolve: () => void } | null>(null);
  private pending: Promise<void> | null = null;
  private listening = false;

  async refresh() {
    this.status = await ipc.vaultStatus();
    if (!this.listening) {
      this.listening = true;
      // The backend locks the vault by itself after inactivity.
      void listen('vault-changed', () => void this.refresh().catch(() => {}));
    }
  }

  /** Before something may need saved passwords: unlock (automatically if remembered,
   *  otherwise by asking). Never fails; the user may skip, and then nothing saved is used.
   *  Concurrent callers (tabs restored at startup) share one dialog. */
  ensureUnlocked(reason = 'Saved passwords are locked in the vault.'): Promise<void> {
    this.pending ??= this.unlockFlow(reason).finally(() => (this.pending = null));
    return this.pending;
  }

  private async unlockFlow(reason: string) {
    try {
      await this.refresh();
      if (!this.status.enabled || this.status.unlocked) return;
      if (this.status.remembered && (await ipc.vaultUnlockRemembered())) {
        await this.refresh();
        return;
      }
    } catch (e) {
      console.error('vault status failed', e);
      return;
    }
    await new Promise<void>((resolve) => {
      this.prompt = {
        reason,
        resolve: () => {
          this.prompt = null;
          resolve();
        },
      };
    });
  }
}

export const vault = new VaultStore();
