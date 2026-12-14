// Split-pane layout as a binary tree, plus pure helpers. Panes are rendered flat and
// absolutely positioned from `computeLayout`, so reshaping the tree never re-mounts a terminal.

import type { SshTarget } from '../ipc';

export type SplitDir = 'row' | 'column'; // row = side by side, column = stacked
export type Direction = 'left' | 'right' | 'up' | 'down';

export interface PaneNode {
  kind: 'pane';
  id: string;
  /** Directory to start the shell in (from a saved layout or the pane it was split from). */
  cwd: string | null;
  /** Set for remote panes: connect over SSH instead of starting a local shell. */
  ssh?: SshTarget | null;
  /** Restored SSH pane: wait for the user before connecting (avoids a burst of logins). */
  deferConnect?: boolean;
  /** Saved profile the remote pane came from; its current settings are used to connect. */
  profileId?: string | null;
}

export interface SplitNode {
  kind: 'split';
  id: string;
  dir: SplitDir;
  /** Share of the split given to `a`, in (0, 1). */
  ratio: number;
  a: LayoutNode;
  b: LayoutNode;
}

export type LayoutNode = PaneNode | SplitNode;

/** Fractions of the container, 0..1. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Divider {
  splitId: string;
  dir: SplitDir;
  /** The whole split's rect; the boundary sits at `ratio` along it. */
  rect: Rect;
  ratio: number;
}

export const MIN_RATIO = 0.05;
export const MAX_RATIO = 0.95;

let seq = 0;
export function newId(prefix: string): string {
  seq += 1;
  return `${prefix}${seq.toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

export function pane(cwd: string | null = null): PaneNode {
  return { kind: 'pane', id: newId('p'), cwd };
}

export function sshPane(ssh: SshTarget, deferConnect = false, profileId: string | null = null): PaneNode {
  return { kind: 'pane', id: newId('p'), cwd: null, ssh, deferConnect, profileId };
}

export function clampRatio(r: number): number {
  return Number.isFinite(r) ? Math.min(MAX_RATIO, Math.max(MIN_RATIO, r)) : 0.5;
}

/** Panes in depth-first order (left/top first). */
export function panes(node: LayoutNode): PaneNode[] {
  return node.kind === 'pane' ? [node] : [...panes(node.a), ...panes(node.b)];
}

export function findPane(node: LayoutNode, id: string): PaneNode | null {
  if (node.kind === 'pane') return node.id === id ? node : null;
  return findPane(node.a, id) ?? findPane(node.b, id);
}

/** Replace pane `paneId` with a split of [that pane, `added`]. */
export function split(root: LayoutNode, paneId: string, dir: SplitDir, added: PaneNode): LayoutNode {
  if (root.kind === 'pane') {
    return root.id === paneId ? { kind: 'split', id: newId('s'), dir, ratio: 0.5, a: root, b: added } : root;
  }
  const a = split(root.a, paneId, dir, added);
  const b = a === root.a ? split(root.b, paneId, dir, added) : root.b;
  return a === root.a && b === root.b ? root : { ...root, a, b };
}

export interface RemoveResult {
  /** New tree, or null if the last pane was removed. */
  root: LayoutNode | null;
  /** Pane that should take focus: the nearest one in the removed pane's sibling subtree. */
  next: PaneNode | null;
}

export function remove(root: LayoutNode, paneId: string): RemoveResult {
  if (root.kind === 'pane') return root.id === paneId ? { root: null, next: null } : { root, next: null };
  if (root.a.kind === 'pane' && root.a.id === paneId) return { root: root.b, next: panes(root.b)[0] };
  if (root.b.kind === 'pane' && root.b.id === paneId) {
    const ps = panes(root.a);
    return { root: root.a, next: ps[ps.length - 1] };
  }
  const ra = remove(root.a, paneId);
  if (ra.root !== root.a) return { root: ra.root ? { ...root, a: ra.root } : root.b, next: ra.next };
  const rb = remove(root.b, paneId);
  if (rb.root !== root.b) return { root: rb.root ? { ...root, b: rb.root } : root.a, next: rb.next };
  return { root, next: null };
}

export function setRatio(root: LayoutNode, splitId: string, ratio: number): LayoutNode {
  if (root.kind === 'pane') return root;
  if (root.id === splitId) return { ...root, ratio: clampRatio(ratio) };
  const a = setRatio(root.a, splitId, ratio);
  const b = a === root.a ? setRatio(root.b, splitId, ratio) : root.b;
  return a === root.a && b === root.b ? root : { ...root, a, b };
}

export function computeLayout(
  root: LayoutNode,
  rect: Rect = { x: 0, y: 0, w: 1, h: 1 },
): { panes: Map<string, Rect>; dividers: Divider[] } {
  const out = { panes: new Map<string, Rect>(), dividers: [] as Divider[] };
  const walk = (node: LayoutNode, r: Rect) => {
    if (node.kind === 'pane') {
      out.panes.set(node.id, r);
      return;
    }
    out.dividers.push({ splitId: node.id, dir: node.dir, rect: r, ratio: node.ratio });
    if (node.dir === 'row') {
      const wa = r.w * node.ratio;
      walk(node.a, { x: r.x, y: r.y, w: wa, h: r.h });
      walk(node.b, { x: r.x + wa, y: r.y, w: r.w - wa, h: r.h });
    } else {
      const ha = r.h * node.ratio;
      walk(node.a, { x: r.x, y: r.y, w: r.w, h: ha });
      walk(node.b, { x: r.x, y: r.y + ha, w: r.w, h: r.h - ha });
    }
  };
  walk(root, rect);
  return out;
}

const EPS = 1e-6;

/** The adjacent pane in `dir`: touching edge first, then the most overlap along the edge. */
export function neighbor(rects: Map<string, Rect>, fromId: string, dir: Direction): string | null {
  const from = rects.get(fromId);
  if (!from) return null;
  let best: { id: string; dist: number; overlap: number } | null = null;
  for (const [id, r] of rects) {
    if (id === fromId) continue;
    let dist: number;
    let overlap: number;
    const vOverlap = Math.min(from.y + from.h, r.y + r.h) - Math.max(from.y, r.y);
    const hOverlap = Math.min(from.x + from.w, r.x + r.w) - Math.max(from.x, r.x);
    switch (dir) {
      case 'left':
        dist = from.x - (r.x + r.w);
        overlap = vOverlap;
        break;
      case 'right':
        dist = r.x - (from.x + from.w);
        overlap = vOverlap;
        break;
      case 'up':
        dist = from.y - (r.y + r.h);
        overlap = hOverlap;
        break;
      case 'down':
        dist = r.y - (from.y + from.h);
        overlap = hOverlap;
        break;
    }
    if (dist < -EPS || overlap <= EPS) continue;
    if (!best || dist < best.dist - EPS || (Math.abs(dist - best.dist) <= EPS && overlap > best.overlap)) {
      best = { id, dist, overlap };
    }
  }
  return best?.id ?? null;
}
