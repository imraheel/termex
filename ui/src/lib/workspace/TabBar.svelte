<script lang="ts">
  import { shortcuts } from '../shortcuts.svelte';
  import { updates } from '../updates.svelte';
  import { sync } from '../sync/sync.svelte';
  import CloudAlert from '@lucide/svelte/icons/cloud-alert';
  import CircleArrowDown from '@lucide/svelte/icons/circle-arrow-down';
  import Plus from '@lucide/svelte/icons/plus';
  import Server from '@lucide/svelte/icons/server';
  import Settings from '@lucide/svelte/icons/settings';
  import X from '@lucide/svelte/icons/x';
  import { tick } from 'svelte';
  import { closeTab, connectionsMenu, tabContextMenu } from './commands';
  import { workspace } from './workspace.svelte';
  import { settings } from '../settings.svelte';

  let barEl: HTMLDivElement;
  let renamingId = $state<string | null>(null);
  let renameValue = $state('');
  let draggingId = $state<string | null>(null);

  async function startRename(tabId: string) {
    const tab = workspace.tabs.find((t) => t.id === tabId);
    if (!tab) return;
    renameValue = tab.customTitle ?? workspace.tabTitle(tab);
    renamingId = tabId;
    await tick();
    const input = barEl.querySelector<HTMLInputElement>('input.rename');
    input?.focus();
    input?.select();
  }

  function commitRename() {
    if (renamingId) workspace.renameTab(renamingId, renameValue);
    renamingId = null;
    workspace.refocus();
  }

  /** Click selects; dragging more than a few px reorders, browser-tab style. */
  function onPointerDown(e: PointerEvent, tabId: string) {
    if (e.button === 1) {
      e.preventDefault();
      void closeTab(tabId);
      return;
    }
    if (e.button !== 0 || renamingId === tabId) return;
    if ((e.target as HTMLElement).closest('.close')) return;
    workspace.activeTabId = tabId;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    let dragging = false;

    const move = (ev: PointerEvent) => {
      if (!dragging && Math.abs(ev.clientX - startX) < 5) return;
      dragging = true;
      draggingId = tabId;
      const from = workspace.tabs.findIndex((t) => t.id === tabId);
      const tabEls = [...barEl.querySelectorAll<HTMLElement>('.tab')];
      let to = tabEls.findIndex((t) => {
        const r = t.getBoundingClientRect();
        return ev.clientX < r.left + r.width / 2;
      });
      if (to === -1) to = tabEls.length - 1;
      else if (to > from) to -= 1;
      workspace.moveTab(from, to);
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      draggingId = null;
      workspace.refocus();
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  }
</script>

<div class="bar" data-tauri-drag-region bind:this={barEl}>
  <div class="tabs" data-tauri-drag-region>
    {#each workspace.tabs as tab, i (tab.id)}
      {@const active = tab.id === workspace.activeTabId}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="tab"
        class:active
        class:dragging={draggingId === tab.id}
        title={workspace.tabTitle(tab)}
        style={tab.color ? `--tab-color:${tab.color}` : ''}
        onpointerdown={(e) => onPointerDown(e, tab.id)}
        ondblclick={() => startRename(tab.id)}
        oncontextmenu={(e) => {
          e.preventDefault();
          void tabContextMenu(tab.id, () => startRename(tab.id));
        }}
      >
        {#if renamingId === tab.id}
          <input
            class="rename"
            bind:value={renameValue}
            onkeydown={(e) => {
              if (e.key === 'Enter') commitRename();
              if (e.key === 'Escape') {
                renamingId = null;
                workspace.refocus();
              }
              e.stopPropagation();
            }}
            onblur={commitRename}
          />
        {:else}
          {#if tab.page === 'settings'}<Settings size={13} class="page-icon" aria-hidden="true" />
          {:else if i < 8}<span class="index">{i + 1}</span>
          {:else if i === workspace.tabs.length - 1}<span class="index">9</span>{/if}
          <span class="title">{workspace.tabTitle(tab)}</span>
        {/if}
        <button class="close" title="Close tab {shortcuts.label('close-tab')}" aria-label="Close tab" onclick={() => closeTab(tab.id)}>
          <X size={12} strokeWidth={2} aria-hidden="true" />
        </button>
      </div>
    {/each}
  </div>
  <button
    class="new"
    title="New tab {shortcuts.label('new-tab')}"
    aria-label="New tab"
    onclick={() => workspace.newTab({ inheritCwd: settings.current.behavior.inherit_cwd })}
  >
    <Plus size={15} strokeWidth={2} aria-hidden="true" />
  </button>
  <div class="spacer" data-tauri-drag-region></div>
  {#if sync.attention}
    <button class="update alert" title={sync.status.error ?? ''} onclick={() => workspace.openSettings('sync')}>
      <CloudAlert size={14} aria-hidden="true" />
      {sync.status.phase === 'error' ? "Couldn't sync" : 'Sync needs attention'}
    </button>
  {/if}
  {#if updates.status === 'available' || updates.status === 'ready'}
    <button class="update" onclick={() => workspace.openSettings('about')}>
      <CircleArrowDown size={14} aria-hidden="true" />
      {updates.status === 'ready' ? 'Restart to update' : `Update ${updates.version}`}
    </button>
  {/if}
  <button class="tool" title="Connections" aria-label="Connections" onclick={() => void connectionsMenu()}>
    <Server size={16} strokeWidth={1.7} aria-hidden="true" />
  </button>
  <button class="tool" title="Settings {shortcuts.label('settings')}" aria-label="Settings" onclick={() => workspace.openSettings()}>
    <Settings size={16} strokeWidth={1.7} aria-hidden="true" />
  </button>
</div>

<style>
  .update {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    margin-right: 6px;
    padding: 0 10px 0 8px;
    border: none;
    border-radius: 12px;
    background: rgba(var(--accent-rgb), 0.2);
    color: var(--accent);
    font: inherit;
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }
  .update:hover {
    background: rgba(var(--accent-rgb), 0.3);
  }
  .update.alert {
    background: rgba(var(--danger-rgb), 0.16);
    color: var(--danger);
  }
  .update.alert:hover {
    background: rgba(var(--danger-rgb), 0.26);
  }
  .bar {
    display: flex;
    align-items: stretch;
    height: 38px;
    /* Room for the macOS traffic-light buttons (overlay title bar). */
    padding-left: 78px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
    user-select: none;
    -webkit-user-select: none;
    box-sizing: border-box;
  }
  .tabs {
    display: flex;
    min-width: 0;
    flex: 0 1 auto;
    gap: 1px;
    padding-top: 5px;
  }
  .tab {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 180px;
    min-width: 72px;
    max-width: 220px;
    padding: 0 6px 0 10px;
    border-radius: 7px 7px 0 0;
    color: var(--fg-muted);
    cursor: default;
  }
  .tab:hover {
    background: var(--bg-hover);
  }
  .tab.active {
    background: var(--bg);
    color: var(--fg);
  }
  .tab.dragging {
    opacity: 0.85;
    z-index: 1;
  }
  .tab::after {
    content: '';
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: 0;
    height: 2px;
    border-radius: 2px;
    background: var(--tab-color, transparent);
  }
  .index {
    font-size: 10px;
    opacity: 0.5;
    font-variant-numeric: tabular-nums;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rename {
    flex: 1;
    min-width: 0;
    font: inherit;
    color: var(--fg);
    background: var(--bg-elevated);
    border: 1px solid var(--accent);
    border-radius: 4px;
    padding: 1px 4px;
    outline: none;
  }
  button {
    display: grid;
    place-items: center;
    border: 0;
    background: none;
    color: inherit;
    border-radius: 4px;
    cursor: default;
  }
  .close {
    width: 18px;
    height: 18px;
    opacity: 0;
    justify-content: center;
  }
  .tab:hover .close,
  .tab.active .close {
    opacity: 0.6;
  }
  .close:hover {
    opacity: 1 !important;
    background: var(--bg-active);
  }
  .new {
    width: 28px;
    margin: 7px 4px 3px;
    color: var(--fg-muted);
  }
  .new:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .spacer {
    flex: 1;
  }
  .tool {
    width: 30px;
    margin: 6px 2px;
    color: var(--fg-muted);
  }
  .tool:last-child {
    margin-right: 8px;
  }
  .tool:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .tab :global(.page-icon) {
    flex: none;
    opacity: 0.7;
  }
</style>
