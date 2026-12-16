<script lang="ts">
  import { onDestroy } from 'svelte';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Search from '@lucide/svelte/icons/search';
  import { displayAccelerator, recordKey, sameAccelerator } from '../accelerator';
  import * as ipc from '../ipc';
  import { settings } from '../settings.svelte';
  import { shortcuts } from '../shortcuts.svelte';
  import { isMac, SHORTCUTS_KEY } from '../platform';

  /** Taken by macOS or the Edit menu; binding them would break copy/paste/hide. */
  const MAC_RESERVED: [string, string][] = [
    ['CmdOrCtrl+C', 'Copy'],
    ['CmdOrCtrl+V', 'Paste'],
    ['CmdOrCtrl+X', 'Cut'],
    ['CmdOrCtrl+H', 'Hide Termex'],
    ['CmdOrCtrl+Alt+H', 'Hide Others'],
    ['CmdOrCtrl+M', 'Minimize'],
    ['Ctrl+CmdOrCtrl+F', 'Enter Full Screen'],
    ['CmdOrCtrl+Tab', 'the app switcher'],
    ['CmdOrCtrl+Space', 'Spotlight'],
  ];
  /** Taken by Windows, or by the terminal's own copy and paste. */
  const WINDOWS_RESERVED: [string, string][] = [
    ['Ctrl+C', 'interrupting programs (and copying a selection)'],
    ['Ctrl+V', 'Paste'],
    ['Ctrl+Shift+C', 'Copy'],
    ['Ctrl+Shift+V', 'Paste'],
    ['Shift+Insert', 'Paste'],
    ['Alt+F4', 'closing the window'],
    ['Alt+Tab', 'the app switcher'],
    ['Alt+Space', 'the window menu'],
  ];
  const RESERVED = isMac ? MAC_RESERVED : WINDOWS_RESERVED;

  let recording = $state<string | null>(null);
  let message = $state<{ id: string; text: string; error?: boolean } | null>(null);
  let query = $state('');

  const groups = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const out = new Map<string, ipc.ShortcutCommand[]>();
    for (const c of shortcuts.commands) {
      if (q && !c.label.toLowerCase().includes(q) && !shortcuts.label(c.id).toLowerCase().includes(q)) continue;
      out.set(c.group, [...(out.get(c.group) ?? []), c]);
    }
    return [...out];
  });
  const changed = $derived(Object.keys(settings.current[SHORTCUTS_KEY] ?? {}).length > 0);

  function start(id: string) {
    if (recording === id) return stop();
    recording = id;
    message = null;
    shortcuts.recording = true;
    void ipc.shortcutsRecording(true);
    window.addEventListener('keydown', onKey, true);
  }

  function stop() {
    if (recording === null) return;
    recording = null;
    shortcuts.recording = false;
    window.removeEventListener('keydown', onKey, true);
    void ipc.shortcutsRecording(false);
  }

  async function onKey(e: KeyboardEvent) {
    const id = recording;
    if (!id) return;
    e.preventDefault();
    e.stopPropagation();
    const r = recordKey(e);
    if (r.kind === 'pending') return;
    if (r.kind === 'cancel') return stop();
    if (r.kind === 'clear') {
      shortcuts.set(id, null);
      return stop();
    }
    if (r.kind === 'invalid') {
      message = { id, text: r.reason, error: true };
      return;
    }
    const accel = r.accelerator;
    const reserved = RESERVED.find(([a]) => sameAccelerator(a, accel));
    if (reserved) {
      message = { id, text: `${displayAccelerator(accel)} is used by ${isMac ? 'macOS' : 'Windows'} for ${reserved[1]}.`, error: true };
      return;
    }
    try {
      await ipc.shortcutValidate(accel);
    } catch {
      message = { id, text: `${displayAccelerator(accel)} can't be used as a shortcut.`, error: true };
      return;
    }
    const other = shortcuts.commands.find((c) => c.id !== id && sameAccelerator(shortcuts.current(c.id), accel));
    if (other) shortcuts.set(other.id, null);
    shortcuts.set(id, accel);
    message = other ? { id, text: `Removed ${displayAccelerator(accel)} from “${other.label}”.` } : null;
    stop();
  }

  onDestroy(stop);
</script>

<svelte:window onblur={stop} />

<div class="top">
  <div class="search">
    <Search size={14} aria-hidden="true" />
    <input placeholder="Search shortcuts" spellcheck="false" bind:value={query} />
  </div>
  <button class="btn small" disabled={!changed} onclick={() => shortcuts.resetAll()}>Reset All to Defaults</button>
</div>
<p class="hint">Click a shortcut, then press the new keys. Esc cancels, {isMac ? '⌫' : 'Backspace'} removes the shortcut.</p>

{#each groups as [group, list] (group)}
  <h3>{group}</h3>
  {#each list as c (c.id)}
    {@const current = shortcuts.current(c.id)}
    <div class="line short">
      <span class="what">
        {c.label}
        {#if message?.id === c.id}
          <span class="msg" class:error={message.error}>{message.text}</span>
        {/if}
      </span>
      {#if current !== c.default}
        <button class="reset" title="Back to {displayAccelerator(c.default) || 'none'}" onclick={() => shortcuts.set(c.id, c.default)}>
          <RotateCcw size={13} aria-hidden="true" />
        </button>
      {/if}
      <button class="keys" class:recording={recording === c.id} class:none={!current} onclick={() => start(c.id)}>
        {#if recording === c.id}
          Press keys…
        {:else}
          {displayAccelerator(current) || 'None'}
        {/if}
      </button>
    </div>
  {/each}
{:else}
  <p class="hint">No shortcut matches “{query}”.</p>
{/each}

<style>
  h3 {
    margin: 22px 0 4px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .top {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-bottom: 6px;
  }
  .search {
    flex: 1;
    position: relative;
    display: flex;
    align-items: center;
    color: var(--fg-muted);
  }
  .search :global(svg) {
    position: absolute;
    left: 9px;
  }
  .search input {
    width: 100%;
    padding-left: 30px;
  }
  .hint {
    color: var(--fg-muted);
    font-size: 12px;
    margin: 4px 0 8px;
  }
  .line.short {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 0;
    border-bottom: 1px solid rgba(var(--border-rgb), 0.5);
  }
  .what {
    flex: 1;
    min-width: 0;
  }
  .msg {
    display: block;
    font-size: 11.5px;
    color: var(--fg-muted);
    margin-top: 2px;
  }
  .msg.error {
    color: var(--danger);
  }
  .keys {
    min-width: 92px;
    height: 26px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-elevated);
    color: var(--fg);
    font: inherit;
    font-size: 12.5px;
    letter-spacing: 0.06em;
  }
  .keys:hover {
    border-color: var(--border-strong);
  }
  .keys.none {
    color: var(--fg-muted);
    letter-spacing: 0;
  }
  .keys.recording {
    border-color: var(--accent);
    color: var(--accent);
    letter-spacing: 0;
    box-shadow: 0 0 0 2px rgba(var(--accent-rgb), 0.3);
  }
  .reset {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: 5px;
    background: none;
    color: var(--fg-muted);
  }
  .reset:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
</style>
