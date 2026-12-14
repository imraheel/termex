// Read color schemes from other terminals' files: iTerm2 (.itermcolors, an XML plist, also
// what most scheme collections publish) and Windows Terminal (JSON). Pure functions.
import type { ColorScheme } from './themes';

type Theme = ColorScheme['theme'];

const ANSI_KEYS = [
  'black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white',
  'brightBlack', 'brightRed', 'brightGreen', 'brightYellow',
  'brightBlue', 'brightMagenta', 'brightCyan', 'brightWhite',
] as const;

const hex2 = (v: number) =>
  Math.round(Math.min(1, Math.max(0, v)) * 255)
    .toString(16)
    .padStart(2, '0');

/** A stable id from a name: `Solarized Dark (Patched)` → `custom-solarized-dark-patched`. */
export function schemeId(name: string): string {
  const slug = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
  return `custom-${slug || 'scheme'}`;
}

/** Parse the top-level dict of an .itermcolors plist into { key: {component: number} }. */
function plistColors(xml: string): Map<string, Record<string, number>> {
  const out = new Map<string, Record<string, number>>();
  // Each color: <key>Name</key> <dict> ... </dict> (color dicts don't nest further).
  const entry = /<key>([^<]+)<\/key>\s*<dict>([\s\S]*?)<\/dict>/g;
  for (const m of xml.matchAll(entry)) {
    const comps: Record<string, number> = {};
    const comp = /<key>([^<]+)<\/key>\s*<(real|integer)>([^<]+)<\/\2>/g;
    for (const c of m[2].matchAll(comp)) comps[c[1].trim()] = Number(c[3]);
    out.set(m[1].trim(), comps);
  }
  return out;
}

function plistHex(c: Record<string, number> | undefined): string | null {
  if (!c || !['Red Component', 'Green Component', 'Blue Component'].every((k) => Number.isFinite(c[k]))) return null;
  return `#${hex2(c['Red Component'])}${hex2(c['Green Component'])}${hex2(c['Blue Component'])}`;
}

export function parseItermColors(xml: string, name: string): ColorScheme {
  if (!/<plist[\s>]/.test(xml)) throw new Error('This isn’t an iTerm2 color file (.itermcolors).');
  const colors = plistColors(xml);
  const get = (key: string) => plistHex(colors.get(key));
  const ansi: string[] = [];
  for (let i = 0; i < 16; i++) {
    const c = get(`Ansi ${i} Color`);
    if (!c) throw new Error(`The file has no “Ansi ${i} Color”.`);
    ansi.push(c);
  }
  const background = get('Background Color') ?? ansi[0];
  const foreground = get('Foreground Color') ?? ansi[7];
  const theme = {
    background,
    foreground,
    cursor: get('Cursor Color') ?? foreground,
    selectionBackground: get('Selection Color') ?? ansi[8],
  } as Theme;
  ANSI_KEYS.forEach((k, i) => (theme[k] = ansi[i]));
  return { id: schemeId(name), name, theme };
}

const WT_KEYS: Record<(typeof ANSI_KEYS)[number], string> = {
  black: 'black', red: 'red', green: 'green', yellow: 'yellow', blue: 'blue', magenta: 'purple', cyan: 'cyan',
  white: 'white', brightBlack: 'brightBlack', brightRed: 'brightRed', brightGreen: 'brightGreen',
  brightYellow: 'brightYellow', brightBlue: 'brightBlue', brightMagenta: 'brightPurple', brightCyan: 'brightCyan',
  brightWhite: 'brightWhite',
};

const isHex = (v: unknown): v is string => typeof v === 'string' && /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(v);

function wtScheme(o: Record<string, unknown>, fallbackName: string): ColorScheme {
  const name = typeof o.name === 'string' && o.name.trim() ? o.name.trim() : fallbackName;
  const theme = {} as Theme;
  for (const k of ANSI_KEYS) {
    const v = o[WT_KEYS[k]] ?? o[k];
    if (!isHex(v)) throw new Error(`“${name}” has no valid “${WT_KEYS[k]}” color.`);
    theme[k] = v;
  }
  theme.background = isHex(o.background) ? o.background : theme.black;
  theme.foreground = isHex(o.foreground) ? o.foreground : theme.white;
  theme.cursor = isHex(o.cursorColor) ? o.cursorColor : theme.foreground;
  theme.selectionBackground = isHex(o.selectionBackground) ? o.selectionBackground : theme.brightBlack;
  return { id: schemeId(name), name, theme };
}

/** One scheme, an array of them, or a whole settings.json with a `schemes` list. */
export function parseWindowsTerminal(text: string, fallbackName: string): ColorScheme[] {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    throw new Error('The file isn’t valid JSON.');
  }
  const list = Array.isArray(data)
    ? data
    : data && typeof data === 'object' && Array.isArray((data as { schemes?: unknown }).schemes)
      ? (data as { schemes: unknown[] }).schemes
      : [data];
  const schemes = list
    .filter((o): o is Record<string, unknown> => !!o && typeof o === 'object')
    .map((o, i) => wtScheme(o, list.length > 1 ? `${fallbackName} ${i + 1}` : fallbackName));
  if (!schemes.length) throw new Error('No color schemes found in the file.');
  return schemes;
}

/** Parse a scheme file by its name/contents. `fileName` gives the scheme its default name. */
export function parseSchemeFile(fileName: string, text: string): ColorScheme[] {
  const base = fileName.replace(/^.*[\\/]/, '').replace(/\.[^.]+$/, '') || 'Imported';
  if (/\.json$/i.test(fileName) || text.trimStart().startsWith('{') || text.trimStart().startsWith('[')) {
    return parseWindowsTerminal(text, base);
  }
  return [parseItermColors(text, base)];
}
