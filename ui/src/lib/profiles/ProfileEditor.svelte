<script lang="ts">
  import { KEYCHAIN } from '../platform';
  import X from '@lucide/svelte/icons/x';
  import * as ipc from '../ipc';
  import type { AuthMethod, Profile } from '../ipc';
  import { TAB_COLORS } from '../themes';
  import { cancelPrompts, ui } from '../ui.svelte';
  import { vault } from '../vault/vault.svelte';
  import { workspace } from '../workspace/workspace.svelte';
  import { profileAddress, profiles } from './profiles.svelte';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { homeDir, join } from '@tauri-apps/api/path';
  import { tildePath } from './keyPath';

  const PROMPT_OWNER = 'profile-editor';
  const AUTH_OPTIONS: { value: AuthMethod; label: string }[] = [
    { value: 'auto', label: 'Automatic — agent, keys, then password' },
    { value: 'password', label: 'Password' },
    { value: 'public_key', label: 'Private key file' },
    { value: 'agent', label: 'SSH agent' },
    { value: 'keyboard_interactive', label: 'Keyboard-interactive (2FA codes)' },
  ];
  const USES_PASSWORD: AuthMethod[] = ['auto', 'password', 'keyboard_interactive'];
  const USES_KEY: AuthMethod[] = ['auto', 'public_key'];

  let dialog: HTMLDialogElement;
  let draft = $state<Profile | null>(null);
  let isNew = $state(false);
  let saveError = $state<string | null>(null);
  let preview = $state<{ ok: boolean; text: string } | null>(null);
  let test = $state<{ running: boolean; ok?: boolean; lines: string[] } | null>(null);
  let inlineJump = $state('');
  let nameInput = $state<HTMLInputElement>();
  let saving = $state(false);

  // Password: kept in the Keychain (per user@host), never in the profile itself.
  let password = $state('');
  let passwordSaved = $state(false);
  let forgetPassword = $state(false);
  let showPassword = $state(false);

  const auth = $derived(draft?.auth ?? 'auto');
  const store = $derived(vault.status.enabled ? 'the vault' : `the ${KEYCHAIN}`);

  $effect(() => {
    if (ui.editor && !dialog.open) {
      draft = ui.editor.profile;
      draft.jump_hosts ??= [];
      draft.auth ??= 'auto';
      isNew = ui.editor.isNew;
      saveError = null;
      test = null;
      inlineJump = '';
      password = '';
      passwordSaved = false;
      forgetPassword = false;
      showPassword = false;
      preview = null;
      dialog.showModal();
      requestAnimationFrame(() => nameInput?.focus());
    } else if (!ui.editor && dialog.open) {
      dialog.close();
    }
  });

  /** A clean copy of the draft as the backend expects it. */
  function snapshot(): Profile | null {
    if (!draft) return null;
    const p = $state.snapshot(draft) as Profile;
    const num = (v: unknown) => (v === '' || v === null || v === undefined || Number.isNaN(Number(v)) ? null : Number(v));
    p.port = num(p.port);
    p.keepalive_interval = num(p.keepalive_interval);
    p.user = p.user?.trim() || null;
    p.identity_file = p.identity_file?.trim() || null;
    return p;
  }

  // Live preview of where this profile connects (resolves ~/.ssh/config and jump hosts), and
  // whether a password is saved for that user@host.
  $effect(() => {
    const p = snapshot();
    if (!p) return;
    if (!p.host.trim()) {
      preview = null;
      passwordSaved = false;
      return;
    }
    const timer = setTimeout(() => {
      ipc
        .profilePreview(p)
        .then((r) => {
          preview = { ok: true, text: r.summary };
          passwordSaved = r.password_saved;
        })
        .catch((e) => (preview = { ok: false, text: String(e) }));
    }, 150);
    return () => clearTimeout(timer);
  });

  const jumpChoices = $derived(
    profiles.file.profiles.filter((p) => p.id !== draft?.id && !draft?.jump_hosts?.includes(p.id)),
  );

  function jumpLabel(entry: string): { name: string; detail: string } {
    const p = profiles.byId(entry);
    return p ? { name: p.name, detail: profileAddress(p) } : { name: entry, detail: '' };
  }

  function addJump(entry: string) {
    if (!draft || !entry.trim()) return;
    draft.jump_hosts = [...(draft.jump_hosts ?? []), entry.trim()];
  }

  function moveJump(i: number, delta: number) {
    if (!draft?.jump_hosts) return;
    const list = [...draft.jump_hosts];
    const j = i + delta;
    if (j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    draft.jump_hosts = list;
  }

  function removeJump(i: number) {
    if (draft?.jump_hosts) draft.jump_hosts = draft.jump_hosts.filter((_, k) => k !== i);
  }

  async function runTest() {
    const p = snapshot();
    if (!p) return;
    test = { running: true, lines: [] };
    await vault.ensureUnlocked();
    try {
      const { target } = await ipc.profilePreview(p);
      const label = p.name || profileAddress(p);
      const typed = USES_PASSWORD.includes(p.auth ?? 'auto') && password ? password : null;
      const lines = await ipc.sshTest(target, typed, (id, request) => {
        ui.prompts.push({ id, paneId: PROMPT_OWNER, label, request });
      });
      test = { running: false, ok: true, lines };
    } catch (e) {
      test = { running: false, ok: false, lines: [String(e)] };
    }
  }

  /** Save the profile (and its password). True if everything was stored. */
  async function save(): Promise<boolean> {
    const p = snapshot();
    if (!p || saving) return false;
    if (!p.host.trim()) {
      saveError = 'Enter a host name or address.';
      return false;
    }
    if (!p.name.trim()) p.name = p.host.trim();
    saving = true;
    try {
      // Saving (or forgetting) a password needs the vault open.
      if (password || forgetPassword) await vault.ensureUnlocked('Passwords are saved in the vault.');
      const err = await profiles.save(p);
      if (err) {
        saveError = err;
        return false;
      }
      if (USES_PASSWORD.includes(p.auth ?? 'auto') && password) {
        await ipc.profilePassword(p, password);
      } else if (forgetPassword) {
        await ipc.profilePassword(p, null);
      }
      return true;
    } catch (e) {
      saveError = `The profile was saved, but not the password: ${e}`;
      return false;
    } finally {
      saving = false;
    }
  }

  async function onSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (await save()) close();
  }

  async function saveAndConnect() {
    const id = draft?.id;
    if (!id || !(await save())) return;
    close();
    void workspace.openProfile(id).catch((e) => (profiles.error = String(e)));
  }

  function close() {
    cancelPrompts(PROMPT_OWNER);
    ui.editor = null;
    workspace.refocus();
  }

  /** Pick the private key file (starting in ~/.ssh). Keys under the home folder are saved as
   *  `~/…`, so the profile works on every synced computer. */
  async function browseKey() {
    const home = await homeDir().catch(() => null);
    const sshDir = home ? await join(home, '.ssh').catch(() => undefined) : undefined;
    const picked = await openDialog({ title: 'Choose a private key', defaultPath: sshDir, multiple: false, directory: false });
    if (typeof picked === 'string' && draft) draft.identity_file = tildePath(picked, home);
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  {#if draft}
    <form onsubmit={onSubmit}>
      <header>
        <div>
          <h2>{isNew ? 'New SSH Profile' : draft.name || 'Edit Profile'}</h2>
          <p class="preview" class:bad={preview && !preview.ok} aria-live="polite">
            {#if preview}{preview.ok ? `Connects to ${preview.text}` : preview.text}{:else}&nbsp;{/if}
          </p>
        </div>
        <button type="button" class="x" aria-label="Close" onclick={close}>
          <X size={15} strokeWidth={2} aria-hidden="true" />
        </button>
      </header>

      <div class="body">
        <section>
          <h3>Connection</h3>
          <div class="row2">
            <label>
              <span>Name</span>
              <input bind:this={nameInput} bind:value={draft.name} placeholder={draft.host || 'web-01'} />
            </label>
            <label>
              <span>Group</span>
              <select bind:value={draft.group}>
                <option value={null}>No group</option>
                {#each profiles.sortedGroups as g (g.id)}<option value={g.id}>{g.name}</option>{/each}
              </select>
            </label>
          </div>
          <div class="row-host">
            <label>
              <span>Host</span>
              <input
                bind:value={draft.host}
                placeholder="example.com, 10.0.0.5 or a ~/.ssh/config alias"
                spellcheck="false"
                autocapitalize="off"
                autocomplete="off"
              />
            </label>
            <label>
              <span>Port</span>
              <input type="number" min="1" max="65535" bind:value={draft.port} placeholder="22" />
            </label>
          </div>
          <label>
            <span>Username</span>
            <input
              bind:value={draft.user}
              placeholder="From ~/.ssh/config, or your Mac username"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
            />
          </label>
        </section>

        <section>
          <h3>Authentication</h3>
          <label>
            <span>Method</span>
            <select bind:value={draft.auth}>
              {#each AUTH_OPTIONS as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
            </select>
          </label>
          {#if USES_PASSWORD.includes(auth)}
            <label>
              <span>Password</span>
              <div class="password">
                <input
                  type={showPassword ? 'text' : 'password'}
                  bind:value={password}
                  placeholder={passwordSaved && !forgetPassword
                    ? `••••••••  saved in ${store} — type to replace`
                    : 'Not saved — you will be asked when connecting'}
                  autocomplete="off"
                  spellcheck="false"
                />
                <button
                  type="button"
                  class="btn small"
                  title={showPassword ? 'Hide' : 'Show'}
                  onclick={() => (showPassword = !showPassword)}>{showPassword ? 'Hide' : 'Show'}</button
                >
                {#if passwordSaved && !forgetPassword && !password}
                  <button type="button" class="btn small danger" onclick={() => (forgetPassword = true)}>Forget</button>
                {/if}
              </div>
              <small>
                {#if forgetPassword && !password}
                  The saved password will be removed when you save.
                {:else if password}
                  Will be saved in {store}.
                {:else if passwordSaved}
                  Used automatically. If the server rejects it, you'll be asked for a new one.
                {:else}
                  Or tick “Save password” the first time you're asked.
                {/if}
              </small>
            </label>
          {/if}
          {#if USES_KEY.includes(auth)}
            <label>
              <span>Private key</span>
              <div class="key-file">
                <input
                  bind:value={draft.identity_file}
                  placeholder="~/.ssh/id_ed25519 (default keys when empty)"
                  spellcheck="false"
                  autocapitalize="off"
                  autocomplete="off"
                />
                <button type="button" class="btn small" onclick={browseKey}>Browse…</button>
              </div>
            </label>
          {/if}
        </section>

        <section>
          <h3>Jump hosts</h3>
          {#if draft.jump_hosts?.length}
            <ol class="jumps">
              {#each draft.jump_hosts as j, i (j + i)}
                {@const l = jumpLabel(j)}
                <li>
                  <span class="step">{i + 1}</span>
                  <span class="jname">{l.name}{#if l.detail}<small>{l.detail}</small>{/if}</span>
                  <button type="button" class="icon" title="Move up" disabled={i === 0} onclick={() => moveJump(i, -1)}>↑</button>
                  <button
                    type="button"
                    class="icon"
                    title="Move down"
                    disabled={i === draft.jump_hosts.length - 1}
                    onclick={() => moveJump(i, 1)}>↓</button
                  >
                  <button type="button" class="icon" title="Remove" onclick={() => removeJump(i)}>✕</button>
                </li>
              {/each}
              <li class="final">
                <span class="step">→</span><span class="jname">{draft.name || draft.host || 'this host'}</span>
              </li>
            </ol>
          {:else}
            <p class="hint">None: connects directly (or via <code>ProxyJump</code> from ~/.ssh/config).</p>
          {/if}
          <div class="row2">
            <select
              aria-label="Add a saved profile as jump host"
              value=""
              disabled={jumpChoices.length === 0}
              onchange={(e) => {
                addJump(e.currentTarget.value);
                e.currentTarget.value = '';
              }}
            >
              <option value="" disabled selected>Add a saved profile…</option>
              {#each jumpChoices as p (p.id)}<option value={p.id}>{p.name} — {profileAddress(p)}</option>{/each}
            </select>
            <div class="password">
              <input
                bind:value={inlineJump}
                placeholder="or user@host:port"
                spellcheck="false"
                autocapitalize="off"
                autocomplete="off"
                onkeydown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    addJump(inlineJump);
                    inlineJump = '';
                  }
                }}
              />
              <button
                type="button"
                class="btn small"
                disabled={!inlineJump.trim()}
                onclick={() => {
                  addJump(inlineJump);
                  inlineJump = '';
                }}>Add</button
              >
            </div>
          </div>
        </section>

        <section>
          <h3>More</h3>
          <div class="row2">
            <label>
              <span>Keepalive (seconds)</span>
              <input type="number" min="0" bind:value={draft.keepalive_interval} placeholder="30" />
            </label>
            <label class="check">
              <input type="checkbox" bind:checked={draft.favorite} />
              <span>Favorite</span>
            </label>
          </div>
          <div class="colors" role="radiogroup" aria-label="Color">
            <span class="label">Color</span>
            <button
              type="button"
              class="swatch none"
              class:on={!draft.color}
              aria-label="No color"
              title="None"
              onclick={() => draft && (draft.color = null)}
            ></button>
            {#each TAB_COLORS as c (c.value)}
              <button
                type="button"
                class="swatch"
                class:on={draft.color === c.value}
                style:background={c.value}
                aria-label={c.name}
                title={c.name}
                onclick={() => draft && (draft.color = c.value)}
              ></button>
            {/each}
          </div>
        </section>

        {#if test}
          <div class="test" class:ok={test.ok === true} class:bad={test.ok === false}>
            {#if test.running}<div>Connecting…</div>{/if}
            {#each test.lines as line, i (i)}<div>{line}</div>{/each}
            {#if test.ok}<div class="result">✓ Connection works</div>{/if}
          </div>
        {/if}
        {#if saveError}<p class="error" role="alert">{saveError}</p>{/if}
      </div>

      <footer>
        <button type="button" class="btn" disabled={!draft.host.trim() || test?.running} onclick={runTest}>
          {test?.running ? 'Testing…' : 'Test Connection'}
        </button>
        <span class="spacer"></span>
        <button type="button" class="btn" onclick={close}>Cancel</button>
        <button type="button" class="btn" disabled={!draft.host.trim() || saving} onclick={saveAndConnect}>Save &amp; Connect</button>
        <button type="submit" class="btn primary" disabled={!draft.host.trim() || saving}>Save</button>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  dialog {
    width: min(600px, calc(100vw - 48px));
    max-height: calc(100vh - 60px);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 24px 70px #00000070;
    font-size: 13px;
  }
  dialog[open] {
    display: flex;
  }
  dialog::backdrop {
    background: #00000055;
  }
  form {
    display: flex;
    flex-direction: column;
    width: 100%;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 20px 12px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .preview {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .bad {
    color: var(--danger);
  }
  .x {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--fg-muted);
  }
  .x:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 20px 12px;
  }
  section {
    display: grid;
    gap: 12px;
    padding: 14px 0 16px;
    border-bottom: 1px solid rgba(var(--border-rgb), 0.6);
  }
  section:last-of-type {
    border-bottom: 0;
  }
  h3 {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  label {
    display: grid;
    gap: 5px;
    min-width: 0;
  }
  label > span,
  .label {
    font-size: 12px;
    color: var(--fg-muted);
  }
  label small,
  .hint {
    font-size: 11.5px;
    color: var(--fg-muted);
  }
  .hint {
    margin: 0;
  }
  label.check {
    display: flex;
    align-items: center;
    gap: 8px;
    align-self: end;
    height: 30px;
  }
  label.check > span {
    color: var(--fg);
    font-size: 13px;
  }
  input,
  select {
    width: 100%;
  }
  .row2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }
  .row-host {
    display: grid;
    grid-template-columns: 1fr 96px;
    gap: 12px;
  }
  .password,
  .key-file {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .password input,
  .key-file input {
    flex: 1;
    min-width: 0;
  }
  .password .btn,
  .key-file .btn {
    height: 30px;
  }
  code {
    font-family: Menlo, Consolas, monospace;
    font-size: 11px;
  }
  .jumps {
    list-style: none;
    margin: 0;
    padding: 4px;
    display: grid;
    gap: 2px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg);
  }
  .jumps li {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 4px 0 6px;
    border-radius: 5px;
  }
  .jumps li:not(.final):hover {
    background: var(--bg-hover);
  }
  .step {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    flex: none;
    border-radius: 50%;
    font-size: 10px;
    font-weight: 600;
    color: var(--fg-muted);
    background: var(--bg-active);
  }
  .final {
    color: var(--fg-muted);
  }
  .jname {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .jname small {
    margin-left: 8px;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--fg-muted);
  }
  .icon:hover:not(:disabled) {
    background: var(--bg-active);
    color: var(--fg);
  }
  .icon:disabled {
    opacity: 0.3;
  }
  .colors {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .colors .label {
    margin-right: 6px;
  }
  .swatch {
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: 50%;
    border: 2px solid transparent;
    box-shadow: inset 0 0 0 1px #00000030;
  }
  .swatch.none {
    background: var(--bg);
    box-shadow: inset 0 0 0 1px var(--fg-muted);
  }
  .swatch.on {
    outline: 2px solid var(--fg);
    outline-offset: 1px;
  }
  .test {
    margin: 4px 0 8px;
    padding: 8px 10px;
    border-radius: 7px;
    background: var(--bg);
    border: 1px solid var(--border);
    font: 11.5px/1.5 Menlo, Consolas, monospace;
    color: var(--fg-muted);
    max-height: 140px;
    overflow: auto;
    user-select: text;
    -webkit-user-select: text;
  }
  .test.bad {
    border-color: var(--danger);
  }
  .test.ok {
    border-color: var(--good);
  }
  .result {
    color: var(--good);
  }
  .error {
    margin: 4px 0 8px;
    color: var(--danger);
    font-size: 12px;
  }
  footer {
    display: flex;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--border);
  }
  .spacer {
    flex: 1;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
