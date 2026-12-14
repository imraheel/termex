import { describe, expect, it } from 'vitest';
import { chromeVars, COLOR_SCHEMES } from './themes';
import appCss from '../app.css?raw';

/** Every stylesheet and component, as text. */
const sources = import.meta.glob<string>(['../**/*.svelte', '../**/*.css'], {
  query: '?raw',
  import: 'default',
  eager: true,
});

describe('chromeVars', () => {
  it('derives every variable as a plain color or rgb list', () => {
    for (const scheme of COLOR_SCHEMES) {
      for (const [k, v] of Object.entries(chromeVars(scheme))) {
        if (k.endsWith('-rgb')) expect(v, `${scheme.id} ${k}`).toMatch(/^\d{1,3}, \d{1,3}, \d{1,3}$/);
        else expect(v, `${scheme.id} ${k}`).toMatch(/^#[0-9a-f]{6}$/i);
      }
    }
  });

  it('matches the defaults in app.css for the default scheme', () => {
    const css = appCss;
    const root = css.slice(css.indexOf(':root {'), css.indexOf('}', css.indexOf(':root {')));
    const vars = chromeVars(COLOR_SCHEMES[0]);
    for (const [k, v] of Object.entries(vars)) {
      expect(root, k).toContain(`${k}: ${v};`);
    }
  });
});

/** macOS 12's system WebKit has no color-mix(): a property using it computes to transparent. */
describe('stylesheets', () => {
  it('avoid CSS features missing from older macOS WebKit', () => {
    expect(Object.keys(sources).length).toBeGreaterThan(20);
    for (const [f, text] of Object.entries(sources)) {
      expect(text.includes('color-mix('), `${f} uses color-mix()`).toBe(false);
      expect(/rgb\(from /.test(text), `${f} uses relative colors`).toBe(false);
    }
  });
});
