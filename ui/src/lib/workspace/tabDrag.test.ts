import { describe, expect, it } from 'vitest';
import { clampOffset, dropIndex, landing, offsets, type Span } from './tabDrag';

// Three items with a 1px gap, of different sizes: [0,100) [101,151) [152,272)
const spans: Span[] = [
  { start: 0, size: 100 },
  { start: 101, size: 50 },
  { start: 152, size: 120 },
];

describe('dropIndex', () => {
  it('lands where the center has passed the other items’ middles', () => {
    expect(dropIndex(spans, 0, 50)).toBe(0); // not moved
    expect(dropIndex(spans, 0, 125)).toBe(0); // just short of the 2nd item's middle (126)
    expect(dropIndex(spans, 0, 127)).toBe(1);
    expect(dropIndex(spans, 0, 213)).toBe(2);
    expect(dropIndex(spans, 2, 120)).toBe(1);
    expect(dropIndex(spans, 2, 10)).toBe(0);
  });
});

describe('offsets', () => {
  it('slides the passed items by the dragged size plus the gap', () => {
    expect(offsets(spans, 0, 0)).toEqual([0, 0, 0]);
    expect(offsets(spans, 0, 2)).toEqual([0, -101, -101]);
    expect(offsets(spans, 2, 0)).toEqual([121, 121, 0]);
    expect(offsets(spans, 1, 0)).toEqual([51, 0, 0]);
  });
  it('handles a single item', () => {
    expect(offsets([{ start: 0, size: 80 }], 0, 0)).toEqual([0]);
  });
});

describe('landing', () => {
  it('puts the dragged item exactly in its new slot', () => {
    // Moving the first item (100px) to the end: it ends where the last one ended.
    expect(landing(spans, 0, 2)).toBe(172);
    // Moving the last item to the front: it starts where the first one started.
    expect(landing(spans, 2, 0)).toBe(-152);
    expect(landing(spans, 1, 1)).toBe(0);
  });
  it('agrees with the slots the others slid out of', () => {
    // Item 0 to slot 2: items 1 and 2 slide left by 101, then the gap, then item 0.
    const lastEnd = spans[2].start - 101 + spans[2].size;
    expect(spans[0].start + landing(spans, 0, 2)).toBe(lastEnd + 1);
  });
});

describe('clampOffset', () => {
  it('keeps the dragged item within its siblings', () => {
    expect(clampOffset(spans, 0, -40)).toBe(0);
    expect(clampOffset(spans, 0, 500)).toBe(172);
    expect(clampOffset(spans, 1, -500)).toBe(-101);
    expect(clampOffset(spans, 1, 30)).toBe(30);
  });
});
