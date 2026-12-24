<script lang="ts">
  import { KEYCHAIN } from '../platform';
  import * as ipc from '../ipc';
  import type { PromptResponse } from '../ipc';
  import { splitLinks } from './links';
  import { answerPrompt, ui } from '../ui.svelte';
  import { vault } from '../vault/vault.svelte';
  import { workspace } from '../workspace/workspace.svelte';

  let dialog: HTMLDialogElement;
  /** Typed answers: one for password/passphrase, one per question for keyboard-interactive. */
  let values = $state<string[]>([]);
  /** "Save password": remembered between prompts (stored choice, not the password). */
  const SAVE_KEY = 'termex.save-passwords';
  let savePassword = $state(readSaveChoice());

  function readSaveChoice(): boolean {
    try {
      return localStorage.getItem(SAVE_KEY) === 'yes';
    } catch {
      return false;
    }
  }

  function rememberSaveChoice() {
    try {
      localStorage.setItem(SAVE_KEY, savePassword ? 'yes' : 'no');
    } catch {
      // ignore
    }
  }


  const current = $derived(ui.prompts[0] ?? null);
  const req = $derived(current?.request ?? null);
  const canSave = $derived(
    !!req && (req.kind === 'password' || req.kind === 'passphrase' || req.kind === 'keyboard_interactive') && req.can_save,
  );

  // Show the oldest prompt; reset the inputs whenever a different prompt comes up.
  let shownId: number | null = null;
  $effect(() => {
    if (current && current.id !== shownId) {
      shownId = current.id;
      values = req?.kind === 'keyboard_interactive' ? req.prompts.map(() => '') : [''];
      if (!dialog.open) dialog.showModal();
      requestAnimationFrame(() => dialog.querySelector<HTMLElement>('[data-autofocus]')?.focus());
    } else if (!current && dialog.open) {
      shownId = null;
      dialog.close();
      workspace.refocus();
    }
  });

  function reply(response: PromptResponse) {
    if (!current) return;
    answerPrompt(current.id, response);
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!req) return;
    const save = canSave && savePassword;
    if (canSave) rememberSaveChoice();
    if (req.kind === 'keyboard_interactive') reply({ kind: 'answers', values: [...values], save });
    else if (req.kind === 'password' || req.kind === 'passphrase') reply({ kind: 'secret', value: values[0] ?? '', save });
    else if (req.kind === 'host_key_unknown') reply({ kind: 'accept_host_key', save: true });
    else reply({ kind: 'cancel' });
  }

  // Not an `<a href>`: following one would replace the app's own page.
  /** Open a sign-in link, and leave the cursor in the answer field for when the user is back. */
  function openLink(url: string) {
    if (!getSelection()?.isCollapsed) return; // selecting the link to copy it
    ipc.openLink(url).catch((err) => console.warn('open link', err));
    dialog.querySelector<HTMLElement>('[data-autofocus]')?.focus();
  }

  const hostPort = (host: string, port: number) => (port === 22 ? host : `${host}:${port}`);
</script>

