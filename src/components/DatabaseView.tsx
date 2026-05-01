import { useState } from "react";
import { useStore } from "@/lib/store";
import { Sidebar } from "./Sidebar";
import { Toolbar } from "./Toolbar";
import { TabBar } from "./TabBar";
import { DataGrid } from "./DataGrid";
import { TableStructure } from "./TableStructure";
import { SQLEditor } from "./SQLEditor";
import { AiChart } from "./AiChart";
import { ActiveSessions } from "./ActiveSessions";
import { SettingsModal } from "./SettingsModal";
import { AiPanel } from "./AiPanel";
import { CreateTableDialog } from "./CreateTableDialog";
import { QueryHistory } from "./QueryHistory";
import {
  Panel,
  Group as PanelGroup,
  Separator as PanelResizeHandle,
} from "react-resizable-panels";

export function DatabaseView() {
  const tabs = useStore((s) => s.tabs);
  const activeTabId = useStore((s) => s.activeTabId);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const historyOpen = useStore((s) => s.historyOpen);
  const setCommandOpen = useStore((s) => s.setCommandOpen);
  const aiPanelOpen = useStore((s) => s.aiPanelOpen);
  const activeTab = tabs.find((t) => t.id === activeTabId);
  const [createTableOpen, setCreateTableOpen] = useState(false);

  function renderContent() {
    if (!activeTab) {
      const addTab = useStore.getState().addTab;
      return (
        <div className="h-full flex flex-col items-center justify-center gap-4 text-text-3">
          <span className="text-[10px] tracking-widest uppercase text-accent/70">
            SELEKT · READY
          </span>
          <p className="text-[12px] text-text-3">
            Pick an object from the sidebar, or press{" "}
            <kbd
              onClick={() => setCommandOpen(true)}
              className="cursor-pointer text-[12px] text-accent bg-accent-soft border border-accent/30 rounded px-1.5 py-px hover:bg-accent-medium transition-colors"
            >
              ⌘P
            </kbd>
          </p>
          <button
            onClick={() => addTab({ id: `query-${Date.now()}`, type: "query", title: "SQL Query" })}
            className="mt-2 flex items-center gap-2 h-8 px-4 rounded border border-line hover:border-accent bg-panel hover:bg-accent-soft text-[11px] text-text-3 hover:text-accent transition-all"
          >
            New SQL Editor
            <kbd className="text-[11px] text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘T</kbd>
          </button>
        </div>
      );
    }
    switch (activeTab.type) {
      case "content":
        return <DataGrid key={activeTab.id} schema={activeTab.schema!} table={activeTab.table!} />;
      case "structure":
        return (
          <TableStructure schema={activeTab.schema!} table={activeTab.table!} />
        );
      case "query":
        return <SQLEditor />;
      case "activity":
        return <ActiveSessions />;
      case "chart":
        return activeTab.chartData ? (
          <div className="h-full flex flex-col bg-inset">
            <div className="shrink-0 flex items-center px-4 h-9 border-b border-line-soft">
              <span className="text-[12px] text-text-2 font-medium">{activeTab.title}</span>
            </div>
            <div className="flex-1 min-h-0 p-4">
              <AiChart spec={activeTab.chartData} height={undefined} />
            </div>
          </div>
        ) : null;
      default:
        return null;
    }
  }

  return (
    <div className="h-full flex flex-col bg-bg">
      <Toolbar />
      <div className="flex-1 min-h-0 flex flex-col">
        <TabBar />
        <div className="flex-1 min-h-0">
          <PanelGroup orientation="horizontal" id="pg-main">
            <Panel defaultSize="22%" minSize="15%" maxSize="38%">
              <Sidebar onCreateTable={() => setCreateTableOpen(true)} />
            </Panel>
            <PanelResizeHandle className="w-[3px] bg-transparent cursor-col-resize" />
            <Panel minSize="25%">
              <div className="h-full bg-inset">{renderContent()}</div>
            </Panel>
            {aiPanelOpen && (
              <>
                <PanelResizeHandle className="w-[3px] bg-transparent cursor-col-resize" />
                <Panel defaultSize="28%" minSize="20%" maxSize="45%">
                  <AiPanel />
                </Panel>
              </>
            )}
          </PanelGroup>
        </div>
      </div>
      {settingsOpen && <SettingsModal />}
      {historyOpen && <QueryHistory />}
      {createTableOpen && (
        <CreateTableDialog onClose={() => setCreateTableOpen(false)} />
      )}
    </div>
  );
}
