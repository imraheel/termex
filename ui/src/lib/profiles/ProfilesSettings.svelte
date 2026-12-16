<script lang="ts">
  import { isMac, KEYCHAIN } from '../platform';
  import { shortcuts } from '../shortcuts.svelte';
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import Folder from '@lucide/svelte/icons/folder';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Play from '@lucide/svelte/icons/play';
  import Plus from '@lucide/svelte/icons/plus';
  import Search from '@lucide/svelte/icons/search';
  import type { Profile } from '../ipc';
  import { popupMenu } from '../menus';
  import { ui } from '../ui.svelte';
  import { connectProfile, editProfile, groupContextMenu, profileContextMenu } from '../workspace/commands';
  import { fuzzyFilter, highlight } from './fuzzy';
  import { profileAddress, profiles } from './profiles.svelte';

  let query = $state('');
  let renamingGroup = $state<string | null>(null);
  let renameValue = $state('');

  const searching = $derived(query.trim().length > 0);
  const results = $derived(
    fuzzyFilter(profiles.file.profiles, query, (p) => [p.name, profileAddress(p), profiles.group(p.group)?.name ?? '']),
  );

  function jumpSummary(p: Profile): string {
    return (p.jump_hosts ?? []).map((j) => profiles.byId(j)?.name ?? j).join(' → ');
  }

  function startRename(id: string) {
    renamingGroup = id;
    renameValue = profiles.group(id)?.name ?? '';
  }

  async function finishRename() {
    const id = renamingGroup;
    renamingGroup = null;
    if (id && renameValue.trim()) {
      const err = await profiles.renameGroup(id, renameValue);
      if (err) profiles.error = err;
    }
  }

  async function newGroup() {
    const before = new Set(profiles.file.groups.map((g) => g.id));
    const err = await profiles.addGroup('New Group');
    if (err) return void (profiles.error = err);
    const created = profiles.file.groups.find((g) => !before.has(g.id));
    if (created) startRename(created.id);
  }

  function newMenu() {
    void popupMenu([
      { text: 'New Profile…', accelerator: shortcuts.current('new-profile') ?? undefined, action: () => editProfile(null) },
      { text: 'New Group', action: () => void newGroup() },
      'separator',
      { text: 'Import from ~/.ssh/config…', action: () => (ui.importOpen = true) },
    ]);
  }

  function focusOnMount(el: HTMLInputElement) {
    el.focus();
    el.select();
  }
</script>

