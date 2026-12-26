import { describe, expect, it } from 'vitest';
import { splitLinks } from './links';

const links = (s: string) => splitLinks(s).filter((p) => p.link).map((p) => p.text);

describe('splitLinks', () => {
  it('splits text around links, keeping line breaks', () => {
    expect(splitLinks('Open https://sso.example/device?code=AB&x=1\nthen press Enter')).toEqual([
      { text: 'Open ', link: false },
      { text: 'https://sso.example/device?code=AB&x=1', link: true },
      { text: '\nthen press Enter', link: false },
    ]);
    expect(splitLinks('Code: ')).toEqual([{ text: 'Code: ', link: false }]);
    expect(splitLinks('')).toEqual([]);
  });
  it('finds several links', () => {
    expect(links('http://a.example or https://b.example/x')).toEqual(['http://a.example', 'https://b.example/x']);
  });
  it('leaves punctuation and surrounding brackets out', () => {
    expect(links('Go to https://a.example/x.')).toEqual(['https://a.example/x']);
    expect(links('(see https://a.example/x), please')).toEqual(['https://a.example/x']);
    expect(links('<https://a.example/x>')).toEqual(['https://a.example/x']);
    expect(links('https://a.example/x_(y)')).toEqual(['https://a.example/x_(y)']);
  });
  it('ignores other schemes and links without a host', () => {
    expect(links('file:///etc/passwd javascript:alert(1) ssh://h https:// http://...')).toEqual([]);
  });
  it('removes characters that hide or reorder text', () => {
    expect(links('https://a.example/\u202emoc.live\u001b')).toEqual(['https://a.example/moc.live']);
    expect(splitLinks('a\r\nb')).toEqual([{ text: 'a\nb', link: false }]);
  });
});
