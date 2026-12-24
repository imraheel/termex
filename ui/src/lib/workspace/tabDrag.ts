// Dragging a tab to reorder it, in either tab bar (only the axis differs).
//
// The tab moves among its siblings only: a grouped tab among its group's tabs, any other tab
// among the bar's top-level items (ungrouped tabs and whole groups). Those are exactly the
// places it can land, since a group's tabs always stay together.
//
// Everything is measured once when the drag starts. While dragging, the tab follows the
// pointer and the others slide aside with CSS transforms; the order itself changes once, on
// drop, after the tab has slid into its slot.

/** An item's place along the bar's axis, in the scroll container's content coordinates. */
export interface Span {
  start: number;
  size: number;
}

const end = (s: Span) => s.start + s.size;

/** The slot (among the other items) where the dragged item lands, from its center. */
export function dropIndex(spans: Span[], from: number, center: number): number {
  let to = 0;
  spans.forEach((s, k) => {
    if (k !== from && s.start + s.size / 2 < center) to++;
  });
  return to;
}

/** How far each item slides to open the gap at `to` (the dragged item's own entry is 0). */
export function offsets(spans: Span[], from: number, to: number): number[] {
  const d = spans[from];
  // The space between items, measured next to the dragged one.
  const gap = spans.length < 2 ? 0 : from > 0 ? d.start - end(spans[from - 1]) : spans[1].start - end(d);
  const shift = d.size + gap;
  return spans.map((_, k) => (k === from ? 0 : from < k && k <= to ? -shift : to <= k && k < from ? shift : 0));
}

/** The offset that puts the dragged item exactly into slot `to`. */
export function landing(spans: Span[], from: number, to: number): number {
  const d = spans[from];
  if (to > from) return end(spans[to]) - end(d);
  if (to < from) return spans[to].start - d.start;
  return 0;
}

/** Keep the dragged item within its siblings' extent. */
export function clampOffset(spans: Span[], from: number, offset: number): number {
  const d = spans[from];
  const min = spans[0].start - d.start;
  const max = end(spans[spans.length - 1]) - end(d);
  return Math.min(Math.max(offset, min), max);
}

const THRESHOLD = 5; // px before a press becomes a drag
const SLIDE_MS = 150;
const EDGE = 32; // px from the scroll container's edge where it starts scrolling
const MAX_SCROLL = 14; // px per frame at the very edge

let settling = false;

export interface TabDragOptions {
  vertical: boolean;
  /** The element that scrolls when the tabs overflow. */
  scroller: HTMLElement;
  onStart: () => void;
  /** Change the order: the dragged item goes to slot `to`. Resolve once the DOM is updated. */
  onDrop: (to: number) => Promise<void>;
  onEnd: () => void;
}

/** Start tracking a press on `el` (a tab). A plain click does nothing here. */
export function trackTabDrag(e: PointerEvent, el: HTMLElement, o: TabDragOptions) {
  if (settling) return;
  const parent = el.parentElement;
  if (!parent) return;
  const axis = (ev: { clientX: number; clientY: number }) => (o.vertical ? ev.clientY : ev.clientX);
  const scroll = () => (o.vertical ? o.scroller.scrollTop : o.scroller.scrollLeft);
  const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const slide = reduced ? 'none' : `transform ${SLIDE_MS}ms ease`;
  const translate = (n: HTMLElement, px: number) => {
    n.style.transform = px ? (o.vertical ? `translateY(${px}px)` : `translateX(${px}px)`) : '';
  };

  const startPointer = axis(e);
  const startScroll = scroll();
  let pointer = startPointer;
  let dragging = false;
  let items: HTMLElement[] = [];
  let spans: Span[] = [];
  let from = -1;
  let to = -1;
  let frame = 0;

  el.setPointerCapture(e.pointerId);

  function begin() {
    dragging = true;
    items = [...parent!.children].filter(
      (c): c is HTMLElement => c instanceof HTMLElement && (c.dataset.tabId !== undefined || c.dataset.groupId !== undefined),
    );
    const box = o.scroller.getBoundingClientRect();
    const base = (o.vertical ? box.top : box.left) - scroll();
    spans = items.map((n) => {
      const r = n.getBoundingClientRect();
      return o.vertical ? { start: r.top - base, size: r.height } : { start: r.left - base, size: r.width };
    });
    from = to = items.indexOf(el);
    for (const n of items) n.style.transition = n === el ? 'none' : slide;
    o.onStart();
    frame = requestAnimationFrame(autoScroll);
  }

  function update() {
    const moved = clampOffset(spans, from, pointer + scroll() - (startPointer + startScroll));
    translate(el, moved);
    const d = spans[from];
    to = dropIndex(spans, from, d.start + d.size / 2 + moved);
    offsets(spans, from, to).forEach((px, k) => k !== from && translate(items[k], px));
  }

  // Scroll while the pointer is near the container's edge (only when the tabs overflow).
  function autoScroll() {
    const box = o.scroller.getBoundingClientRect();
    const [lo, hi] = o.vertical ? [box.top, box.bottom] : [box.left, box.right];
    const speed = (depth: number) => Math.ceil(MAX_SCROLL * Math.min(1, depth / EDGE));
    const v = pointer < lo + EDGE ? -speed(lo + EDGE - pointer) : pointer > hi - EDGE ? speed(pointer - (hi - EDGE)) : 0;
    if (v) {
      const before = scroll();
      if (o.vertical) o.scroller.scrollTop += v;
      else o.scroller.scrollLeft += v;
      if (scroll() !== before) update();
    }
    frame = requestAnimationFrame(autoScroll);
  }

  const move = (ev: PointerEvent) => {
    pointer = axis(ev);
    if (!dragging) {
      if (Math.abs(pointer - startPointer) < THRESHOLD) return;
      begin();
    }
    update();
  };

  const key = (ev: KeyboardEvent) => {
    if (ev.key !== 'Escape' || !dragging) return;
    ev.preventDefault();
    ev.stopPropagation();
    void finish(false);
  };

  async function finish(commit: boolean) {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', drop);
    el.removeEventListener('pointercancel', cancel);
    window.removeEventListener('keydown', key, true);
    cancelAnimationFrame(frame);
    if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
    if (!dragging) return o.onEnd();
    dragging = false;
    settling = true;
    try {
      const target = commit ? to : from;
      // Slide the tab into its slot (or everything back, when cancelled).
      el.style.transition = slide;
      translate(el, landing(spans, from, target));
      if (target === from) items.forEach((n) => translate(n, 0));
      if (!reduced) await new Promise((r) => setTimeout(r, SLIDE_MS));
      for (const n of items) n.style.transition = 'none';
      // The new order and the cleared transforms show up in the same frame, so nothing jumps.
      if (target !== from) await o.onDrop(target);
      for (const n of items) translate(n, 0);
      void parent!.offsetWidth; // apply without a transition before restoring it
      for (const n of items) n.style.transition = '';
    } finally {
      settling = false;
      o.onEnd();
    }
  }
  const drop = () => void finish(true);
  const cancel = () => void finish(false);

  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', drop);
  el.addEventListener('pointercancel', cancel);
  window.addEventListener('keydown', key, true);
}
