import { describe, expect, it } from 'vitest';
import { displayAccelerator, recordKey, sameAccelerator } from './accelerator';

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
    expect(recordKey(key('KeyO', { metaKey: true, shiftKey: true }))).toEqual({
      kind: 'accelerator',
      accelerator: 'CmdOrCtrl+Shift+O',
    });
    expect(recordKey(key('ArrowLeft', { metaKey: true, altKey: true }))).toEqual({
      kind: 'accelerator',
      accelerator: 'CmdOrCtrl+Alt+Left',
    });
    expect(recordKey(key('Equal', { metaKey: true }))).toEqual({ kind: 'accelerator', accelerator: 'CmdOrCtrl+=' });
    expect(recordKey(key('F5'))).toEqual({ kind: 'accelerator', accelerator: 'F5' });
    expect(recordKey(key('Digit1', { ctrlKey: true }))).toEqual({ kind: 'accelerator', accelerator: 'Ctrl+1' });
  });

  it('waits, cancels, clears and refuses', () => {
    expect(recordKey(key('MetaLeft', { metaKey: true })).kind).toBe('pending');
    expect(recordKey(key('Escape')).kind).toBe('cancel');
    expect(recordKey(key('Backspace')).kind).toBe('clear');
    expect(recordKey(key('KeyA')).kind).toBe('invalid');
    expect(recordKey(key('KeyA', { shiftKey: true })).kind).toBe('invalid');
    expect(recordKey(key('IntlRo', { metaKey: true })).kind).toBe('invalid');
  });

  it('displays the macOS way', () => {
    expect(displayAccelerator('CmdOrCtrl+Shift+O')).toBe('⇧⌘O');
    expect(displayAccelerator('CmdOrCtrl+Alt+Left')).toBe('⌥⌘←');
    expect(displayAccelerator('Ctrl+Alt+Shift+CmdOrCtrl+K')).toBe('⌃⌥⇧⌘K');
    expect(displayAccelerator('CmdOrCtrl+Shift+Enter')).toBe('⇧⌘↩');
    expect(displayAccelerator('CmdOrCtrl+=')).toBe('⌘=');
    expect(displayAccelerator('CmdOrCtrl+,')).toBe('⌘,');
    expect(displayAccelerator(null)).toBe('');
    expect(sameAccelerator('cmdorctrl+shift+o', 'CmdOrCtrl+Shift+O')).toBe(true);
    expect(sameAccelerator('CmdOrCtrl+O', 'CmdOrCtrl+Shift+O')).toBe(false);
  });
});
