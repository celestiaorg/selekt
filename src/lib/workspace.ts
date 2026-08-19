import type { Tab } from "./types";
import { saveWorkspaceState, getWorkspaceState } from "./commands";

export interface WorkspaceState {
  tabs: Tab[];
  activeTabId: string | null;
  queryText: string;
  selectedSchema: string;
  aiPanelOpen: boolean;
  sidebarsSwapped?: boolean;
}

export function saveWorkspace(connectionId: string, state: WorkspaceState) {
  saveWorkspaceState(connectionId, JSON.stringify(state)).catch(() => {});
}

export async function loadWorkspace(connectionId: string): Promise<WorkspaceState | null> {
  try {
    const raw = await getWorkspaceState(connectionId);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed.tabs)) return null;
    return parsed as WorkspaceState;
  } catch {
    return null;
  }
}
