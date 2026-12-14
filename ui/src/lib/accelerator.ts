// Keyboard shortcuts as menu accelerators (`CmdOrCtrl+Shift+O`): from key presses, and shown
// the macOS way (⇧⌘O). Pure functions, unit-tested.

const CODE_KEYS: Record<string, string> = {
  Enter: 'Enter',
  NumpadEnter: 'Enter',
  Backspace: 'Backspace',
  Delete: 'Delete',
  Tab: 'Tab',
  Space: 'Space',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  Equal: '=',
  Minus: '-',
  BracketLeft: '[',
  BracketRight: ']',
  Comma: ',',
  Period: '.',
  Slash: '/',
  Backslash: '\\',
  Semicolon: ';',
  Quote: "'",
  Backquote: '`',
};

/** The key part of an accelerator for a physical key, or null for keys we don't bind. */
function keyOf(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return CODE_KEYS[code] ?? null;
}

export type Recorded =
  | { kind: 'accelerator'; accelerator: string }
  /** Still waiting (only modifiers pressed so far). */
  | { kind: 'pending' }
  | { kind: 'cancel' }
  | { kind: 'clear' }
  | { kind: 'invalid'; reason: string };

/** Interpret a key press while recording a shortcut. */
export function recordKey(e: Pick<KeyboardEvent, 'code' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>): Recorded {
  const mods = e.metaKey || e.ctrlKey || e.altKey;
  if (!mods && !e.shiftKey && e.code === 'Escape') return { kind: 'cancel' };
  if (!mods && !e.shiftKey && (e.code === 'Backspace' || e.code === 'Delete')) return { kind: 'clear' };
  if (/^(Meta|Control|Alt|Shift)(Left|Right)$/.test(e.code) || e.code === 'CapsLock') return { kind: 'pending' };
  const key = keyOf(e.code);
  if (!key) return { kind: 'invalid', reason: 'That key can’t be used in a shortcut.' };
  const fn = /^F\d+$/.test(key);
  if (!mods && !fn) return { kind: 'invalid', reason: 'Include ⌘, ⌃ or ⌥ (typing needs plain keys).' };
  const parts: string[] = [];
  if (e.metaKey) parts.push('CmdOrCtrl');
  if (e.ctrlKey) parts.push('Ctrl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  parts.push(key);
  return { kind: 'accelerator', accelerator: parts.join('+') };
}

const GLYPHS: Record<string, string> = {
  Enter: '↩',
  Backspace: '⌫',
  Delete: '⌦',
  Tab: '⇥',
  Space: 'Space',
  Left: '←',
  Right: '→',
  Up: '↑',
  Down: '↓',
  Home: '↖',
  End: '↘',
  PageUp: '⇞',
  PageDown: '⇟',
};

/** `CmdOrCtrl+Shift+O` → `⇧⌘O` (modifiers in the order macOS menus use: ⌃⌥⇧⌘). */
export function displayAccelerator(accel: string | null | undefined): string {
  if (!accel) return '';
  const parts = accel.split('+');
  // `CmdOrCtrl+=`… and `CmdOrCtrl++` style: the key is the last part (may itself be '+').
  const key = accel.endsWith('++') ? '+' : parts[parts.length - 1];
  const mods = new Set(parts.slice(0, accel.endsWith('++') ? -2 : -1).map((m) => m.toLowerCase()));
  let out = '';
  if (mods.has('ctrl') || mods.has('control')) out += '⌃';
  if (mods.has('alt') || mods.has('option')) out += '⌥';
  if (mods.has('shift')) out += '⇧';
  if (mods.has('cmdorctrl') || mods.has('commandorcontrol') || mods.has('cmd') || mods.has('command') || mods.has('super'))
    out += '⌘';
  return out + (GLYPHS[key] ?? key.toUpperCase());
}

/** Same shortcut, however it's spelled (`cmdorctrl+shift+o` = `CmdOrCtrl+Shift+O`). */
export function sameAccelerator(a: string | null | undefined, b: string | null | undefined): boolean {
  return !!a && !!b && displayAccelerator(a) === displayAccelerator(b);
}
