<script lang="ts">
  import { isMac } from './lib/platform';
  import WindowControls from './lib/workspace/WindowControls.svelte';
  import { installShortcutKeys } from './lib/workspace/keys';
  import { shortcuts } from './lib/shortcuts.svelte';
  import { updates } from './lib/updates.svelte';
  import { sync } from './lib/sync/sync.svelte';
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import DevHud from './lib/DevHud.svelte';
  import * as ipc from './lib/ipc';
  import CommandPalette from './lib/profiles/CommandPalette.svelte';
  import ImportDialog from './lib/profiles/ImportDialog.svelte';
  import ProfileEditor from './lib/profiles/ProfileEditor.svelte';
  import { profiles } from './lib/profiles/profiles.svelte';
  import { settings } from './lib/settings.svelte';
  import { registry } from './lib/terminal/registry';
  import { applyChrome, schemeById } from './lib/themes';
  import { customSchemes } from './lib/schemes.svelte';
  import QuickConnect from './lib/ssh/QuickConnect.svelte';
  import ConfirmDialog from './lib/ui/ConfirmDialog.svelte';
  import SshPromptDialog from './lib/ui/SshPromptDialog.svelte';
  import VaultUnlockDialog from './lib/vault/VaultUnlockDialog.svelte';
  import { vault } from './lib/vault/vault.svelte';
  import { sftp } from './lib/sftp/sftp.svelte';
  import { ui } from './lib/ui.svelte';
  import { requestQuit, runCommand } from './lib/workspace/commands';
  import TabBar from './lib/workspace/TabBar.svelte';
  import TabView from './lib/workspace/TabView.svelte';
  import { workspace } from './lib/workspace/workspace.svelte';

  const INFO_POLL_MS = 1500;
  const SAVE_DEBOUNCE_MS = 500;

  let ready = $state(false);
  let autorun = $state(false);

  onMount(() => {
    sftp.init();
    let markTimer: ReturnType<typeof setInterval> | undefined;

    (async () => {
      // Sessions orphaned by a UI reload (dev hot reload) would otherwise linger.
      await ipc.closeAllSessions().catch(() => {});
      await settings.load().catch((e) => (settings.warning = `Could not load settings: ${e}`));
      await customSchemes.load().catch((e) => console.error('color schemes failed', e));
      await profiles.load().catch((e) => (profiles.error = `Could not load profiles: ${e}`));
      await vault.refresh().catch((e) => console.error('vault status failed', e));
      await shortcuts.load().catch((e) => console.error('shortcuts failed', e));
      void updates.init().catch((e) => console.error('updates failed', e));
      void sync.init().catch((e) => console.error('sync status failed', e));
      ui.hud = settings.current.dev.show_hud;
      autorun = (await ipc.devBenchConfig().catch(() => ({ autorun: false }))).autorun;
      if (autorun) ui.hud = true;

      // The benchmark always runs in a fresh single tab.
      const restore = settings.current.behavior.restore_layout && !autorun;
      const saved = restore ? await ipc.stateLoad().catch(() => null) : null;
      if (!saved || !workspace.restore(saved)) workspace.newTab();
      ready = true;

      // Log time-to-first-shell once.
      markTimer = setInterval(() => {
        if (registry.get(workspace.focusedPaneId)?.sessionId()) {
          clearInterval(markTimer);
          void ipc.devMark('terminal-ready');
        }
      }, 50);
    })();

    const unlistenMenu = listen<string>('menu', (e) => runCommand(e.payload));
    const stopShortcutKeys = installShortcutKeys();
    const unlistenClose = getCurrentWindow().onCloseRequested((e) => {
      // Closing the window quits (single-window app), after confirming if programs are running.
      e.preventDefault();
      void requestQuit();
    });
    const poll = setInterval(() => void workspace.pollInfo(), INFO_POLL_MS);

    return () => {
      clearInterval(markTimer);
      clearInterval(poll);
      void unlistenMenu.then((f) => f());
      stopShortcutKeys();
      void unlistenClose.then((f) => f());
    };
  });

  // Window chrome follows the terminal color scheme.
  $effect(() => applyChrome(schemeById(settings.current.terminal.color_scheme)));

  // Save the layout shortly after it changes. The backend fills in each shell's current
  // directory, and saves once more on exit.
  $effect(() => {
    if (!ready || !settings.current.behavior.restore_layout || autorun) return;
    const state = workspace.toState();
    const timer = setTimeout(() => {
      ipc.stateSave(state).catch((e) => console.error('save state failed', e));
    }, SAVE_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    const tab = workspace.activeTab;
    document.title = tab ? `${workspace.tabTitle(tab)} — Termex` : 'Termex';
  });

  // Tabs of a group stay together (after opening, closing, dragging, or a profile changing
  // group), and the active tab's group is never collapsed.
  $effect(() => {
    workspace.regroup();
  });
  $effect(() => {
    workspace.revealActive();
  });
</script>

<main class:vertical={settings.current.behavior.tab_position === 'left'}>
  <TabBar />
  <div class="column">
    {#if !isMac && settings.current.behavior.tab_position === 'left'}
      <!-- Windows, vertical tabs: a title strip for dragging and the window buttons. -->
      <div class="titlebar" data-tauri-drag-region><WindowControls /></div>
    {/if}
    <div class="body">
      <section class="workspace">
        {#each workspace.tabs as tab (tab.id)}
          <TabView {tab} active={tab.id === workspace.activeTabId} />
        {/each}
        {#if ready && workspace.tabs.length === 0}
          <div class="empty">
            <p>No open tabs</p>
            <button onclick={() => workspace.newTab()}>New Tab <kbd>{shortcuts.label('new-tab')}</kbd></button>
            <button onclick={() => (ui.quickConnectOpen = true)}>Connect via SSH <kbd>{shortcuts.label('quick-connect')}</kbd></button>
          </div>
        {/if}
      </section>
    </div>
    {#if settings.warning}
      <div class="warning" role="alert">
        <span>{settings.warning}</span>
        <button aria-label="Dismiss" onclick={() => (settings.warning = null)}>✕</button>
      </div>
    {/if}
  </div>
  {#if ui.hud}
    <DevHud {autorun} />
  {/if}
</main>

<ConfirmDialog />
<QuickConnect />
<ProfileEditor />
<CommandPalette />
<ImportDialog />
<SshPromptDialog />
<VaultUnlockDialog />

<style>
  main {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  main.vertical {
    flex-direction: row;
  }
  .titlebar {
    display: flex;
    justify-content: flex-end;
    flex: none;
    height: 32px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
  }
  .column {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .workspace {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    background: var(--bg);
  }
  .empty {
    position: absolute;
    inset: 0;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 10px;
    color: var(--fg-muted);
  }
  .empty p {
    margin: 0;
  }
  .empty button {
    font: inherit;
    color: var(--fg);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 14px;
  }
  kbd {
    margin-left: 6px;
    color: var(--fg-muted);
    font-family: inherit;
  }
  .warning {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 12px;
    background: var(--bg-elevated);
    border-top: 2px solid var(--danger);
    font-size: 12px;
  }
  .warning span {
    flex: 1;
  }
  .warning button {
    border: 0;
    background: none;
    color: inherit;
  }
</style>
