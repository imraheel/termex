// Saved connections, mirrored from profiles.toml. Every change is saved right away; if the
// backend rejects it (validation), the change is rolled back and the error returned.
import * as ipc from '../ipc';
import type { Profile, ProfileGroup, ProfilesFile } from '../ipc';

const RECENTS_KEY = 'termex.recent-profiles';
const MAX_RECENTS = 10;

export function newId(): string {
  return crypto.randomUUID();
}

export function blankProfile(groupId: string | null = null): Profile {
  return { id: newId(), name: '', group: groupId, host: '', auth: 'auto', jump_hosts: [] };
}

/** `user@host:port` as entered, for secondary text. */
export function profileAddress(p: Profile): string {
  return ipc.targetLabel({ host: p.host, port: p.port, user: p.user });
}

const byName = (a: { name: string }, b: { name: string }) =>
  a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true });

class ProfileStore {
  file = $state<ProfilesFile>({ schema_version: 1, groups: [], profiles: [] });
  /** Profile ids, most recently connected first. */
  recents = $state<string[]>(loadRecents());
  /** Last load/save problem, shown in the sidebar. */
  error = $state<string | null>(null);

  async load() {
    const { profiles, warning } = await ipc.profilesGet();
    this.file = profiles;
    this.error = warning;
    this.recents = this.recents.filter((id) => this.byId(id));
  }

  byId(id: string | null | undefined): Profile | undefined {
    return id ? this.file.profiles.find((p) => p.id === id) : undefined;
  }

  /** A detached copy, for editing. */
  copy(id: string | null | undefined): Profile | undefined {
    const p = this.byId(id);
    return p ? (structuredClone($state.snapshot(p)) as Profile) : undefined;
  }

  group(id: string | null | undefined): ProfileGroup | undefined {
    return id ? this.file.groups.find((g) => g.id === id) : undefined;
  }

  get sortedGroups(): ProfileGroup[] {
    return [...this.file.groups].sort(byName);
  }

  inGroup(groupId: string | null): Profile[] {
    return this.file.profiles.filter((p) => (p.group ?? null) === groupId).sort(byName);
  }

  get favorites(): Profile[] {
    return this.file.profiles.filter((p) => p.favorite).sort(byName);
  }

  get recentProfiles(): Profile[] {
    return this.recents.map((id) => this.byId(id)).filter((p): p is Profile => !!p);
  }

  /** Apply `change` to a copy and save it. Returns an error message, or null on success. */
  async update(change: (f: ProfilesFile) => void): Promise<string | null> {
    const before = $state.snapshot(this.file) as ProfilesFile;
    const next = structuredClone(before);
    change(next);
    this.file = next;
    try {
      this.file = await ipc.profilesSave(next);
      this.error = null;
      return null;
    } catch (e) {
      this.file = before;
      return String(e);
    }
  }

  /** Add or replace a profile. */
  save(profile: Profile) {
    return this.update((f) => {
      const i = f.profiles.findIndex((p) => p.id === profile.id);
      if (i === -1) f.profiles.push(profile);
      else f.profiles[i] = profile;
    });
  }

  remove(id: string) {
    this.recents = this.recents.filter((r) => r !== id);
    saveRecents(this.recents);
    return this.update((f) => {
      f.profiles = f.profiles.filter((p) => p.id !== id);
      // Profiles that jumped through it now go direct; don't leave dangling ids.
      for (const p of f.profiles) p.jump_hosts = (p.jump_hosts ?? []).filter((j) => j !== id);
    });
  }

  duplicate(id: string) {
    const p = this.byId(id);
    if (!p) return Promise.resolve(null);
    const copy: Profile = { ...structuredClone($state.snapshot(p) as Profile), id: newId(), name: `${p.name} copy` };
    copy.imported_from = null;
    return this.save(copy);
  }

  patch(id: string, fields: Partial<Profile>) {
    return this.update((f) => {
      const p = f.profiles.find((p) => p.id === id);
      if (p) Object.assign(p, fields);
    });
  }

  addGroup(name: string): Promise<string | null> {
    return this.update((f) => {
      f.groups.push({ id: newId(), name: name.trim() || 'New Group' });
    });
  }

  renameGroup(id: string, name: string) {
    return this.update((f) => {
      const g = f.groups.find((g) => g.id === id);
      if (g && name.trim()) g.name = name.trim();
    });
  }

  /** Deletes the group; its profiles become ungrouped. */
  removeGroup(id: string) {
    return this.update((f) => {
      f.groups = f.groups.filter((g) => g.id !== id);
      for (const p of f.profiles) if (p.group === id) p.group = null;
    });
  }

  toggleCollapsed(id: string) {
    return this.update((f) => {
      const g = f.groups.find((g) => g.id === id);
      if (g) g.collapsed = !g.collapsed;
    });
  }

  markUsed(id: string) {
    this.recents = [id, ...this.recents.filter((r) => r !== id)].slice(0, MAX_RECENTS);
    saveRecents(this.recents);
  }
}

function loadRecents(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENTS_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

function saveRecents(ids: string[]) {
  try {
    localStorage.setItem(RECENTS_KEY, JSON.stringify(ids));
  } catch {
    // Recents are a convenience only.
  }
}

export const profiles = new ProfileStore();
