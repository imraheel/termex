<script lang="ts">
  import { KEYCHAIN, THIS_DEVICE } from '../platform';
  import LockKeyhole from '@lucide/svelte/icons/lock-keyhole';
  import * as ipc from '../ipc';
  import { workspace } from '../workspace/workspace.svelte';
  import { vault } from './vault.svelte';

  let dialog: HTMLDialogElement;
  let input = $state<HTMLInputElement>();
  let password = $state('');
  let remember = $state(false);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    if (vault.prompt && !dialog.open) {
      password = '';
      error = null;
      remember = vault.status.remembered;
      dialog.showModal();
      requestAnimationFrame(() => input?.focus());
    } else if (!vault.prompt && dialog.open) {
      dialog.close();
      workspace.refocus();
    }
  });

  async function unlock(e: SubmitEvent) {
    e.preventDefault();
    if (!password || busy) return;
    busy = true;
    error = null;
    try {
      await ipc.vaultUnlock(password, remember);
      await vault.refresh();
      password = '';
      vault.prompt?.resolve();
    } catch (err) {
      error = String(err);
      requestAnimationFrame(() => input?.select());
    } finally {
      busy = false;
    }
  }

  function skip() {
    password = '';
    vault.prompt?.resolve();
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    skip();
  }}
>
  {#if vault.prompt}
    <form onsubmit={unlock}>
      <div class="icon" aria-hidden="true">
        <LockKeyhole size={26} strokeWidth={1.6} aria-hidden="true" />
      </div>
      <h2>Unlock the vault</h2>
      <p>{vault.prompt.reason} Enter your master password to use them.</p>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        bind:this={input}
        type="password"
        bind:value={password}
        placeholder="Master password"
        autocomplete="off"
        spellcheck="false"
        aria-label="Master password"
      />
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <label class="check">
        <input type="checkbox" bind:checked={remember} />
        <span>Unlock automatically on {THIS_DEVICE} (keeps the master password in the {KEYCHAIN})</span>
      </label>
      <div class="actions">
        <button type="button" class="btn" onclick={skip}>Continue Without</button>
        <button type="submit" class="btn primary" disabled={!password || busy}>{busy ? 'Unlocking…' : 'Unlock'}</button>
      </div>
    </form>
  {/if}
</dialog>

<style>
  dialog {
    width: 400px;
    padding: 22px 22px 16px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 24px 70px #00000070;
    font-size: 13px;
  }
  dialog::backdrop {
    background: #00000055;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 46px;
    height: 46px;
    margin-bottom: 12px;
    border-radius: 12px;
    color: var(--accent);
    background: rgba(var(--accent-rgb), 0.14);
  }
  h2 {
    margin: 0 0 6px;
    font-size: 15px;
  }
  p {
    margin: 0 0 14px;
    color: var(--fg-muted);
    line-height: 1.45;
  }
  input[type='password'] {
    width: 100%;
  }
  .error {
    margin: 8px 0 0;
    color: var(--danger);
  }
  .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 14px 0 18px;
    color: var(--fg-muted);
    font-size: 12px;
    line-height: 1.4;
  }
  .check input {
    margin-top: 1px;
    flex: none;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
