<script lang="ts">
  import { shortcuts } from '../shortcuts.svelte';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import SettingsPage from '../settings/SettingsPage.svelte';
  import SftpPanel from '../sftp/SftpPanel.svelte';
  import { sftp } from '../sftp/sftp.svelte';
  import TerminalPane from '../terminal/TerminalPane.svelte';
  import { computeLayout, panes, type Divider, type Rect } from './layout';
  import { workspace, type Tab } from './workspace.svelte';
  import { paneContextMenu } from './commands';

  let { tab, active }: { tab: Tab; active: boolean } = $props();

  let el: HTMLDivElement;
  const MIN_PANE_PX = 60;
  const FULL: Rect = { x: 0, y: 0, w: 1, h: 1 };

  const layout = $derived(computeLayout(tab.root));
  const paneList = $derived(panes(tab.root));
  const multi = $derived(paneList.length > 1);

  /** Zoomed pane fills the tab. Others keep their own size while hidden, so programs in them
   *  aren't resized back and forth. */
  function rectOf(paneId: string): Rect {
    if (tab.zoomedPaneId === paneId) return FULL;
    return layout.panes.get(paneId) ?? FULL;
  }

  const pct = (v: number) => `${(v * 100).toFixed(4)}%`;

  function dividerStyle(d: Divider): string {
    const r = d.rect;
    if (d.dir === 'row') {
      return `left: calc(${pct(r.x + r.w * d.ratio)} - 3px); top: ${pct(r.y)}; height: ${pct(r.h)};`;
    }
    return `top: calc(${pct(r.y + r.h * d.ratio)} - 3px); left: ${pct(r.x)}; width: ${pct(r.w)};`;
  }

  function startDrag(e: PointerEvent, d: Divider) {
    e.preventDefault();
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const box = el.getBoundingClientRect();
    const horizontal = d.dir === 'row';
    const splitPx = horizontal ? d.rect.w * box.width : d.rect.h * box.height;
    const minRatio = Math.min(0.5, MIN_PANE_PX / splitPx);

    const move = (ev: PointerEvent) => {
      const frac = horizontal ? (ev.clientX - box.left) / box.width : (ev.clientY - box.top) / box.height;
      const start = horizontal ? d.rect.x : d.rect.y;
      const size = horizontal ? d.rect.w : d.rect.h;
      const ratio = Math.min(1 - minRatio, Math.max(minRatio, (frac - start) / size));
      workspace.setRatio(tab.id, d.splitId, ratio);
    };
    const up = () => {
      target.removeEventListener('pointermove', move);
      target.removeEventListener('pointerup', up);
      target.removeEventListener('pointercancel', up);
      workspace.refocus();
    };
    target.addEventListener('pointermove', move);
    target.addEventListener('pointerup', up);
    target.addEventListener('pointercancel', up);
  }
</script>

<div class="tabview" class:active bind:this={el}>
  {#if tab.page === 'settings'}
    <SettingsPage />
  {:else}
    {#each paneList as p (p.id)}
      {@const r = rectOf(p.id)}
      {@const hidden = !!tab.zoomedPaneId && tab.zoomedPaneId !== p.id}
      <div
        class="pane"
        class:hidden
        class:dimmed={multi && !tab.zoomedPaneId && p.id !== tab.focusedPaneId}
        style="left:{pct(r.x)};top:{pct(r.y)};width:{pct(r.w)};height:{pct(r.h)};"
      >
        <TerminalPane
          paneId={p.id}
          cwd={p.cwd}
          ssh={p.ssh ?? null}
          profileId={p.profileId ?? null}
          deferConnect={p.deferConnect ?? false}
          visible={active && !hidden}
          geometry="{r.x},{r.y},{r.w},{r.h}"
          focused={p.id === tab.focusedPaneId}
          onFocus={() => workspace.focusPane(p.id)}
          onClose={() => workspace.closePane(p.id)}
          onTitle={(title) => (workspace.paneTitles[p.id] = title)}
          onSession={() => {
            workspace.revision++;
            void workspace.pollInfo();
          }}
          onContextMenu={() => void paneContextMenu(p.id)}
        />
        {#if p.ssh}
          {#if sftp.isOpen(p.id)}
            <SftpPanel paneId={p.id} />
          {:else}
            <button class="sftp-toggle" title="Browse files (SFTP) {shortcuts.label('sftp')}" onclick={() => void sftp.toggle(p.id, true)}>
              <FolderOpen size={13} strokeWidth={1.8} aria-hidden="true" />
              SFTP
            </button>
          {/if}
        {/if}
      </div>
    {/each}
    {#if !tab.zoomedPaneId}
      {#each layout.dividers as d (d.splitId)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="divider {d.dir}" style={dividerStyle(d)} onpointerdown={(e) => startDrag(e, d)}></div>
      {/each}
    {/if}
    {#if tab.zoomedPaneId}
      <div class="zoom-badge">Zoomed{shortcuts.label('zoom-pane') ? ` — ${shortcuts.label('zoom-pane')} to restore` : ''}</div>
    {/if}
  {/if}
</div>

<style>
  .tabview {
    position: absolute;
    inset: 0;
    visibility: hidden;
    pointer-events: none;
  }
  .tabview.active {
    visibility: visible;
    pointer-events: auto;
  }
  .pane {
    position: absolute;
    overflow: hidden;
    transition: opacity 0.12s;
  }
  .pane.hidden {
    visibility: hidden;
  }
  .pane.dimmed {
    opacity: 0.72;
  }
  .divider {
    position: absolute;
    z-index: 2;
  }
  .divider.row {
    width: 6px;
    cursor: col-resize;
  }
  .divider.column {
    height: 6px;
    cursor: row-resize;
  }
  .divider::after {
    content: '';
    position: absolute;
    background: var(--border);
  }
  .divider.row::after {
    left: 2.5px;
    top: 0;
    bottom: 0;
    width: 1px;
  }
  .divider.column::after {
    top: 2.5px;
    left: 0;
    right: 0;
    height: 1px;
  }
  .divider:hover::after {
    background: var(--accent);
  }
  .sftp-toggle {
    position: absolute;
    top: 6px;
    right: 16px;
    z-index: 3;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg-elevated);
    color: var(--fg-muted);
    font: inherit;
    font-size: 11.5px;
    opacity: 0;
    transition: opacity 0.12s;
  }
  .pane:hover .sftp-toggle {
    opacity: 1;
  }
  .sftp-toggle:hover {
    color: var(--fg);
    border-color: var(--border-strong);
  }
  .zoom-badge {
    position: absolute;
    bottom: 8px;
    right: 14px;
    z-index: 3;
    padding: 2px 8px;
    border-radius: 4px;
    background: var(--bg-elevated);
    color: var(--fg-muted);
    font-size: 11px;
    pointer-events: none;
  }
</style>
