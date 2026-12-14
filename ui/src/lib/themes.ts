// Built-in terminal color schemes. The app chrome (tab bar, dialogs) is derived from the
// active scheme so the whole window matches.
import type { ITheme } from '@xterm/xterm';
import { customSchemes } from './schemes.svelte';

export interface ColorScheme {
  id: string;
  name: string;
  theme: Required<
    Pick<
      ITheme,
      | 'background' | 'foreground' | 'cursor' | 'selectionBackground'
      | 'black' | 'red' | 'green' | 'yellow' | 'blue' | 'magenta' | 'cyan' | 'white'
      | 'brightBlack' | 'brightRed' | 'brightGreen' | 'brightYellow'
      | 'brightBlue' | 'brightMagenta' | 'brightCyan' | 'brightWhite'
    >
  >;
}

const ansi = (c: string[]) => ({
  black: c[0], red: c[1], green: c[2], yellow: c[3], blue: c[4], magenta: c[5], cyan: c[6], white: c[7],
  brightBlack: c[8], brightRed: c[9], brightGreen: c[10], brightYellow: c[11],
  brightBlue: c[12], brightMagenta: c[13], brightCyan: c[14], brightWhite: c[15],
});

const SOLARIZED = [
  '#073642', '#dc322f', '#859900', '#b58900', '#268bd2', '#d33682', '#2aa198', '#eee8d5',
  '#002b36', '#cb4b16', '#586e75', '#657b83', '#839496', '#6c71c4', '#93a1a1', '#fdf6e3',
];

