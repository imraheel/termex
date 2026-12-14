// Recently used SSH destinations (as typed), newest first. Kept in localStorage until
// saved profiles arrive with the vault in Phase 4.

const KEY = 'termex.recent-ssh';
const MAX = 12;

export function loadRecents(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string').slice(0, MAX) : [];
  } catch {
    return [];
  }
}

export function addRecent(input: string, list = loadRecents()): string[] {
  const entry = input.trim().replace(/\s+/g, ' ');
  const next = [entry, ...list.filter((r) => r !== entry)].slice(0, MAX);
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Storage full or disabled: recents are a convenience only.
  }
  return next;
}

export function removeRecent(input: string): string[] {
  const next = loadRecents().filter((r) => r !== input);
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // ignore
  }
  return next;
}

/** Recents first, then ~/.ssh/config aliases, filtered by what's typed. */
export function suggestions(query: string, recents: string[], configHosts: string[]): string[] {
  const q = query.trim().toLowerCase();
  const all = [...recents, ...configHosts.filter((h) => !recents.includes(h))];
  return q ? all.filter((s) => s.toLowerCase().includes(q)) : all;
}
