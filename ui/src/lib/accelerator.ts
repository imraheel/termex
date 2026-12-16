// Keyboard shortcuts as menu accelerators (`CmdOrCtrl+Shift+O`): from key presses, matched
// against key presses (Windows has no menu bar to do it), and shown the platform's way (⇧⌘O on
// macOS, Ctrl+Shift+O elsewhere). Pure functions, unit-tested; `mac` picks the platform.
import { isMac } from './platform';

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
type Keys = Pick<KeyboardEvent, 'code' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>;

export function recordKey(e: Keys, mac = isMac): Recorded {
  const mods = e.metaKey || e.ctrlKey || e.altKey;
  if (!mods && !e.shiftKey && e.code === 'Escape') return { kind: 'cancel' };
  if (!mods && !e.shiftKey && (e.code === 'Backspace' || e.code === 'Delete')) return { kind: 'clear' };
  if (/^(Meta|Control|Alt|Shift)(Left|Right)$/.test(e.code) || e.code === 'CapsLock') return { kind: 'pending' };
  const key = keyOf(e.code);
  if (!key) return { kind: 'invalid', reason: 'That key can’t be used in a shortcut.' };
  const fn = /^F\d+$/.test(key);
  if (!mods && !fn) {
    return { kind: 'invalid', reason: mac ? 'Include ⌘, ⌃ or ⌥ (typing needs plain keys).' : 'Include Ctrl or Alt (typing needs plain keys).' };
  }
  const parts: string[] = [];
  // ⌘ on macOS; the Windows key elsewhere (Ctrl is spelled Ctrl there).
  if (e.metaKey) parts.push(mac ? 'CmdOrCtrl' : 'Super');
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

interface Parsed {
  cmd: boolean;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  /** As in accelerators: `O`, `1`, `=`, `Left`, `Enter`, `F5`… */
  key: string;
}

/** Split an accelerator into modifiers and key. `CmdOrCtrl` is ⌘ on macOS and Ctrl elsewhere. */
function parse(accel: string, mac: boolean): Parsed {
  const parts = accel.split('+');
  // `CmdOrCtrl+=`… and `CmdOrCtrl++` style: the key is the last part (may itself be '+').
  const plusKey = accel.endsWith('++');
  const key = plusKey ? '+' : parts[parts.length - 1];
  const mods = new Set(parts.slice(0, plusKey ? -2 : -1).map((m) => m.toLowerCase()));
  const either = mods.has('cmdorctrl') || mods.has('commandorcontrol');
  const meta = mods.has('cmd') || mods.has('command') || mods.has('super') || mods.has('meta');
  const ctrl = mods.has('ctrl') || mods.has('control');
  return {
    cmd: meta || (either && mac),
    ctrl: ctrl || (either && !mac),
    alt: mods.has('alt') || mods.has('option'),
    shift: mods.has('shift'),
    key,
  };
}

const WORDS: Record<string, string> = { Left: '←', Right: '→', Up: '↑', Down: '↓' };

/** `CmdOrCtrl+Shift+O` → `⇧⌘O` on macOS (modifiers in macOS menu order: ⌃⌥⇧⌘), and
 *  `Ctrl+Shift+O` elsewhere. */
export function displayAccelerator(accel: string | null | undefined, mac = isMac): string {
  if (!accel) return '';
  const p = parse(accel, mac);
  if (!mac) {
    const mods = [p.ctrl && 'Ctrl', p.alt && 'Alt', p.shift && 'Shift', p.cmd && 'Win'].filter(Boolean);
    const key = WORDS[p.key] ?? (p.key.length === 1 ? p.key.toUpperCase() : p.key);
    return [...mods, key].join('+');
  }
  let out = '';
  if (p.ctrl) out += '⌃';
  if (p.alt) out += '⌥';
  if (p.shift) out += '⇧';
  if (p.cmd) out += '⌘';
  return out + (GLYPHS[p.key] ?? p.key.toUpperCase());
}

/** Same shortcut, however it's spelled (`cmdorctrl+shift+o` = `CmdOrCtrl+Shift+O`). */
export function sameAccelerator(a: string | null | undefined, b: string | null | undefined, mac = isMac): boolean {
  return !!a && !!b && displayAccelerator(a, mac) === displayAccelerator(b, mac);
}

/** Whether a key press is this shortcut (exactly these modifiers). */
export function matchesAccelerator(accel: string | null | undefined, e: Keys, mac = isMac): boolean {
  if (!accel) return false;
  const key = keyOf(e.code);
  if (!key) return false;
  const p = parse(accel, mac);
  return (
    p.key.toUpperCase() === key.toUpperCase() &&
    p.cmd === e.metaKey &&
    p.ctrl === e.ctrlKey &&
    p.alt === e.altKey &&
    p.shift === e.shiftKey
  );
}
