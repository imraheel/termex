<script lang="ts">
  import { isMac } from '../platform';
  import { shortcuts } from '../shortcuts.svelte';
  import ShortcutsSettings from './ShortcutsSettings.svelte';
  import AboutSettings from './AboutSettings.svelte';
  import Info from '@lucide/svelte/icons/info';
  import AppWindow from '@lucide/svelte/icons/app-window';
  import Keyboard from '@lucide/svelte/icons/keyboard';
  import LockKeyhole from '@lucide/svelte/icons/lock-keyhole';
  import Palette from '@lucide/svelte/icons/palette';
  import Server from '@lucide/svelte/icons/server';
  import SquareTerminal from '@lucide/svelte/icons/square-terminal';
  import Terminal from '@lucide/svelte/icons/terminal';
  import ProfilesSettings from '../profiles/ProfilesSettings.svelte';
  import { settings } from '../settings.svelte';
  import { allSchemes, COLOR_SCHEMES, type ColorScheme } from '../themes';
  import { customSchemes } from '../schemes.svelte';
  import { parseSchemeFile } from '../schemeImport';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import * as ipc from '../ipc';
  import X from '@lucide/svelte/icons/x';
  import FileUp from '@lucide/svelte/icons/file-up';
  import { ui, type SettingsSection } from '../ui.svelte';
  import VaultSettings from '../vault/VaultSettings.svelte';
  import SyncSettings from '../sync/SyncSettings.svelte';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';

  const s = $derived(settings.current);

  let schemeNote = $state<{ text: string; error?: boolean } | null>(null);

  async function importSchemes() {
    schemeNote = null;
    const picked = await openDialog({
      multiple: true,
      title: 'Import color schemes',
      filters: [{ name: 'Color schemes', extensions: ['itermcolors', 'json'] }],
    });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (!paths.length) return;
    const found: ColorScheme[] = [];
    const problems: string[] = [];
    for (const path of paths) {
      const file = path.split('/').pop() ?? path;
      try {
        const parsed = parseSchemeFile(file, await ipc.colorSchemeRead(path));
        // Never shadow a built-in scheme's id.
        found.push(...parsed.filter((p) => !COLOR_SCHEMES.some((b) => b.id === p.id)));
      } catch (e) {
        problems.push(`${file}: ${e instanceof Error ? e.message : e}`);
      }
    }
    if (found.length) {
      await customSchemes.add(found);
      settings.update((x) => (x.terminal.color_scheme = found[found.length - 1].id));
    }
    schemeNote = problems.length
      ? { text: problems.join(' '), error: true }
      : { text: `Imported ${found.map((f) => f.name).join(', ')}.` };
  }

  async function removeScheme(id: string, name: string) {
    if (s.terminal.color_scheme === id) settings.update((x) => (x.terminal.color_scheme = COLOR_SCHEMES[0].id));
    await customSchemes.remove(id);
    schemeNote = { text: `Removed ${name}.` };
  }

  const SECTIONS: { id: SettingsSection; label: string; icon: typeof Server }[] = [
    { id: 'profiles', label: 'Profiles & Connections', icon: Server },
    { id: 'vault', label: 'Vault', icon: LockKeyhole },
    { id: 'sync', label: 'Sync', icon: RefreshCw },
    { id: 'appearance', label: 'Appearance', icon: Palette },
    { id: 'terminal', label: 'Terminal', icon: SquareTerminal },
    { id: 'shell', label: 'Shell', icon: Terminal },
    { id: 'behavior', label: 'Window & Tabs', icon: AppWindow },
    { id: 'shortcuts', label: 'Keyboard Shortcuts', icon: Keyboard },
    { id: 'about', label: 'About & Updates', icon: Info },
  ];

  const FONT_SUGGESTIONS = ['Menlo', 'SF Mono', 'Monaco', 'JetBrains Mono', 'Fira Code', 'Cascadia Code', 'Hack', 'Source Code Pro'];


  // Free-text fields are committed on change, so typing isn't disturbed by re-parsing.
  let argsText = $state(settings.current.shell.args?.join(' ') ?? '');
  let envText = $state(envToText(settings.current.shell.env));

  function envToText(env: Record<string, string>) {
    return Object.entries(env)
      .map(([k, v]) => `${k}=${v}`)
      .join('\n');
  }

  function num(e: Event, min: number, max: number, apply: (n: number) => void) {
    const n = Number((e.target as HTMLInputElement).value);
    if (Number.isFinite(n)) apply(Math.min(max, Math.max(min, n)));
  }

  function commitArgs() {
    const args = argsText.trim() ? argsText.trim().split(/\s+/) : null;
    settings.update((x) => (x.shell.args = args));
  }

  function commitEnv() {
    const env: Record<string, string> = {};
    for (const line of envText.split('\n')) {
      const i = line.indexOf('=');
      if (i > 0) env[line.slice(0, i).trim()] = line.slice(i + 1);
    }
    settings.update((x) => (x.shell.env = env));
  }

  const checked = (e: Event) => (e.target as HTMLInputElement).checked;
  const value = (e: Event) => (e.target as HTMLInputElement | HTMLSelectElement).value;
