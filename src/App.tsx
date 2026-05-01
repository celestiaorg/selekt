import { useEffect, useRef } from "react";
import { useStore } from "./lib/store";
import { ConnectionManager } from "./components/ConnectionManager";
import { DatabaseView } from "./components/DatabaseView";
import { CommandPalette } from "./components/CommandPalette";
import { Toaster } from "sonner";
import { applyTheme, DEFAULT_THEME } from "./lib/themes";
import { saveWorkspace } from "./lib/workspace";
import { getCurrentWindow } from "@tauri-apps/api/window";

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
    const stored = localStorage.getItem("selekt_connections");
    if (stored) {
      try {
        const parsed = JSON.parse(stored);
        const migrated = parsed.map((c: Record<string, unknown>) => ({
          ...c,
          db_type: c.db_type ?? "postgres",
        }));
        setSavedConnections(migrated);
      } catch {
        /* ignore */
      }
    }
    const aiStored = localStorage.getItem("selekt_ai_settings");
    if (aiStored) {
      try {
        setAiSettings(JSON.parse(aiStored));
      } catch {
        /* ignore */
      }
    }
    applyTheme(DEFAULT_THEME);
    const savedAutoRun = localStorage.getItem("selekt_nl_auto_run");
    if (savedAutoRun !== null) {
      setNlAutoRun(savedAutoRun !== "false");
    }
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
        state.aiPanelOpen !== prev.aiPanelOpen;
      if (!changed) return;

      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(() => {
        const s = useStore.getState();
        if (!s.activeConnectionId) return;
        const tabs = s.tabs
          .filter((t) => t.type !== "chart" && t.type !== "activity")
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
    </div>
  );
}
