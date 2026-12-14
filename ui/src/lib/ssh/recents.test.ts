import { beforeEach, describe, expect, it } from 'vitest';
import { targetLabel } from '../ipc';
import { addRecent, loadRecents, removeRecent, suggestions } from './recents';

const store = new Map<string, string>();
beforeEach(() => {
  store.clear();
  globalThis.localStorage = {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => void store.set(k, v),
  } as Storage;
});

describe('recents', () => {
  it('adds newest first, dedupes and normalizes spaces', () => {
    addRecent('a@one');
    addRecent('ssh  -p 22   b@two');
    addRecent('a@one');
    expect(loadRecents()).toEqual(['a@one', 'ssh -p 22 b@two']);
    expect(removeRecent('a@one')).toEqual(['ssh -p 22 b@two']);
  });

  it('survives garbage in storage', () => {
    store.set('termex.recent-ssh', '{"not":"a list"}');
    expect(loadRecents()).toEqual([]);
    store.set('termex.recent-ssh', 'nope');
    expect(loadRecents()).toEqual([]);
  });

  it('suggests recents then config hosts, filtered', () => {
    expect(suggestions('', ['me@web'], ['web', 'db', 'me@web'])).toEqual(['me@web', 'web', 'db']);
    expect(suggestions('DB', ['me@web'], ['web', 'db'])).toEqual(['db']);
  });
});

describe('targetLabel', () => {
  it('formats user, host and port', () => {
    expect(targetLabel({ host: 'web' })).toBe('web');
    expect(targetLabel({ host: 'web', user: 'me', port: 2222 })).toBe('me@web:2222');
    expect(targetLabel({ host: '::1', port: 2200 })).toBe('[::1]:2200');
  });
});

describe('sameTarget', () => {
  it('treats unset and null alike, but not different values', async () => {
    const { sameTarget } = await import('../ipc');
    expect(sameTarget({ host: 'web' }, { host: 'web', port: null, user: null })).toBe(true);
    expect(sameTarget({ host: 'web', user: 'a' }, { host: 'web' })).toBe(false);
    expect(sameTarget({ host: 'web', port: 22 }, { host: 'web' })).toBe(false);
  });
});
