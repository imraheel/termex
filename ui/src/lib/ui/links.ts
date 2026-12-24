// Web links in text a server sent (login instructions and questions), so they can be opened
// from the dialog. The text isn't trusted: only http(s) links count, and what is shown is
// exactly what opens.

export type TextPart = { text: string; link: boolean };

// Control characters (except tab and line breaks), and Unicode characters that reorder text on
// screen, which could make a link look like a different one. Same list as `clean` in
// crates/ssh/src/output.rs.
const HIDDEN = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;
const LINK = /https?:\/\/[^\s<>"'`]+/gi;

/** Drop what doesn't belong to a link at its end: punctuation, and brackets around it. */
function trimEnd(url: string): string {
  for (;;) {
    const last = url[url.length - 1];
    const open = { ')': '(', ']': '[', '}': '{' }[last];
    const unbalanced = open && url.split(last).length > url.split(open).length;
    if (!/[.,;:!?]/.test(last) && !unbalanced) return url;
    url = url.slice(0, -1);
  }
}

/** Split text into plain parts and links, in order. */
export function splitLinks(raw: string): TextPart[] {
  const text = raw.replace(HIDDEN, '');
  const parts: TextPart[] = [];
  let from = 0;
  for (const m of text.matchAll(LINK)) {
    const url = trimEnd(m[0]);
    if (/^https?:\/*$/i.test(url)) continue; // no host
    if (m.index > from) parts.push({ text: text.slice(from, m.index), link: false });
    parts.push({ text: url, link: true });
    from = m.index + url.length;
  }
  if (from < text.length) parts.push({ text: text.slice(from), link: false });
  return parts;
}
