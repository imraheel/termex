import { describe, expect, it } from 'vitest';
import { groupColor, groupOrder, insertAfterGroup, segments } from './tabGroups';

// Tabs as "id:group" strings ("x:" = no group).
const g = (t: string) => t.split(':')[1] || null;

describe('groupOrder', () => {
  it('gathers each group at its first tab, keeping order otherwise', () => {
    expect(groupOrder(['a:', 'b:web', 'c:', 'd:db', 'e:web', 'f:db'], g)).toEqual([
      'a:',
      'b:web',
      'e:web',
      'c:',
      'd:db',
      'f:db',
    ]);
  });
  it('returns the same array when already grouped', () => {
    const tabs = ['a:', 'b:web', 'c:web', 'd:'];
    expect(groupOrder(tabs, g)).toBe(tabs);
    expect(groupOrder([], g)).toEqual([]);
  });
});

describe('segments', () => {
  it('splits into tabs and groups with workspace indexes', () => {
    const s = segments(['a:', 'b:web', 'c:web', 'd:'], g);
    expect(s.map((x) => (x.kind === 'tab' ? x.tab : `${x.groupId}[${x.tabs.map((t) => t.index).join(',')}]`))).toEqual([
      'a:',
      'web[1,2]',
      'd:',
    ]);
  });
});

describe('insertAfterGroup', () => {
  it('finds the last tab of the group', () => {
    expect(insertAfterGroup(['a:', 'b:web', 'c:web', 'd:'], 'web', g)).toBe(2);
    expect(insertAfterGroup(['a:'], 'web', g)).toBeNull();
  });
});

describe('groupColor', () => {
  it('is stable and a known color', () => {
    expect(groupColor('abc')).toBe(groupColor('abc'));
    expect(groupColor('abc')).toMatch(/^#[0-9a-f]{6}$/i);
  });
});
