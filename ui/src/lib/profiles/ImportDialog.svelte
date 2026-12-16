<script lang="ts">
  import X from '@lucide/svelte/icons/x';
  import * as ipc from '../ipc';
  import type { ImportCandidate, ImportStatus } from '../ipc';
  import { ui } from '../ui.svelte';
  import { workspace } from '../workspace/workspace.svelte';
  import { profiles } from './profiles.svelte';

  const DEFAULT_GROUP = 'SSH Config';
  const BADGE: Record<ImportStatus, string> = {
    new: 'New',
    update: 'Update',
    same: 'Up to date',
    duplicate: 'Already saved',
  };

  let dialog: HTMLDialogElement;
  let preview = $state<ipc.ImportPreview | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let selected = $state<Set<string>>(new Set());
  let filter = $state('');
  /** '' = no group, '+new' = new group named `newGroup`, otherwise an existing group id. */
  let groupChoice = $state('+new');
  let newGroup = $state(DEFAULT_GROUP);
  let busy = $state(false);
  let done = $state<string | null>(null);

  $effect(() => {
    if (ui.importOpen && !dialog.open) {
      dialog.showModal();
      void load();
    } else if (!ui.importOpen && dialog.open) {
      dialog.close();
    }
  });

  async function load() {
    loading = true;
    error = null;
    done = null;
    preview = null;
    filter = '';
    try {
      const p = await ipc.importSshConfigPreview();
      preview = p;
      // New hosts and changes are picked by default; duplicates and unchanged ones aren't.
      selected = new Set(p.candidates.filter((c) => c.status === 'new' || c.status === 'update').map((c) => c.alias));
      const existing = profiles.file.groups.find((g) => g.name.toLowerCase() === DEFAULT_GROUP.toLowerCase());
      groupChoice = existing ? existing.id : '+new';
      newGroup = DEFAULT_GROUP;
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  const shown = $derived(
    (preview?.candidates ?? []).filter(
      (c) => !filter.trim() || `${c.alias} ${c.profile.host} ${c.profile.user ?? ''}`.toLowerCase().includes(filter.trim().toLowerCase()),
    ),
  );
  const importable = $derived((preview?.candidates ?? []).filter((c) => c.status !== 'same'));
  const count = $derived([...selected].filter((a) => importable.some((c) => c.alias === a)).length);
  const allPicked = $derived(importable.length > 0 && importable.every((c) => selected.has(c.alias)));

  function toggle(alias: string) {
    const next = new Set(selected);
    if (next.has(alias)) next.delete(alias);
    else next.add(alias);
    selected = next;
  }

  function toggleAll() {
    selected = allPicked ? new Set() : new Set(importable.map((c) => c.alias));
  }

  function address(c: ImportCandidate): string {
    const p = c.profile;
    const host = p.port && p.port !== 22 ? `${p.host}:${p.port}` : p.host;
    return p.user ? `${p.user}@${host}` : host;
  }

  function statusDetail(c: ImportCandidate): string {
    if (c.status === 'update') return `Changed: ${c.changes.join(', ')}`;
    if (c.status === 'duplicate') return `Same server as "${c.existing?.name}"`;
    if (c.status === 'same' && c.existing && c.existing.name !== c.alias) return `Saved as "${c.existing.name}"`;
    return '';
  }

  async function run() {
    if (!count || busy) return;
    busy = true;
    error = null;
    const group: ipc.ImportGroup =
      groupChoice === '' ? { kind: 'none' } : groupChoice === '+new' ? { kind: 'new', name: newGroup } : { kind: 'existing', id: groupChoice };
    try {
      const r = await ipc.importSshConfigApply(
        [...selected].filter((a) => importable.some((c) => c.alias === a)),
        group,
      );
      profiles.file = r.profiles;
      const parts = [r.added && `${r.added} added`, r.updated && `${r.updated} updated`].filter(Boolean);
      done = parts.length ? `Imported: ${parts.join(', ')}.` : 'Nothing to import.';
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function close() {
    ui.importOpen = false;
    workspace.refocus();
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  <header>
    <div>
      <h2>Import from SSH Config</h2>
      <p class="sub">{preview?.path ?? '~/.ssh/config'} and the files it includes</p>
    </div>
    <button class="x" aria-label="Close" onclick={close}>
      <X size={15} strokeWidth={2} aria-hidden="true" />
    </button>
  </header>

  <div class="body">
    {#if loading}
      <p class="muted">Reading your SSH config…</p>
    {:else if done}
      <div class="done">
        <p><strong>{done}</strong></p>
        <p class="muted">Imported hosts are in Settings → Profiles &amp; Connections. Import again any time to pick up changes.</p>
      </div>
    {:else if preview && preview.candidates.length === 0}
      <p class="muted">No hosts found. Only <code>Host</code> entries with a plain name are imported (not patterns like <code>Host *</code>).</p>
    {:else if preview}
      <div class="toolbar">
        <label class="all">
          <input type="checkbox" checked={allPicked} indeterminate={count > 0 && !allPicked} onchange={toggleAll} disabled={!importable.length} />
          <span>{preview.candidates.length} host{preview.candidates.length === 1 ? '' : 's'}</span>
        </label>
        {#if preview.candidates.length > 8}
          <input type="search" bind:value={filter} placeholder="Filter" aria-label="Filter hosts" />
        {/if}
      </div>
      <div class="list" role="list">
        {#each shown as c (c.alias)}
          {@const disabled = c.status === 'same'}
          <label class="row" class:disabled role="listitem">
            <input type="checkbox" checked={!disabled && selected.has(c.alias)} {disabled} onchange={() => toggle(c.alias)} />
            <span class="main">
              <span class="alias">{c.alias}</span>
              <span class="addr">
                {address(c)}{#if c.profile.jump_hosts?.length}<span class="via"> via {c.profile.jump_hosts.join(' → ')}</span>{/if}
              </span>
              {#if statusDetail(c)}<span class="detail">{statusDetail(c)}</span>{/if}
              {#each c.notes as note (note)}<span class="note">⚠ {note}</span>{/each}
            </span>
            <span class="badge {c.status}">{BADGE[c.status]}</span>
          </label>
        {/each}
      </div>
      {#if preview.patterns.length}
        <p class="muted small">
          Settings from {preview.patterns.map((p) => `Host ${p}`).join(', ')} are applied to the hosts they match.
        </p>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>

  <footer>
    {#if done}
      <span class="spacer"></span>
      <button class="btn" onclick={() => void load()}>Import More</button>
      <button class="btn primary" onclick={close}>Done</button>
    {:else}
      <label class="group">
        <span>Add new profiles to</span>
        <select bind:value={groupChoice} disabled={!preview?.candidates.length}>
          <option value="+new">New group…</option>
          {#each profiles.sortedGroups as g (g.id)}<option value={g.id}>{g.name}</option>{/each}
          <option value="">No group</option>
        </select>
        {#if groupChoice === '+new'}<input bind:value={newGroup} aria-label="New group name" />{/if}
      </label>
      <span class="spacer"></span>
      <button class="btn" onclick={close}>Cancel</button>
      <button class="btn primary" disabled={!count || busy} onclick={() => void run()}>
        {busy ? 'Importing…' : `Import ${count || ''}`.trim()}
      </button>
    {/if}
  </footer>
</dialog>

<style>
  dialog {
    width: min(680px, calc(100vw - 48px));
    max-height: calc(100vh - 60px);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 24px 70px #00000070;
    font-size: 13px;
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
  }
  dialog::backdrop {
    background: #00000055;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    padding: 16px 20px 12px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    font-size: 15px;
  }
  .sub {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .x {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--fg-muted);
  }
  .x:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .body {
    flex: 1;
    min-height: 120px;
    overflow-y: auto;
    padding: 14px 20px;
  }
  .muted {
    color: var(--fg-muted);
    line-height: 1.5;
  }
  .small {
    margin: 10px 0 0;
    font-size: 12px;
  }
  code {
    font-family: Menlo, Consolas, monospace;
    font-size: 12px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 8px;
  }
  .toolbar input[type='search'] {
    flex: 1;
  }
  .all {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-left: 10px;
    color: var(--fg-muted);
  }
  .list {
    border: 1px solid var(--border);
    border-radius: 9px;
    padding: 4px;
    background: var(--bg);
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px 8px 8px 6px;
    border-radius: 6px;
  }
  .row:hover:not(.disabled) {
    background: var(--bg-hover);
  }
  .row input {
    margin-top: 2px;
    flex: none;
  }
  .row.disabled {
    opacity: 0.6;
  }
  .main {
    display: grid;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .alias {
    font-weight: 600;
  }
  .addr,
  .detail {
    font-size: 12px;
    color: var(--fg-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .addr {
    font-family: Menlo, Consolas, monospace;
  }
  .note {
    font-size: 12px;
    color: #e0af68;
  }
  .badge {
    flex: none;
    padding: 1px 7px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 600;
  }
  .badge.new {
    color: var(--good);
    background: rgba(var(--good-rgb), 0.15);
  }
  .badge.update {
    color: var(--accent);
    background: rgba(var(--accent-rgb), 0.15);
  }
  .badge.same,
  .badge.duplicate {
    color: var(--fg-muted);
    background: var(--bg-active);
  }
  .done p {
    margin: 0 0 8px;
  }
  .error {
    margin: 10px 0 0;
    color: var(--danger);
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
  }
  .group {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .group select {
    width: 150px;
  }
  .group input {
    width: 130px;
  }
  .spacer {
    flex: 1;
  }
</style>
