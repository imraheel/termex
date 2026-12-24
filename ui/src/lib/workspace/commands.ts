// App commands, triggered by the native menu (src-tauri/src/menu.rs ids) or context menus.
import * as ipc from '../ipc';
import type { Profile } from '../ipc';
import { popupMenu, type MenuSpec } from '../menus';
import { DEFAULT_FONT_SIZE, settings } from '../settings.svelte';
import { registry } from '../terminal/registry';
import { TAB_COLORS } from '../themes';
import { blankProfile, profiles } from '../profiles/profiles.svelte';
import { sftp } from '../sftp/sftp.svelte';
import { shortcuts } from '../shortcuts.svelte';
import { updates } from '../updates.svelte';

/** A command's shortcut for a context menu (shown, not registered). */
const accel = (id: string) => shortcuts.current(id) ?? undefined;
import { confirmDialog, ui } from '../ui.svelte';
import { workspace } from './workspace.svelte';

const inherit = () => settings.current.behavior.inherit_cwd;

/** Programs (other than the shell) running in these panes, and live SSH connections, for
 *  close confirmations. */
async function runningPrograms(paneIds: string[]): Promise<string[]> {
  const names = await Promise.all(
    paneIds.map(async (id) => {
      const sid = registry.sessionId(id);
      if (!sid) return null;
      try {
        const info = await ipc.sessionInfo(sid);
        return info.foreground ?? (info.title ? `ssh ${info.title}` : null);
      } catch {
        return null;
      }
    }),
  );
  return names.filter((n): n is string => !!n);
}

/** True if it's OK to close these panes (nothing running, confirmations off, or user agreed). */
async function confirmClose(paneIds: string[], what: string, action: string): Promise<boolean> {
  if (!settings.current.behavior.confirm_close) return true;
  const running = await runningPrograms(paneIds);
  if (running.length === 0) return true;
  const list = [...new Set(running)].join(', ');
  return confirmDialog(
    `${action} ${what}?`,
    `${list} ${running.length === 1 ? 'is' : 'are'} still running and will be stopped.`,
    action,
  );
}

export async function closePane(paneId: string) {
  if (await confirmClose([paneId], 'this pane', 'Close')) workspace.closePane(paneId);
}

export async function closeTab(tabId: string) {
  const tab = workspace.tabs.find((t) => t.id === tabId);
  if (!tab) return;
  if (await confirmClose(workspace.allPaneIds(tab), 'this tab', 'Close')) workspace.closeTab(tabId);
}

async function closeOtherTabs(tabId: string) {
  const others = workspace.tabs.filter((t) => t.id !== tabId);
  const paneIds = others.flatMap((t) => workspace.allPaneIds(t));
  if (await confirmClose(paneIds, 'the other tabs', 'Close')) workspace.closeOtherTabs(tabId);
}

/** Quit the app (also used when the window's close button is clicked). */
export async function requestQuit() {
  if (await confirmClose(workspace.allPaneIds(), 'Termex', 'Quit')) {
    await saveWorkspaceNow();
    await ipc.appQuit();
  }
}

export async function saveWorkspaceNow() {
  if (!settings.current.behavior.restore_layout) return;
  await ipc.stateSave(workspace.toState()).catch((e) => console.error('save state failed', e));
}

function isTextInput(el: Element | null): el is HTMLInputElement | HTMLTextAreaElement {
  return (
    (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) &&
    !el.classList.contains('xterm-helper-textarea')
  );
}

function setFontSize(size: number) {
  settings.update((s) => (s.terminal.font_size = Math.min(72, Math.max(6, size))));
}

const focused = () => registry.get(workspace.focusedPaneId);