</script>

<div class="page">
  <nav aria-label="Settings sections">
    <h1>Settings</h1>
    {#each SECTIONS as sec (sec.id)}
      <button class:active={ui.settingsSection === sec.id} onclick={() => (ui.settingsSection = sec.id)}>
        <sec.icon size={16} strokeWidth={1.7} aria-hidden="true" />
        {sec.label}
      </button>
    {/each}
  </nav>

  <div class="content">
    <div class="inner">
      {#if ui.settingsSection === 'profiles'}
        <ProfilesSettings />
      {:else if ui.settingsSection === 'vault'}
        <VaultSettings />
      {:else if ui.settingsSection === 'sync'}
        <SyncSettings />
      {:else if ui.settingsSection === 'appearance'}
        <h2>Appearance</h2>
        <div class="scheme-head">
          <h3>Color scheme</h3>
          <button class="btn small" onclick={() => void importSchemes()} title="iTerm2 (.itermcolors) or Windows Terminal (.json)">
            <FileUp size={14} aria-hidden="true" /> Import…
          </button>
        </div>
        {#if schemeNote}<p class="scheme-note" class:error={schemeNote.error}>{schemeNote.text}</p>{/if}
        <div class="schemes">
          {#each allSchemes() as scheme (scheme.id)}
            {@const t = scheme.theme}
            {@const custom = !COLOR_SCHEMES.includes(scheme)}
            <div class="scheme-wrap">
            {#if custom}
              <button class="remove" title="Remove {scheme.name}" onclick={() => void removeScheme(scheme.id, scheme.name)}>
                <X size={12} strokeWidth={2.2} aria-hidden="true" />
              </button>
            {/if}
            <button
              class="scheme"
              class:selected={s.terminal.color_scheme === scheme.id}
              style="background:{t.background};color:{t.foreground}"
              onclick={() => settings.update((x) => (x.terminal.color_scheme = scheme.id))}
            >
              <span class="swatches">
                {#each [t.red, t.green, t.yellow, t.blue, t.magenta, t.cyan] as c, i (i)}<i style="background:{c}"></i>{/each}
              </span>
              {scheme.name}
            </button>
            </div>
          {/each}
        </div>

        <h3>Font</h3>
        <div class="line">
          <div class="label"><span>Font family</span><small>Any installed monospace font.</small></div>
          <input
            class="wide"
            list="font-suggestions"
            value={s.terminal.font_family}
            onchange={(e) => settings.update((x) => (x.terminal.font_family = value(e)))}
          />
          <datalist id="font-suggestions">
            {#each FONT_SUGGESTIONS as f (f)}<option value={f}></option>{/each}
          </datalist>
        </div>
        <div class="line">
          <div class="label"><span>Font size</span><small>{shortcuts.label('font-bigger')} and {shortcuts.label('font-smaller')} change it too.</small></div>
          <input
            type="number"
            min="6"
            max="72"
            step="1"
            value={s.terminal.font_size}
            onchange={(e) => num(e, 6, 72, (n) => settings.update((x) => (x.terminal.font_size = n)))}
          />
        </div>
        <div class="line">
          <div class="label"><span>Line height</span></div>
          <input
            type="number"
            min="0.8"
            max="3"
            step="0.05"
            value={s.terminal.line_height}
            onchange={(e) => num(e, 0.8, 3, (n) => settings.update((x) => (x.terminal.line_height = n)))}
          />
        </div>

        <h3>Cursor</h3>
        <div class="line">
          <div class="label"><span>Cursor shape</span></div>
          <select
            value={s.terminal.cursor_style}
            onchange={(e) => settings.update((x) => (x.terminal.cursor_style = value(e) as 'block'))}
          >
            <option value="block">Block</option>
            <option value="bar">Bar</option>
            <option value="underline">Underline</option>
          </select>
        </div>
        <label class="line">
          <div class="label"><span>Blinking cursor</span></div>
          <input
            type="checkbox"
            checked={s.terminal.cursor_blink}
            onchange={(e) => settings.update((x) => (x.terminal.cursor_blink = checked(e)))}
          />
        </label>
      {:else if ui.settingsSection === 'terminal'}
        <h2>Terminal</h2>
        <div class="line">
          <div class="label"><span>Scrollback</span><small>Lines kept per pane.</small></div>
          <input
            type="number"
            min="0"
            max="1000000"
            step="1000"
            value={s.terminal.scrollback}
            onchange={(e) => num(e, 0, 1_000_000, (n) => settings.update((x) => (x.terminal.scrollback = Math.round(n))))}
          />
        </div>
        <div class="line">
          <div class="label"><span>Bell</span><small>When a program rings the terminal bell.</small></div>
          <select value={s.terminal.bell} onchange={(e) => settings.update((x) => (x.terminal.bell = value(e) as 'none'))}>
            <option value="visual">Flash the pane</option>
            <option value="none">Off</option>
          </select>
        </div>
        <label class="line">
          <div class="label"><span>Copy on select</span><small>Selected text goes to the clipboard.</small></div>
          <input
            type="checkbox"
            checked={s.terminal.copy_on_select}
            onchange={(e) => settings.update((x) => (x.terminal.copy_on_select = checked(e)))}
          />
        </label>
        <label class="line">
          <div class="label">
            <span>Paste on right click</span><small>Instead of the menu; {isMac ? '⌃-click' : 'Shift+right-click'} still opens the menu.</small>
          </div>
          <input
            type="checkbox"
            checked={s.terminal.paste_on_right_click}
            onchange={(e) => settings.update((x) => (x.terminal.paste_on_right_click = checked(e)))}
          />
        </label>
        {#if isMac}
          <label class="line">
            <div class="label">
              <span>Use ⌥ as Meta key</span><small>Off: ⌥ types special characters, like in other Mac apps.</small>
            </div>
            <input
              type="checkbox"
              checked={s.terminal.option_as_meta}
              onchange={(e) => settings.update((x) => (x.terminal.option_as_meta = checked(e)))}
            />
          </label>
        {/if}
      {:else if ui.settingsSection === 'shell'}
        <h2>Shell</h2>
        <p class="intro">For local tabs and panes. Changes apply to new ones.</p>
        <div class="line">
          <div class="label"><span>Program</span><small>{isMac ? 'Empty: your login shell ($SHELL).' : 'Empty: PowerShell (PowerShell 7 if installed).'}</small></div>
          <input
            class="wide"
            placeholder={isMac ? '/bin/zsh' : 'pwsh.exe'}
            value={s.shell.program ?? ''}
            onchange={(e) => settings.update((x) => (x.shell.program = value(e).trim() || null))}
          />
        </div>
        <div class="line">
          <div class="label"><span>Arguments</span></div>
          <input class="wide" placeholder={s.shell.program ? 'none' : '-l'} bind:value={argsText} onchange={commitArgs} />
        </div>
        <div class="line top">
          <div class="label"><span>Environment</span><small>KEY=value, one per line.</small></div>
          <textarea class="wide mono" rows="4" bind:value={envText} onchange={commitEnv}></textarea>
        </div>
      {:else if ui.settingsSection === 'behavior'}
        <h2>Window &amp; Tabs</h2>
        <div class="line">
          <div class="label"><span>Tab bar</span><small>Across the top, or a list on the left (drag its edge to resize).</small></div>
          <select
            value={s.behavior.tab_position}
            onchange={(e) => settings.update((x) => (x.behavior.tab_position = value(e) as 'top' | 'left'))}
          >
            <option value="top">Top</option>
            <option value="left">Left (vertical)</option>
          </select>
        </div>
        <label class="line">
          <div class="label">
            <span>Group tabs by profile group</span><small>Tabs opened from profiles in the same group are kept together in a collapsible group.</small>
          </div>
          <input
            type="checkbox"
            checked={s.behavior.group_tabs}
            onchange={(e) => settings.update((x) => (x.behavior.group_tabs = checked(e)))}
          />
        </label>
        <label class="line">
          <div class="label"><span>Restore tabs on launch</span><small>Reopen tabs, splits and SSH connections.</small></div>
          <input
            type="checkbox"
            checked={s.behavior.restore_layout}
            onchange={(e) => settings.update((x) => (x.behavior.restore_layout = checked(e)))}
          />
        </label>
        <label class="line">
          <div class="label">
            <span>Open in the current directory</span><small>New local tabs and splits start where you are.</small>
          </div>
          <input
            type="checkbox"
            checked={s.behavior.inherit_cwd}
            onchange={(e) => settings.update((x) => (x.behavior.inherit_cwd = checked(e)))}
          />
        </label>
        <label class="line">
          <div class="label">
            <span>Confirm before closing</span><small>When a program or SSH connection is still running.</small>
          </div>
          <input
            type="checkbox"
            checked={s.behavior.confirm_close}
            onchange={(e) => settings.update((x) => (x.behavior.confirm_close = checked(e)))}
          />
        </label>
      {:else if ui.settingsSection === 'shortcuts'}
        <h2>Keyboard Shortcuts</h2>
        <ShortcutsSettings />
      {:else if ui.settingsSection === 'about'}
        <AboutSettings />
      {/if}
    </div>
  </div>
</div>

<style>
  .page {
    position: absolute;
    inset: 0;
    display: flex;
    background: var(--bg);
    color: var(--fg);
    font-size: 13px;
  }
  nav {
    width: 220px;
    flex: none;
    padding: 18px 10px;
    background: var(--bg-chrome);
    border-right: 1px solid var(--border);
    user-select: none;
    -webkit-user-select: none;
  }
  h1 {
    margin: 0 10px 14px;
    font-size: 18px;
    font-weight: 600;
  }
  nav button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 10px;
    margin-bottom: 2px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: var(--fg-muted);
    font: inherit;
    text-align: left;
  }
  nav button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  nav button.active {
    background: var(--bg-active);
    color: var(--fg);
  }
  nav button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .content {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
  }
  .inner {
    max-width: 820px;
    padding: 26px 36px 48px;
  }
  h2 {
    margin: 0 0 18px;
    font-size: 20px;
    font-weight: 600;
  }
  h3 {
    margin: 26px 0 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .intro {
    margin: -8px 0 14px;
    color: var(--fg-muted);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 24px;
    min-height: 48px;
    padding: 8px 0;
    border-bottom: 1px solid rgba(var(--border-rgb), 0.6);
  }
  .line.top {
    align-items: flex-start;
  }
  .label {
    display: grid;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .label small {
    color: var(--fg-muted);
    font-size: 12px;
  }
  input[type='number'] {
    width: 110px;
  }
  select {
    width: 220px;
  }
  .wide {
    width: 320px;
  }
  .mono {
    font-family: Menlo, Consolas, monospace;
    font-size: 12px;
    resize: vertical;
  }
  .schemes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 10px;
  }
  .scheme-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .scheme-head h3 {
    margin: 0 0 8px;
  }
  .scheme-note {
    margin: 0 0 10px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .scheme-note.error {
    color: var(--danger);
  }
  .scheme-wrap {
    position: relative;
  }
  .scheme-wrap .scheme {
    width: 100%;
  }
  .remove {
    position: absolute;
    top: -6px;
    right: -6px;
    z-index: 1;
    display: none;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--fg);
  }
  .scheme-wrap:hover .remove {
    display: inline-flex;
  }
  .scheme {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border: 2px solid transparent;
    border-radius: 9px;
    font: inherit;
    font-size: 12px;
    text-align: left;
    box-shadow: inset 0 0 0 1px #ffffff14;
  }
  .scheme.selected {
    border-color: var(--accent);
  }
  .swatches {
    display: flex;
    gap: 3px;
  }
  .swatches i {
    width: 12px;
    height: 12px;
    border-radius: 3px;
  }
</style>
