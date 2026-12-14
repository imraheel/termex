// Window-level UI state: open dialogs, the settings section, HUD, confirm dialog, SSH prompts.
import { sshPromptReply, type Profile, type PromptRequest, type PromptResponse } from './ipc';

export type SettingsSection = 'profiles' | 'vault' | 'sync' | 'appearance' | 'terminal' | 'shell' | 'behavior' | 'shortcuts' | 'about';

export interface ConfirmRequest {
  title: string;
  message: string;
  confirmLabel: string;
  resolve: (ok: boolean) => void;
}

/** A question from an SSH connection, waiting for the user. */
export interface PendingPrompt {
  id: number;
  paneId: string;
  /** `user@host` of the pane asking, shown in the dialog. */
  label: string;
  request: PromptRequest;
}

export const ui = $state({
  /** Section shown in the Settings tab. */
  settingsSection: 'profiles' as SettingsSection,
  quickConnectOpen: false,
  /** "Import from ~/.ssh/config" dialog. */
  importOpen: false,
  paletteOpen: false,
  /** Profile being edited (a copy); `isNew` for unsaved profiles. */
  editor: null as { profile: Profile; isNew: boolean } | null,
  hud: false,
  confirm: null as ConfirmRequest | null,
  /** Shown one at a time, oldest first. */
  prompts: [] as PendingPrompt[],
});

export function answerPrompt(id: number, response: PromptResponse) {
  ui.prompts = ui.prompts.filter((p) => p.id !== id);
  void sshPromptReply(id, response).catch((e) => console.error('prompt reply failed', e));
}

/** The pane closed or its connection ended: its questions no longer matter. */
export function dropPrompts(paneId: string) {
  ui.prompts = ui.prompts.filter((p) => p.paneId !== paneId);
}

/** Ask the user to confirm (styled in-app dialog). Resolves false if dismissed. */
export function confirmDialog(title: string, message: string, confirmLabel = 'Close'): Promise<boolean> {
  ui.confirm?.resolve(false);
  return new Promise((resolve) => {
    ui.confirm = {
      title,
      message,
      confirmLabel,
      resolve: (ok) => {
        ui.confirm = null;
        resolve(ok);
      },
    };
  });
}

/** Answer `paneId`'s open questions with "cancel" (e.g. its dialog closed mid-login). */
export function cancelPrompts(paneId: string) {
  for (const p of ui.prompts.filter((p) => p.paneId === paneId)) answerPrompt(p.id, { kind: 'cancel' });
}
