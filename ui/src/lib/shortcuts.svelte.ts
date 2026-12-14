// The commands that have keyboard shortcuts, and the shortcut each has now (defaults from the
// backend's command table, changed by `settings.shortcuts`).
import { displayAccelerator } from './accelerator';
import * as ipc from './ipc';
import { settings } from './settings.svelte';

class Shortcuts {
  commands = $state<ipc.ShortcutCommand[]>([]);

  async load() {
    this.commands = await ipc.shortcutsList();
  }

  /** The accelerator `id` has now, or null for none. */
  current(id: string): string | null {
    const override = settings.current.shortcuts?.[id];
    if (override !== undefined) return override || null;
    return this.commands.find((c) => c.id === id)?.default ?? null;
  }

  /** `⇧⌘O` style, or '' for none. */
  label(id: string): string {
    return displayAccelerator(this.current(id));
  }

  /** Set `id`'s shortcut (null = none). Back to the default drops the override. */
  set(id: string, accelerator: string | null) {
    const def = this.commands.find((c) => c.id === id)?.default ?? null;
    settings.update((s) => {
      s.shortcuts ??= {};
      if (accelerator === def) delete s.shortcuts[id];
      else s.shortcuts[id] = accelerator ?? '';
    });
  }

  resetAll() {
    settings.update((s) => (s.shortcuts = {}));
  }
}

export const shortcuts = new Shortcuts();