export const COLOR_SCHEMES: ColorScheme[] = [
  {
    id: 'termex-dark',
    name: 'Termex Dark',
    theme: {
      background: '#1e1f29', foreground: '#e6e6ef', cursor: '#7aa2f7', selectionBackground: '#3b3d57',
      ...ansi([
        '#15161e', '#f7768e', '#9ece6a', '#e0af68', '#7aa2f7', '#bb9af7', '#7dcfff', '#a9b1d6',
        '#414868', '#ff899d', '#9fe044', '#faba4a', '#8db0ff', '#c7a9ff', '#a4daff', '#c0caf5',
      ]),
    },
  },
  {
    id: 'dracula',
    name: 'Dracula',
    theme: {
      background: '#282a36', foreground: '#f8f8f2', cursor: '#f8f8f2', selectionBackground: '#44475a',
      ...ansi([
        '#21222c', '#ff5555', '#50fa7b', '#f1fa8c', '#bd93f9', '#ff79c6', '#8be9fd', '#f8f8f2',
        '#6272a4', '#ff6e6e', '#69ff94', '#ffffa5', '#d6acff', '#ff92df', '#a4ffff', '#ffffff',
      ]),
    },
  },
  {
    id: 'one-dark',
    name: 'One Dark',
    theme: {
      background: '#282c34', foreground: '#abb2bf', cursor: '#528bff', selectionBackground: '#3e4451',
      ...ansi([
        '#282c34', '#e06c75', '#98c379', '#e5c07b', '#61afef', '#c678dd', '#56b6c2', '#abb2bf',
        '#5c6370', '#e06c75', '#98c379', '#e5c07b', '#61afef', '#c678dd', '#56b6c2', '#ffffff',
      ]),
    },
  },
  {
    id: 'nord',
    name: 'Nord',
    theme: {
      background: '#2e3440', foreground: '#d8dee9', cursor: '#d8dee9', selectionBackground: '#434c5e',
      ...ansi([
        '#3b4252', '#bf616a', '#a3be8c', '#ebcb8b', '#81a1c1', '#b48ead', '#88c0d0', '#e5e9f0',
        '#4c566a', '#bf616a', '#a3be8c', '#ebcb8b', '#81a1c1', '#b48ead', '#8fbcbb', '#eceff4',
      ]),
    },
  },
  {
    id: 'gruvbox-dark',
    name: 'Gruvbox Dark',
    theme: {
      background: '#282828', foreground: '#ebdbb2', cursor: '#ebdbb2', selectionBackground: '#504945',
      ...ansi([
        '#282828', '#cc241d', '#98971a', '#d79921', '#458588', '#b16286', '#689d6a', '#a89984',
        '#928374', '#fb4934', '#b8bb26', '#fabd2f', '#83a598', '#d3869b', '#8ec07c', '#ebdbb2',
      ]),
    },
  },
  {
    id: 'solarized-dark',
    name: 'Solarized Dark',
    theme: {
      background: '#002b36', foreground: '#839496', cursor: '#93a1a1', selectionBackground: '#073642',
      ...ansi(SOLARIZED),
    },
  },
  {
    id: 'tokyo-night',
    name: 'Tokyo Night',
    theme: {
      background: '#1a1b26', foreground: '#c0caf5', cursor: '#c0caf5', selectionBackground: '#33467c',
      ...ansi([
        '#15161e', '#f7768e', '#9ece6a', '#e0af68', '#7aa2f7', '#bb9af7', '#7dcfff', '#a9b1d6',
        '#414868', '#f7768e', '#9ece6a', '#e0af68', '#7aa2f7', '#bb9af7', '#7dcfff', '#c0caf5',
      ]),
    },
  },
  {
    id: 'catppuccin-mocha',
    name: 'Catppuccin Mocha',
    theme: {
      background: '#1e1e2e', foreground: '#cdd6f4', cursor: '#f5e0dc', selectionBackground: '#45475a',
      ...ansi([
        '#45475a', '#f38ba8', '#a6e3a1', '#f9e2af', '#89b4fa', '#f5c2e7', '#94e2d5', '#bac2de',
        '#585b70', '#f38ba8', '#a6e3a1', '#f9e2af', '#89b4fa', '#f5c2e7', '#94e2d5', '#a6adc8',
      ]),
    },
  },
  {
    id: 'monokai',
    name: 'Monokai',
    theme: {
      background: '#272822', foreground: '#f8f8f2', cursor: '#f8f8f0', selectionBackground: '#49483e',
      ...ansi([
        '#272822', '#f92672', '#a6e22e', '#f4bf75', '#66d9ef', '#ae81ff', '#a1efe4', '#f8f8f2',
        '#75715e', '#f92672', '#a6e22e', '#f4bf75', '#66d9ef', '#ae81ff', '#a1efe4', '#f9f8f5',
      ]),
    },
  },
  {
    id: 'ayu-dark',
    name: 'Ayu Dark',
    theme: {
      background: '#0b0e14', foreground: '#bfbdb6', cursor: '#e6b450', selectionBackground: '#273747',
      ...ansi([
        '#1e232b', '#ea6c73', '#7fd962', '#f9af4f', '#53bdfa', '#cda1fa', '#90e1c6', '#c7c7c7',
        '#686868', '#f07178', '#aad94c', '#ffb454', '#59c2ff', '#d2a6ff', '#95e6cb', '#ffffff',
      ]),
    },
  },
  {
    id: 'catppuccin-latte',
    name: 'Catppuccin Latte',
    theme: {
      background: '#eff1f5', foreground: '#4c4f69', cursor: '#dc8a78', selectionBackground: '#acb0be',
      ...ansi([
        '#5c5f77', '#d20f39', '#40a02b', '#df8e1d', '#1e66f5', '#ea76cb', '#179299', '#acb0be',
        '#6c6f85', '#d20f39', '#40a02b', '#df8e1d', '#1e66f5', '#ea76cb', '#179299', '#bcc0cc',
      ]),
    },
  },
  {
    id: 'solarized-light',
    name: 'Solarized Light',
    theme: {
      background: '#fdf6e3', foreground: '#657b83', cursor: '#586e75', selectionBackground: '#eee8d5',
      ...ansi(SOLARIZED),
    },
  },
  {
    id: 'github-light',
    name: 'GitHub Light',
    theme: {
      background: '#ffffff', foreground: '#24292f', cursor: '#0969da', selectionBackground: '#b6e3ff',
      ...ansi([
        '#24292f', '#cf222e', '#116329', '#4d2d00', '#0969da', '#8250df', '#1b7c83', '#6e7781',
        '#57606a', '#a40e26', '#1a7f37', '#633c01', '#218bff', '#a475f9', '#3192aa', '#8c959f',
      ]),
    },
  },
];

