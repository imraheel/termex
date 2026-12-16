<script lang="ts">
  // Header of an SSH pane: where it's connected, and buttons to reconnect and browse files.
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import type { SshTarget } from '../ipc';
  import { profiles } from '../profiles/profiles.svelte';
  import { sftp } from '../sftp/sftp.svelte';
  import { shortcuts } from '../shortcuts.svelte';
  import { registry } from '../terminal/registry';
  import { workspace } from './workspace.svelte';

  let { paneId, target, profileId }: { paneId: string; target: SshTarget; profileId: string | null } = $props();

  const status = $derived(workspace.paneStatus[paneId] ?? 'connecting');
  const host = $derived(target.host.includes(':') ? `[${target.host}]` : target.host);
  const address = $derived(`${host}:${target.port || 22}`);
  const profileName = $derived(profiles.byId(profileId)?.name ?? null);
  const statusText = $derived(
    status === 'connected' ? 'Connected' : status === 'connecting' ? 'Connecting…' : 'Disconnected',
  );
  const sftpOpen = $derived(sftp.isOpen(paneId));

  function reconnect() {
    registry.get(paneId)?.reconnect();
    workspace.focusPane(paneId);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="pane-header" onpointerdown={() => workspace.focusPane(paneId)}>
  <span class="status {status}" title={statusText} aria-label={statusText}></span>
  <span class="where" title="{profileName ? `${profileName} — ` : ''}{target.user ? `${target.user}@` : ''}{address}">
    {#if target.user}<span class="user">{target.user}</span><span class="at">@</span>{/if}<span class="host">{address}</span>
  </span>
  <span class="spacer"></span>
  <button
    class="hbtn"
    title="Reconnect {shortcuts.label('reconnect')}"
    aria-label="Reconnect"
    disabled={status === 'connecting'}
    onclick={reconnect}
  >
    <RotateCw size={13} strokeWidth={1.9} aria-hidden="true" class={status === 'connecting' ? 'spin' : ''} />
  </button>
  <button
    class="hbtn"
    class:on={sftpOpen}
    aria-pressed={sftpOpen}
    title="{sftpOpen ? 'Close SFTP' : 'Browse files (SFTP)'} {shortcuts.label('sftp')}"
    aria-label="SFTP"
    onclick={() => void sftp.toggle(paneId)}
  >
    <FolderOpen size={13} strokeWidth={1.9} aria-hidden="true" />
    <span>SFTP</span>
  </button>
</div>

<style>
  .pane-header {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
    height: 28px;
    padding: 0 6px 0 10px;
    background: var(--bg);
    font-size: 12px;
    color: var(--fg-muted);
    user-select: none;
    -webkit-user-select: none;
    box-sizing: border-box;
    min-width: 0;
  }
  .status {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--fg-muted);
  }
  .status.connected {
    background: var(--good);
  }
  .status.connecting {
    background: var(--accent);
  }
  .status.disconnected {
    background: var(--danger);
  }
  .where {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .user {
    color: var(--fg);
    font-weight: 600;
  }
  .at {
    opacity: 0.6;
  }
  .host {
    color: var(--fg);
  }
  .spacer {
    flex: 1;
  }
  .hbtn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    height: 22px;
    min-width: 24px;
    justify-content: center;
    padding: 0 6px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--fg-muted);
    font: inherit;
    font-size: 11.5px;
    cursor: default;
  }
  .hbtn:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .hbtn:active:not(:disabled) {
    background: var(--bg-pressed);
  }
  .hbtn:disabled {
    opacity: 0.6;
  }
  .hbtn.on {
    background: rgba(var(--accent-rgb), 0.18);
    color: var(--accent);
  }
  .hbtn.on:hover {
    background: rgba(var(--accent-rgb), 0.28);
    color: var(--accent);
  }
  .hbtn :global(.spin) {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
