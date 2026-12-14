import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ Channel: class {}, invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));

const { secretLabel } = await import('./vault.svelte');

describe('secretLabel', () => {
  it('names passwords and passphrases', () => {
    expect(secretLabel('ssh-password:deploy@web:22')).toEqual({ kind: 'Password', target: 'deploy@web:22' });
    expect(secretLabel('ssh-passphrase:/Users/me/.ssh/id_ed25519')).toEqual({
      kind: 'Key passphrase',
      target: '/Users/me/.ssh/id_ed25519',
    });
    expect(secretLabel('other')).toEqual({ kind: 'Secret', target: 'other' });
  });
});
