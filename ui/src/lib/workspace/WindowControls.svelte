<script lang="ts">
  // Minimize, maximize and close for the frameless window on Windows (macOS draws its own
  // traffic lights over the tab bar).
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount } from 'svelte';
  import { requestQuit } from './commands';

  const win = getCurrentWindow();
  let maximized = $state(false);

  onMount(() => {
    const update = () => void win.isMaximized().then((m) => (maximized = m));
    update();
    const unlisten = win.onResized(update);
    return () => void unlisten.then((f) => f());
  });
</script>

<div class="controls">
  <button title="Minimize" aria-label="Minimize" onclick={() => void win.minimize()}>
    <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5.5h10" /></svg>
  </button>
  <button
    title={maximized ? 'Restore Down' : 'Maximize'}
    aria-label={maximized ? 'Restore Down' : 'Maximize'}
    onclick={() => void win.toggleMaximize()}
  >
    {#if maximized}
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
        <path d="M2.5 2.5V0.5h7v7h-2" /><rect x="0.5" y="2.5" width="7" height="7" />
      </svg>
    {:else}
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" /></svg>
    {/if}
  </button>
  <!-- Closing the window quits, after confirming if programs are running. -->
  <button class="close" title="Close" aria-label="Close" onclick={() => void requestQuit()}>
    <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10" /></svg>
  </button>
</div>

<style>
  .controls {
    display: flex;
    align-self: stretch;
    flex: none;
  }
  button {
    display: grid;
    place-items: center;
    width: 46px;
    height: 100%;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
    color: var(--fg);
    cursor: default;
  }
  button:hover {
    background: var(--bg-hover);
  }
  button:active {
    background: var(--bg-pressed);
  }
  button.close:hover {
    background: #c42b1c;
    color: #fff;
  }
  button.close:active {
    background: #b22a1b;
    color: #fff;
  }
  svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1;
    shape-rendering: crispEdges;
  }
</style>
