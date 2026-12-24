<script lang="ts">
  import { isMac } from '../platform';
  import CornerLeftUp from '@lucide/svelte/icons/corner-left-up';
  import File from '@lucide/svelte/icons/file';
  import FileSymlink from '@lucide/svelte/icons/file-symlink';
  import Folder from '@lucide/svelte/icons/folder';
  import FolderPlus from '@lucide/svelte/icons/folder-plus';
  import FolderUp from '@lucide/svelte/icons/folder-up';
  import Funnel from '@lucide/svelte/icons/funnel';
  import House from '@lucide/svelte/icons/house';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import SquareTerminal from '@lucide/svelte/icons/square-terminal';
  import Upload from '@lucide/svelte/icons/upload';
  import X from '@lucide/svelte/icons/x';
  import { onMount, tick } from 'svelte';
  import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { writeText } from '@tauri-apps/plugin-clipboard-manager';
  import * as ipc from '../ipc';
  import { popupMenu, type MenuSpec } from '../menus';
  import { registry } from '../terminal/registry';
  import { confirmDialog } from '../ui.svelte';
  import { workspace } from '../workspace/workspace.svelte';
  import { badName, formatDate, formatSize, joinPath, modeString, parentPath, parseMode, pathSegments } from './format';
  import { sftp } from './sftp.svelte';
  import TransferList from './TransferList.svelte';

  let { paneId }: { paneId: string } = $props();

  /** The pane's current session (changes when it reconnects). */
  const sessionId = $derived.by(() => {
    void workspace.revision;
    return registry.sessionId(paneId);
  });

  let panel: HTMLDivElement;
  let list = $state<HTMLDivElement>();
  let path = $state<string | null>(null);
  let home = $state('');
  let entries = $state<ipc.RemoteEntry[] | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  /** An action failed (the listing itself is fine). */
  let notice = $state<string | null>(null);
  let selected = $state<Set<string>>(new Set());
  let anchor: string | null = null;
  let filter = $state('');
  let showFilter = $state(false);
  let editingPath = $state<string | null>(null);
  /** Inline form: new folder, rename, or permissions. */
  let form = $state<{ kind: 'mkdir' | 'rename' | 'chmod'; target?: ipc.RemoteEntry; value: string } | null>(null);
  let formError = $state<string | null>(null);

  const terminalCwd = $derived(sftp.cwd[paneId] ?? null);
  const visible = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return (entries ?? []).filter((e) => !q || e.name.toLowerCase().includes(q));
  });
  const segments = $derived(path ? pathSegments(path) : []);
  const dropHere = $derived(sftp.dragOver?.paneId === paneId);
  const transfers = $derived(sftp.transfers.filter((t) => t.session === sessionId));

  const isDir = (e: ipc.RemoteEntry) => e.kind === 'dir' || e.link_to_dir;
  const full = (name: string) => joinPath(path ?? '/', name);

  // (Re)open SFTP whenever the pane gets a new session.
  let openedFor: string | null = null;
  $effect(() => {
    const sid = sessionId;
    if (!sid || sid === openedFor) return;
    openedFor = sid;
    void start(sid, false);
  });

  async function start(sid: string, fresh: boolean) {
    loading = true;
    error = null;
    try {
      home = (await ipc.sftpOpen(sid, fresh)).home;
      if (sid !== sessionId) return;
      const first = path ?? terminalCwd ?? home;
      await navigate(first).catch(() => navigate(home));
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  async function navigate(to: string, keepSelection = false) {
    const sid = sessionId;
    if (!sid) return;
    loading = true;
    try {
      const result = await ipc.sftpList(sid, to);
      if (sid !== sessionId) return;
      const changedDir = to !== path;
      path = to;
      entries = result;
      error = null;
      if (changedDir) {
        filter = '';
        showFilter = false;
      }
      if (!keepSelection || changedDir) {
        selected = new Set();
        anchor = null;
      } else {
        const names = new Set(result.map((e) => e.name));
        selected = new Set([...selected].filter((n) => names.has(n)));
      }
    } catch (e) {
      if (path === null) throw e;
      notice = String(e);
    } finally {
      loading = false;
    }
  }

  const refresh = () => (path ? navigate(path, true) : sessionId ? start(sessionId, true) : undefined);

  onMount(() => {
    const stopDrops = sftp.acceptDrops(paneId, (paths, dir) => void upload(paths, dir ?? path));
    const stopUploads = sftp.onUploaded((session, dir) => {
      if (session === sessionId && dir === path) void navigate(dir, true);
    });
    list?.focus();
    return () => {
      stopDrops();
      stopUploads();
      if (openedFor) void ipc.sftpClose(openedFor);
    };
  });

  function close() {
    void sftp.toggle(paneId, false).then(() => {
      if (sftp.isOpen(paneId)) list?.focus();
    });
  }

  // ---- selection

  function click(e: MouseEvent, entry: ipc.RemoteEntry) {
    if (e.metaKey || e.ctrlKey) {
      const next = new Set(selected);
      if (next.has(entry.name)) next.delete(entry.name);
      else next.add(entry.name);
      selected = next;
      anchor = entry.name;
      return;
    }
    if (e.shiftKey && anchor) {
      const names = visible.map((v) => v.name);
      const [a, b] = [names.indexOf(anchor), names.indexOf(entry.name)].sort((x, y) => x - y);
      if (a >= 0) {
        selected = new Set(names.slice(a, b + 1));
        return;
      }
    }
    selected = new Set([entry.name]);
    anchor = entry.name;
  }

  function activate(entry: ipc.RemoteEntry) {
    if (isDir(entry)) void navigate(full(entry.name));
    else void download([entry]);
  }

  const selectedEntries = () => visible.filter((e) => selected.has(e.name));

  function keydown(e: KeyboardEvent) {
    if (form || editingPath !== null) return;
    const names = visible.map((v) => v.name);
    const at = anchor ? names.indexOf(anchor) : -1;
    // ⌘ on macOS, Ctrl elsewhere. The parent folder: ⌘↑, or Alt+↑ like File Explorer.
    const mod = isMac ? e.metaKey : e.ctrlKey;
    const parentKey = e.key === 'ArrowUp' && (isMac ? e.metaKey : e.altKey);
    if (parentKey) {
      e.preventDefault();
      goUp();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!names.length) return;
      const next = e.key === 'ArrowDown' ? Math.min(names.length - 1, at + 1) : Math.max(0, at - 1);
      anchor = names[next];
      selected = new Set([anchor]);
      list?.querySelector(`[data-name="${CSS.escape(anchor)}"]`)?.scrollIntoView({ block: 'nearest' });
    } else if (e.key === 'Enter') {
      const sel = selectedEntries();
      if (sel.length === 1) activate(sel[0]);
    } else if ((e.key === 'Backspace' && mod) || e.key === 'Delete') {
      e.preventDefault();
      void remove(selectedEntries());
    } else if (e.key === 'Backspace' && path && path !== '/') {
      goUp();
    } else if (e.key === 'a' && mod) {
      e.preventDefault();
      selected = new Set(names);
    } else if (e.key === 'f' && mod) {
      e.preventDefault();
      showFilter = true;
    } else if (e.key === 'Escape') {
      if (showFilter) {
        showFilter = false;
        filter = '';
      } else close();
    }
  }

  // The Find command (⌘F), when the focus is in this panel: filter the files.
  $effect(() => {
    const openFilter = async () => {
      showFilter = true;
      await tick();
      const input = panel.querySelector<HTMLInputElement>('.bar input');
      input?.focus();
      input?.select();
    };
    panel.addEventListener('sftp-filter', openFilter);
    return () => panel.removeEventListener('sftp-filter', openFilter);
  });

  function goUp() {
    if (path && path !== '/') void navigate(parentPath(path));
  }

  // ---- path bar

  async function confirmPath() {
    const typed = editingPath?.trim();
    editingPath = null;
    if (!typed || !sessionId) return;
    const resolved = await ipc.sftpResolve(sessionId, typed).catch(() => null);
    if (resolved) void navigate(resolved);
    else notice = `${typed} doesn't exist.`;
  }

  // ---- actions

  function startForm(kind: 'mkdir' | 'rename' | 'chmod', target?: ipc.RemoteEntry) {
    formError = null;
    const value =
      kind === 'rename' ? (target?.name ?? '') : kind === 'chmod' ? ((target?.mode ?? 0o644).toString(8).padStart(3, '0')) : '';
    form = { kind, target, value };
  }

  async function submitForm() {
    if (!form || !sessionId || !path) return;
    const { kind, target, value } = form;
    try {
      if (kind === 'chmod') {
        const mode = parseMode(value);
        if (mode === null) return void (formError = 'Use octal digits, like 644 or 755.');
        await ipc.sftpChmod(sessionId, full(target!.name), mode);
      } else {
        const problem = badName(value);
        if (problem) return void (formError = problem);
        const name = value.trim();
        if (kind === 'mkdir') await ipc.sftpMkdir(sessionId, full(name));
        else if (name !== target!.name) await ipc.sftpRename(sessionId, full(target!.name), full(name));
        selected = new Set([name]);
        anchor = name;
      }
      form = null;
      await navigate(path, true);
      list?.focus();
    } catch (e) {
      formError = String(e);
    }
  }

  async function remove(items: ipc.RemoteEntry[]) {
    if (!items.length || !sessionId || !path) return;
    const what = items.length === 1 ? `“${items[0].name}”` : `${items.length} items`;
    const folders = items.some((i) => i.kind === 'dir');
    const ok = await confirmDialog(
      `Delete ${what}?`,
      `${folders ? 'Folders are deleted with everything in them. ' : ''}This can't be undone.`,
      'Delete',
    );
    list?.focus();
    if (!ok) return;
    try {
      await ipc.sftpDelete(sessionId, items.map((i) => full(i.name)));
    } catch (e) {
      notice = String(e);
    }
    await navigate(path, true);
  }

  async function download(items: ipc.RemoteEntry[]) {
    const sid = sessionId;
    if (!items.length || !sid || !path) return;
    const defaultDir = sftp.downloadDir ?? (await ipc.sftpDownloadsDir().catch(() => null)) ?? undefined;
    try {
      if (items.length === 1 && !isDir(items[0])) {
        const name = items[0].name;
        const dest = await saveDialog({ defaultPath: defaultDir ? `${defaultDir}/${name}` : name, title: `Download ${name}` });
        if (!dest) return;
        sftp.downloadDir = dest.slice(0, dest.lastIndexOf('/')) || null;
        await ipc.sftpDownload(sid, full(name), { localPath: dest });
      } else {
        const dir = await openDialog({ directory: true, defaultPath: defaultDir, title: 'Download to…' });
        if (typeof dir !== 'string') return;
        sftp.downloadDir = dir;
        for (const item of items) await ipc.sftpDownload(sid, full(item.name), { localDir: dir });
      }
    } catch (e) {
      notice = String(e);
    } finally {
      list?.focus();
    }
  }

  async function pickUpload(folders: boolean) {
    const picked = await openDialog({ multiple: true, directory: folders, title: folders ? 'Upload folders' : 'Upload files' });
    list?.focus();
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    if (paths.length) await upload(paths, path);
  }

  /** Upload local files/folders into `dir`, asking before replacing anything. */
  async function upload(paths: string[], dir: string | null) {
    const sid = sessionId;
    if (!sid || !dir || !paths.length) return;
    try {
      const existing = dir === path && entries ? entries : await ipc.sftpList(sid, dir);
      const taken = new Set(existing.map((e) => e.name));
      const clashes = paths.map((p) => p.split('/').pop() ?? p).filter((n) => taken.has(n));
      if (clashes.length) {
        const what = clashes.length === 1 ? `“${clashes[0]}” already exists` : `${clashes.length} items already exist`;
        const ok = await confirmDialog('Replace existing files?', `${what} in ${dir}. Replace?`, 'Replace');
        list?.focus();
        if (!ok) return;
      }
      for (const p of paths) await ipc.sftpUpload(sid, p, dir);
    } catch (e) {
      notice = String(e);
    }
  }

  function copyPaths(items: ipc.RemoteEntry[]) {
    void writeText(items.map((i) => full(i.name)).join('\n'));
  }

  function rowMenu(e: MouseEvent, entry: ipc.RemoteEntry) {
    e.preventDefault();
    e.stopPropagation();
    if (!selected.has(entry.name)) {
      selected = new Set([entry.name]);
      anchor = entry.name;
    }
    const items = selectedEntries();
    const one = items.length === 1;
    const spec: MenuSpec[] = [
      ...(one && isDir(entry) ? [{ text: 'Open', action: () => activate(entry) }] : []),
      { text: one ? 'Download…' : `Download ${items.length} Items…`, action: () => void download(items) },
      'separator',
      { text: 'Rename…', enabled: one, action: () => startForm('rename', entry) },
      { text: 'Permissions…', enabled: one && entry.mode !== null, action: () => startForm('chmod', entry) },
      { text: one ? 'Copy Path' : 'Copy Paths', action: () => copyPaths(items) },
      'separator',
      { text: one ? 'Delete' : `Delete ${items.length} Items`, action: () => void remove(items) },
    ];
    void popupMenu(spec);
  }

  function blankMenu(e: MouseEvent) {
    e.preventDefault();
    selected = new Set();
    void popupMenu([
      { text: 'New Folder…', action: () => startForm('mkdir') },
      { text: 'Upload Files…', action: () => void pickUpload(false) },
      { text: 'Upload Folders…', action: () => void pickUpload(true) },
      'separator',
      { text: 'Refresh', action: () => void refresh() },
      { text: 'Copy Folder Path', enabled: !!path, action: () => path && void writeText(path) },
    ]);
  }

  // ---- resizing (drag the bottom edge)

  function startResize(e: PointerEvent) {
    e.preventDefault();
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const box = panel.parentElement!.getBoundingClientRect();
    const move = (ev: PointerEvent) => sftp.setHeight((ev.clientY - box.top) / box.height);
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
  }

  function icon(e: ipc.RemoteEntry): string {
    if (isDir(e)) return 'dir';
    if (e.kind === 'link') return 'link';
    return 'file';
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="sftp"
  class:drop={dropHere && !sftp.dragOver?.dir}
  bind:this={panel}
  data-sftp-pane={paneId}
  style="height: {sftp.height * 100}%"
  onkeydown={(e) => e.stopPropagation()}
>
  <div class="header">
    {#if editingPath !== null}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="path-input"
        autofocus
        spellcheck="false"
        bind:value={editingPath}
        onkeydown={(e) => {
          if (e.key === 'Enter') void confirmPath();
          if (e.key === 'Escape') editingPath = null;
        }}
        onblur={() => (editingPath = null)}
      />
    {:else}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="crumbs" title="Double-click to type a path" ondblclick={() => (editingPath = path ?? '')}>
        <button class="crumb root" onclick={() => void navigate('/')}>SFTP</button>
        {#each segments as s (s.path)}
          <span class="sep">/</span>
          <button class="crumb" onclick={() => void navigate(s.path)}>{s.name}</button>
        {/each}
        <span class="fill"></span>
      </div>
    {/if}
    <div class="tools">
      {#if terminalCwd && terminalCwd !== path}
        <button class="tool" title="Go to the terminal's folder ({terminalCwd})" onclick={() => void navigate(terminalCwd)}>
          <SquareTerminal size={15} aria-hidden="true" />
        </button>
      {/if}
      <button class="tool" title="Home ({home})" disabled={!home} onclick={() => void navigate(home)}>
        <House size={15} aria-hidden="true" />
      </button>
      <button class="tool" title="Refresh" onclick={() => void refresh()}>
        <RefreshCw size={15} aria-hidden="true" class={loading ? 'spin' : ''} />
      </button>
      <button class="tool" class:on={showFilter} title="Filter ({isMac ? '⌘F' : 'Ctrl+F'})" onclick={() => ((showFilter = !showFilter), (filter = ''))}>
        <Funnel size={15} aria-hidden="true" />
      </button>
      <button class="tool" title="New folder" onclick={() => startForm('mkdir')}>
        <FolderPlus size={15} aria-hidden="true" />
      </button>
      <button class="tool label" title="Upload files" onclick={() => void pickUpload(false)}>
        <Upload size={15} aria-hidden="true" />
        Upload
      </button>
      <button class="tool" title="Upload folder" onclick={() => void pickUpload(true)}>
        <FolderUp size={15} aria-hidden="true" />
      </button>
      <button class="tool" title="Close SFTP (Esc)" onclick={close}>
        <X size={15} strokeWidth={2} aria-hidden="true" />
      </button>
    </div>
  </div>

  {#if showFilter}
    <div class="bar">
      <!-- svelte-ignore a11y_autofocus -->
      <input
        autofocus
        placeholder="Filter this folder"
        spellcheck="false"
        bind:value={filter}
        onkeydown={(e) => {
          if (e.key === 'Escape') ((showFilter = false), (filter = ''), list?.focus());
          if (e.key === 'ArrowDown' || e.key === 'Enter') list?.focus();
        }}
      />
    </div>
  {/if}

  {#if form}
    <form
      class="bar"
      onsubmit={(e) => {
        e.preventDefault();
        void submitForm();
      }}
    >
      <span class="form-label">
        {form.kind === 'mkdir' ? 'New folder' : form.kind === 'rename' ? `Rename “${form.target?.name}”` : `Permissions of “${form.target?.name}”`}
      </span>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        autofocus
        spellcheck="false"
        bind:value={form.value}
        placeholder={form.kind === 'chmod' ? '644' : 'Name'}
        class:mode={form.kind === 'chmod'}
        onkeydown={(e) => {
          if (e.key === 'Escape') ((form = null), list?.focus());
        }}
      />
      {#if form.kind === 'chmod'}
        <code class="preview">{parseMode(form.value) !== null ? modeString({ kind: form.target?.kind ?? 'file', mode: parseMode(form.value) }) : '—'}</code>
      {/if}
      <button class="btn small primary" type="submit">{form.kind === 'mkdir' ? 'Create' : form.kind === 'rename' ? 'Rename' : 'Apply'}</button>
      <button class="btn small" type="button" onclick={() => ((form = null), list?.focus())}>Cancel</button>
      {#if formError}<span class="form-error">{formError}</span>{/if}
    </form>
  {/if}

  {#if notice}
    <div class="notice">
      <span>{notice}</span>
      <button class="tool" title="Dismiss" onclick={() => (notice = null)}>
        <X size={13} strokeWidth={2} aria-hidden="true" />
      </button>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="list" tabindex="0" bind:this={list} onkeydown={keydown} oncontextmenu={blankMenu}>
    {#if !sessionId}
      <div class="empty">Not connected. Press Enter in the terminal to reconnect.</div>
    {:else if error}
      <div class="empty error">
        <p>{error}</p>
        <button class="btn small" onclick={() => sessionId && void start(sessionId, true)}>Try again</button>
      </div>
    {:else if entries === null}
      <div class="empty">Connecting…</div>
    {:else}
      {#if path !== '/' && !filter}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="row up" role="button" tabindex="-1" ondblclick={goUp} onclick={goUp}>
          <span class="icon"><CornerLeftUp size={15} aria-hidden="true" /></span>
          <span class="name">..</span>
        </div>
      {/if}
      {#each visible as e (e.name)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="row"
          class:selected={selected.has(e.name)}
          class:target={sftp.dragOver?.paneId === paneId && sftp.dragOver.dir === full(e.name)}
          role="option"
          aria-selected={selected.has(e.name)}
          tabindex="-1"
          data-name={e.name}
          data-sftp-dir={isDir(e) ? full(e.name) : undefined}
          onclick={(ev) => click(ev, e)}
          ondblclick={() => activate(e)}
          oncontextmenu={(ev) => rowMenu(ev, e)}
        >
          <span class="icon {icon(e)}">
            {#if icon(e) === 'dir'}
              <Folder size={16} strokeWidth={1.6} aria-hidden="true" fill="currentColor" fill-opacity="0.18" />
            {:else}
              {#if e.kind === 'link'}<FileSymlink size={16} strokeWidth={1.6} aria-hidden="true" />{:else}<File size={16} strokeWidth={1.6} aria-hidden="true" />{/if}
            {/if}
          </span>
          <span class="name" title={e.name}>{e.name}</span>
          <span class="size">{isDir(e) ? '' : formatSize(e.size)}</span>
          <span class="date">{formatDate(e.modified)}</span>
          <span class="mode">{modeString(e)}</span>
        </div>
      {:else}
        <div class="empty">{filter ? `Nothing here matches “${filter}”.` : 'This folder is empty. Drop files here to upload them.'}</div>
      {/each}
    {/if}
  </div>

  {#if transfers.length}
    <TransferList {transfers} onClear={() => sessionId && sftp.clearFinished(sessionId)} />
  {/if}

  {#if dropHere && !sftp.dragOver?.dir}
    <div class="drop-hint">Drop to upload to {path}</div>
  {/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="resize" onpointerdown={startResize}></div>
</div>

<style>
  .sftp {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    min-height: 140px;
    z-index: 4;
    display: flex;
    flex-direction: column;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
    box-shadow: 0 8px 24px #00000055;
    font-size: 12.5px;
  }
  .sftp.drop {
    outline: 2px dashed var(--accent);
    outline-offset: -4px;
  }
  .header {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 6px 0 10px;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .crumbs {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    overflow: hidden;
    white-space: nowrap;
    height: 100%;
  }
  .crumbs .fill {
    flex: 1;
    align-self: stretch;
  }
  .crumb {
    background: none;
    border: none;
    color: var(--fg);
    font: inherit;
    padding: 2px 4px;
    border-radius: 4px;
    cursor: default;
    overflow: hidden;
    text-overflow: ellipsis;
    flex-shrink: 1;
    min-width: 0;
  }
  .crumb:hover {
    background: var(--bg-hover);
  }
  .crumb.root {
    color: var(--accent);
    font-weight: 600;
    flex-shrink: 0;
  }
  .sep {
    color: var(--fg-muted);
    padding: 0 1px;
  }
  .path-input {
    flex: 1;
    height: 24px;
    font-family: var(--mono, Menlo, Consolas, monospace);
    font-size: 12px;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }
  .tool {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    min-width: 24px;
    padding: 0 5px;
    justify-content: center;
    background: none;
    border: none;
    border-radius: 5px;
    color: var(--fg-muted);
    font: inherit;
    font-size: 12px;
  }
  .tool:hover:not(:disabled),
  .tool.on {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .tool:disabled {
    opacity: 0.4;
  }
  .tool.label {
    padding: 0 8px 0 6px;
    color: var(--fg);
  }
  .tool :global(.spin) {
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .bar input {
    flex: 1;
    height: 26px;
    font-size: 12.5px;
  }
  .bar input.mode {
    flex: 0 0 70px;
    font-family: Menlo, Consolas, monospace;
  }
  .form-label {
    color: var(--fg-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 40%;
  }
  .preview {
    color: var(--fg-muted);
    font-size: 12px;
    flex: 1;
  }
  .form-error {
    color: var(--danger);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .notice {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px 5px 10px;
    background: linear-gradient(rgba(var(--danger-rgb), 0.14), rgba(var(--danger-rgb), 0.14)), var(--bg-chrome);
    color: var(--fg);
    flex-shrink: 0;
  }
  .notice span {
    flex: 1;
  }
  .list {
    flex: 1;
    overflow-y: auto;
    outline: none;
    padding: 4px 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 26px;
    padding: 0 12px;
    cursor: default;
    user-select: none;
  }
  .row:hover {
    background: var(--bg-hover);
  }
  .row.selected {
    background: rgba(var(--accent-rgb), 0.22);
  }
  .list:focus .row.selected {
    background: rgba(var(--accent-rgb), 0.34);
  }
  .row.target {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .icon {
    display: inline-flex;
    color: var(--fg-muted);
    flex-shrink: 0;
  }
  .icon.dir {
    color: var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.up .name {
    color: var(--fg-muted);
  }
  .size,
  .date,
  .mode {
    color: var(--fg-muted);
    white-space: nowrap;
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }
  .size {
    width: 70px;
    text-align: right;
  }
  .date {
    width: 100px;
    text-align: right;
  }
  .mode {
    width: 84px;
    font-family: Menlo, Consolas, monospace;
    font-size: 11px;
  }
  .empty {
    padding: 18px;
    color: var(--fg-muted);
    text-align: center;
  }
  .empty.error p {
    color: var(--danger);
    margin: 0 0 10px;
  }
  .drop-hint {
    position: absolute;
    bottom: 12px;
    left: 50%;
    transform: translateX(-50%);
    padding: 5px 12px;
    border-radius: 6px;
    background: var(--accent);
    color: var(--bg);
    font-weight: 600;
    pointer-events: none;
  }
  .resize {
    position: absolute;
    left: 0;
    right: 0;
    bottom: -4px;
    height: 7px;
    cursor: row-resize;
    z-index: 1;
  }
  @media (max-width: 560px) {
    .mode,
    .date {
      display: none;
    }
  }
</style>
