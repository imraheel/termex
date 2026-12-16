// User settings. Mirrors crates/config/src/settings.rs (snake_case, as stored in settings.toml).
import * as ipc from './ipc';

export interface TerminalSettings {
  font_family: string;
  font_size: number;
  line_height: number;
  cursor_style: 'block' | 'underline' | 'bar';
  cursor_blink: boolean;
  scrollback: number;
  color_scheme: string;
  copy_on_select: boolean;
  /** Right-click pastes instead of opening the menu. */
  paste_on_right_click: boolean;
  option_as_meta: boolean;
  bell: 'none' | 'visual';
}

export interface Settings {
  schema_version: number;
  terminal: TerminalSettings;
  shell: { program?: string | null; args?: string[] | null; env: Record<string, string> };
  behavior: {
    restore_layout: boolean;
    confirm_close: boolean;
    inherit_cwd: boolean;
    /** Tab bar across the top, or a vertical list on the left. */
    tab_position: 'top' | 'left';
    /** Group tabs by the profile group they were opened from. */
    group_tabs: boolean;
    /** Width of the vertical tab bar (160–480 px). */
    side_tab_width: number;
  };
  vault: { auto_lock_minutes: number };
  updates: { auto_check: boolean };
  /** Shortcuts changed from their defaults: command id → accelerator, '' for none. */
  /** Shortcut changes on macOS. */
  shortcuts: Record<string, string>;
  /** Shortcut changes on Windows (each device keeps both; see `platform.ts`). */
  shortcuts_windows: Record<string, string>;
  dev: { show_hud: boolean };
}

export const DEFAULT_FONT_SIZE = 13;

export function defaultSettings(): Settings {
  return {
    schema_version: 1,
    terminal: {
      font_family: 'Menlo',
      font_size: DEFAULT_FONT_SIZE,
      line_height: 1,
      cursor_style: 'block',
      cursor_blink: true,
      scrollback: 10_000,
      color_scheme: 'termex-dark',
      copy_on_select: false,
      paste_on_right_click: false,
      option_as_meta: true,
      bell: 'visual',
    },
    shell: { program: null, args: null, env: {} },
    behavior: {
      restore_layout: true,
      confirm_close: true,
      inherit_cwd: true,
      tab_position: 'top',
      group_tabs: true,
      side_tab_width: 220,
    },
    vault: { auto_lock_minutes: 15 },
    updates: { auto_check: true },
    shortcuts: {},
    shortcuts_windows: {},
    dev: { show_hud: false },
  };
}

const SAVE_DELAY_MS = 300;

class SettingsStore {
  current = $state<Settings>(defaultSettings());
  /** One-time problem report from loading (e.g. a syntax error in settings.toml). */
  warning = $state<string | null>(null);
  private timer: ReturnType<typeof setTimeout> | undefined;

  async load() {
    const r = await ipc.settingsGet();
    this.current = r.settings;
    this.warning = r.warning;
  }

  /** Mutate settings; changes apply immediately and are saved shortly after. */
  update(mutate: (s: Settings) => void) {
    mutate(this.current);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      ipc.settingsSave($state.snapshot(this.current) as Settings).catch((e) => {
        this.warning = `Could not save settings: ${e}`;
      });
    }, SAVE_DELAY_MS);
  }
}

export const settings = new SettingsStore();
