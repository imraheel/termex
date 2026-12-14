import { describe, expect, it } from 'vitest';
import { ago, reportSummary } from './sync.svelte';

describe('ago', () => {
  const now = 1_000_000_000_000;
  it('reads naturally', () => {
    expect(ago(now - 5_000, now)).toBe('just now');
    expect(ago(now - 60_000, now)).toBe('1 minute ago');
    expect(ago(now - 5 * 60_000, now)).toBe('5 minutes ago');
    expect(ago(now - 3 * 3_600_000, now)).toBe('3 hours ago');
    expect(ago(now - 26 * 3_600_000, now)).toBe('yesterday');
    expect(ago(now - 3 * 86_400_000, now)).toBe('3 days ago');
    expect(ago(now + 10_000, now)).toBe('just now');
  });
});

describe('reportSummary', () => {
  const r = { received: 0, sent: 0, conflicts: [], items: 3, at: 0 };
  it('says what moved', () => {
    expect(reportSummary(null)).toBeNull();
    expect(reportSummary(r)).toBeNull();
    expect(reportSummary({ ...r, received: 1 })).toBe('Received 1 change.');
    expect(reportSummary({ ...r, received: 2, sent: 1 })).toBe('Received 2 changes, sent 1 change.');
    expect(reportSummary({ ...r, sent: 4 })).toBe('Sent 4 changes.');
  });
});
