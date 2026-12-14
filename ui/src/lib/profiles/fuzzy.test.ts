import { describe, expect, it } from 'vitest';
import { fuzzyFilter, fuzzyMatch, highlight } from './fuzzy';

describe('fuzzyMatch', () => {
  it('matches subsequences, case-insensitively', () => {
    expect(fuzzyMatch('wb1', 'web-01')).not.toBeNull();
    expect(fuzzyMatch('WEB', 'web-01')!.positions).toEqual([0, 1, 2]);
    expect(fuzzyMatch('xyz', 'web-01')).toBeNull();
    expect(fuzzyMatch('', 'anything')).toEqual({ score: 0, positions: [] });
  });

  it('prefers substrings, prefixes and word starts', () => {
    const score = (q: string, t: string) => fuzzyMatch(q, t)!.score;
    expect(score('db', 'db-primary')).toBeGreaterThan(score('db', 'prod-db'));
    expect(score('prod', 'prod-db')).toBeGreaterThan(score('prod', 'xprodx'));
    expect(score('pd', 'prod-db')).toBeGreaterThan(score('pd', 'xpxxxxd'));
    // Word-start subsequence: "pdb" → p(rod) d(b)… prefers the start of "db".
    expect(fuzzyMatch('pdb', 'prod-db')!.positions).toEqual([0, 5, 6]);
  });
});

describe('fuzzyFilter', () => {
  const items = [
    { name: 'web-01', host: 'deploy@10.0.0.5' },
    { name: 'db-primary', host: 'postgres@db.internal' },
    { name: 'bastion', host: 'jump@203.0.113.9' },
  ];
  const fields = (i: (typeof items)[number]) => [i.name, i.host];

  it('ranks name matches above host matches', () => {
    const names = (q: string) => fuzzyFilter(items, q, fields).map((r) => r.item.name);
    expect(names('db')).toEqual(['db-primary']);
    expect(names('203')).toEqual(['bastion']);
    expect(names('')).toEqual(['web-01', 'db-primary', 'bastion']);
    expect(fuzzyFilter(items, '203', fields)[0].positions).toEqual([]);
  });

  it('handles 1000 items quickly', () => {
    const many = Array.from({ length: 1000 }, (_, i) => ({ name: `server-${i}`, host: `u@10.0.${i % 255}.1` }));
    const start = performance.now();
    const r = fuzzyFilter(many, 's9', fields);
    expect(r.length).toBeGreaterThan(0);
    expect(performance.now() - start).toBeLessThan(50);
  });
});

describe('highlight', () => {
  it('groups consecutive hits', () => {
    expect(highlight('web-01', [0, 1, 4])).toEqual([
      { text: 'we', hit: true },
      { text: 'b-', hit: false },
      { text: '0', hit: true },
      { text: '1', hit: false },
    ]);
  });
});
