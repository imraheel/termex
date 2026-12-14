import { describe, expect, it } from 'vitest';
import {
  clampRatio,
  computeLayout,
  findPane,
  neighbor,
  pane,
  panes,
  remove,
  setRatio,
  split,
  type LayoutNode,
  type PaneNode,
} from './layout';

function three(): { root: LayoutNode; a: PaneNode; b: PaneNode; c: PaneNode } {
  // a | (b / c)
  const a = pane('/a');
  const b = pane();
  const c = pane();
  let root: LayoutNode = a;
  root = split(root, a.id, 'row', b);
  root = split(root, b.id, 'column', c);
  return { root, a, b, c };
}

describe('split', () => {
  it('replaces the pane with a split and keeps the original first', () => {
    const { root, a, b, c } = three();
    expect(panes(root).map((p) => p.id)).toEqual([a.id, b.id, c.id]);
    expect(root.kind === 'split' && root.dir).toBe('row');
  });

  it('returns the same object when the pane is not found', () => {
    const { root } = three();
    expect(split(root, 'missing', 'row', pane())).toBe(root);
  });

  it('keeps unchanged subtrees by reference', () => {
    const { root, c } = three();
    const next = split(root, c.id, 'row', pane());
    expect(next.kind === 'split' && root.kind === 'split' && next.a).toBe(root.kind === 'split' && root.a);
  });
});

describe('remove', () => {
  it('collapses the parent split and focuses the sibling', () => {
    const { root, a, b, c } = three();
    const r = remove(root, c.id);
    expect(panes(r.root!).map((p) => p.id)).toEqual([a.id, b.id]);
    expect(r.next?.id).toBe(b.id);
  });

  it('focuses the nearest pane of the sibling subtree', () => {
    const { root, a, b } = three();
    const r = remove(root, a.id);
    expect(r.next?.id).toBe(b.id);
    expect(findPane(r.root!, a.id)).toBeNull();
  });

  it('removing the last pane yields null', () => {
    const p = pane();
    expect(remove(p, p.id)).toEqual({ root: null, next: null });
  });
});

describe('computeLayout', () => {
  it('splits rects by ratio and reports dividers', () => {
    const { root, a, b, c } = three();
    const moved = setRatio(root, (root as { id: string }).id, 0.25);
    const { panes: rects, dividers } = computeLayout(moved);
    expect(rects.get(a.id)).toEqual({ x: 0, y: 0, w: 0.25, h: 1 });
    expect(rects.get(b.id)).toEqual({ x: 0.25, y: 0, w: 0.75, h: 0.5 });
    expect(rects.get(c.id)).toEqual({ x: 0.25, y: 0.5, w: 0.75, h: 0.5 });
    expect(dividers).toHaveLength(2);
  });

  it('clamps ratios', () => {
    expect(clampRatio(2)).toBe(0.95);
    expect(clampRatio(-1)).toBe(0.05);
    expect(clampRatio(NaN)).toBe(0.5);
  });
});

describe('neighbor', () => {
  it('moves between adjacent panes', () => {
    const { root, a, b, c } = three();
    const { panes: rects } = computeLayout(root);
    expect(neighbor(rects, a.id, 'right')).toBe(b.id); // ties on distance; b listed first
    expect(neighbor(rects, b.id, 'down')).toBe(c.id);
    expect(neighbor(rects, c.id, 'up')).toBe(b.id);
    expect(neighbor(rects, c.id, 'left')).toBe(a.id);
    expect(neighbor(rects, a.id, 'left')).toBeNull();
    expect(neighbor(rects, b.id, 'up')).toBeNull();
  });

  it('prefers the pane with more overlap along the shared edge', () => {
    // left column split 70/30, right single pane: from right, "left" goes to the bigger one
    const l1 = pane();
    const l2 = pane();
    const r = pane();
    let root: LayoutNode = split(l1, l1.id, 'row', r);
    root = split(root, l1.id, 'column', l2);
    root = setRatio(root, (root as { a: { id: string } }).a.id, 0.7);
    const { panes: rects } = computeLayout(root);
    expect(neighbor(rects, r.id, 'left')).toBe(l1.id);
  });
});
