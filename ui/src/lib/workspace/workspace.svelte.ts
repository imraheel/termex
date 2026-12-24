// Tabs and their split layouts. All mutations go through this store; components render it.
import * as ipc from '../ipc';
import type { PaneInfo, PersistNode, SshTarget, WorkspaceStateDto } from '../ipc';
import { profiles } from '../profiles/profiles.svelte';
import { registry } from '../terminal/registry';
import { sftp } from '../sftp/sftp.svelte';
import { ui, type SettingsSection } from '../ui.svelte';
import * as L from './layout';
import { settings } from '../settings.svelte';
import { groupOrder, insertAfterGroup, moveAmongSiblings } from './tabGroups';

const COLLAPSED_KEY = 'termex.collapsed-tab-groups';

function loadCollapsed(): Record<string, boolean> {
  try {
    const v = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? '{}');
    return v && typeof v === 'object' ? v : {};
  } catch {
    return {};
  }
}

export type PaneStatus = 'connecting' | 'connected' | 'disconnected';

export interface Tab {
  id: string;
  root: L.LayoutNode;
  focusedPaneId: string;
  customTitle: string | null;
  color: string | null;
  /** When set, only this pane is shown (View → Zoom Pane). */
  zoomedPaneId: string | null;
  /** A page instead of terminals (its `root` is an unused placeholder pane). Not saved. */
  page?: 'settings';
}

function toPersist(node: L.LayoutNode): PersistNode {
  if (node.kind === 'split') {
    return { kind: 'split', dir: node.dir, ratio: node.ratio, a: toPersist(node.a), b: toPersist(node.b) };
  }
  if (node.ssh) return { kind: 'pane', ssh: node.ssh, profile: node.profileId ?? null };
  return { kind: 'pane', cwd: node.cwd, session_id: registry.sessionId(node.id) };
}

function fromPersist(node: PersistNode): L.LayoutNode {
  if (node.kind === 'split') {
    return {
      kind: 'split',
      id: L.newId('s'),
      dir: node.dir === 'column' ? 'column' : 'row',
      ratio: L.clampRatio(node.ratio),
      a: fromPersist(node.a),
      b: fromPersist(node.b),
    };
  }
  if (node.ssh?.host) return L.sshPane(node.ssh, true, node.profile ?? null);
  return L.pane(node.cwd ?? null);
}

class Workspace {
  tabs = $state<Tab[]>([]);
  activeTabId = $state<string | null>(null);
  /** Title set by the program via escape sequence (OSC 0/2), per pane. */
  paneTitles = $state<Record<string, string>>({});
  /** Polled from the backend: directory and foreground program, per pane. */
  paneInfo = $state<Record<string, PaneInfo>>({});
  /** Connection state of SSH panes (drives the pane header). */
  paneStatus = $state<Record<string, PaneStatus>>({});
  /** Bumped when something that should be saved changes outside `tabs` (e.g. a session id). */
  revision = $state(0);
  /** Tab groups (profile group ids) shown collapsed. Remembered between launches. */
  collapsedGroups = $state<Record<string, boolean>>(loadCollapsed());

  /** The profile group a tab belongs to: that of the profile it was opened with (its first
   *  profile pane). Null when grouping is off, or for local shells and pages. */
  tabGroupId(tab: Tab): string | null {
    if (!settings.current.behavior.group_tabs || tab.page) return null;
    const pane = L.panes(tab.root).find((p) => p.profileId);
    const group = profiles.byId(pane?.profileId)?.group;
    return group && profiles.group(group) ? group : null;
  }

  /** Keep each group's tabs next to each other (after opening, dragging, regrouping). */
  regroup() {
    const ordered = groupOrder(this.tabs, (t) => this.tabGroupId(t));
    if (ordered !== this.tabs) this.tabs = ordered;
  }

  isCollapsed(groupId: string): boolean {
    return !!this.collapsedGroups[groupId];
  }

  /** Collapse or expand a tab group. Collapsing the group with the active tab switches to the
   *  nearest tab outside it (like Chrome); with no other tab, the group stays open. */
  toggleGroup(groupId: string) {
    if (this.isCollapsed(groupId)) {
      delete this.collapsedGroups[groupId];
    } else {
      const active = this.activeTab;
      if (active && this.tabGroupId(active) === groupId) {
        const idx = this.tabs.indexOf(active);
        const outside = (t: Tab) => this.tabGroupId(t) !== groupId;
        const next = this.tabs.slice(idx + 1).find(outside) ?? this.tabs.slice(0, idx).reverse().find(outside);
        if (!next) return;
        this.activeTabId = next.id;
      }
      this.collapsedGroups[groupId] = true;
    }
    this.saveCollapsed();
  }

