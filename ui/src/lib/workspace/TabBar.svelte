<script lang="ts">
  import { shortcuts } from '../shortcuts.svelte';
  import { updates } from '../updates.svelte';
  import { sync } from '../sync/sync.svelte';
  import CloudAlert from '@lucide/svelte/icons/cloud-alert';
  import CircleArrowDown from '@lucide/svelte/icons/circle-arrow-down';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Plus from '@lucide/svelte/icons/plus';
  import Server from '@lucide/svelte/icons/server';
  import Settings from '@lucide/svelte/icons/settings';
  import X from '@lucide/svelte/icons/x';
  import { tick } from 'svelte';
  import { closeTab, connectionsMenu, tabContextMenu, tabGroupMenu } from './commands';
  import { workspace, type Tab } from './workspace.svelte';
  import { settings } from '../settings.svelte';
  import { profiles } from '../profiles/profiles.svelte';
  import { groupColor, segments } from './tabGroups';
  import { isMac } from '../platform';
  import WindowControls from './WindowControls.svelte';

  let barEl: HTMLElement | undefined = $state();
  let renamingId = $state<string | null>(null);
  let renameValue = $state('');
  let draggingId = $state<string | null>(null);

  const vertical = $derived(settings.current.behavior.tab_position === 'left');
  const segs = $derived(segments(workspace.tabs, (t) => workspace.tabGroupId(t)));

  // Width of the vertical bar while resizing (saved when the drag ends).
  let liveWidth = $state<number | null>(null);
  const sideWidth = $derived(liveWidth ?? settings.current.behavior.side_tab_width);

  async function startRename(tabId: string) {
    const tab = workspace.tabs.find((t) => t.id === tabId);
    if (!tab) return;
    renameValue = tab.customTitle ?? workspace.tabTitle(tab);
    renamingId = tabId;
    await tick();
    const input = barEl?.querySelector<HTMLInputElement>('input.rename');
    input?.focus();
    input?.select();
  }

  function commitRename() {
    if (renamingId) workspace.renameTab(renamingId, renameValue);
    renamingId = null;
    workspace.refocus();
  }

  /** Click selects; dragging more than a few px reorders, browser-tab style. Works along
   *  either axis; tabs hidden in a collapsed group are skipped. */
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
    const pos = (ev: PointerEvent) => (vertical ? ev.clientY : ev.clientX);
    const start = pos(e);
    let dragging = false;

    const move = (ev: PointerEvent) => {
      if (!dragging && Math.abs(pos(ev) - start) < 5) return;
      dragging = true;
      draggingId = tabId;
      const from = workspace.tabs.findIndex((t) => t.id === tabId);
      const tabEls = [...(barEl?.querySelectorAll<HTMLElement>('[data-tab-id]') ?? [])];
      const over = tabEls.find((t) => {
        const r = t.getBoundingClientRect();
        return vertical ? ev.clientY < r.top + r.height / 2 : ev.clientX < r.left + r.width / 2;
      });
      let to = over ? workspace.tabs.findIndex((t) => t.id === over.dataset.tabId) : workspace.tabs.length - 1;
      if (to > from && over) to -= 1;
      workspace.moveTab(from, to);
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      draggingId = null;
      workspace.regroup();
      workspace.refocus();
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  }

  function startResize(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = sideWidth;
    const move = (ev: PointerEvent) => (liveWidth = Math.round(Math.min(480, Math.max(160, startW + ev.clientX - startX))));
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      el.removeEventListener('pointercancel', up);
      if (liveWidth !== null) {
        const w = liveWidth;
        settings.update((x) => (x.behavior.side_tab_width = w));
      }
      liveWidth = null;
      workspace.refocus();
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);
  }

  function indexLabel(i: number): string | null {
    if (i < 8) return String(i + 1);
    return i === workspace.tabs.length - 1 ? '9' : null;
  }
</script>

