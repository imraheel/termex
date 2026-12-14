import { describe, expect, it } from 'vitest';
import { parseSchemeFile, schemeId } from './schemeImport';

function itermColor(key: string, r: number, g: number, b: number) {
  return `<key>${key}</key>
	<dict>
		<key>Alpha Component</key><real>1</real>
		<key>Blue Component</key><real>${b}</real>
		<key>Color Space</key><string>sRGB</string>
		<key>Green Component</key><real>${g}</real>
		<key>Red Component</key><real>${r}</real>
	</dict>`;
}

function itermFile(extra = '') {
  const ansi = Array.from({ length: 16 }, (_, i) => itermColor(`Ansi ${i} Color`, i / 15, 0, 1 - i / 15)).join('\n');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
${ansi}
${itermColor('Background Color', 0.1, 0.1, 0.1)}
${itermColor('Foreground Color', 1, 1, 1)}
${extra}
</dict>
</plist>`;
}

describe('scheme import', () => {
  it('reads iTerm2 files', () => {
    const [s] = parseSchemeFile('/Users/me/Downloads/My Theme.itermcolors', itermFile());
    expect(s.name).toBe('My Theme');
    expect(s.id).toBe('custom-my-theme');
    expect(s.theme.background).toBe('#1a1a1a');
    expect(s.theme.foreground).toBe('#ffffff');
    expect(s.theme.black).toBe('#0000ff');
    expect(s.theme.brightWhite).toBe('#ff0000');
    // Missing cursor/selection fall back sensibly.
    expect(s.theme.cursor).toBe('#ffffff');
    expect(s.theme.selectionBackground).toBe(s.theme.brightBlack);
    const [withCursor] = parseSchemeFile('x.itermcolors', itermFile(itermColor('Cursor Color', 1, 0.5, 0)));
    expect(withCursor.theme.cursor).toBe('#ff8000');
  });

  it('rejects incomplete iTerm2 files', () => {
    expect(() => parseSchemeFile('a.itermcolors', '<plist><dict></dict></plist>')).toThrow(/Ansi 0/);
    expect(() => parseSchemeFile('a.itermcolors', 'hello')).toThrow(/iTerm2/);
  });

  it('reads Windows Terminal schemes', () => {
    const one = {
      name: 'Campbell',
      background: '#0C0C0C',
      foreground: '#CCCCCC',
      cursorColor: '#FFFFFF',
      black: '#0C0C0C', red: '#C50F1F', green: '#13A10E', yellow: '#C19C00', blue: '#0037DA', purple: '#881798',
      cyan: '#3A96DD', white: '#CCCCCC', brightBlack: '#767676', brightRed: '#E74856', brightGreen: '#16C60C',
      brightYellow: '#F9F1A5', brightBlue: '#3B78FF', brightPurple: '#B4009E', brightCyan: '#61D6D6', brightWhite: '#F2F2F2',
    };
    const [s] = parseSchemeFile('campbell.json', JSON.stringify(one));
    expect(s.name).toBe('Campbell');
    expect(s.theme.magenta).toBe('#881798');
    expect(s.theme.cursor).toBe('#FFFFFF');
    const many = parseSchemeFile('settings.json', JSON.stringify({ schemes: [one, { ...one, name: 'Other' }] }));
    expect(many.map((m) => m.name)).toEqual(['Campbell', 'Other']);
    expect(() => parseSchemeFile('bad.json', JSON.stringify({ name: 'X', red: 'red' }))).toThrow(/black/);
    expect(() => parseSchemeFile('bad.json', '{nope')).toThrow(/JSON/);
  });

  it('makes ids from names', () => {
    expect(schemeId('Solarized Dark (Patched)')).toBe('custom-solarized-dark-patched');
    expect(schemeId('***')).toBe('custom-scheme');
  });
});
