// The commands that have keyboard shortcuts, and the shortcut each has now (defaults from the
// backend's command table, changed by `settings.shortcuts` on macOS, `shortcuts_windows` else).

import { displayAccelerator } from './accelerator';
import * as ipc from './ipc';
import { SHORTCUTS_KEY } from './platform';
import { settings } from './settings.svelte';

class Shortcuts {
  commands = $state<ipc.ShortcutCommand[]>([]);
  /** A shortcut is being recorded in the settings: key presses go there, not to commands. */
  recording = $state(false);

  async load() {
    this.commands = await ipc.shortcutsList();
  }

  /** The accelerator `id` has now, or null for none. */
  current(id: string): string | null {
    const override = settings.current[SHORTCUTS_KEY]?.[id];
    if (override !== undefined) return override || null;
    return this.commands.find((c) => c.id === id)?.default ?? null;
  }

  /** `⇧⌘O` (macOS) or `Ctrl+Shift+O` style, or '' for none. */
  label(id: string): string {
    return displayAccelerator(this.current(id));
  }

  /** Set `id`'s shortcut (null = none). Back to the default drops the override. */
  set(id: string, accelerator: string | null) {
    const def = this.commands.find((c) => c.id === id)?.default ?? null;
    settings.update((s) => {
      const map = (s[SHORTCUTS_KEY] ??= {});
      if (accelerator === def) delete map[id];
      else map[id] = accelerator ?? '';
    });
  }

  resetAll() {
    settings.update((s) => (s[SHORTCUTS_KEY] = {}));
  }
}

export const shortcuts = new Shortcuts();
