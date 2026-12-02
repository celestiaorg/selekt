import { useEffect, useRef } from "react";
import { useStore } from "./lib/store";
import { ConnectionManager } from "./components/ConnectionManager";
import { DatabaseView } from "./components/DatabaseView";
import { CommandPalette } from "./components/CommandPalette";
import { ShortcutsModal } from "./components/ShortcutsModal";
import { Toaster } from "sonner";
import { applyTheme, DEFAULT_THEME } from "./lib/themes";
import { saveWorkspace } from "./lib/workspace";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  listSavedConnections,
  getAppSetting,
  getSecret,
  setAppSetting,
  saveStoredConnection,
  setSecret,
  saveWorkspaceState,
} from "./lib/commands";
import { migrateAiSettings } from "@/lib/ai-providers";

async function migrateFromLocalStorage() {
  try {
    // Migrate connections
    const connJson = localStorage.getItem("selekt_connections");
    if (connJson) {
      const conns = JSON.parse(connJson) as Record<string, unknown>[];
      for (const c of conns) {
        await saveStoredConnection(
          {
            id: c.id as string,
            name: c.name as string,
            host: (c.host as string) || "",
            port: (c.port as number) || 5432,
            database: (c.database as string) || "",
            username: (c.user as string) || "",
            ssl_mode: (c.ssl_mode as string) || "prefer",
            color: (c.color as string) || null,
            db_type: (c.db_type as string) || "postgres",
            file_path: (c.file_path as string) || null,
          },
          (c.password as string) || null,
        );
      }
    }

    // Migrate AI settings
    const aiJson = localStorage.getItem("selekt_ai_settings");
    if (aiJson) {
      const ai = JSON.parse(aiJson);
      if (ai.apiKey) {
        await setSecret("ai:api_key", ai.apiKey);
      }
      const { apiKey: _, ...rest } = ai;
      await setAppSetting("ai_settings", JSON.stringify(rest));
    }

    // Migrate preferences
    const autoRun = localStorage.getItem("selekt_nl_auto_run");
    if (autoRun !== null) {
      await setAppSetting("nl_auto_run", autoRun);
    }

    const panelSizes = localStorage.getItem("selekt_panel_sizes");
    if (panelSizes) {
      await setAppSetting("panel_sizes", panelSizes);
    }

    // Migrate workspace states
    for (let i = 0; i < localStorage.length; i++) {
      const key = localStorage.key(i);
      if (key?.startsWith("selekt_workspace_")) {
        const connectionId = key.replace("selekt_workspace_", "");
        const val = localStorage.getItem(key);
        if (val) {
          await saveWorkspaceState(connectionId, val);
        }
      }
    }

    await setAppSetting("migrated_from_localstorage", "true");

    // Clear localStorage
    const keysToRemove: string[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const key = localStorage.key(i);
      if (key?.startsWith("selekt_")) keysToRemove.push(key);
    }
    keysToRemove.forEach((k) => localStorage.removeItem(k));
  } catch (e) {
    console.error("Migration from localStorage failed:", e);
  }
}

