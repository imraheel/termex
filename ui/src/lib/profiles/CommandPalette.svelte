<script lang="ts">
  import { isMac } from '../platform';
  import { shortcuts } from '../shortcuts.svelte';
  import * as ipc from '../ipc';
  import { loadRecents } from '../ssh/recents';
  import { ui } from '../ui.svelte';
  import { connectProfile, editProfile, runCommand } from '../workspace/commands';
  import { workspace } from '../workspace/workspace.svelte';
  import { fuzzyFilter, highlight } from './fuzzy';
  import { profileAddress, profiles } from './profiles.svelte';

  interface Entry {
    id: string;
    kind: 'profile' | 'recent' | 'action';
    title: string;
    detail: string;
    shortcut?: string;
    color?: string | null;
    run: (alt: boolean) => void;
  }

  const ACTIONS: [string, string][] = [
    ['new-tab', 'New Tab'],
    ['quick-connect', 'Connect via SSH…'],
    ['new-profile', 'New Profile…'],
    ['split-right', 'Split Right'],
    ['split-down', 'Split Down'],
    ['manage-profiles', 'Manage Profiles…'],
    ['import-ssh-config', 'Import from ~/.ssh/config…'],
    ['reconnect', 'Reconnect'],
    ['sftp', 'Browse Files (SFTP)'],
    ['zoom-pane', 'Zoom Pane'],
    ['close-pane', 'Close Pane'],
    ['clear', 'Clear Buffer'],
    ['settings', 'Settings…'],
  ];

  let dialog: HTMLDialogElement;
  let input = $state<HTMLInputElement>();
  let query = $state('');
  let selected = $state(0);
  let listEl = $state<HTMLUListElement>();

  const entries = $derived.by((): Entry[] => {
    if (!ui.paletteOpen) return [];
    const recentIds = profiles.recents;
    const ordered = [
      ...profiles.recentProfiles,
      ...profiles.file.profiles.filter((p) => !recentIds.includes(p.id)),
    ];
    const profileEntries: Entry[] = ordered.map((p) => ({
      id: `p:${p.id}`,
      kind: 'profile',
      title: p.name,
      detail: [profileAddress(p), profiles.group(p.group)?.name].filter(Boolean).join(' · '),
      color: p.color,
      run: (alt) => void connectProfile(p.id, alt ? 'split-right' : 'tab'),
    }));
    const saved = new Set(profiles.file.profiles.map((p) => profileAddress(p)));
    const recentEntries: Entry[] = loadRecents()
      .filter((r) => !saved.has(r))
      .map((r) => ({
        id: `r:${r}`,
        kind: 'recent',
        title: r,
        detail: 'Recent quick connect',
        run: () =>
          void ipc
            .sshParseTarget(r)
            .then(({ target }) => workspace.newSshTab(target))
            .catch((e) => (profiles.error = String(e))),
      }));
    const actions: Entry[] = ACTIONS.map(([id, title]) => ({
      id: `a:${id}`,
      kind: 'action',
      title,
      detail: '',
      shortcut: shortcuts.label(id),
      run: () => runCommand(id),
    }));
    const editEntries: Entry[] = profiles.file.profiles.map((p) => ({
      id: `e:${p.id}`,
      kind: 'action',
      title: `Edit Profile: ${p.name}`,
      detail: profileAddress(p),
      run: () => editProfile(p.id),
    }));
    return [...profileEntries, ...recentEntries, ...actions, ...editEntries];
  });

  const results = $derived.by(() => {
    if (!query.trim()) {
      // Without a query: connections first, but skip the long "edit" list.
      return entries.filter((e) => !e.id.startsWith('e:')).map((item) => ({ item, positions: [] as number[] }));
    }
    return fuzzyFilter(entries, query, (e) => [e.title, e.detail]).slice(0, 50);
  });

  $effect(() => {
    if (ui.paletteOpen && !dialog.open) {
      query = '';
      selected = 0;
      dialog.showModal();
      input?.focus();
    } else if (!ui.paletteOpen && dialog.open) {
      dialog.close();
    }
  });

  $effect(() => {
    void query;
    selected = 0;
  });

  function close(refocus = true) {
    ui.paletteOpen = false;
    if (refocus) workspace.refocus();
  }

  function choose(i: number, alt: boolean) {
    const entry = results[i]?.item;
    if (!entry) return;
    close(false);
    entry.run(alt);
    if (entry.kind === 'action') workspace.refocus();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || (e.ctrlKey && e.key === 'n')) {
      e.preventDefault();
      selected = Math.min(results.length - 1, selected + 1);
    } else if (e.key === 'ArrowUp' || (e.ctrlKey && e.key === 'p')) {
      e.preventDefault();
      selected = Math.max(0, selected - 1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      choose(selected, e.altKey);
    } else {
      return;
    }
    requestAnimationFrame(() => listEl?.children[selected]?.scrollIntoView({ block: 'nearest' }));
  }

  const KIND_LABEL = { profile: 'Connect', recent: 'SSH', action: '' } as const;
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclick={(e) => e.target === dialog && close()}
>
  <input
    bind:this={input}
    bind:value={query}
    onkeydown={onKeydown}
    placeholder="Connect to a profile, or run a command…"
    spellcheck="false"
    autocomplete="off"
    aria-label="Command palette"
  />
  <ul bind:this={listEl} role="listbox" aria-label="Results">
    {#each results as r, i (r.item.id)}
      <li role="option" aria-selected={i === selected}>
        <button class:selected={i === selected} onmousemove={() => (selected = i)} onclick={(e) => choose(i, e.altKey)}>
          {#if r.item.kind !== 'action'}
            <span class="dot" style:background={r.item.color ?? 'transparent'} class:no-color={!r.item.color}></span>
          {:else}
            <span class="dot action">›</span>
          {/if}
          <span class="title">
            {#if KIND_LABEL[r.item.kind]}<span class="kind">{KIND_LABEL[r.item.kind]}</span>{/if}
            {#each highlight(r.item.title, r.positions) as part, k (k)}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}
          </span>
          <span class="detail">{r.item.detail}</span>
          {#if r.item.shortcut}<kbd>{r.item.shortcut}</kbd>{/if}
        </button>
      </li>
    {:else}
      <li class="none">No matches</li>
    {/each}
  </ul>
  <footer>{isMac ? '↵ open · ⌥↵ open in split · esc close' : 'Enter open · Alt+Enter open in split · Esc close'}</footer>
</dialog>

<style>
  dialog {
    width: 560px;
    margin-top: 12vh;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 20px 60px #00000070;
    font-size: 13px;
    overflow: hidden;
  }
  dialog::backdrop {
    background: #00000030;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    padding: 12px 14px;
    border: 0;
    border-bottom: 1px solid var(--border);
    background: transparent;
    color: var(--fg);
    font-family: inherit;
    font-size: 14px;
    outline: none;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 4px;
    max-height: 360px;
    overflow-y: auto;
  }
  li button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 6px 10px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--fg);
    font: inherit;
    text-align: left;
  }
  li button.selected {
    background: var(--bg-active);
  }
  .dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
  }
  .dot.no-color {
    box-shadow: inset 0 0 0 1px var(--border);
  }
  .dot.action {
    width: 8px;
    height: auto;
    color: var(--fg-muted);
    line-height: 1;
  }
  .title {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 0 1 auto;
  }
  .kind {
    color: var(--fg-muted);
    margin-right: 6px;
    font-size: 11px;
  }
  .detail {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--fg-muted);
    font-size: 12px;
  }
  mark {
    background: none;
    color: var(--accent);
    font-weight: 600;
  }
  kbd {
    font-family: inherit;
    font-size: 11px;
    color: var(--fg-muted);
  }
  .none {
    padding: 12px;
    color: var(--fg-muted);
  }
  footer {
    padding: 6px 12px;
    border-top: 1px solid var(--border);
    font-size: 11px;
    color: var(--fg-muted);
  }
</style>
