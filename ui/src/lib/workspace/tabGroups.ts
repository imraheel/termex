// Tab groups: tabs opened from profiles in the same profile group are shown together, as a
// collapsible group (a chip in the top bar, a header in the vertical bar). Membership is
// derived, never stored: a tab belongs to the group of the profile it was opened with.
import { TAB_COLORS } from '../themes';

/** Display items of the tab bar, in order. `index` is the tab's position in the workspace. */
export type Segment<T> =
  | { kind: 'tab'; tab: T; index: number }
  | { kind: 'group'; groupId: string; tabs: { tab: T; index: number }[] };

/** Stable reorder so each group's tabs are next to each other, gathered where the group's
 *  first tab is. Returns the same array when nothing moves. */
export function groupOrder<T>(tabs: T[], groupOf: (t: T) => string | null): T[] {
  const byGroup = new Map<string, T[]>();
  for (const t of tabs) {
    const g = groupOf(t);
    if (g) byGroup.set(g, [...(byGroup.get(g) ?? []), t]);
  }
  const out: T[] = [];
  const placed = new Set<string>();
  for (const t of tabs) {
    const g = groupOf(t);
    if (!g) out.push(t);
    else if (!placed.has(g)) {
      placed.add(g);
      out.push(...byGroup.get(g)!);
    }
  }
  return out.every((t, i) => t === tabs[i]) ? tabs : out;
}

/** Split (already grouped) tabs into tabs and groups. */
export function segments<T>(tabs: T[], groupOf: (t: T) => string | null): Segment<T>[] {
  const out: Segment<T>[] = [];
  tabs.forEach((tab, index) => {
    const g = groupOf(tab);
    const last = out[out.length - 1];
    if (!g) out.push({ kind: 'tab', tab, index });
    else if (last?.kind === 'group' && last.groupId === g) last.tabs.push({ tab, index });
    else out.push({ kind: 'group', groupId: g, tabs: [{ tab, index }] });
  });
  return out;
}

/** Where a new tab of group `g` goes: after the group's last tab, or null if none is open. */
export function insertAfterGroup<T>(tabs: T[], g: string, groupOf: (t: T) => string | null): number | null {
  for (let i = tabs.length - 1; i >= 0; i--) if (groupOf(tabs[i]) === g) return i;
  return null;
}

/** A stable color per group (Chrome-style), from the tab colors. */
export function groupColor(groupId: string): string {
  let h = 0;
  for (const c of groupId) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return TAB_COLORS[h % TAB_COLORS.length].value;
}
