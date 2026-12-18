import { describe, expect, it } from 'vitest';
import { tildePath } from './keyPath';

describe('tildePath', () => {
  it('shortens keys under the home folder', () => {
    expect(tildePath('/Users/me/.ssh/id_ed25519', '/Users/me')).toBe('~/.ssh/id_ed25519');
    expect(tildePath('/Users/me/.ssh/id_ed25519', '/Users/me/')).toBe('~/.ssh/id_ed25519');
    expect(tildePath('C:\\Users\\me\\.ssh\\id_rsa', 'C:\\Users\\me')).toBe('~/.ssh/id_rsa');
  });
  it('keeps other paths as they are', () => {
    expect(tildePath('/Users/me2/.ssh/key', '/Users/me')).toBe('/Users/me2/.ssh/key');
    expect(tildePath('/etc/keys/deploy', '/Users/me')).toBe('/etc/keys/deploy');
    expect(tildePath('D:\\keys\\k', 'C:\\Users\\me')).toBe('D:\\keys\\k');
    expect(tildePath('/Users/me/key', null)).toBe('/Users/me/key');
  });
});
