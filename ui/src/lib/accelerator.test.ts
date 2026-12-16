import { describe, expect, it } from 'vitest';
import { displayAccelerator, matchesAccelerator, recordKey, sameAccelerator } from './accelerator';

const key = (code: string, mods: Partial<Record<'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey', boolean>> = {}) => ({
  code,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe('accelerators', () => {
  it('records key presses', () => {
    expect(recordKey(key('KeyO', { metaKey: true, shiftKey: true }), true)).toEqual({
      kind: 'accelerator',
      accelerator: 'CmdOrCtrl+Shift+O',
    });
    expect(recordKey(key('ArrowLeft', { metaKey: true, altKey: true }), true)).toEqual({
      kind: 'accelerator',
      accelerator: 'CmdOrCtrl+Alt+Left',
    });
    expect(recordKey(key('Equal', { metaKey: true }), true)).toEqual({ kind: 'accelerator', accelerator: 'CmdOrCtrl+=' });
    expect(recordKey(key('F5'), true)).toEqual({ kind: 'accelerator', accelerator: 'F5' });
    expect(recordKey(key('Digit1', { ctrlKey: true }), true)).toEqual({ kind: 'accelerator', accelerator: 'Ctrl+1' });
  });

  it('waits, cancels, clears and refuses', () => {
    expect(recordKey(key('MetaLeft', { metaKey: true }), true).kind).toBe('pending');
    expect(recordKey(key('Escape'), true).kind).toBe('cancel');
    expect(recordKey(key('Backspace'), true).kind).toBe('clear');
    expect(recordKey(key('KeyA'), true).kind).toBe('invalid');
    expect(recordKey(key('KeyA', { shiftKey: true }), true).kind).toBe('invalid');
    expect(recordKey(key('IntlRo', { metaKey: true }), true).kind).toBe('invalid');
  });

  it('displays the macOS way', () => {
    expect(displayAccelerator('CmdOrCtrl+Shift+O', true)).toBe('⇧⌘O');
    expect(displayAccelerator('CmdOrCtrl+Alt+Left', true)).toBe('⌥⌘←');
    expect(displayAccelerator('Ctrl+Alt+Shift+CmdOrCtrl+K', true)).toBe('⌃⌥⇧⌘K');
    expect(displayAccelerator('CmdOrCtrl+Shift+Enter', true)).toBe('⇧⌘↩');
    expect(displayAccelerator('CmdOrCtrl+=', true)).toBe('⌘=');
    expect(displayAccelerator('CmdOrCtrl+,', true)).toBe('⌘,');
    expect(displayAccelerator(null, true)).toBe('');
    expect(sameAccelerator('cmdorctrl+shift+o', 'CmdOrCtrl+Shift+O', true)).toBe(true);
    expect(sameAccelerator('CmdOrCtrl+O', 'CmdOrCtrl+Shift+O', true)).toBe(false);
  });

  it('records and displays the Windows way', () => {
    expect(recordKey(key('KeyT', { ctrlKey: true, shiftKey: true }), false)).toEqual({
      kind: 'accelerator',
      accelerator: 'Ctrl+Shift+T',
    });
    expect(recordKey(key('KeyA'), false)).toEqual({ kind: 'invalid', reason: 'Include Ctrl or Alt (typing needs plain keys).' });
    expect(displayAccelerator('Ctrl+Shift+T', false)).toBe('Ctrl+Shift+T');
    expect(displayAccelerator('CmdOrCtrl+Shift+O', false)).toBe('Ctrl+Shift+O');
    expect(displayAccelerator('Ctrl+Alt+Left', false)).toBe('Ctrl+Alt+←');
    expect(displayAccelerator('Ctrl+Shift+Tab', false)).toBe('Ctrl+Shift+Tab');
    expect(displayAccelerator('Alt+1', false)).toBe('Alt+1');
    expect(displayAccelerator('Ctrl+=', false)).toBe('Ctrl+=');
    // CmdOrCtrl is Ctrl on Windows, ⌘ on macOS.
    expect(sameAccelerator('CmdOrCtrl+K', 'Ctrl+K', false)).toBe(true);
    expect(sameAccelerator('CmdOrCtrl+K', 'Ctrl+K', true)).toBe(false);
  });

  it('matches key presses', () => {
    const ctrlShiftT = key('KeyT', { ctrlKey: true, shiftKey: true });
    expect(matchesAccelerator('Ctrl+Shift+T', ctrlShiftT, false)).toBe(true);
    expect(matchesAccelerator('CmdOrCtrl+Shift+T', ctrlShiftT, false)).toBe(true);
    expect(matchesAccelerator('CmdOrCtrl+Shift+T', ctrlShiftT, true)).toBe(false);
    expect(matchesAccelerator('Ctrl+T', ctrlShiftT, false)).toBe(false);
    expect(matchesAccelerator('Ctrl+Shift+T', key('KeyT', { ctrlKey: true }), false)).toBe(false);
    expect(matchesAccelerator('Ctrl+Tab', key('Tab', { ctrlKey: true }), false)).toBe(true);
    expect(matchesAccelerator('Alt+3', key('Digit3', { altKey: true }), false)).toBe(true);
    expect(matchesAccelerator('Ctrl+=', key('Equal', { ctrlKey: true }), false)).toBe(true);
    expect(matchesAccelerator('Ctrl+Alt+Enter', key('NumpadEnter', { ctrlKey: true, altKey: true }), false)).toBe(true);
    expect(matchesAccelerator('CmdOrCtrl+K', key('KeyK', { metaKey: true }), true)).toBe(true);
    expect(matchesAccelerator(null, ctrlShiftT, false)).toBe(false);
  });
});