  /** The active tab is always visible: expand its group if collapsed. */
  revealActive() {
    const tab = this.activeTab;
    const g = tab && this.tabGroupId(tab);
    if (g && this.isCollapsed(g)) {
      delete this.collapsedGroups[g];
      this.saveCollapsed();
    }
  }

  private saveCollapsed() {
    // Only groups that still exist.
    const kept = Object.fromEntries(Object.keys(this.collapsedGroups).filter((g) => profiles.group(g)).map((g) => [g, true]));
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify(kept));
  }

  get activeTab(): Tab | null {
    return this.tabs.find((t) => t.id === this.activeTabId) ?? null;
  }

  get focusedPaneId(): string | null {
    return this.activeTab?.focusedPaneId ?? null;
  }

  tabOf(paneId: string): Tab | undefined {
    return this.tabs.find((t) => L.findPane(t.root, paneId));
  }

  paneTitle(paneId: string): string {
    const osc = this.paneTitles[paneId];
    if (osc) return osc;
    const info = this.paneInfo[paneId];
    const profile = profiles.byId(this.findPane(paneId)?.profileId);
    if (profile) return profile.name;
    if (info?.title) return info.title;
    const ssh = this.paneTarget(paneId);
    if (ssh) return ipc.targetLabel(ssh);
    return info?.foreground ?? info?.cwd_display ?? info?.shell ?? 'Shell';
  }

  /** A live session connected to `target` (other than `exceptPaneId`'s), whose connection a
   *  new pane can share instead of logging in again. Prefers panes in the same tab. */
  sshSessionFor(target: SshTarget, exceptPaneId: string): string | null {
    const own = this.tabOf(exceptPaneId);
    const tabs = own ? [own, ...this.tabs.filter((t) => t !== own)] : this.tabs;
    for (const t of tabs) {
      for (const p of L.panes(t.root)) {
        if (p.id === exceptPaneId || !p.ssh || !ipc.sameTarget(p.ssh, target)) continue;
        const sid = registry.sessionId(p.id);
        if (sid) return sid;
      }
    }
    return null;
  }

  findPane(paneId: string): L.PaneNode | null {
    for (const t of this.tabs) {
      const p = L.findPane(t.root, paneId);
      if (p) return p;
    }
    return null;
  }

  /** SSH target of a pane, if it is a remote pane. */
  paneTarget(paneId: string): SshTarget | null {
    return this.findPane(paneId)?.ssh ?? null;
  }

  /** The pane connected with a fresh target (e.g. its profile was edited). */
  setPaneTarget(paneId: string, target: SshTarget) {
    const p = this.findPane(paneId);
    if (p) p.ssh = target;
  }

  /** Connect to a saved profile in a new tab, or in a split of the focused pane. */
  async openProfile(profileId: string, where: 'tab' | 'split-right' | 'split-down' = 'tab') {
    const { target } = await ipc.profileTarget(profileId);
    profiles.markUsed(profileId);
    const p = L.sshPane(target, false, profileId);
    const tab = this.terminalTab;
    if (where === 'tab' || !tab) {
      // Join the tabs of the same profile group, at the end of the group.
      const group = settings.current.behavior.group_tabs ? profiles.byId(profileId)?.group : null;
      const after = group ? insertAfterGroup(this.tabs, group, (t) => this.tabGroupId(t)) : null;
      return this.openTab(p, undefined, after);
    }
    tab.root = L.split(tab.root, tab.focusedPaneId, where === 'split-right' ? 'row' : 'column', p);
    tab.focusedPaneId = p.id;
    tab.zoomedPaneId = null;
  }

  tabTitle(tab: Tab): string {
    if (tab.page === 'settings') return 'Settings';
    return tab.customTitle ?? this.paneTitle(tab.focusedPaneId);
  }

  /** Show the Settings tab (one per window), optionally at a section. */
  openSettings(section?: SettingsSection) {
    if (section) ui.settingsSection = section;
    const existing = this.tabs.find((t) => t.page === 'settings');
    if (existing) {
      this.activeTabId = existing.id;
      return;
    }
    this.openTab(L.pane(null), 'settings');
  }

  /** The active tab, if it shows terminals. */
  private get terminalTab(): Tab | null {
    const tab = this.activeTab;
    return tab && !tab.page ? tab : null;
  }

  /** Directory a new tab/split should start in. */
  private inheritedCwd(inherit: boolean): string | null {
    if (!inherit) return null;
    const id = this.focusedPaneId;
    return (id && this.paneInfo[id]?.cwd) || null;
  }

  newTab(opts: { inheritCwd?: boolean; cwd?: string | null } = {}) {
    this.openTab(L.pane(opts.cwd ?? this.inheritedCwd(opts.inheritCwd ?? false)));
  }

  /** Open a tab connected to `target`. */
  newSshTab(target: SshTarget) {
    this.openTab(L.sshPane(target));
  }

  /** Open a tab after `after` (an index), or next to the current tab like browsers do. */
  private openTab(p: L.PaneNode, page?: Tab['page'], after: number | null = null) {
    const tab: Tab = { id: L.newId('t'), root: p, focusedPaneId: p.id, customTitle: null, color: null, zoomedPaneId: null, page };
    let idx = after ?? this.tabs.findIndex((t) => t.id === this.activeTabId);
    // A plain new tab next to a grouped tab goes after the whole group, not into it.
    if (after === null && idx !== -1) {
      const g = this.tabGroupId(this.tabs[idx]);
      if (g) idx = insertAfterGroup(this.tabs, g, (t) => this.tabGroupId(t)) ?? idx;
    }
    this.tabs.splice(idx === -1 ? this.tabs.length : idx + 1, 0, tab);
    this.activeTabId = tab.id;
  }

  duplicateTab(tabId: string) {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab || tab.page) return;
    this.activeTabId = tab.id;
    const from = this.findPane(tab.focusedPaneId);
    if (from?.ssh) {
      this.openTab(L.sshPane(from.ssh, false, from.profileId ?? null));
      this.activeTab!.color = tab.color;
      return;
    }
    const cwd = this.paneInfo[tab.focusedPaneId]?.cwd ?? null;
    this.newTab({ cwd });
    const created = this.activeTab!;
    created.color = tab.color;
  }

  closeTab(tabId: string) {
    const idx = this.tabs.findIndex((t) => t.id === tabId);
    if (idx === -1) return;
    for (const p of L.panes(this.tabs[idx].root)) this.forgetPane(p.id);
    this.tabs.splice(idx, 1);
    if (this.activeTabId === tabId) {
      this.activeTabId = this.tabs[Math.min(idx, this.tabs.length - 1)]?.id ?? null;
    }
  }

  /** Tabs in a group, in order. */
  groupTabs(groupId: string): Tab[] {
    return this.tabs.filter((t) => this.tabGroupId(t) === groupId);
  }

  closeOtherTabs(tabId: string) {
    for (const t of this.tabs.filter((t) => t.id !== tabId)) this.closeTab(t.id);
  }

  selectTab(index: number) {
    const tab = index < 0 ? this.tabs[this.tabs.length - 1] : this.tabs[index];
    if (tab) this.activeTabId = tab.id;
  }

  cycleTab(delta: number) {
    if (this.tabs.length === 0) return;
    const idx = this.tabs.findIndex((t) => t.id === this.activeTabId);
    this.selectTab((idx + delta + this.tabs.length) % this.tabs.length);
  }

  /** Drop a dragged tab into slot `to` among its siblings (see `moveAmongSiblings`). */
  dropTab(tabId: string, to: number) {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (!tab) return;
    const moved = moveAmongSiblings(this.tabs, (t) => this.tabGroupId(t), tab, to);
    if (moved !== this.tabs) this.tabs = moved;
  }

  renameTab(tabId: string, title: string | null) {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (tab) tab.customTitle = title?.trim() || null;
  }

  setTabColor(tabId: string, color: string | null) {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (tab) tab.color = color;
  }

  splitFocused(dir: L.SplitDir, inheritCwd: boolean) {
    const tab = this.terminalTab;
    if (!tab) return this.newTab({ inheritCwd });
    // Splitting a remote pane opens another shell on the same server (sharing its connection).
    const from = this.findPane(tab.focusedPaneId);
    const added = from?.ssh
      ? L.sshPane(from.ssh, false, from.profileId ?? null)
      : L.pane(this.inheritedCwd(inheritCwd));
    tab.root = L.split(tab.root, tab.focusedPaneId, dir, added);
    tab.focusedPaneId = added.id;
    tab.zoomedPaneId = null;
  }

  closePane(paneId: string) {
    const tab = this.tabOf(paneId);
    if (!tab) return;
    const { root, next } = L.remove(tab.root, paneId);
    this.forgetPane(paneId);
    if (!root) return this.closeTab(tab.id);
    tab.root = root;
    if (tab.focusedPaneId === paneId) tab.focusedPaneId = next?.id ?? L.panes(root)[0].id;
    if (tab.zoomedPaneId === paneId) tab.zoomedPaneId = null;
  }

  focusPane(paneId: string) {
    const tab = this.tabOf(paneId);
    if (!tab) return;
    tab.focusedPaneId = paneId;
    this.activeTabId = tab.id;
  }

  /** Put keyboard focus back into the focused terminal (after dialogs, renames, drags). */
  refocus() {
    requestAnimationFrame(() => registry.get(this.focusedPaneId)?.focus());
  }

  focusDirection(dir: L.Direction) {
    const tab = this.activeTab;
    if (!tab || tab.zoomedPaneId) return;
    const next = L.neighbor(L.computeLayout(tab.root).panes, tab.focusedPaneId, dir);
    if (next) tab.focusedPaneId = next;
  }

  toggleZoom() {
    const tab = this.terminalTab;
    if (!tab) return;
    tab.zoomedPaneId = tab.zoomedPaneId ? null : L.panes(tab.root).length > 1 ? tab.focusedPaneId : null;
  }

  setRatio(tabId: string, splitId: string, ratio: number) {
    const tab = this.tabs.find((t) => t.id === tabId);
    if (tab) tab.root = L.setRatio(tab.root, splitId, ratio);
  }

  allPaneIds(tab?: Tab): string[] {
    return (tab ? [tab] : this.tabs).flatMap((t) => L.panes(t.root).map((p) => p.id));
  }

  private forgetPane(paneId: string) {
    delete this.paneTitles[paneId];
    delete this.paneInfo[paneId];
    delete this.paneStatus[paneId];
    sftp.forget(paneId);
  }

  // Persistence

  toState(): WorkspaceStateDto {
    void this.revision; // dependency for callers inside $effect
    const tabs = this.tabs.filter((t) => !t.page);
    return {
      version: 1,
      active_tab: Math.max(0, tabs.findIndex((t) => t.id === this.activeTabId)),
      tabs: tabs.map((t) => ({
        custom_title: t.customTitle,
        color: t.color,
        focused_index: Math.max(0, L.panes(t.root).findIndex((p) => p.id === t.focusedPaneId)),
        layout: toPersist(t.root),
      })),
    };
  }

  restore(state: WorkspaceStateDto): boolean {
    const tabs: Tab[] = state.tabs.map((t) => {
      const root = fromPersist(t.layout);
      const ps = L.panes(root);
      return {
        id: L.newId('t'),
        root,
        focusedPaneId: (ps[t.focused_index] ?? ps[0]).id,
        customTitle: t.custom_title ?? null,
        color: t.color ?? null,
        zoomedPaneId: null,
      };
    });
    if (tabs.length === 0) return false;
    this.tabs = tabs;
    this.activeTabId = (tabs[state.active_tab] ?? tabs[0]).id;
    return true;
  }

  /** Refresh directory/program info for every live pane (drives tab titles). */
  async pollInfo() {
    await Promise.all(
      this.allPaneIds().map(async (paneId) => {
        const sid = registry.sessionId(paneId);
        if (!sid) return;
        try {
          const info = await ipc.sessionInfo(sid);
          if (!this.tabOf(paneId)) return; // closed while we were asking
          const prev = this.paneInfo[paneId];
          if (
            !prev ||
            prev.cwd !== info.cwd ||
            prev.foreground !== info.foreground ||
            prev.shell !== info.shell ||
            prev.title !== info.title
          ) {
            this.paneInfo[paneId] = info;
          }
        } catch {
          // Session ended between listing and querying; the exit handler cleans up.
        }
      }),
    );
  }
}

export const workspace = new Workspace();
