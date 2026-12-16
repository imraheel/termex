<script lang="ts">
  import { isMac, KEYCHAIN, THIS_DEVICE } from '../platform';
  import KeyRound from '@lucide/svelte/icons/key-round';
  import LockKeyhole from '@lucide/svelte/icons/lock-keyhole';
  import * as ipc from '../ipc';
  import { settings } from '../settings.svelte';
  import { confirmDialog } from '../ui.svelte';
  import { secretLabel, vault } from './vault.svelte';

  const MIN_LEN = 8;
  const AUTO_LOCK = [
    [0, 'Never'],
    [5, 'After 5 minutes'],
    [15, 'After 15 minutes'],
    [30, 'After 30 minutes'],
    [60, 'After 1 hour'],
    [240, 'After 4 hours'],
  ] as const;

  let entries = $state<string[]>([]);
  let revealed = $state<Record<string, string>>({});
  let filter = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);

  // Forms: set up / change password / turn off / turn on "unlock automatically".
  let form = $state<null | 'create' | 'change' | 'disable' | 'remember'>(null);
  let pw = $state('');
  let pw2 = $state('');
  let oldPw = $state('');
  let rememberNew = $state(false);

  const status = $derived(vault.status);
  const shown = $derived(
    entries
      .map((key) => ({ key, ...secretLabel(key) }))
      .filter((e) => !filter.trim() || `${e.kind} ${e.target}`.toLowerCase().includes(filter.trim().toLowerCase()))
      .sort((a, b) => a.target.localeCompare(b.target)),
  );

  $effect(() => {
    void vault.refresh().catch((e) => (error = String(e)));
  });

  // Load the list whenever the vault is (or becomes) unlocked; forget it when locked.
  $effect(() => {
    if (status.enabled && status.unlocked) {
      ipc
        .vaultEntries()
        .then((list) => (entries = list))
        .catch((e) => (error = String(e)));
    } else {
      entries = [];
      revealed = {};
    }
  });

  function openForm(f: typeof form) {
    form = f;
    pw = pw2 = oldPw = '';
    rememberNew = false;
    error = null;
  }

  async function run(op: () => Promise<unknown>) {
    busy = true;
    error = null;
    try {
      await op();
      form = null;
      pw = pw2 = oldPw = '';
      await vault.refresh();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  const newPasswordProblem = $derived(
    pw.length > 0 && pw.length < MIN_LEN
      ? `At least ${MIN_LEN} characters.`
      : pw2.length > 0 && pw !== pw2
        ? "The passwords don't match."
        : null,
  );
  const newPasswordOk = $derived(pw.length >= MIN_LEN && pw === pw2);

  async function toggleReveal(key: string) {
    if (revealed[key] !== undefined) {
      delete revealed[key];
      return;
    }
    try {
      revealed[key] = await ipc.vaultReveal(key);
    } catch (e) {
      error = String(e);
    }
  }

  async function remove(key: string) {
    const { kind, target } = secretLabel(key);
    if (!(await confirmDialog(`Delete ${kind.toLowerCase()}?`, `The saved ${kind.toLowerCase()} for ${target} will be deleted.`, 'Delete'))) {
      return;
    }
    await run(async () => {
      await ipc.vaultDelete(key);
      entries = entries.filter((k) => k !== key);
    });
  }

  function onRememberToggle(e: Event) {
    const on = (e.target as HTMLInputElement).checked;
    (e.target as HTMLInputElement).checked = status.remembered; // until confirmed
    if (on) openForm('remember');
    else void run(() => ipc.vaultSetRemembered(null));
  }
</script>

<h2>Vault</h2>
<p class="intro">
  An encrypted file for your saved SSH passwords and key passphrases, protected by a master password
  (Argon2id + XChaCha20-Poly1305). Without the vault, they're kept in the {isMac ? 'macOS Keychain' : KEYCHAIN}.
</p>

{#if error}<div class="error" role="alert"><span>{error}</span><button class="x" aria-label="Dismiss" onclick={() => (error = null)}>✕</button></div>{/if}

{#if !status.enabled}
  <div class="hero">
    <KeyRound size={40} strokeWidth={1.4} aria-hidden="true" />
    <h3>The vault is not set up</h3>
    <p>
      Saved passwords are currently in the {isMac ? 'macOS Keychain' : KEYCHAIN}. Set a master password to keep them in the vault
      instead; ones already saved for your profiles are moved into it.
    </p>
    {#if form !== 'create'}
      <button class="btn primary" onclick={() => openForm('create')}>Set Master Password</button>
    {/if}
  </div>
  {#if form === 'create'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), newPasswordOk && run(() => ipc.vaultCreate(pw, rememberNew)))}>
      <label><span>Master password</span><input type="password" bind:value={pw} autocomplete="new-password" /></label>
      <label><span>Repeat it</span><input type="password" bind:value={pw2} autocomplete="new-password" /></label>
      {#if newPasswordProblem}<p class="problem">{newPasswordProblem}</p>{/if}
      <label class="check">
        <input type="checkbox" bind:checked={rememberNew} />
        <span>Unlock automatically on {THIS_DEVICE} (keeps the master password in the {KEYCHAIN})</span>
      </label>
      <p class="warn">There is no way to recover the saved passwords if you forget the master password.</p>
      <div class="actions">
        <button type="button" class="btn" onclick={() => (form = null)}>Cancel</button>
        <button class="btn primary" disabled={!newPasswordOk || busy}>{busy ? 'Creating…' : 'Create Vault'}</button>
      </div>
    </form>
  {/if}
{:else if !status.unlocked}
  <div class="hero">
    <LockKeyhole size={40} strokeWidth={1.4} aria-hidden="true" />
    <h3>The vault is locked</h3>
    <p>Unlock it to see or change what's stored.</p>
    <button class="btn primary" onclick={() => void vault.ensureUnlocked('The vault is locked.')}>Unlock</button>
  </div>
{:else}
  <div class="status">
    <span class="pill">● Unlocked</span>
    <span class="spacer"></span>
    <button class="btn" onclick={() => void run(() => ipc.vaultLock())}>Lock Now</button>
  </div>

  <h3>Stored secrets</h3>
  {#if entries.length > 4}
    <input class="filter" type="search" bind:value={filter} placeholder="Filter" aria-label="Filter secrets" />
  {/if}
  <div class="list">
    {#each shown as e (e.key)}
      <div class="row">
        <span class="kind">{e.kind}</span>
        <span class="target" title={e.target}>{e.target}</span>
        {#if revealed[e.key] !== undefined}<code class="secret">{revealed[e.key]}</code>{/if}
        <button class="btn small" onclick={() => void toggleReveal(e.key)}>{revealed[e.key] !== undefined ? 'Hide' : 'Show'}</button>
        <button class="btn small danger" onclick={() => void remove(e.key)}>Delete</button>
      </div>
    {:else}
      <p class="none">
        {entries.length ? 'Nothing matches.' : 'Nothing saved yet. Tick “Save password” when connecting, or add a password in a profile.'}
      </p>
    {/each}
  </div>

  <h3>Options</h3>
  <div class="line">
    <div class="label"><span>Lock automatically</span><small>When the vault hasn't been used for a while.</small></div>
    <select
      value={settings.current.vault.auto_lock_minutes}
      onchange={(e) => settings.update((x) => (x.vault.auto_lock_minutes = Number((e.target as HTMLSelectElement).value)))}
    >
      {#each AUTO_LOCK as [m, label] (m)}<option value={m}>{label}</option>{/each}
    </select>
  </div>
  <label class="line">
    <div class="label">
      <span>Unlock automatically on {THIS_DEVICE}</span><small>Keeps the master password in the {KEYCHAIN}, so you're never asked.</small>
    </div>
    <input type="checkbox" checked={status.remembered} onchange={onRememberToggle} />
  </label>
  {#if form === 'remember'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), pw && run(() => ipc.vaultSetRemembered(pw)))}>
      <label><span>Master password</span><input type="password" bind:value={pw} autocomplete="current-password" /></label>
      <div class="actions">
        <button type="button" class="btn" onclick={() => (form = null)}>Cancel</button>
        <button class="btn primary" disabled={!pw || busy}>Turn On</button>
      </div>
    </form>
  {/if}
  <div class="line">
    <div class="label"><span>Master password</span></div>
    <button class="btn" onclick={() => openForm('change')}>Change…</button>
  </div>
  {#if form === 'change'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), oldPw && newPasswordOk && run(() => ipc.vaultChangePassword(oldPw, pw)))}>
      <label><span>Current password</span><input type="password" bind:value={oldPw} autocomplete="current-password" /></label>
      <label><span>New password</span><input type="password" bind:value={pw} autocomplete="new-password" /></label>
      <label><span>Repeat new password</span><input type="password" bind:value={pw2} autocomplete="new-password" /></label>
      {#if newPasswordProblem}<p class="problem">{newPasswordProblem}</p>{/if}
      <div class="actions">
        <button type="button" class="btn" onclick={() => (form = null)}>Cancel</button>
        <button class="btn primary" disabled={!oldPw || !newPasswordOk || busy}>{busy ? 'Saving…' : 'Change Password'}</button>
      </div>
    </form>
  {/if}
  <div class="line">
    <div class="label">
      <span>Turn off the vault</span><small>Moves the stored secrets back to the {KEYCHAIN} and deletes the vault file.</small>
    </div>
    <button class="btn danger" onclick={() => openForm('disable')}>Turn Off…</button>
  </div>
  {#if form === 'disable'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), pw && run(() => ipc.vaultDisable(pw)))}>
      <label><span>Master password</span><input type="password" bind:value={pw} autocomplete="current-password" /></label>
      <div class="actions">
        <button type="button" class="btn" onclick={() => (form = null)}>Cancel</button>
        <button class="btn primary" disabled={!pw || busy}>{busy ? 'Working…' : 'Turn Off Vault'}</button>
      </div>
    </form>
  {/if}
{/if}

<style>
  h2 {
    margin: 0 0 6px;
    font-size: 20px;
    font-weight: 600;
  }
  .intro {
    margin: 0 0 18px;
    color: var(--fg-muted);
    line-height: 1.5;
  }
  h3 {
    margin: 26px 0 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .hero {
    display: grid;
    justify-items: center;
    gap: 6px;
    padding: 28px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
    text-align: center;
    color: var(--fg-muted);
  }
  .hero :global(svg) {
    color: var(--accent);
  }
  .hero h3 {
    margin: 6px 0 0;
    font-size: 15px;
    text-transform: none;
    letter-spacing: 0;
    color: var(--fg);
  }
  .hero p {
    max-width: 460px;
    margin: 0 0 10px;
    line-height: 1.5;
  }
  .card {
    display: grid;
    gap: 10px;
    max-width: 460px;
    margin: 12px 0;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-elevated);
  }
  .card label {
    display: grid;
    gap: 5px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .card .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    line-height: 1.4;
  }
  .check input {
    margin-top: 1px;
    flex: none;
  }
  .problem {
    margin: 0;
    color: var(--danger);
    font-size: 12px;
  }
  .warn {
    margin: 0;
    font-size: 12px;
    color: #e0af68;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .status {
    display: flex;
    align-items: center;
  }
  .pill {
    padding: 3px 10px;
    border-radius: 20px;
    font-size: 12px;
    color: var(--good);
    background: rgba(var(--good-rgb), 0.14);
  }
  .spacer {
    flex: 1;
  }
  .filter {
    width: 100%;
    margin-bottom: 8px;
  }
  .list {
    border: 1px solid var(--border);
    border-radius: 9px;
    padding: 4px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 0 8px;
    border-radius: 6px;
  }
  .row:hover {
    background: var(--bg-hover);
  }
  .kind {
    flex: none;
    width: 108px;
    font-size: 11.5px;
    color: var(--fg-muted);
  }
  .target {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: Menlo, Consolas, monospace;
    font-size: 12px;
  }
  .secret {
    max-width: 30%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 2px 6px;
    border-radius: 4px;
    background: var(--bg);
    font-size: 12px;
    user-select: text;
    -webkit-user-select: text;
  }
  .none {
    margin: 0;
    padding: 10px;
    color: var(--fg-muted);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 24px;
    min-height: 48px;
    padding: 8px 0;
    border-bottom: 1px solid rgba(var(--border-rgb), 0.6);
  }
  .label {
    display: grid;
    gap: 2px;
    flex: 1;
  }
  .label small {
    color: var(--fg-muted);
    font-size: 12px;
  }
  select {
    width: 200px;
  }
  .error {
    display: flex;
    gap: 8px;
    margin-bottom: 14px;
    padding: 8px 10px;
    border-radius: 7px;
    border-left: 3px solid var(--danger);
    background: var(--bg-elevated);
  }
  .error span {
    flex: 1;
  }
  .x {
    border: 0;
    background: none;
    color: var(--fg-muted);
  }
</style>