export function runCommand(id: string) {
  const fontSize = settings.current.terminal.font_size;
  switch (id) {
    case 'settings':
      return workspace.openSettings();
    case 'import-ssh-config':
      ui.importOpen = true;
      return;
    case 'about':
      return workspace.openSettings('about');
    case 'check-updates':
      workspace.openSettings('about');
      return void updates.check();
    case 'manage-profiles':
      return workspace.openSettings('profiles');
    case 'quit':
      return void requestQuit();
    case 'new-tab':
      return workspace.newTab({ inheritCwd: inherit() });
    case 'quick-connect':
      ui.quickConnectOpen = true;
      return;
    case 'new-profile':
      return editProfile(null);
    case 'command-palette':
      ui.paletteOpen = true;
      return;
    case 'split-right':
      return workspace.splitFocused('row', inherit());
    case 'split-down':
      return workspace.splitFocused('column', inherit());
    case 'reconnect': {
      const id = workspace.focusedPaneId;
      if (id && workspace.paneTarget(id)) registry.get(id)?.reconnect();
      return;
    }
    case 'sftp': {
      const id = workspace.focusedPaneId;
      if (id && workspace.paneTarget(id)) void sftp.toggle(id);
      return;
    }
    case 'close-pane': {
      if (ui.quickConnectOpen || ui.paletteOpen || ui.editor || ui.importOpen) {
        ui.importOpen = false;
        ui.quickConnectOpen = false;
        ui.paletteOpen = false;
        ui.editor = null;
        return;
      }
      // ⌘W in an SFTP panel closes the panel, not the pane.
      const panelPane = document.activeElement?.closest<HTMLElement>('[data-sftp-pane]')?.dataset.sftpPane;
      if (panelPane) return void sftp.toggle(panelPane, false);
      if (workspace.focusedPaneId) void closePane(workspace.focusedPaneId);
      return;
    }
    case 'close-tab':
      if (workspace.activeTabId) void closeTab(workspace.activeTabId);
      return;
    case 'select-all': {
      const el = document.activeElement;
      if (isTextInput(el)) return el.select();
      return focused()?.selectAll();
    }
    case 'find': {
      // ⌘F in an SFTP panel filters its files (the menu shortcut catches the key first).
      const panel = document.activeElement?.closest<HTMLElement>('[data-sftp-pane]');
      if (panel) return void panel.dispatchEvent(new CustomEvent('sftp-filter'));
      return focused()?.find();
    }
    case 'clear':
      return focused()?.clear();
    case 'font-bigger':
      return setFontSize(fontSize + 1);
    case 'font-smaller':
      return setFontSize(fontSize - 1);
    case 'font-reset':
      return setFontSize(DEFAULT_FONT_SIZE);
    case 'zoom-pane':
      return workspace.toggleZoom();
      return;
    case 'next-tab':
      return workspace.cycleTab(1);
    case 'prev-tab':
      return workspace.cycleTab(-1);
    case 'focus-left':
    case 'focus-right':
    case 'focus-up':
    case 'focus-down':
      return workspace.focusDirection(id.slice(6) as 'left' | 'right' | 'up' | 'down');
  }
  const tabMatch = /^tab-(\d)$/.exec(id);
  if (tabMatch) {
    const n = Number(tabMatch[1]);
    workspace.selectTab(n === 9 ? -1 : n - 1);
    return;
  }
  console.warn('unknown command', id);
}

export async function paneContextMenu(paneId: string) {
  const handle = registry.get(paneId);
  const items: MenuSpec[] = [
    { text: 'Copy', accelerator: 'CmdOrCtrl+C', enabled: !!handle?.hasSelection(), action: () => void handle?.copySelection() },
    { text: 'Paste', accelerator: 'CmdOrCtrl+V', action: () => void handle?.paste() },
    { text: 'Select All', action: () => handle?.selectAll() },
    { text: 'Find…', accelerator: accel('find'), action: () => handle?.find() },
    { text: 'Clear Buffer', action: () => handle?.clear() },
    'separator',
    ...(workspace.paneTarget(paneId)
      ? ([
          { text: 'Reconnect', accelerator: accel('reconnect'), action: () => handle?.reconnect() },
          {
            text: sftp.isOpen(paneId) ? 'Close SFTP' : 'Browse Files (SFTP)',
            accelerator: accel('sftp'),
            action: () => void sftp.toggle(paneId),
          },
          'separator',
        ] as MenuSpec[])
      : []),
    { text: 'Split Right', action: () => runCommand('split-right') },
    { text: 'Split Down', action: () => runCommand('split-down') },
    'separator',
    { text: 'Close Pane', action: () => void closePane(paneId) },
  ];
  await popupMenu(items);
}

export async function tabContextMenu(tabId: string, startRename: () => void) {
  const tab = workspace.tabs.find((t) => t.id === tabId);
  if (!tab) return;
  const items: MenuSpec[] = [
    { text: 'Rename…', action: startRename },
    {
      text: 'Color',
      items: [
        { text: 'None', checked: tab.color === null, action: () => workspace.setTabColor(tabId, null) },
        'separator',
        ...TAB_COLORS.map((c) => ({
          text: c.name,
          checked: tab.color === c.value,
          action: () => workspace.setTabColor(tabId, c.value),
        })),
      ],
    },
    { text: 'Duplicate Tab', action: () => workspace.duplicateTab(tabId) },
    'separator',
    { text: 'Close Tab', action: () => void closeTab(tabId) },
    { text: 'Close Other Tabs', enabled: workspace.tabs.length > 1, action: () => void closeOtherTabs(tabId) },
  ];
  await popupMenu(items);
}

/** Close every tab of a tab group (asking first if programs are running). */
export async function closeTabGroup(groupId: string) {
  const tabs = workspace.groupTabs(groupId);
  const paneIds = tabs.flatMap((t) => workspace.allPaneIds(t));
  if (!(await confirmClose(paneIds, 'the tabs in this group', 'Close'))) return;
  for (const t of tabs) workspace.closeTab(t.id);
}