export default function App() {
  const view = useStore((s) => s.view);
  const setSavedConnections = useStore((s) => s.setSavedConnections);
  const setAiSettings = useStore((s) => s.setAiSettings);
  const setNlAutoRun = useStore((s) => s.setNlAutoRun);
  const toggleCommand = useStore((s) => s.toggleCommand);
  const toggleAiPanel = useStore((s) => s.toggleAiPanel);
  const toggleHistory = useStore((s) => s.toggleHistory);
  const setCommandOpen = useStore((s) => s.setCommandOpen);
  const setSettingsOpen = useStore((s) => s.setSettingsOpen);

  useEffect(() => {
    async function loadPersistedState() {
      // Migrate from localStorage if needed (one-time)
      const migrated = await getAppSetting("migrated_from_localstorage");
      if (!migrated) {
        await migrateFromLocalStorage();
      }

      // Load connections from SQLite
      const conns = await listSavedConnections();
      setSavedConnections(
        conns.map((c) => ({
          id: c.id,
          name: c.name,
          host: c.host,
          port: c.port,
          database: c.database,
          user: c.username,
          password: "",
          ssl_mode: c.ssl_mode,
          color: c.color ?? undefined,
          db_type: (c.db_type as "postgres" | "sqlite") || "postgres",
          file_path: c.file_path ?? undefined,
          ssh_config: c.ssh_config ?? undefined,
        })),
      );

      // Load AI settings from SQLite + keychain
      const aiStored = await getAppSetting("ai_settings");
      if (aiStored) {
        try {
          const parsed = JSON.parse(aiStored);
          const apiKey = await getSecret("ai:api_key").catch(() => null);
          parsed.apiKey = apiKey ?? "";
          setAiSettings(migrateAiSettings(parsed));
        } catch { /* ignore */ }
      }

      // Load preferences
      const savedAutoRun = await getAppSetting("nl_auto_run");
      if (savedAutoRun !== null) {
        setNlAutoRun(savedAutoRun !== "false");
      }
    }

    applyTheme(DEFAULT_THEME);
    loadPersistedState();
  }, [setSavedConnections, setAiSettings, setNlAutoRun]);

  // Listen for menu events from the native menu bar
  useEffect(() => {
    const unlisten = getCurrentWindow().listen("menu-settings", () => {
      const { settingsOpen } = useStore.getState();
      setSettingsOpen(!settingsOpen);
    });
    return () => { unlisten.then((f) => f()); };
  }, [setSettingsOpen]);

  // Persist workspace state per connection (debounced)
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    const unsub = useStore.subscribe((state, prev) => {
      if (!state.activeConnectionId) return;
      const changed =
        state.tabs !== prev.tabs ||
        state.activeTabId !== prev.activeTabId ||
        state.queryText !== prev.queryText ||
        state.selectedSchema !== prev.selectedSchema ||
        state.aiPanelOpen !== prev.aiPanelOpen ||
        state.sidebarsSwapped !== prev.sidebarsSwapped;
      if (!changed) return;

      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(() => {
        const s = useStore.getState();
        if (!s.activeConnectionId) return;
        const tabs = s.tabs
          .filter((t) => t.type !== "chart" && t.type !== "activity" && t.type !== "notify")
          .map((t) => {
            const { queryResult, queryError, suggestedFix, chartData, ...rest } = t;
            return t.id === s.activeTabId && t.type === "query"
              ? { ...rest, query: s.queryText }
              : rest;
          });
        saveWorkspace(s.activeConnectionId, {
          tabs,
          activeTabId: s.activeTabId,
          queryText: s.queryText,
          selectedSchema: s.selectedSchema,
          aiPanelOpen: s.aiPanelOpen,
          sidebarsSwapped: s.sidebarsSwapped,
        });
      }, 500);
    });
    return () => {
      unsub();
      if (saveTimer.current) clearTimeout(saveTimer.current);
    };
  }, []);

  // Global keyboard shortcuts
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const mod = e.metaKey || e.ctrlKey;
      // In the SQL editor CodeMirror handles ⌘/ (toggle comment) first and marks the event handled.
      if (mod && e.code === "Slash" && !e.defaultPrevented) {
        e.preventDefault();
        const { shortcutsOpen, setShortcutsOpen } = useStore.getState();
        setShortcutsOpen(!shortcutsOpen);
        return;
      }
      if (mod && e.key.toLowerCase() === "p") {
        e.preventDefault();
        if (view === "database") toggleCommand();
      } else if (mod && e.key.toLowerCase() === "l") {
        e.preventDefault();
        if (view === "database") toggleAiPanel();
      } else if (mod && e.key.toLowerCase() === "y") {
        e.preventDefault();
        if (view === "database") toggleHistory();
      } else if (mod && e.key.toLowerCase() === "t") {
        e.preventDefault();
        if (view === "database") {
          const { addTab } = useStore.getState();
          addTab({
            id: `query-${crypto.randomUUID()}`,
            type: "query",
            title: "SQL Query",
          });
        }
      } else if (mod && e.shiftKey && e.code === "KeyA") {
        e.preventDefault();
        if (view === "database" && useStore.getState().activeConnection?.db_type !== "sqlite") {
          const { addTab } = useStore.getState();
          addTab({ id: "activity", type: "activity", title: "Active Sessions" });
        }
      } else if (mod && e.key.toLowerCase() === "w") {
        e.preventDefault();
        if (view === "database") {
          const { activeTabId, removeTab } = useStore.getState();
          if (activeTabId) removeTab(activeTabId);
        }
      } else if (mod && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
        const tag = (e.target as HTMLElement)?.tagName;
        const isEditable =
          tag === "INPUT" ||
          tag === "TEXTAREA" ||
          (e.target as HTMLElement)?.closest?.(".cm-editor") != null ||
          (e.target as HTMLElement)?.isContentEditable;
        if (isEditable) return;
        e.preventDefault();
        const { tabs, activeTabId, setActiveTab } = useStore.getState();
        if (tabs.length < 2) return;
        const idx = tabs.findIndex((t) => t.id === activeTabId);
        const next =
          e.key === "ArrowRight"
            ? (idx + 1) % tabs.length
            : (idx - 1 + tabs.length) % tabs.length;
        setActiveTab(tabs[next].id);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleCommand, toggleAiPanel, toggleHistory, setSettingsOpen, setCommandOpen, view]);

  return (
    <div className="h-full w-full flex flex-col bg-bg">
      <Toaster
        position="bottom-right"
        toastOptions={{
          style: {
            background: "var(--color-panel-2)",
            border: "1px solid var(--color-line)",
            color: "var(--color-text)",
            fontFamily: "var(--font-mono)",
            fontSize: "12px",
            borderRadius: "4px",
            padding: "10px 12px",
            boxShadow: "0 12px 32px rgba(0, 0, 0, 0.45)",
          },
        }}
      />
      {view === "connections" ? <ConnectionManager /> : <DatabaseView />}
      {view === "database" && <CommandPalette />}
      <ShortcutsModal />
    </div>
  );
}
