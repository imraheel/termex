import { beforeEach, describe, expect, it, vi } from 'vitest';

const backend = vi.hoisted(() => ({
  saved: [] as unknown[],
  reject: null as string | null,
}));

vi.mock('@tauri-apps/api/core', () => ({
  Channel: class {},
  invoke: vi.fn(async (cmd: string, args: { profiles?: unknown }) => {
    if (cmd === 'profiles_save') {
      if (backend.reject) throw backend.reject;
      backend.saved.push(args.profiles);
      return args.profiles;
    }
    if (cmd === 'profiles_get') {
      return {
        profiles: {
          schema_version: 1,
          groups: [{ id: 'g', name: 'Prod' }],
          profiles: [
            { id: 'web', name: 'web', host: 'web', group: 'g', jump_hosts: ['bastion'] },
            { id: 'bastion', name: 'bastion', host: 'b', jump_hosts: [] },
          ],
        },
        warning: null,
      };
    }
    throw new Error(`unexpected ${cmd}`);
  }),
}));

const store = new Map<string, string>();
globalThis.localStorage = {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
} as Storage;

const { profiles } = await import('./profiles.svelte');

beforeEach(async () => {
  backend.saved = [];
  backend.reject = null;
  await profiles.load();
});

describe('profile store', () => {
  it('groups and sorts', () => {
    expect(profiles.inGroup('g').map((p) => p.id)).toEqual(['web']);
    expect(profiles.inGroup(null).map((p) => p.id)).toEqual(['bastion']);
  });

  it('deleting a profile removes it from jump host lists', async () => {
    expect(await profiles.remove('bastion')).toBeNull();
    expect(profiles.byId('web')!.jump_hosts).toEqual([]);
    expect(backend.saved).toHaveLength(1);
  });

  it('rolls back when the backend rejects a change', async () => {
    backend.reject = 'jump hosts form a loop';
    const err = await profiles.patch('bastion', { jump_hosts: ['web'] });
    expect(err).toBe('jump hosts form a loop');
    expect(profiles.byId('bastion')!.jump_hosts).toEqual([]);
  });

  it('deleting a group keeps its profiles', async () => {
    await profiles.removeGroup('g');
    expect(profiles.file.groups).toEqual([]);
    expect(profiles.byId('web')!.group).toBeNull();
  });

  it('tracks recents, newest first, without duplicates', () => {
    profiles.markUsed('web');
    profiles.markUsed('bastion');
    profiles.markUsed('web');
    expect(profiles.recentProfiles.map((p) => p.id)).toEqual(['web', 'bastion']);
  });

  it('duplicates with a fresh id', async () => {
    await profiles.duplicate('web');
    const copy = profiles.file.profiles.find((p) => p.name === 'web copy')!;
    expect(copy.id).not.toBe('web');
    expect(copy.jump_hosts).toEqual(['bastion']);
  });
});
