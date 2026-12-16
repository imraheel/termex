<script lang="ts">
  import { isMac, KEYCHAIN, OTHER_DEVICE, THIS_DEVICE, YOUR_DEVICES } from '../platform';
  import Cloud from '@lucide/svelte/icons/cloud';
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import * as ipc from '../ipc';
  import { ago, reportSummary, sync } from './sync.svelte';

  const MIN_LEN = 8;

  let error = $state<string | null>(null);
  let busy = $state(false);
  // Re-render "5 minutes ago" now and then.
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  $effect(() => {
    void sync.init().catch((e) => (error = String(e)));
  });

  const status = $derived(sync.status);

  // ---- setup
  let step = $state<null | 'token' | 'passphrase'>(null);
  let token = $state('');
  let check = $state<ipc.SyncTokenCheck | null>(null);
  let pw = $state('');
  let pw2 = $state('');
  let includeSecrets = $state(false);

  // ---- forms when set up
  let form = $state<null | 'change' | 'off'>(null);
  let deleteRemote = $state(false);
  let deviceName = $state('');
  $effect(() => {
    deviceName = status.device;
  });

  const joining = $derived(!!check?.existing);
  const newPassphraseProblem = $derived(
    pw.length > 0 && pw.length < MIN_LEN
      ? `At least ${MIN_LEN} characters.`
      : pw2.length > 0 && pw !== pw2
        ? "The passphrases don't match."
        : null,
  );
  const newPassphraseOk = $derived(pw.length >= MIN_LEN && pw === pw2);

  function reset() {
    step = null;
    form = null;
    token = pw = pw2 = '';
    check = null;
    includeSecrets = false;
    deleteRemote = false;
  }

  async function run(op: () => Promise<ipc.SyncStatus | void>, after?: () => void) {
    busy = true;
    error = null;
    try {
      const s = await op();
      if (s) sync.set(s);
      after?.();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  const checkToken = () =>
    run(
      async () => {
        check = await ipc.syncCheckToken(token);
      },
      () => (step = 'passphrase'),
    );

  const setUp = () =>
    run(
      () => ipc.syncSetup(token, pw, check?.existing?.id ?? null, includeSecrets),
      reset,
    );

  const PHASE: Record<ipc.SyncPhase, { text: string; tone: 'good' | 'busy' | 'bad' }> = {
    off: { text: 'Off', tone: 'busy' },
    idle: { text: 'Up to date', tone: 'good' },
    syncing: { text: 'Syncing…', tone: 'busy' },
    error: { text: "Couldn't sync", tone: 'bad' },
    passphrase: { text: 'Passphrase needed', tone: 'bad' },
    token: { text: 'GitHub sign-in needed', tone: 'bad' },
  };
  const phase = $derived(PHASE[status.phase]);
  const summary = $derived(reportSummary(status.report));
</script>

<h2>Sync</h2>
<p class="intro">
  Keep your connections and settings the same on all {YOUR_DEVICES}. Everything is encrypted on {THIS_DEVICE} with a
  passphrase only you know, then stored in a secret gist in your GitHub account.
</p>

{#if error}<div class="error" role="alert"><span>{error}</span><button class="x" aria-label="Dismiss" onclick={() => (error = null)}>✕</button></div>{/if}

{#if status.phase === 'off'}
  {#if step === null}
    <div class="hero">
      <Cloud size={40} strokeWidth={1.4} aria-hidden="true" />
      <h3>Sync is off</h3>
      <p>
        You'll need a GitHub account and a token that can only create and edit gists. GitHub only ever sees
        encrypted data.
      </p>
      <button class="btn primary" onclick={() => (step = 'token')}>Set Up Sync</button>
    </div>
  {:else if step === 'token'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), token.trim() && checkToken())}>
      <h4>1. Connect to GitHub</h4>
      <p class="help">
        Create a personal access token with only the <b>gist</b> scope, and paste it here. It's kept in the
        {isMac ? 'macOS Keychain' : KEYCHAIN}.
      </p>
      <button type="button" class="btn link-btn" onclick={() => void ipc.syncOpenTokenPage()}>
        Create a token on GitHub <ExternalLink size={12} aria-hidden="true" />
      </button>
      <label>
        <span>Token</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input type="password" bind:value={token} placeholder="ghp_…" autocomplete="off" spellcheck="false" autofocus />
      </label>
      <div class="actions">
        <button type="button" class="btn" onclick={reset}>Cancel</button>
        <button class="btn primary" disabled={!token.trim() || busy}>{busy ? 'Checking…' : 'Continue'}</button>
      </div>
    </form>
  {:else}
    <form
      class="card"
      onsubmit={(e) => (e.preventDefault(), (joining ? pw.length > 0 : newPassphraseOk) && setUp())}
    >
      <h4>2. {joining ? 'Enter your sync passphrase' : 'Choose a sync passphrase'}</h4>
      <p class="help">
        Signed in as <b>@{check?.login}</b>.
        {#if joining}
          This account already has Termex sync data, last updated {ago(Date.parse(check?.existing?.updated_at ?? ''), now)}.
          Enter the passphrase you chose on your other {isMac ? 'Mac' : 'computer'}. Your profiles here are kept and merged in.
        {:else}
          It encrypts everything before it leaves {THIS_DEVICE}. You'll enter it once on each of {YOUR_DEVICES}.
        {/if}
      </p>
      <label>
        <span>Passphrase</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input type="password" bind:value={pw} autocomplete={joining ? 'current-password' : 'new-password'} autofocus />
      </label>
      {#if !joining}
        <label><span>Repeat it</span><input type="password" bind:value={pw2} autocomplete="new-password" /></label>
        {#if newPassphraseProblem}<p class="problem">{newPassphraseProblem}</p>{/if}
      {/if}
      <label class="check">
        <input type="checkbox" bind:checked={includeSecrets} />
        <span>Also sync saved passwords and key passphrases (encrypted like everything else)</span>
      </label>
      {#if !joining}
        <p class="warn">There is no way to recover the synced data if you forget the passphrase.</p>
      {/if}
      <div class="actions">
        <button type="button" class="btn" onclick={reset}>Cancel</button>
        <button class="btn primary" disabled={busy || (joining ? !pw : !newPassphraseOk)}>
          {busy ? 'Setting up…' : 'Start Syncing'}
        </button>
      </div>
    </form>
  {/if}
{:else}
  <div class="status">
    <span class="pill {phase.tone}">● {phase.text}</span>
    <span class="meta">
      {#if status.login}GitHub @{status.login}{/if}
      {#if status.lastSync} · synced {ago(status.lastSync, now)}{/if}
    </span>
    <span class="spacer"></span>
    <button
      class="btn"
      disabled={busy || status.phase === 'syncing' || status.phase === 'passphrase' || status.phase === 'token'}
      onclick={() => void run(() => ipc.syncNow())}
    >
      <RefreshCw size={13} aria-hidden="true" class={status.phase === 'syncing' ? 'spin' : ''} />
      Sync Now
    </button>
  </div>

  {#if status.error && status.phase !== 'syncing'}
    <p class="problem block">{status.error}</p>
  {/if}

  {#if status.phase === 'passphrase'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), pw && run(() => ipc.syncUnlock(pw), reset))}>
      <p class="help">The sync passphrase is needed on {THIS_DEVICE} (it may have been changed on {OTHER_DEVICE}).</p>
      <label><span>Sync passphrase</span><input type="password" bind:value={pw} autocomplete="current-password" /></label>
      <div class="actions">
        <button class="btn primary" disabled={!pw || busy}>{busy ? 'Checking…' : 'Continue'}</button>
      </div>
    </form>
  {:else if status.phase === 'token'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), token.trim() && run(() => ipc.syncSetToken(token), reset))}>
      <p class="help">GitHub no longer accepts the token. Create a new one with the <b>gist</b> scope.</p>
      <button type="button" class="btn link-btn" onclick={() => void ipc.syncOpenTokenPage()}>
        Create a token on GitHub <ExternalLink size={12} aria-hidden="true" />
      </button>
      <label><span>New token</span><input type="password" bind:value={token} placeholder="ghp_…" autocomplete="off" /></label>
      <div class="actions">
        <button class="btn primary" disabled={!token.trim() || busy}>{busy ? 'Checking…' : 'Save Token'}</button>
      </div>
    </form>
  {/if}

  {#if summary || status.report?.conflicts.length}
    <h3>Last sync</h3>
    {#if summary}<p class="note">{summary}</p>{/if}
    {#if status.report?.conflicts.length}
      <div class="list">
        {#each status.report.conflicts as c (c.key)}
          <div class="row">
            <span>
              {c.label} was changed on more than one Mac. Kept the {c.keptDeletion ? 'deletion' : 'version'} from
              <b>{c.keptFrom}</b>.
            </span>
          </div>
        {/each}
      </div>
    {/if}
  {/if}

  <h3>What's synced</h3>
  <ul class="what">
    <li>Profiles and groups</li>
    <li>Imported color schemes</li>
    <li>Terminal, Window &amp; Tabs, Keyboard Shortcuts and Updates settings</li>
    <li class:off={!status.includeSecrets}>
      Saved passwords and key passphrases{status.includeSecrets ? '' : ' (off)'}
    </li>
  </ul>
  <p class="note">Shell settings, vault settings and open tabs stay on each Mac.</p>

  <h3>Options</h3>
  <label class="line">
    <div class="label">
      <span>Sync saved passwords</span>
      <small>From the {KEYCHAIN} or the vault (while it's unlocked).</small>
    </div>
    <input
      type="checkbox"
      checked={status.includeSecrets}
      onchange={(e) => void run(() => ipc.syncSetOptions(deviceName, (e.target as HTMLInputElement).checked))}
    />
  </label>
  <div class="line">
    <div class="label"><span>This Mac's name</span><small>Shown when two Macs change the same thing.</small></div>
    <input
      class="name"
      bind:value={deviceName}
      maxlength="64"
      onchange={() => void run(() => ipc.syncSetOptions(deviceName, status.includeSecrets))}
    />
  </div>
  <div class="line">
    <div class="label"><span>Sync passphrase</span><small>Your other Macs will ask for the new one.</small></div>
    <button class="btn" onclick={() => ((form = 'change'), (pw = pw2 = ''))}>Change…</button>
  </div>
  {#if form === 'change'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), newPassphraseOk && run(() => ipc.syncChangePassphrase(pw), reset))}>
      <label><span>New passphrase</span><input type="password" bind:value={pw} autocomplete="new-password" /></label>
      <label><span>Repeat it</span><input type="password" bind:value={pw2} autocomplete="new-password" /></label>
      {#if newPassphraseProblem}<p class="problem">{newPassphraseProblem}</p>{/if}
      <div class="actions">
        <button type="button" class="btn" onclick={reset}>Cancel</button>
        <button class="btn primary" disabled={!newPassphraseOk || busy}>{busy ? 'Re-encrypting…' : 'Change Passphrase'}</button>
      </div>
    </form>
  {/if}
  <div class="line">
    <div class="label">
      <span>Turn off sync</span><small>Your profiles and settings stay on {THIS_DEVICE}.</small>
    </div>
    <button class="btn danger" onclick={() => ((form = 'off'), (deleteRemote = false))}>Turn Off…</button>
  </div>
  {#if form === 'off'}
    <form class="card" onsubmit={(e) => (e.preventDefault(), run(() => ipc.syncDisconnect(deleteRemote), reset))}>
      <label class="check">
        <input type="checkbox" bind:checked={deleteRemote} />
        <span>Also delete the synced data from GitHub (your other Macs stop syncing too)</span>
      </label>
      <div class="actions">
        <button type="button" class="btn" onclick={reset}>Cancel</button>
        <button class="btn primary" disabled={busy}>{busy ? 'Working…' : 'Turn Off Sync'}</button>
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
  h4 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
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
    max-width: 480px;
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
  .help {
    margin: 0;
    line-height: 1.5;
    color: var(--fg-muted);
  }
  .link-btn {
    justify-self: start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .problem {
    margin: 0;
    color: var(--danger);
    font-size: 12px;
  }
  .problem.block {
    margin-top: 10px;
    line-height: 1.5;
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
    gap: 10px;
  }
  .status .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .pill {
    flex: none;
    padding: 3px 10px;
    border-radius: 20px;
    font-size: 12px;
  }
  .pill.good {
    color: var(--good);
    background: rgba(var(--good-rgb), 0.14);
  }
  .pill.busy {
    color: var(--fg-muted);
    background: var(--bg-elevated);
  }
  .pill.bad {
    color: var(--danger);
    background: rgba(var(--danger-rgb), 0.14);
  }
  .meta {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .spacer {
    flex: 1;
  }
  .status :global(.spin) {
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .note {
    margin: 6px 0 0;
    color: var(--fg-muted);
    line-height: 1.5;
  }
  .list {
    border: 1px solid var(--border);
    border-radius: 9px;
    padding: 4px;
  }
  .row {
    padding: 8px;
    line-height: 1.45;
  }
  .what {
    margin: 0;
    padding-left: 18px;
    line-height: 1.7;
  }
  .what .off {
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
  .name {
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
