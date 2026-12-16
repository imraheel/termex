// App shortcuts on Windows (and Linux). On macOS the menu bar's accelerators run commands; there
// is no menu bar elsewhere, so key presses are matched against the shortcuts here, before the
// terminal (or any other element) sees them.
import { matchesAccelerator } from '../accelerator';
import { isMac } from '../platform';
import { shortcuts } from '../shortcuts.svelte';
import { runCommand } from './commands';

/** The command a key press is the shortcut of, if any. */
export function commandFor(e: KeyboardEvent): string | null {
  // Lone modifiers, and while a new shortcut is being recorded (the recorder wants the keys).
  if (shortcuts.recording || ['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return null;
  return shortcuts.commands.find((c) => matchesAccelerator(shortcuts.current(c.id), e))?.id ?? null;
}

/** Start handling shortcut keys (not on macOS). Returns the function that stops it. */
export function installShortcutKeys(): () => void {
  if (isMac) return () => {};
  const onKey = (e: KeyboardEvent) => {
    const id = commandFor(e);
    if (!id) return;
    e.preventDefault();
    e.stopPropagation();
    runCommand(id);
  };
  // Capture phase on the window: runs before xterm's own key handling.
  window.addEventListener('keydown', onKey, true);
  return () => window.removeEventListener('keydown', onKey, true);
}
