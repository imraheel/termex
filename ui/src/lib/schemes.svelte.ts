// Color schemes the user imported (saved in color-schemes.json next to the settings).
import * as ipc from './ipc';
import type { ColorScheme } from './themes';

class CustomSchemes {
  list = $state<ColorScheme[]>([]);

  async load() {
    this.list = (await ipc.colorSchemesLoad()) as ColorScheme[];
  }

  /** Add (or replace, by id) schemes and save. */
  async add(schemes: ColorScheme[]) {
    const ids = new Set(schemes.map((s) => s.id));
    this.list = [...this.list.filter((s) => !ids.has(s.id)), ...schemes];
    await ipc.colorSchemesSave($state.snapshot(this.list) as ColorScheme[]);
  }

  async remove(id: string) {
    this.list = this.list.filter((s) => s.id !== id);
    await ipc.colorSchemesSave($state.snapshot(this.list) as ColorScheme[]);
  }
}

export const customSchemes = new CustomSchemes();
