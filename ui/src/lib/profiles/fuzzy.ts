// Fuzzy matching for search and the command palette: the query's characters must appear in
// order; matches at word starts and in runs score higher.

export interface Match {
  score: number;
  /** Indexes of matched characters in the text, for highlighting. */
  positions: number[];
}

const WORD_BREAK = /[\s\-_./@:[\]()]/;

function isWordStart(text: string, i: number): boolean {
  if (i === 0) return true;
  const prev = text[i - 1];
  if (WORD_BREAK.test(prev)) return true;
  // camelCase boundary
  return prev === prev.toLowerCase() && text[i] !== text[i].toLowerCase();
}

/** `null` if `query` doesn't match. Empty query matches everything with score 0. */
export function fuzzyMatch(query: string, text: string): Match | null {
  const q = query.trim().toLowerCase().replace(/\s+/g, ' ');
  if (!q) return { score: 0, positions: [] };
  const t = text.toLowerCase();

  // Exact substring: best case, scored by where it starts.
  const at = t.indexOf(q);
  if (at !== -1) {
    const positions = Array.from({ length: q.length }, (_, k) => at + k);
    const score = 1000 + q.length * 10 - at + (isWordStart(text, at) ? 100 : 0) + (at === 0 ? 100 : 0);
    return { score, positions };
  }

  // Subsequence: prefer word starts, then the earliest occurrence.
  const positions: number[] = [];
  let score = 0;
  let from = 0;
  for (const ch of q) {
    if (ch === ' ') continue;
    let found = -1;
    for (let i = from; i < t.length; i++) {
      if (t[i] === ch && isWordStart(text, i)) {
        found = i;
        break;
      }
    }
    // A word start far ahead is worse than continuing the current run.
    const next = t.indexOf(ch, from);
    if (next === -1) return null;
    if (found === -1 || (positions.length > 0 && next === positions[positions.length - 1] + 1)) found = next;
    const prev = positions[positions.length - 1];
    if (prev !== undefined && found === prev + 1) score += 15;
    if (isWordStart(text, found)) score += 10;
    if (prev !== undefined) score -= Math.min(found - prev - 1, 10);
    positions.push(found);
    from = found + 1;
  }
  return { score, positions };
}

export interface Ranked<T> {
  item: T;
  score: number;
  /** Highlight positions in the first field. */
  positions: number[];
}

/**
 * Filter and sort `items` by the best match over their fields. The first field (usually the
 * name) counts most. Stable for equal scores; an empty query returns everything in order.
 */
export function fuzzyFilter<T>(items: T[], query: string, fields: (item: T) => string[]): Ranked<T>[] {
  if (!query.trim()) return items.map((item) => ({ item, score: 0, positions: [] }));
  const out: Ranked<T>[] = [];
  for (const item of items) {
    let best: Ranked<T> | null = null;
    fields(item).forEach((text, i) => {
      const m = text ? fuzzyMatch(query, text) : null;
      if (!m) return;
      const score = m.score - i * 50;
      if (!best || score > best.score) best = { item, score, positions: i === 0 ? m.positions : [] };
    });
    if (best) out.push(best);
  }
  return out.sort((a, b) => b.score - a.score);
}

/** Split `text` into plain and highlighted parts for rendering. */
export function highlight(text: string, positions: number[]): { text: string; hit: boolean }[] {
  if (positions.length === 0) return [{ text, hit: false }];
  const set = new Set(positions);
  const parts: { text: string; hit: boolean }[] = [];
  for (let i = 0; i < text.length; i++) {
    const hit = set.has(i);
    const last = parts[parts.length - 1];
    if (last && last.hit === hit) last.text += text[i];
    else parts.push({ text: text[i], hit });
  }
  return parts;
}