/** Right-click menu of a tab group (chip or header). */
export async function tabGroupMenu(groupId: string) {
  const collapsed = workspace.isCollapsed(groupId);
  const members = profiles.inGroup(groupId);
  const items: MenuSpec[] = [
    { text: collapsed ? 'Expand Group' : 'Collapse Group', action: () => workspace.toggleGroup(groupId) },
    {
      text: 'New Tab in Group',
      items: members.map((p) => ({ text: p.name, action: () => void connectProfile(p.id) })),
    },
    'separator',
    { text: 'Close Group', action: () => void closeTabGroup(groupId) },
  ];
  await popupMenu(items);
}

/** Open the profile editor: an existing profile by id, or a new one (optionally prefilled). */
export function editProfile(id: string | null, prefill: Partial<Profile> = {}) {
  const existing = profiles.copy(id);
  ui.editor = existing
    ? { profile: existing, isNew: false }
    : { profile: { ...blankProfile(), ...prefill }, isNew: true };
}

async function connectProfile(id: string, where: 'tab' | 'split-right' | 'split-down' = 'tab') {
  try {
    await workspace.openProfile(id, where);
  } catch (e) {
    profiles.error = String(e);
  }
}
export { connectProfile };

async function reportError(op: Promise<string | null>) {
  const err = await op;
  if (err) profiles.error = err;
}

export async function profileContextMenu(id: string) {
  const p = profiles.byId(id);
  if (!p) return;
  const items: MenuSpec[] = [
    { text: 'Connect', action: () => void connectProfile(id) },
    { text: 'Connect in Split Right', enabled: !!workspace.activeTab, action: () => void connectProfile(id, 'split-right') },
    { text: 'Connect in Split Down', enabled: !!workspace.activeTab, action: () => void connectProfile(id, 'split-down') },
    'separator',
    { text: 'Edit…', action: () => editProfile(id) },
    { text: 'Duplicate', action: () => void reportError(profiles.duplicate(id)) },
    {
      text: p.favorite ? 'Remove from Favorites' : 'Add to Favorites',
      action: () => void reportError(profiles.patch(id, { favorite: !p.favorite })),
    },
    {
      text: 'Move to Group',
      items: [
        { text: 'No Group', checked: !p.group, action: () => void reportError(profiles.patch(id, { group: null })) },
        ...(profiles.sortedGroups.length ? (['separator'] as MenuSpec[]) : []),
        ...profiles.sortedGroups.map((g) => ({
          text: g.name,
          checked: p.group === g.id,
          action: () => void reportError(profiles.patch(id, { group: g.id })),
        })),
      ],
    },
    {
      text: 'Color',
      items: [
        { text: 'None', checked: !p.color, action: () => void reportError(profiles.patch(id, { color: null })) },
        'separator',
        ...TAB_COLORS.map((c) => ({
          text: c.name,
          checked: p.color === c.value,
          action: () => void reportError(profiles.patch(id, { color: c.value })),
        })),
      ],
    },
    'separator',
    {
      text: 'Delete…',
      action: async () => {
        if (await confirmDialog('Delete profile?', `"${p.name}" will be removed from your saved connections.`, 'Delete')) {
          void reportError(profiles.remove(id));
        }
      },
    },
  ];
  await popupMenu(items);
}

export async function groupContextMenu(id: string, startRename: () => void) {
  const g = profiles.group(id);
  if (!g) return;
  const count = profiles.inGroup(id).length;
  await popupMenu([
    { text: 'New Profile in Group…', action: () => editProfile(null, { group: id }) },
    { text: 'Rename…', action: startRename },
    'separator',
    {
      text: 'Delete Group…',
      action: async () => {
        const msg = count
          ? `Its ${count} profile${count === 1 ? '' : 's'} will be kept, without a group.`
          : 'The group is empty.';
        if (await confirmDialog(`Delete group "${g.name}"?`, msg, 'Delete')) {
          void reportError(profiles.removeGroup(id));
        }
      },
    },
  ]);
}

/** The tab bar's connections button: saved profiles (by group), recents and quick connect. */
export async function connectionsMenu() {
  const item = (p: Profile): MenuSpec => ({
    text: p.favorite ? `★ ${p.name}` : p.name,
    action: () => void connectProfile(p.id),
  });
  const recent = profiles.recentProfiles.slice(0, 5);
  const loose = profiles.inGroup(null);
  const items: MenuSpec[] = [
    { text: 'Connect via SSH…', accelerator: accel('quick-connect'), action: () => (ui.quickConnectOpen = true) },
    'separator',
  ];
  if (recent.length) {
    items.push({ text: 'Recent', enabled: false }, ...recent.map(item), 'separator');
  }
  for (const g of profiles.sortedGroups) {
    const members = profiles.inGroup(g.id);
    if (members.length) items.push({ text: g.name, items: members.map(item) });
  }
  items.push(...loose.map(item));
  if (profiles.file.profiles.length) items.push('separator');
  items.push(
    { text: 'New Profile…', accelerator: accel('new-profile'), action: () => editProfile(null) },
    { text: 'Manage Profiles…', accelerator: accel('manage-profiles'), action: () => workspace.openSettings('profiles') },
  );
  await popupMenu(items);
}
