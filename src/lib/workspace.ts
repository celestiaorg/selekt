import type { Tab } from "./types";

const STORAGE_KEY = "selekt_workspace";

export interface WorkspaceState {
  tabs: Tab[];
  activeTabId: string | null;
  queryText: string;
  selectedSchema: string;
  aiPanelOpen: boolean;
}

function storageKey(connectionId: string) {
  return `${STORAGE_KEY}_${connectionId}`;
}

export function saveWorkspace(connectionId: string, state: WorkspaceState) {
  try {
    localStorage.setItem(storageKey(connectionId), JSON.stringify(state));
  } catch {
    /* quota exceeded or unavailable */
  }
}

export function loadWorkspace(connectionId: string): WorkspaceState | null {
  try {
    const raw = localStorage.getItem(storageKey(connectionId));
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed.tabs)) return null;
    return parsed as WorkspaceState;
  } catch {
    return null;
  }
}
