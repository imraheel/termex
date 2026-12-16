<script lang="ts">
  import { FILE_MANAGER } from '../platform';
  import Search from '@lucide/svelte/icons/search';
  import X from '@lucide/svelte/icons/x';
  import * as ipc from '../ipc';
  import { formatSize } from './format';
  import { sftp, type TransferView } from './sftp.svelte';

  let { transfers, onClear }: { transfers: TransferView[]; onClear: () => void } = $props();

  const running = $derived(transfers.filter((t) => t.state === 'running').length);

  function progress(t: TransferView): number {
    if (t.state === 'done') return 1;
    return t.total > 0 ? Math.min(1, t.done / t.total) : 0;
  }

  function status(t: TransferView): string {
    switch (t.state) {
      case 'running': {
        if (t.cancelling) return 'Cancelling…';
        if (t.total === 0) return 'Preparing…';
        const left = t.rate && t.rate > 0 ? ` · ${eta((t.total - t.done) / t.rate)} left` : '';
        const speed = t.rate ? ` · ${formatSize(t.rate)}/s` : '';
        return `${formatSize(t.done)} of ${formatSize(t.total)}${speed}${left}`;
      }
      case 'done':
        return formatSize(t.total);
      case 'cancelled':
        return 'Cancelled';
      case 'failed':
        return t.error ?? 'Failed';
    }
  }

  function eta(seconds: number): string {
    if (!isFinite(seconds)) return '';
    if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
    if (seconds < 3600) return `${Math.round(seconds / 60)} min`;
    return `${(seconds / 3600).toFixed(1)} h`;
  }
</script>

<div class="transfers">
  <div class="head">
    <span>{running ? `${running} transfer${running === 1 ? '' : 's'} running` : 'Transfers'}</span>
    {#if transfers.length > running}
      <button class="link" onclick={onClear}>Clear finished</button>
    {/if}
  </div>
  <div class="items">
    {#each transfers as t (t.id)}
      <div class="item {t.state}">
        <span class="dir" title={t.direction === 'upload' ? 'Upload' : 'Download'}>{t.direction === 'upload' ? '↑' : '↓'}</span>
        <div class="main">
          <div class="line">
            <span class="name" title={t.dest}>{t.name}</span>
            {#if t.state === 'running' && t.current && t.current !== t.name}
              <span class="current">{t.current}</span>
            {/if}
          </div>
          <div class="bar"><div style="width: {progress(t) * 100}%"></div></div>
          <div class="status" title={t.error ?? undefined}>{status(t)}</div>
        </div>
        {#if t.state === 'running'}
          <button class="act" title="Cancel" disabled={t.cancelling} onclick={() => sftp.cancel(t.id)}>
            <X size={13} strokeWidth={2} aria-hidden="true" />
          </button>
        {:else if t.state === 'done' && t.direction === 'download'}
          <button class="act" title="Show in {FILE_MANAGER}" onclick={() => void ipc.revealPath(t.dest)}>
            <Search size={13} strokeWidth={2} aria-hidden="true" />
          </button>
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .transfers {
    border-top: 1px solid var(--border);
    flex-shrink: 0;
    max-height: 40%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 5px 12px 3px;
    color: var(--fg-muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    text-transform: none;
    letter-spacing: 0;
    font-size: 11.5px;
  }
  .items {
    overflow-y: auto;
    padding-bottom: 4px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 8px 4px 12px;
  }
  .dir {
    color: var(--fg-muted);
    width: 12px;
    text-align: center;
  }
  .main {
    flex: 1;
    min-width: 0;
  }
  .line {
    display: flex;
    gap: 8px;
    min-width: 0;
  }
  .name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex-shrink: 0;
    max-width: 60%;
  }
  .current {
    color: var(--fg-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    direction: rtl;
    text-align: left;
  }
  .bar {
    height: 3px;
    margin: 4px 0 3px;
    border-radius: 2px;
    background: var(--bg-active);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--accent);
    transition: width 0.2s linear;
  }
  .done .bar div {
    background: var(--good);
  }
  .failed .bar div,
  .cancelled .bar div {
    background: var(--fg-muted);
  }
  .status {
    color: var(--fg-muted);
    font-size: 11.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-variant-numeric: tabular-nums;
  }
  .failed .status {
    color: var(--danger);
  }
  .act {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    background: none;
    border: none;
    border-radius: 5px;
    color: var(--fg-muted);
  }
  .act:disabled {
    opacity: 0.4;
  }
  .act:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg);
  }
</style>
