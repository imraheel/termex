<script lang="ts">
  import * as ipc from '../ipc';
  import { editProfile } from '../workspace/commands';
  import { ui } from '../ui.svelte';
  import { workspace } from '../workspace/workspace.svelte';
  import { addRecent, loadRecents, removeRecent, suggestions } from './recents';

  let dialog: HTMLDialogElement;
  let input = $state<HTMLInputElement>();
  let query = $state('');
  let recents = $state<string[]>([]);
  let configHosts = $state<string[]>([]);
  /** Highlighted suggestion; -1 = use what's typed. */
  let selected = $state(-1);
  let preview = $state<{ ok: true; summary: string } | { ok: false; error: string } | null>(null);

  const list = $derived(suggestions(query, recents, configHosts).slice(0, 8));

  $effect(() => {
    if (ui.quickConnectOpen && !dialog.open) {
      query = '';
      selected = -1;
      preview = null;
      recents = loadRecents();
      void ipc
        .sshConfigHosts()
        .then((h) => (configHosts = h))
        .catch(() => (configHosts = []));
      dialog.showModal();
      input?.focus();
    } else if (!ui.quickConnectOpen && dialog.open) {
      dialog.close();
    }
  });

  // Validate and show where the typed text resolves to (via ~/.ssh/config), debounced.
  $effect(() => {
    const text = (selected >= 0 ? list[selected] : query)?.trim() ?? '';
    if (!text) {
      preview = null;
      return;
    }
    const timer = setTimeout(() => {
      ipc
        .sshParseTarget(text)
        .then((r) => (preview = { ok: true, summary: r.summary }))
        .catch((e) => (preview = { ok: false, error: String(e) }));
    }, 120);
    return () => clearTimeout(timer);
  });

  function close() {
    ui.quickConnectOpen = false;
    workspace.refocus();
  }

  async function connect(text: string) {
    text = text.trim();
    if (!text) return;
    try {
      const { target } = await ipc.sshParseTarget(text);
      recents = addRecent(text, recents);
      ui.quickConnectOpen = false;
      workspace.newSshTab(target);
    } catch (e) {
      preview = { ok: false, error: String(e) };
    }
  }

  /** Turn what's typed into a saved profile (opens the editor prefilled). */
  async function saveAsProfile() {
    const text = (selected >= 0 ? list[selected] : query).trim();
    if (!text) return;
    try {
      const { target } = await ipc.sshParseTarget(text);
      ui.quickConnectOpen = false;
      editProfile(null, {
        name: target.host,
        host: target.host,
        port: target.port ?? null,
        user: target.user ?? null,
        identity_file: target.identity_file ?? null,
        jump_hosts: (target.jump ?? []).map(ipc.targetLabel),
      });
    } catch (e) {
      preview = { ok: false, error: String(e) };
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      selected = Math.min(list.length - 1, selected + 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      selected = Math.max(-1, selected - 1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      void connect(selected >= 0 ? list[selected] : query);
    }
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  <h2>Connect via SSH</h2>
  <input
    bind:this={input}
    bind:value={query}
    oninput={() => (selected = -1)}
    onkeydown={onKeydown}
    placeholder="user@host:port  or  ssh -p 2222 -J bastion user@host"
    autocomplete="off"
    autocapitalize="off"
    spellcheck="false"
    aria-label="SSH destination"
  />
  <div class="preview" aria-live="polite">
    {#if preview?.ok}
      <span>→ {preview.summary}</span>
    {:else if preview}
      <span class="error">{preview.error}</span>
    {:else}
      <span>Host aliases from ~/.ssh/config work too.</span>
    {/if}
  </div>
  {#if list.length > 0}
    <ul role="listbox" aria-label="Suggestions">
      {#each list as item, i (item)}
        <li role="option" aria-selected={i === selected}>
          <button class="item" class:selected={i === selected} onclick={() => void connect(item)}>
            {item}
            {#if !recents.includes(item)}<span class="tag">ssh config</span>{/if}
          </button>
          {#if recents.includes(item)}
            <button class="forget" title="Remove from recents" onclick={() => (recents = removeRecent(item))}>✕</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  <div class="actions">
    <button class="btn left" disabled={!query.trim() && selected < 0} onclick={() => void saveAsProfile()}>Save as Profile…</button>
    <button class="btn" onclick={close}>Cancel</button>
    <button class="btn primary" disabled={!query.trim() && selected < 0} onclick={() => void connect(selected >= 0 ? list[selected] : query)}>
      Connect
    </button>
  </div>
</dialog>

<style>
  dialog {
    width: 480px;
    padding: 16px 18px 14px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 20px 60px #00000060;
    font-size: 13px;
  }
  dialog::backdrop {
    background: #00000040;
  }
  h2 {
    margin: 0 0 10px;
    font-size: 14px;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    font: 13px Menlo, Consolas, monospace;
    padding: 7px 9px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
  }
  input:focus {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .preview {
    min-height: 18px;
    margin: 6px 2px 8px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .error {
    color: var(--danger);
  }
  ul {
    list-style: none;
    margin: 0 0 12px;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    max-height: 240px;
    overflow: auto;
  }
  li {
    display: flex;
    align-items: center;
  }
  .item {
    flex: 1;
    display: flex;
    justify-content: space-between;
    text-align: left;
    font: 12px Menlo, Consolas, monospace;
    padding: 5px 8px;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--fg);
  }
  .item:hover,
  .item.selected {
    background: var(--bg-active);
  }
  .tag {
    font: 11px -apple-system, sans-serif;
    color: var(--fg-muted);
  }
  .forget {
    border: 0;
    background: none;
    color: var(--fg-muted);
    padding: 2px 6px;
    visibility: hidden;
  }
  li:hover .forget {
    visibility: visible;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .actions .left {
    margin-right: auto;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
