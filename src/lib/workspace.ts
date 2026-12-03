import type { ConnectionConfig, Tab } from "./types";
import { saveWorkspaceState, getWorkspaceState } from "./commands";

export interface WorkspaceState {
  tabs: Tab[];
  activeTabId: string | null;
  queryText: string;
  selectedSchema: string;
  aiPanelOpen: boolean;
  sidebarsSwapped?: boolean;
}

type Snapshot = WorkspaceState & { activeConnection: ConnectionConfig | null };

/** Saves the open tabs under the active connection's current database. */
export function saveWorkspace(s: Snapshot) {
  if (!s.activeConnection) return;
  const tabs = s.tabs
    .filter((t) => t.type !== "chart" && t.type !== "activity" && t.type !== "notify")
    .map((t) => {
      const { queryResult, queryError, suggestedFix, widget, ...rest } = t;
      return t.id === s.activeTabId && t.type === "query" ? { ...rest, query: s.queryText } : rest;
    });
  const state: WorkspaceState = {
    tabs,
    activeTabId: s.activeTabId,
    queryText: s.queryText,
    selectedSchema: s.selectedSchema,
    aiPanelOpen: s.aiPanelOpen,
    sidebarsSwapped: s.sidebarsSwapped,
  };
  saveWorkspaceState(s.activeConnection.id, s.activeConnection.database, JSON.stringify(state)).catch(() => {});
}

export async function loadWorkspace(connectionId: string, database: string): Promise<WorkspaceState | null> {
  try {
    const raw = await getWorkspaceState(connectionId, database);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed.tabs)) return null;
    return parsed as WorkspaceState;
  } catch {
    return null;
  }
}

/** Tabs to show for a saved workspace, or a single empty query tab. */
export function workspaceTabs(saved: WorkspaceState | null) {
  const tabs: Tab[] = saved?.tabs?.length
    ? saved.tabs
    : [{ id: "query-default", type: "query", title: "SQL Query", query: "" }];
  const activeTabId = saved?.activeTabId ?? tabs[0].id;
  const activeQueryTab = tabs.find((t) => t.id === activeTabId && t.type === "query");
  return {
    tabs,
    activeTabId,
    queryText: activeQueryTab?.query ?? saved?.queryText ?? "",
    tableViewStates: {},
    tableViewVersion: {},
  };
}
