<script lang="ts">
  import { FILE_MANAGER } from '../platform';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleArrowDown from '@lucide/svelte/icons/circle-arrow-down';
  import * as ipc from '../ipc';
  import { formatSize } from '../sftp/format';
  import { settings } from '../settings.svelte';
  import { updates } from '../updates.svelte';

  const info = $derived(updates.info);

  function when(d: Date | null): string {
    return d ? d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' }) : '';
  }
</script>

<div class="hero">
  <img src="/icon.png" alt="" width="72" height="72" />
  <div>
    <h2>Termex</h2>
    <p class="version">Version {info?.version ?? '…'}</p>
    <p class="muted">A fast SSH client and terminal, in Rust.</p>
  </div>
</div>

<h3>Updates</h3>
<div class="update">
  {#if updates.status === 'unconfigured'}
    <p class="muted">This build doesn't check for updates (development build). Release builds look for new versions on GitHub.</p>
  {:else}
    <div class="row">
      <div class="state">
        {#if updates.status === 'checking'}
          Checking for updates…
        {:else if updates.status === 'none'}
          <CircleCheck size={15} class="ok" aria-hidden="true" /> Termex is up to date.
          <span class="muted">Checked at {when(updates.lastChecked)}.</span>
        {:else if updates.status === 'available'}
          <CircleArrowDown size={15} class="new" aria-hidden="true" /> Version {updates.version} is available.
        {:else if updates.status === 'downloading'}
          Downloading {updates.version}…
          {#if updates.progress}
            <span class="muted">
              {formatSize(updates.progress.done)}{updates.progress.total ? ` of ${formatSize(updates.progress.total)}` : ''}
            </span>
          {/if}
        {:else if updates.status === 'ready'}
          <CircleCheck size={15} class="ok" aria-hidden="true" /> Version {updates.version} is installed. Restart to use it.
        {:else if updates.status === 'error'}
          <span class="error">{updates.error}</span>
        {:else}
          <span class="muted">Not checked yet.</span>
        {/if}
      </div>
      {#if updates.status === 'available'}
        <button class="btn primary" onclick={() => void updates.install()}>Download and Install</button>
      {:else if updates.status === 'ready'}
        <button class="btn primary" onclick={() => updates.restart()}>Restart Now</button>
      {:else}
        <button class="btn" disabled={updates.status === 'checking' || updates.status === 'downloading'} onclick={() => void updates.check()}>
          Check for Updates
        </button>
      {/if}
    </div>
    {#if updates.status === 'downloading' && updates.progress?.total}
      <div class="bar"><div style="width: {(updates.progress.done / updates.progress.total) * 100}%"></div></div>
    {/if}
    {#if updates.notes && (updates.status === 'available' || updates.status === 'downloading' || updates.status === 'ready')}
      <pre class="notes">{updates.notes}</pre>
    {/if}
    <label class="line">
      <div class="label"><span>Check automatically</span><small>At startup and once a day. Updates install only when you say so.</small></div>
      <input
        type="checkbox"
        checked={settings.current.updates.auto_check}
        onchange={(e) => settings.update((x) => (x.updates.auto_check = (e.currentTarget as HTMLInputElement).checked))}
      />
    </label>
  {/if}
</div>

<h3>Your data</h3>
<div class="line">
  <div class="label">
    <span>Settings, profiles and vault</span>
    <small class="path">{info?.config_dir ?? ''}</small>
  </div>
  <button class="btn" disabled={!info?.config_dir} onclick={() => info?.config_dir && void ipc.revealPath(info.config_dir)}>
    Show in {FILE_MANAGER}
  </button>
</div>

<style>
  .hero {
    display: flex;
    align-items: center;
    gap: 18px;
    margin-bottom: 8px;
  }
  .hero h2 {
    margin: 0 0 2px;
  }
  .version {
    margin: 0 0 4px;
    font-variant-numeric: tabular-nums;
  }
  .muted {
    color: var(--fg-muted);
    margin: 0;
    font-size: 12.5px;
  }
  h3 {
    margin: 26px 0 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
  }
  .state {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .state :global(.ok) {
    color: var(--good);
  }
  .state :global(.new) {
    color: var(--accent);
  }
  .error {
    color: var(--danger);
  }
  .bar {
    height: 4px;
    border-radius: 2px;
    background: var(--bg-active);
    overflow: hidden;
    margin: 4px 0 8px;
  }
  .bar div {
    height: 100%;
    background: var(--accent);
  }
  .notes {
    white-space: pre-wrap;
    font: inherit;
    font-size: 12.5px;
    color: var(--fg-muted);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 12px;
    max-height: 200px;
    overflow: auto;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 48px;
    padding: 8px 0;
    border-bottom: 1px solid rgba(var(--border-rgb), 0.6);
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
  .path {
    font-family: Menlo, Consolas, monospace;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