{#snippet tabEl(tab: Tab, i: number)}
  {@const active = tab.id === workspace.activeTabId}
  {@const label = indexLabel(i)}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="tab"
    class:active
    class:dragging={draggingId === tab.id}
    data-tab-id={tab.id}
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
      {:else if label}<span class="index">{label}</span>{/if}
      <span class="title">{workspace.tabTitle(tab)}</span>
    {/if}
    <button class="close" title="Close tab {shortcuts.label('close-tab')}" aria-label="Close tab" onclick={() => closeTab(tab.id)}>
      <X size={12} strokeWidth={2} aria-hidden="true" />
    </button>
  </div>
{/snippet}

{#snippet groupHead(groupId: string, count: number)}
  {@const collapsed = workspace.isCollapsed(groupId)}
  {@const name = profiles.group(groupId)?.name ?? 'Group'}
  <button
    class="chip"
    class:collapsed
    aria-expanded={!collapsed}
    title="{name} · {count} {count === 1 ? 'tab' : 'tabs'} — click to {collapsed ? 'expand' : 'collapse'}"
    onclick={() => workspace.toggleGroup(groupId)}
    oncontextmenu={(e) => {
      e.preventDefault();
      void tabGroupMenu(groupId);
    }}
  >
    {#if vertical}
      <ChevronRight size={13} strokeWidth={2} class="chevron" aria-hidden="true" />
      <span class="dot" aria-hidden="true"></span>
    {/if}
    <span class="gname">{name}</span>
    {#if vertical || collapsed}<span class="count">{count}</span>{/if}
  </button>
{/snippet}

{#snippet segmentList()}
  {#each segs as seg (seg.kind === 'tab' ? seg.tab.id : `g:${seg.groupId}`)}
    {#if seg.kind === 'tab'}
      {@render tabEl(seg.tab, seg.index)}
    {:else}
      {@const collapsed = workspace.isCollapsed(seg.groupId)}
      <div class="group" class:collapsed style="--group-color:{groupColor(seg.groupId)}">
        {@render groupHead(seg.groupId, seg.tabs.length)}
        {#if !collapsed}
          <div class="members">
            {#each seg.tabs as t (t.tab.id)}{@render tabEl(t.tab, t.index)}{/each}
          </div>
        {/if}
      </div>
    {/if}
  {/each}
{/snippet}

{#snippet pills()}
  {#if sync.attention}
    <button class="pill alert" title={sync.status.error ?? ''} onclick={() => workspace.openSettings('sync')}>
      <CloudAlert size={14} aria-hidden="true" />
      <span>{sync.status.phase === 'error' ? "Couldn't sync" : 'Sync needs attention'}</span>
    </button>
  {/if}
  {#if updates.status === 'available' || updates.status === 'ready'}
    <button class="pill" onclick={() => workspace.openSettings('about')}>
      <CircleArrowDown size={14} aria-hidden="true" />
      <span>{updates.status === 'ready' ? 'Restart to update' : `Update ${updates.version}`}</span>
    </button>
  {/if}
{/snippet}

{#snippet tools()}
  <button class="tool" title="Connections" aria-label="Connections" onclick={() => void connectionsMenu()}>
    <Server size={16} strokeWidth={1.7} aria-hidden="true" />
  </button>
  <button class="tool" title="Settings {shortcuts.label('settings')}" aria-label="Settings" onclick={() => workspace.openSettings()}>
    <Settings size={16} strokeWidth={1.7} aria-hidden="true" />
  </button>
{/snippet}

{#if vertical}
  <aside class="side" style="width:{sideWidth}px" aria-label="Tabs">
    <!-- Room for the macOS window buttons (Windows: lines up with the title strip); drags the
         window. -->
    <div class="side-top" class:mac={isMac} data-tauri-drag-region></div>
    <div class="side-tabs" bind:this={barEl}>
      {@render segmentList()}
      <button
        class="new-row"
        title="New tab {shortcuts.label('new-tab')}"
        onclick={() => workspace.newTab({ inheritCwd: settings.current.behavior.inherit_cwd })}
      >
        <Plus size={14} strokeWidth={2} aria-hidden="true" />
        <span>New Tab</span>
      </button>
      <div class="side-fill" data-tauri-drag-region></div>
    </div>
    <div class="side-foot">
      {@render pills()}
      <span class="spacer"></span>
      {@render tools()}
    </div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="resize" class:active={liveWidth !== null} title="Drag to resize" onpointerdown={startResize}></div>
  </aside>
{:else}
  <div class="bar" class:mac={isMac} data-tauri-drag-region>
    <div class="tabs" data-tauri-drag-region bind:this={barEl}>
      {@render segmentList()}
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
    {@render pills()}
    {@render tools()}
    {#if !isMac}<WindowControls />{/if}
  </div>
{/if}

<style>
  button {
    display: grid;
    place-items: center;
    border: 0;
    background: none;
    color: inherit;
    border-radius: 4px;
    cursor: default;
    font: inherit;
  }

  /* ---- pills (update, sync) */
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    margin-right: 6px;
    padding: 0 10px 0 8px;
    border-radius: 12px;
    background: rgba(var(--accent-rgb), 0.2);
    color: var(--accent);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    min-width: 0;
  }
  .pill span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pill:hover {
    background: rgba(var(--accent-rgb), 0.3);
  }
  .pill.alert {
    background: rgba(var(--danger-rgb), 0.16);
    color: var(--danger);
  }
  .pill.alert:hover {
    background: rgba(var(--danger-rgb), 0.26);
  }

  .tool {
    width: 30px;
    margin: 6px 2px;
    color: var(--fg-muted);
  }
  .tool:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .spacer {
    flex: 1;
  }

  /* ---- a tab (both layouts) */
  .tab {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--fg-muted);
    cursor: default;
  }
  .tab:hover {
    background: var(--bg-hover);
  }
  .tab.dragging {
    opacity: 0.85;
    z-index: 1;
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
    height: auto;
    font: inherit;
    color: var(--fg);
    background: var(--bg-elevated);
    border: 1px solid var(--accent);
    border-radius: 4px;
    padding: 1px 4px;
    outline: none;
  }
  .close {
    flex: none;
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
  .tab :global(.page-icon) {
    flex: none;
    opacity: 0.7;
  }

  /* ---- group chip / header (both layouts) */
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--fg);
    font-weight: 600;
  }
  .gname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    flex: none;
    font-size: 11px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  /* ---- top bar */
  .bar {
    display: flex;
    align-items: stretch;
    height: 38px;
    padding-left: 6px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
    user-select: none;
    -webkit-user-select: none;
    box-sizing: border-box;
  }
  /* Room for the macOS traffic-light buttons (overlay title bar). */
  .bar.mac {
    padding-left: 78px;
  }
  .bar.mac .tool:last-child {
    margin-right: 8px;
  }
  .tabs {
    display: flex;
    min-width: 0;
    flex: 0 1 auto;
    gap: 1px;
    padding-top: 5px;
  }
  .bar .tab {
    flex: 1 1 180px;
    min-width: 72px;
    max-width: 220px;
    padding: 0 6px 0 10px;
    border-radius: 7px 7px 0 0;
  }
  .bar .tab.active {
    background: var(--bg);
    color: var(--fg);
  }
  .bar .tab::after {
    content: '';
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: 0;
    height: 2px;
    border-radius: 2px;
    background: var(--tab-color, transparent);
  }
  .bar .group {
    position: relative;
    display: flex;
    align-items: stretch;
    gap: 1px;
    min-width: 0;
    flex: 0 1 auto;
  }
  .bar .group .members {
    display: flex;
    gap: 1px;
    min-width: 0;
    flex: 1 1 auto;
  }
  /* The group's color runs under its tabs, from the chip on. */
  .bar .group:not(.collapsed)::after {
    content: '';
    position: absolute;
    left: 6px;
    right: 2px;
    bottom: 0;
    height: 2px;
    border-radius: 2px;
    background: var(--group-color);
    pointer-events: none;
  }
  .bar .chip {
    align-self: center;
    max-width: 140px;
    height: 20px;
    margin: 0 4px 0 6px;
    padding: 0 8px;
    border-radius: 10px;
    background: var(--group-color);
    color: var(--bg);
    font-size: 11.5px;
  }
  .bar .chip:hover {
    filter: brightness(1.08);
  }
  .bar .chip .count {
    padding: 0 5px;
    border-radius: 8px;
    background: rgba(0, 0, 0, 0.18);
  }
  .bar .group.collapsed .chip {
    margin-right: 6px;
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

  /* ---- vertical bar */
  .side {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: none;
    min-height: 0;
    background: var(--bg-chrome);
    border-right: 1px solid var(--border);
    user-select: none;
    -webkit-user-select: none;
    box-sizing: border-box;
  }
  .side-top {
    flex: none;
    height: 32px;
  }
  .side-top.mac {
    height: 38px;
  }
  .side-tabs {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 6px 6px;
    gap: 1px;
  }
  .side-fill {
    flex: 1;
    min-height: 12px;
  }
  .side .tab {
    flex: none;
    height: 30px;
    padding: 0 4px 0 10px;
    border-radius: 6px;
  }
  .side .tab.active {
    background: var(--bg-active);
    color: var(--fg);
  }
  /* Tab color: a bar on the left edge. */
  .side .tab::after {
    content: '';
    position: absolute;
    left: 2px;
    top: 8px;
    bottom: 8px;
    width: 3px;
    border-radius: 2px;
    background: var(--tab-color, transparent);
  }
  .side .group {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .side .chip {
    height: 28px;
    padding: 0 8px 0 4px;
    border-radius: 6px;
    font-size: 12px;
    justify-content: flex-start;
  }
  .side .chip:hover {
    background: var(--bg-hover);
  }
  .side .chip :global(.chevron) {
    flex: none;
    color: var(--fg-muted);
    transform: rotate(90deg);
    transition: transform 0.12s;
  }
  .side .chip.collapsed :global(.chevron) {
    transform: none;
  }
  .side .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--group-color);
  }
  .side .chip .gname {
    flex: 1;
    text-align: left;
  }
  .side .chip .count {
    color: var(--fg-muted);
  }
  .side .members {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-left: 13px;
    padding-left: 6px;
    border-left: 2px solid var(--group-color);
  }
  .new-row {
    display: flex;
    justify-content: flex-start;
    gap: 8px;
    height: 30px;
    margin-top: 4px;
    padding: 0 10px;
    border-radius: 6px;
    color: var(--fg-muted);
  }
  .new-row:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .side-foot {
    display: flex;
    align-items: center;
    flex: none;
    min-width: 0;
    padding: 0 6px;
    border-top: 1px solid var(--border);
  }
  .resize {
    position: absolute;
    top: 0;
    right: -3px;
    bottom: 0;
    width: 6px;
    cursor: col-resize;
    z-index: 2;
  }
  .resize:hover,
  .resize.active {
    background: rgba(var(--accent-rgb), 0.35);
  }
</style>
