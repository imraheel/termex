// Live terminal panes by pane id, so menu commands and the workspace can reach them.
// Deliberately not reactive: handles are imperative objects that never drive rendering.

export interface PaneHandle {
  /** Null until the shell has started (or after it exited). */
  sessionId(): string | null;
  send(text: string): void;
  focus(): void;
  clear(): void;
  selectAll(): void;
  hasSelection(): boolean;
  copySelection(): Promise<void>;
  paste(): Promise<void>;
  /** SSH panes: drop the session and log in again with a fresh connection. */
  reconnect(): void;
  /** Open the find bar, or select its text if it's already open. */
  find(): void;
}

const handles = new Map<string, PaneHandle>();

export const registry = {
  set(paneId: string, handle: PaneHandle) {
    handles.set(paneId, handle);
  },
  delete(paneId: string) {
    handles.delete(paneId);
  },
  get(paneId: string | null | undefined): PaneHandle | undefined {
    return paneId ? handles.get(paneId) : undefined;
  },
  sessionId(paneId: string): string | null {
    return handles.get(paneId)?.sessionId() ?? null;
  },
};