{#snippet linked(text: string)}{#each splitLinks(text) as part, i (i)}{#if part.link}<span
        class="link"
        role="link"
        tabindex="0"
        title="Open in your browser"
        onclick={() => openLink(part.text)}
        onkeydown={(e) => {
          if (e.key === 'Enter') openLink(part.text);
        }}>{part.text}</span
      >{:else}{part.text}{/if}{/each}{/snippet}

{#snippet saveBox(what: string)}
  <label class="save">
    <input type="checkbox" bind:checked={savePassword} />
    <span>Save {what} in {vault.status.enabled ? 'the vault' : KEYCHAIN}</span>
  </label>
{/snippet}

<dialog
  bind:this={dialog}
  class:warn={req?.kind === 'host_key_changed'}
  oncancel={(e) => {
    e.preventDefault();
    reply({ kind: 'cancel' });
  }}
>
  {#if current && req}
    <form onsubmit={submit}>
      {#if req.kind === 'host_key_unknown'}
        <h2>Unknown host</h2>
        <p>
          This is the first connection to <strong>{hostPort(req.host, req.port)}</strong>. Check that the
          fingerprint matches the server's before trusting it.
        </p>
        <div class="fp"><span>{req.key_type}</span><code>{req.fingerprint}</code></div>
        <div class="actions">
          <button type="button" class="btn" onclick={() => reply({ kind: 'cancel' })}>Cancel</button>
          <button type="button" class="btn" onclick={() => reply({ kind: 'accept_host_key', save: false })}>Connect Once</button>
          <button type="submit" class="btn primary" data-autofocus>Trust &amp; Connect</button>
        </div>
      {:else if req.kind === 'host_key_changed'}
        <h2>⚠ Host key has changed</h2>
        <p>
          <strong>{hostPort(req.host, req.port)}</strong> presented a different key than the one saved
          before. Someone may be intercepting the connection, or the server was reinstalled. The
          connection has been refused.
        </p>
        <div class="fp"><span>New {req.key_type}</span><code>{req.fingerprint}</code></div>
        <p class="hint">
          If the change is expected, remove the old key (line {req.line} of <code>{req.known_hosts}</code>)
          and reconnect.
        </p>
        <div class="actions">
          <button type="submit" class="btn primary danger" data-autofocus>Close</button>
        </div>
      {:else if req.kind === 'password' || req.kind === 'passphrase'}
        <h2>{req.kind === 'password' ? 'Password' : 'Key passphrase'}</h2>
        <p>
          {#if req.kind === 'password'}
            Password for <strong>{req.user}@{req.host}</strong>
          {:else}
            Passphrase for <code>{req.key_path}</code>
          {/if}
        </p>
        {#if req.saved_rejected && req.attempt === 1}
          <p class="error">
            The saved {req.kind === 'password' ? 'password' : 'passphrase'} didn't work. Enter the current one.
          </p>
        {:else if req.attempt > 1}
          <p class="error">{req.kind === 'password' ? 'Wrong password' : 'Wrong passphrase'}, try again.</p>
        {/if}
        <!-- svelte-ignore a11y_autofocus -->
        <input type="password" autocomplete="off" spellcheck="false" bind:value={values[0]} data-autofocus />
        {#if canSave}{@render saveBox(req.kind === 'password' ? 'password' : 'passphrase')}{/if}
        <div class="actions">
          <button type="button" class="btn" onclick={() => reply({ kind: 'cancel' })}>
            {req.kind === 'passphrase' ? 'Skip Key' : 'Cancel'}
          </button>
          <button type="submit" class="btn primary">{req.kind === 'password' ? 'Log In' : 'Unlock'}</button>
        </div>
      {:else if req.kind === 'keyboard_interactive'}
        <h2>{req.name || 'Authentication'}</h2>
        <p><strong>{req.user}@{req.host}</strong></p>
        {#if req.instructions}<p class="instructions">{@render linked(req.instructions)}</p>{/if}
        {#each req.prompts as prompt, i (i)}
          <label for="prompt-{i}">
            <span>{@render linked(prompt.text.trim())}</span>
            <input
              id="prompt-{i}"
              type={prompt.echo ? 'text' : 'password'}
              autocomplete="off"
              spellcheck="false"
              bind:value={values[i]}
              data-autofocus={i === 0 ? '' : undefined}
            />
          </label>
        {/each}
        {#if canSave}{@render saveBox('password')}{/if}
        <div class="actions">
          <button type="button" class="btn" onclick={() => reply({ kind: 'cancel' })}>Cancel</button>
          <button type="submit" class="btn primary">Continue</button>
        </div>
      {/if}
      {#if ui.prompts.length > 1}
        <p class="queue">{ui.prompts.length - 1} more waiting</p>
      {/if}
    </form>
  {/if}
</dialog>

<style>
  dialog {
    width: 420px;
    padding: 18px 20px 14px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 20px 60px #00000060;
    font-size: 13px;
  }
  dialog.warn {
    border-color: var(--danger);
  }
  dialog::backdrop {
    background: #00000040;
  }
  h2 {
    margin: 0 0 8px;
    font-size: 14px;
  }
  p {
    margin: 0 0 12px;
    color: var(--fg-muted);
    line-height: 1.45;
  }
  strong {
    color: var(--fg);
    font-weight: 600;
  }
  code {
    font-family: Menlo, Consolas, monospace;
    font-size: 12px;
    word-break: break-all;
  }
  .fp {
    display: grid;
    gap: 4px;
    margin: 0 0 14px;
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--bg);
    border: 1px solid var(--border);
  }
  .fp span {
    color: var(--fg-muted);
    font-size: 11px;
  }
  .hint {
    font-size: 12px;
  }
  .error {
    color: var(--danger);
  }
  .instructions {
    white-space: pre-wrap;
  }
  .link {
    color: var(--accent);
    text-decoration: underline;
    word-break: break-word;
    cursor: pointer;
  }
  .link:hover {
    color: var(--accent-hover);
  }
  label.save {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: -4px 0 14px;
    color: var(--fg);
  }
  label.save input {
    width: 14px;
    height: 14px;
    margin: 0;
  }
  label {
    display: grid;
    gap: 4px;
    margin-bottom: 10px;
  }
  label span {
    color: var(--fg-muted);
  }
  input:not([type='checkbox']) {
    width: 100%;
    box-sizing: border-box;
    margin-bottom: 14px;
    font: inherit;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
  }
  label input:not([type='checkbox']) {
    margin-bottom: 0;
  }
  input:focus {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .queue {
    margin: 10px 0 0;
    font-size: 11px;
    text-align: right;
  }
</style>
