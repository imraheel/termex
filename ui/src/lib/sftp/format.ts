// Display helpers for the SFTP panel (pure, unit-tested).
import type { RemoteEntry } from '../ipc';

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** Today: time only; this year: day and month; otherwise the full date. */
export function formatDate(seconds: number | null, now = new Date()): string {
  if (seconds === null) return '';
  const d = new Date(seconds * 1000);
  if (d.toDateString() === now.toDateString()) {
    return d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  }
  if (d.getFullYear() === now.getFullYear()) {
    return d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' });
  }
  return d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
}

/** `drwxr-xr-x` style. */
export function modeString(e: Pick<RemoteEntry, 'kind' | 'mode'>): string {
  if (e.mode === null) return '';
  const type = e.kind === 'dir' ? 'd' : e.kind === 'link' ? 'l' : '-';
  let s = '';
  for (let shift = 6; shift >= 0; shift -= 3) {
    const bits = (e.mode >> shift) & 7;
    s += (bits & 4 ? 'r' : '-') + (bits & 2 ? 'w' : '-') + (bits & 1 ? 'x' : '-');
  }
  return type + s;
}

/** Parse `755` / `0755` / `0o755`; null if not valid octal permissions. */
export function parseMode(text: string): number | null {
  const t = text.trim().replace(/^0o/i, '');
  if (!/^[0-7]{3,4}$/.test(t)) return null;
  return parseInt(t, 8);
}

export function joinPath(dir: string, name: string): string {
  return dir.endsWith('/') ? dir + name : `${dir}/${name}`;
}

export function parentPath(path: string): string {
  const trimmed = path.replace(/\/+$/, '');
  const i = trimmed.lastIndexOf('/');
  return i <= 0 ? '/' : trimmed.slice(0, i);
}

/** Breadcrumb parts: `/srv/app` → [{name:'srv',path:'/srv'},{name:'app',path:'/srv/app'}]. */
export function pathSegments(path: string): { name: string; path: string }[] {
  const out: { name: string; path: string }[] = [];
  let acc = '';
  for (const part of path.split('/')) {
    if (!part) continue;
    acc += `/${part}`;
    out.push({ name: part, path: acc });
  }
  return out;
}

/** A name the user typed for a new file or folder: null if fine, otherwise why not. */
export function badName(name: string): string | null {
  const n = name.trim();
  if (!n) return 'Enter a name.';
  if (n === '.' || n === '..') return 'That name is reserved.';
  if (n.includes('/')) return 'Names can’t contain “/”.';
  return null;
}

/** Path of a `file://host/path` URL (OSC 7, the shell's current directory). */
export function cwdFromOsc7(data: string): string | null {
  try {
    const url = new URL(data);
    if (url.protocol !== 'file:') return null;
    return decodeURIComponent(url.pathname) || '/';
  } catch {
    return null;
  }
}