/** Built-in and imported schemes, built-in first. */
export function allSchemes(): ColorScheme[] {
  return [...COLOR_SCHEMES, ...customSchemes.list];
}

export function schemeById(id: string): ColorScheme {
  return COLOR_SCHEMES.find((s) => s.id === id) ?? customSchemes.list.find((s) => s.id === id) ?? COLOR_SCHEMES[0];
}

function parseHex(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  const full = h.length === 3 ? [...h].map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(full, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

/** Blend `a` toward `b` by `t` (0..1). */
export function mix(a: string, b: string, t: number): string {
  const [ar, ag, ab] = parseHex(a);
  const [br, bg, bb] = parseHex(b);
  const ch = (x: number, y: number) => Math.round(x + (y - x) * t).toString(16).padStart(2, '0');
  return `#${ch(ar, br)}${ch(ag, bg)}${ch(ab, bb)}`;
}

export function isLight(hex: string): boolean {
  const [r, g, b] = parseHex(hex);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 140;
}

/** `#7aa2f7` → `122, 162, 247`, for `rgba(var(--accent-rgb), 0.2)`. */
function rgbList(hex: string): string {
  return parseHex(hex).join(', ');
}

/** App chrome colors derived from a scheme, as CSS variables.
 *
 *  Every blend is computed here rather than with CSS `color-mix()`: the system WebKit on
 *  macOS 12 and older doesn't support it, and a color it can't compute leaves the property
 *  transparent (buttons disappeared on hover). Translucent tints use the `-rgb` lists. */
export function chromeVars(scheme: ColorScheme): Record<string, string> {
  const { background: bg, foreground: fg, blue, red, green } = scheme.theme;
  const light = isLight(bg);
  const elevated = mix(bg, fg, 0.06);
  const active = mix(bg, fg, 0.16);
  const border = mix(bg, fg, 0.14);
  const muted = mix(fg, bg, 0.4);
  return {
    '--bg': bg,
    '--fg': fg,
    '--bg-chrome': mix(bg, '#000000', light ? 0.04 : 0.18),
    '--bg-elevated': elevated,
    '--bg-hover': mix(bg, fg, 0.1),
    '--bg-active': active,
    '--bg-pressed': mix(active, fg, 0.12),
    '--bg-sunken': mix(bg, elevated, 0.45),
    '--border': border,
    '--border-strong': mix(border, muted, 0.55),
    '--fg-muted': muted,
    '--accent': blue,
    '--accent-hover': mix(blue, '#000000', 0.12),
    '--accent-pressed': mix(blue, '#000000', 0.22),
    '--danger': red,
    '--danger-hover': mix(red, '#000000', 0.12),
    '--danger-pressed': mix(red, '#000000', 0.22),
    '--good': green,
    '--accent-rgb': rgbList(blue),
    '--danger-rgb': rgbList(red),
    '--good-rgb': rgbList(green),
    '--border-rgb': rgbList(border),
  };
}

/** Apply a scheme's chrome colors to the page. */
export function applyChrome(scheme: ColorScheme) {
  const root = document.documentElement;
  for (const [k, v] of Object.entries(chromeVars(scheme))) root.style.setProperty(k, v);
  root.style.colorScheme = isLight(scheme.theme.background) ? 'light' : 'dark';
}

export const TAB_COLORS: { name: string; value: string }[] = [
  { name: 'Red', value: '#f7768e' },
  { name: 'Orange', value: '#ff9e64' },
  { name: 'Yellow', value: '#e0af68' },
  { name: 'Green', value: '#9ece6a' },
  { name: 'Cyan', value: '#7dcfff' },
  { name: 'Blue', value: '#7aa2f7' },
  { name: 'Purple', value: '#bb9af7' },
];