{#snippet row(p: Profile, positions: number[] = [])}
  {@const groupName = searching ? profiles.group(p.group)?.name : null}
  <div
    class="row"
    role="button"
    tabindex="0"
    title="Edit {p.name}"
    onclick={() => editProfile(p.id)}
    onkeydown={(e) => {
      if (e.key === 'Enter') editProfile(p.id);
    }}
    oncontextmenu={(e) => {
      e.preventDefault();
      void profileContextMenu(p.id);
    }}
  >
    <span class="dot" style:background={p.color ?? 'transparent'} class:no-color={!p.color}></span>
    <span class="name"
      >{#each highlight(p.name, positions) as part, i (i)}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span
    >
    {#if p.favorite}<span class="star" title="Favorite">★</span>{/if}
    <span class="addr">
      {profileAddress(p)}
      {#if p.jump_hosts?.length}<span class="via">via {jumpSummary(p)}</span>{/if}
      {#if groupName}<span class="via">· {groupName}</span>{/if}
    </span>
    <span class="actions">
      <button
        class="icon"
        title="Connect"
        aria-label="Connect to {p.name}"
        onclick={(e) => {
          e.stopPropagation();
          void connectProfile(p.id);
        }}
      >
        <Play size={13} aria-hidden="true" fill="currentColor" />
      </button>
      <button
        class="icon"
        title="More"
        aria-label="More actions for {p.name}"
        onclick={(e) => {
          e.stopPropagation();
          void profileContextMenu(p.id);
        }}
      >
        <Ellipsis size={15} aria-hidden="true" />
      </button>
    </span>
    <span class="badge">SSH</span>
  </div>
{/snippet}

<h2>Profiles &amp; Connections</h2>
<p class="intro">
  Saved SSH connections. Passwords you choose to save go to the {isMac ? 'macOS Keychain' : KEYCHAIN} (or the vault, if you set
  one up), never into the profiles file.
</p>

<div class="toolbar">
  <div class="search">
    <Search size={14} aria-hidden="true" />
    <input type="search" bind:value={query} placeholder="Filter" spellcheck="false" autocomplete="off" aria-label="Filter profiles" />
  </div>
  <button class="btn" onclick={() => (ui.importOpen = true)} title="Import hosts from ~/.ssh/config">Import</button>
  <button class="btn" onclick={() => (ui.quickConnectOpen = true)}>Quick Connect</button>
  <button class="btn primary" onclick={newMenu}>
    <Plus size={14} strokeWidth={2.2} aria-hidden="true" />
    New
  </button>
</div>

{#if profiles.error}
  <div class="error" role="alert">
    <span>{profiles.error}</span>
    <button class="icon" aria-label="Dismiss" onclick={() => (profiles.error = null)}>✕</button>
  </div>
{/if}

<div class="list">
  {#if searching}
    {#each results as r (r.item.id)}
      {@render row(r.item, r.positions)}
    {:else}
      <p class="none">No profiles match “{query}”.</p>
    {/each}
  {:else if profiles.file.profiles.length === 0 && profiles.file.groups.length === 0}
    <div class="empty">
      <p><strong>No saved connections yet.</strong></p>
      <p>Save the servers you use so you can connect with one click, from the tab bar's connections button or the command palette ({shortcuts.label('command-palette')}).</p>
      <button class="btn primary" onclick={() => editProfile(null)}>New Profile</button>
      <button class="btn" onclick={() => (ui.importOpen = true)}>Import from ~/.ssh/config</button>
    </div>
  {:else}
    {#each profiles.sortedGroups as g (g.id)}
      {@const members = profiles.inGroup(g.id)}
      {#if renamingGroup === g.id}
        <div class="group-head">
          <input
            class="rename"
            bind:value={renameValue}
            use:focusOnMount
            onkeydown={(e) => {
              if (e.key === 'Enter') void finishRename();
              if (e.key === 'Escape') renamingGroup = null;
            }}
            onblur={finishRename}
            aria-label="Group name"
          />
        </div>
      {:else}
        <div
          class="group-head"
          role="button"
          tabindex="0"
          aria-expanded={!g.collapsed}
          onclick={() => void profiles.toggleCollapsed(g.id)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              void profiles.toggleCollapsed(g.id);
            }
          }}
          oncontextmenu={(e) => {
            e.preventDefault();
            void groupContextMenu(g.id, () => startRename(g.id));
          }}
        >
          {#if g.collapsed}<Folder size={16} strokeWidth={1.6} class="folder" aria-hidden="true" />{:else}<FolderOpen size={16} strokeWidth={1.6} class="folder" aria-hidden="true" />{/if}
          <span class="gname">{g.name}</span>
          <span class="count">{members.length}</span>
          <span class="actions">
            <button
              class="icon"
              title="New profile in this group"
              aria-label="New profile in {g.name}"
              onclick={(e) => {
                e.stopPropagation();
                editProfile(null, { group: g.id });
              }}
            >
              <Plus size={13} strokeWidth={2} aria-hidden="true" />
            </button>
            <button
              class="icon"
              title="Rename group"
              aria-label="Rename {g.name}"
              onclick={(e) => {
                e.stopPropagation();
                startRename(g.id);
              }}
            >
              <Pencil size={13} aria-hidden="true" />
            </button>
            <button
              class="icon"
              title="More"
              aria-label="More actions for {g.name}"
              onclick={(e) => {
                e.stopPropagation();
                void groupContextMenu(g.id, () => startRename(g.id));
              }}
            >
              <Ellipsis size={15} aria-hidden="true" />
            </button>
          </span>
        </div>
      {/if}
      {#if !g.collapsed}
        <div class="members">
          {#each members as p (p.id)}{@render row(p)}{:else}<p class="none">Empty group</p>{/each}
        </div>
      {/if}
    {/each}
    {@const loose = profiles.inGroup(null)}
    {#if loose.length}
      {#if profiles.file.groups.length}
        <div class="group-head static">
          <Folder size={16} strokeWidth={1.6} class="folder" aria-hidden="true" />
          <span class="gname">Ungrouped</span>
          <span class="count">{loose.length}</span>
        </div>
      {/if}
      <div class="members" class:flat={!profiles.file.groups.length}>
        {#each loose as p (p.id)}{@render row(p)}{/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  h2 {
    margin: 0 0 6px;
    font-size: 20px;
    font-weight: 600;
  }
  .intro {
    margin: 0 0 18px;
    color: var(--fg-muted);
    line-height: 1.5;
  }
  .toolbar {
    display: flex;
    gap: 8px;
    margin-bottom: 14px;
  }
  .search {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
  }
  .search :global(svg) {
    position: absolute;
    left: 10px;
    color: var(--fg-muted);
    pointer-events: none;
  }
  .search input {
    width: 100%;
    padding-left: 30px;
  }
  .list {
    border: 1px solid var(--border);
    border-radius: 9px;
    padding: 6px;
    background: var(--bg-sunken);
    user-select: none;
    -webkit-user-select: none;
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    padding: 0 8px;
    border-radius: 6px;
    font-weight: 600;
  }
  .group-head:not(.static):hover {
    background: var(--bg-hover);
  }
  .group-head:focus-visible,
  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .group-head :global(.folder) {
    flex: none;
    color: var(--fg-muted);
  }
  .gname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    margin-right: auto;
    color: var(--fg-muted);
    font-weight: 400;
    font-size: 12px;
  }
  .rename {
    width: 260px;
    height: 26px;
  }
  .members {
    padding-left: 22px;
  }
  .members.flat {
    padding-left: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    padding: 0 8px;
    border-radius: 6px;
  }
  .row:hover {
    background: var(--bg-hover);
  }
  .dot {
    width: 9px;
    height: 9px;
    flex: none;
    border-radius: 50%;
  }
  .dot.no-color {
    box-shadow: inset 0 0 0 1px var(--fg-muted);
    opacity: 0.6;
  }
  .name {
    flex: none;
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .star {
    color: #e0af68;
    font-size: 11px;
  }
  .addr {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .via {
    margin-left: 6px;
    opacity: 0.8;
  }
  mark {
    background: none;
    color: var(--accent);
    font-weight: 600;
  }
  .actions {
    display: flex;
    gap: 2px;
    opacity: 0;
  }
  .row:hover .actions,
  .row:focus-within .actions,
  .group-head:hover .actions,
  .group-head:focus-within .actions {
    opacity: 1;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 26px;
    height: 24px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--fg-muted);
  }
  .icon:hover {
    background: var(--bg-active);
    color: var(--fg);
  }
  .icon:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .badge {
    padding: 1px 6px;
    border-radius: 4px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.03em;
    color: var(--accent);
    background: rgba(var(--accent-rgb), 0.15);
  }
  .none {
    margin: 0;
    padding: 8px 10px;
    color: var(--fg-muted);
  }
  .empty {
    padding: 28px;
    text-align: center;
    color: var(--fg-muted);
    line-height: 1.5;
  }
  .empty p {
    margin: 0 0 8px;
  }
  .empty strong {
    color: var(--fg);
  }
  .empty .btn {
    margin-top: 8px;
  }
  .error {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin-bottom: 12px;
    padding: 8px 10px;
    border-radius: 7px;
    border-left: 3px solid var(--danger);
    background: var(--bg-elevated);
    line-height: 1.4;
  }
  .error span {
    flex: 1;
  }
</style>
