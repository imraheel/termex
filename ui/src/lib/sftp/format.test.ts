import { describe, expect, it } from 'vitest';
import { badName, cwdFromOsc7, formatSize, joinPath, modeString, parentPath, parseMode, pathSegments } from './format';

describe('sftp format', () => {
  it('sizes', () => {
    expect(formatSize(0)).toBe('0 B');
    expect(formatSize(1023)).toBe('1023 B');
    expect(formatSize(1536)).toBe('1.5 KB');
    expect(formatSize(50 * 1024 * 1024)).toBe('50 MB');
    expect(formatSize(3 * 1024 ** 4)).toBe('3.0 TB');
  });

  it('modes', () => {
    expect(modeString({ kind: 'dir', mode: 0o755 })).toBe('drwxr-xr-x');
    expect(modeString({ kind: 'file', mode: 0o640 })).toBe('-rw-r-----');
    expect(modeString({ kind: 'link', mode: 0o777 })).toBe('lrwxrwxrwx');
    expect(modeString({ kind: 'file', mode: null })).toBe('');
    expect(parseMode('755')).toBe(0o755);
    expect(parseMode('0644')).toBe(0o644);
    expect(parseMode('0o600')).toBe(0o600);
    expect(parseMode('789')).toBeNull();
    expect(parseMode('rwx')).toBeNull();
  });

  it('paths', () => {
    expect(joinPath('/', 'etc')).toBe('/etc');
    expect(joinPath('/home/me', 'a b')).toBe('/home/me/a b');
    expect(parentPath('/home/me')).toBe('/home');
    expect(parentPath('/home')).toBe('/');
    expect(parentPath('/')).toBe('/');
    expect(pathSegments('/srv/app/')).toEqual([
      { name: 'srv', path: '/srv' },
      { name: 'app', path: '/srv/app' },
    ]);
    expect(pathSegments('/')).toEqual([]);
  });

  it('names', () => {
    expect(badName('logs')).toBeNull();
    expect(badName('  ')).not.toBeNull();
    expect(badName('..')).not.toBeNull();
    expect(badName('a/b')).not.toBeNull();
  });

  it('OSC 7', () => {
    expect(cwdFromOsc7('file://web1/home/deploy/my%20app')).toBe('/home/deploy/my app');
    expect(cwdFromOsc7('file:///var/log')).toBe('/var/log');
    expect(cwdFromOsc7('not a url')).toBeNull();
    expect(cwdFromOsc7('http://x/y')).toBeNull();
  });
});
