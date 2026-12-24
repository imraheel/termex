<script lang="ts">
  import { onMount } from 'svelte';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import { Unicode11Addon } from '@xterm/addon-unicode11';
  import { WebglAddon } from '@xterm/addon-webgl';
  import { WebLinksAddon } from '@xterm/addon-web-links';
  import { SearchAddon } from '@xterm/addon-search';
  import FindBar from './FindBar.svelte';
  import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager';
  import '@xterm/xterm/css/xterm.css';
  import { vault } from '../vault/vault.svelte';
  import * as ipc from '../ipc';
  import { settings } from '../settings.svelte';
  import { cwdFromOsc7 } from '../sftp/format';
  import { sftp } from '../sftp/sftp.svelte';
  import { schemeById } from '../themes';
  import { dropPrompts, ui } from '../ui.svelte';
  import { workspace } from '../workspace/workspace.svelte';
  import { AckBatcher } from './flow';
  import { registry } from './registry';
  import { shortcuts } from '../shortcuts.svelte';
  import { isMac } from '../platform';

  interface Props {
    paneId: string;
    cwd: string | null;
    /** Remote pane: connect over SSH instead of starting a local shell. */
    ssh: ipc.SshTarget | null;
    /** Wait for Enter before connecting (restored SSH panes). */
    deferConnect: boolean;
    /** Saved profile of a remote pane: reconnects use its current settings. */
    profileId: string | null;
    /** In the active tab (and not hidden by zoom). */
    visible: boolean;
    focused: boolean;
    onFocus: () => void;
    /** The shell exited (or the user dismissed an error exit): remove this pane. */
    onClose: () => void;
    onTitle: (title: string) => void;
    onSession: (sessionId: string) => void;
    onContextMenu: (e: MouseEvent) => void;
    /** Changes whenever the pane's box changes (split, close, zoom, divider drag). */
    geometry: string;
  }
  let {
    paneId,
    cwd,
    ssh,
    deferConnect,
    profileId,
    visible,
    focused,
    onFocus,
    onClose,
    onTitle,
    onSession,
    onContextMenu,
    geometry,
  }: Props = $props();

  let container: HTMLDivElement;
  let term: Terminal | undefined = $state.raw();
  let fit: FitAddon | undefined;
  let webgl: WebglAddon | undefined;
  let bell = $state(false);
  let search: SearchAddon | undefined = $state.raw();
  let findOpen = $state(false);
  let findBar: ReturnType<typeof FindBar> | undefined = $state();

  function openFind() {
    if (findOpen) findBar?.focusInput();
    else findOpen = true;
  }

  function closeFind() {
    findOpen = false;
    term?.focus();
  }

  function enableWebgl() {
    if (!term || webgl) return;
    try {
      const addon = new WebglAddon();
      addon.onContextLoss(() => {
        addon.dispose();
        if (webgl === addon) webgl = undefined;
      });
      term.loadAddon(addon);
      webgl = addon;
    } catch (e) {
      console.warn('WebGL renderer unavailable, using DOM renderer', e);
    }
  }

  // Browsers cap live WebGL contexts (~16), so only visible panes hold one.
  function disableWebgl() {
    webgl?.dispose();
    webgl = undefined;
  }

  onMount(() => {
    const t = settings.current.terminal;
    const xterm = new Terminal({
      fontFamily: fontStack(t.font_family),
      fontSize: t.font_size,
      lineHeight: t.line_height,
      cursorStyle: t.cursor_style,
      cursorBlink: t.cursor_blink,
      scrollback: t.scrollback,
      macOptionIsMeta: t.option_as_meta,
      theme: schemeById(t.color_scheme).theme,
      allowProposedApi: true, // needed by the unicode11 addon
    });
    fit = new FitAddon();
    xterm.loadAddon(fit);
    xterm.loadAddon(new Unicode11Addon());
    xterm.unicode.activeVersion = '11';
    // Links open with ⌘-click (Ctrl-click elsewhere), so a plain click can't open one by accident.
    xterm.loadAddon(
      new WebLinksAddon(
        (e, uri) => {
          if (isMac ? e.metaKey : e.ctrlKey) ipc.openLink(uri).catch((err) => console.warn('open link', err));
        },
        {
          hover: () => (container.title = `${isMac ? '⌘' : 'Ctrl'}-click to open link`),
          leave: () => container.removeAttribute('title'),
        },
      ),
    );
    search = new SearchAddon();
    xterm.loadAddon(search);
    xterm.open(container);
    term = xterm;
    if (visible) enableWebgl();
    fit.fit();

    let sessionId: string | null = null;
    let disposed = false;
    /** No session is running and a key decides what happens: `close` = any key closes the
     *  pane; `connect` = Enter (re)connects, Esc closes. */
    let waiting: null | 'close' | 'connect' = null;
    /** Bumped by each (re)connect: events of an earlier attempt are ignored. */
    let attempt = 0;
    const setStatus = (s: 'connecting' | 'connected' | 'disconnected') => {
      if (ssh && !disposed) workspace.paneStatus[paneId] = s;
    };
    let acks = new AckBatcher((sid, bytes) => void ipc.ackSession(sid, bytes));
    const label = ssh ? ipc.targetLabel(ssh) : '';
    const dim = (text: string) => `\x1b[2m${text}\x1b[0m`;
    const reconnectKeys = () => {
      const key = shortcuts.label('reconnect');
      return key ? `Enter or ${key}` : 'Enter';
    };

    const send = (data: string, binary = false) => {
      if (waiting === 'close') return onClose();
      if (waiting === 'connect') {
        if (data === '\r') start();
        else if (data === '\x1b') onClose();
        return;
      }
      if (sessionId === null) return;
      ipc.writeSession(sessionId, data, binary).catch((e) => console.error('write failed', e));
    };

    function sessionEnded(code: number | null, message: string | null) {
      sessionId = null;
      dropPrompts(paneId);
      setStatus('disconnected');
      if (!ssh) {
        if (code === 0 || code === null) return onClose();
        waiting = 'close';
        xterm.write(`\r\n${dim(`[process exited with code ${code} — press any key to close]`)}\r\n`);
        return;
      }
      // `exit` in the remote shell closes the pane, like a local shell.
      if (code === 0) return onClose();
      const why = message ?? (code === null ? 'Connection closed' : `Remote shell exited with code ${code}`);
      waiting = 'connect';
      xterm.write(`\r\n${dim(`[${why} — press ${reconnectKeys()} to reconnect, Esc to close]`)}\r\n`);
    }

    /** Drop the session (if any) and log in again with a fresh connection. */
    function reconnect() {
      if (!ssh) return;
      const old = sessionId;
      sessionId = null;
      dropPrompts(paneId);
      if (old !== null) void ipc.closeSession(old);
      xterm.write(`\r\n${dim(`[Reconnecting to ${label}…]`)}\r\n`);
      start(true);
    }

    /** Connect using the profile's current settings when there is one (it may have been
     *  edited since this pane opened), sharing a live connection to the same place. */
    async function connectSsh(fallback: ipc.SshTarget, handlers: ipc.SessionHandlers, fresh: boolean) {
      let target = fallback;
      if (profileId) {
        try {
          target = (await ipc.profileTarget(profileId)).target;
          workspace.setPaneTarget(paneId, target);
        } catch {
          // Profile deleted: keep using where this pane was connected.
        }
      }
      // A reconnect logs in again: the shared connection may be the one that's stuck.
      const share = fresh ? null : workspace.sshSessionFor(target, paneId);
      // A new login may need saved passwords: unlock the vault first (or go on without).
      if (!share) await vault.ensureUnlocked();
      return ipc.openSshSession(target, share, xterm.cols, xterm.rows, handlers);
    }

    /** Start the local shell, or (re)connect over SSH (`fresh`: with a new connection). */
    function start(fresh = false) {
      waiting = null;
      const mine = ++attempt;
      const current = () => !disposed && mine === attempt;
      setStatus('connecting');
      acks.dispose();
      const batcher = (acks = new AckBatcher((sid, bytes) => void ipc.ackSession(sid, bytes)));
      /** Set once this attempt's session ended; a late open result must not revive it. */
      let ended = false;
      const handlers: ipc.SessionHandlers = {
        onOutput: (data) => {
          if (!current()) return;
          xterm.write(data, () => batcher.ack(data.length));
        },
        onEvent: (e) => {
          if (!current()) return;
          if (e.type === 'prompt') {
            ui.prompts.push({ id: e.id, paneId, label, request: e.request });
            return;
          }
          ended = true;
          sessionEnded(e.code, e.message);
        },
      };
      const opening = ssh
        ? connectSsh(ssh, handlers, fresh)
        : ipc.openLocalSession(xterm.cols, xterm.rows, cwd, handlers);
      opening
        .then((sid) => {
          if (!current()) return void ipc.closeSession(sid);
          batcher.setId(sid);
          if (ended) return;
          sessionId = sid;
          setStatus('connected');
          onSession(sid);
        })
        .catch((e) => {
          if (!current()) return;
          setStatus('disconnected');
          // A remote pane can try again; a local shell that can't start just closes.
          if (ssh) {
            waiting = 'connect';
            xterm.write(`\x1b[31mFailed to connect to ${label}: ${e}\x1b[0m\r\n${dim(`[press ${reconnectKeys()} to reconnect, Esc to close]`)}\r\n`);
            return;
          }
          waiting = 'close';
          xterm.write(`\x1b[31mFailed to start shell: ${e}\x1b[0m\r\n${dim('[press any key to close]')}\r\n`);
        });
    }

    // Windows/Linux copy and paste (macOS uses ⌘C/⌘V from the Edit menu): Ctrl+Shift+C/V
    // and Shift+Insert like other terminals; Ctrl+C copies when text is selected (else it
    // interrupts, as usual); Ctrl+V pastes, like Windows Terminal.
    if (!isMac) {
      xterm.attachCustomKeyEventHandler((e) => {
        if (e.type !== 'keydown' || e.altKey || e.metaKey) return true;
        const k = e.key.toLowerCase();
        const copy = e.ctrlKey && k === 'c' && (e.shiftKey || xterm.hasSelection());
        const paste = (e.ctrlKey && k === 'v') || (e.shiftKey && !e.ctrlKey && e.key === 'Insert');
        if (!copy && !paste) return true;
        // Keep the browser from also pasting into xterm's text field.
        e.preventDefault();
        if (copy) {
          if (xterm.hasSelection()) {
            void writeText(xterm.getSelection());
            if (!e.shiftKey) xterm.clearSelection();
          }
        } else {
          void readText()
            .catch(() => '')
            .then((text) => text && xterm.paste(text));
        }
        return false;
      });
    }

    xterm.onData((d) => send(d));
    xterm.onBinary((d) => send(d, true));
    xterm.onTitleChange((title) => onTitle(title));
    // The remote shell's directory (OSC 7, sent by shells set up for it): SFTP opens there.
    if (ssh) {
      xterm.parser.registerOscHandler(7, (data) => {
        const dir = cwdFromOsc7(data);
        if (dir) sftp.cwd[paneId] = dir;
        return true;
      });
    }
    xterm.onBell(() => {
      if (settings.current.terminal.bell !== 'visual') return;
      bell = true;
      setTimeout(() => (bell = false), 150);
    });
    xterm.onSelectionChange(() => {
      // Finding selects each match; that shouldn't replace the clipboard.
      if (settings.current.terminal.copy_on_select && !findOpen && xterm.hasSelection()) {
        void writeText(xterm.getSelection());
      }
    });
    xterm.textarea?.addEventListener('focus', () => onFocus());

    let resizeTimer: ReturnType<typeof setTimeout> | undefined;
    xterm.onResize(({ cols, rows }) => {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => {
        if (sessionId !== null) void ipc.resizeSession(sessionId, cols, rows);
      }, 50);
    });

    // Window resizes: the `resize` event fires before this frame's animation callbacks, so
    // fitting here lets xterm redraw in the same frame (see fitNow). The ResizeObserver is a
    // fallback for any other size change; it fires later, so it may show one stale frame.
    window.addEventListener('resize', fitNow);
    const ro = new ResizeObserver(fitNow);
    ro.observe(container);

    registry.set(paneId, {
      sessionId: () => sessionId,
      send: (text) => send(text),
      focus: () => xterm.focus(),
      clear: () => xterm.clear(),
      selectAll: () => xterm.selectAll(),
      hasSelection: () => xterm.hasSelection(),
      copySelection: async () => {
        if (xterm.hasSelection()) await writeText(xterm.getSelection());
      },
      paste: async () => {
        const text = await readText().catch(() => '');
        if (text) xterm.paste(text);
      },
      reconnect,
      find: openFind,
    });

    if (ssh && deferConnect) {
      waiting = 'connect';
      setStatus('disconnected');
      xterm.write(dim(`${label} — press Enter to connect`) + '\r\n');
    } else {
      start();
    }

    return () => {
      disposed = true;
      dropPrompts(paneId);
      registry.delete(paneId);
      ro.disconnect();
      window.removeEventListener('resize', fitNow);
      clearTimeout(resizeTimer);
      acks.dispose();
      if (sessionId !== null) void ipc.closeSession(sessionId);
      disableWebgl();
      xterm.dispose();
    };
  });

  /**
   * Resize the terminal to its container, synchronously.
   *
   * xterm resizes (and clears) the WebGL canvas immediately but draws on the next animation
   * frame. Fitting *before* the frame's animation callbacks run (from a Svelte effect or a
   * window `resize` event) lets that draw land in the same frame. Deferring the fit to
   * requestAnimationFrame instead paints one frame of the old picture stretched to the new size.
   */
  function fitNow() {
    // Zero-size boxes (e.g. not laid out yet) would shrink the PTY to 1 column; skip.
    if (fit && container.clientWidth > 0 && container.clientHeight > 0) fit.fit();
  }

  // The pane's box changed because the layout changed: fit right after the DOM update.
  $effect(() => {
    void geometry;
    if (term) fitNow();
  });

  function fontStack(family: string): string {
    const quoted = /[\s,]/.test(family) && !family.includes(',') ? `"${family}"` : family;
    // Fallbacks for both platforms: the font setting is synced between Macs and PCs.
    return `${quoted}, Menlo, Monaco, Consolas, "Cascadia Mono", monospace`;
  }

  // Live-apply settings.
  $effect(() => {
    const t = settings.current.terminal;
    if (!term) return;
    term.options.fontFamily = fontStack(t.font_family);
    term.options.fontSize = t.font_size;
    term.options.lineHeight = t.line_height;
    term.options.cursorStyle = t.cursor_style;
    term.options.cursorBlink = t.cursor_blink;
    term.options.scrollback = t.scrollback;
    term.options.macOptionIsMeta = t.option_as_meta;
    term.options.theme = schemeById(t.color_scheme).theme;
    fitNow();
  });

  $effect(() => {
    if (!term) return;
    if (visible) {
      enableWebgl();
      fitNow();
    } else {
      disableWebgl();
    }
  });

  $effect(() => {
    if (term && visible && focused) term.focus();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="terminal"
  class:bell
  bind:this={container}
  onpointerdown={onFocus}
  oncontextmenu={(e) => {
    e.preventDefault();
    onFocus();
    // A real right click pastes when that's turned on; ⌃-click (also a context menu on
    // macOS), or Shift+right-click elsewhere, keeps opening the menu, so it stays reachable.
    const wantsMenu = isMac ? e.ctrlKey : e.shiftKey;
    if (settings.current.terminal.paste_on_right_click && e.button === 2 && !wantsMenu) {
      void registry.get(paneId)?.paste();
    } else {
      onContextMenu(e);
    }
  }}
></div>
{#if findOpen && search}
  <FindBar bind:this={findBar} {search} onclose={closeFind} />
{/if}

<style>
  .terminal {
    position: absolute;
    inset: 0;
    padding: 4px 0 0 6px;
    box-sizing: border-box;
    transition: filter 0.15s;
  }
  .terminal.bell {
    filter: brightness(1.6);
  }
</style>
