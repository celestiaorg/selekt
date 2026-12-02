import { useState, useCallback, useRef, useEffect } from "react";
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
import { ObjectDetail } from "./ObjectDetail";
import { NotifyMonitor } from "./NotifyMonitor";
import { getAppSetting, setAppSetting } from "@/lib/commands";
import { ErDiagram } from "./ErDiagram";
import { SchemaDiff } from "./SchemaDiff";
import { ReportView, ReportsList } from "./ReportView";
import {
  Panel,
  Group as PanelGroup,
  Separator as PanelResizeHandle,
  type PanelSize,
} from "react-resizable-panels";

export function DatabaseView() {
  const tabs = useStore((s) => s.tabs);
  const activeTabId = useStore((s) => s.activeTabId);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const historyOpen = useStore((s) => s.historyOpen);
  const setCommandOpen = useStore((s) => s.setCommandOpen);
  const aiPanelOpen = useStore((s) => s.aiPanelOpen);
  const sidebarsSwapped = useStore((s) => s.sidebarsSwapped);
  const activeTab = tabs.find((t) => t.id === activeTabId);
  const hasNotifyTab = tabs.some((t) => t.type === "notify");
  const connKey = useStore((s) => `${s.activeConnectionId}:${s.activeConnection?.database}`);
  const [createTableOpen, setCreateTableOpen] = useState(false);

  const sizesRef = useRef<Record<string, number>>({});
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    getAppSetting("panel_sizes").then((raw) => {
      if (raw) {
        try { sizesRef.current = JSON.parse(raw); } catch {}
      }
    });
  }, []);

  const handlePanelResize = useCallback(
    (size: PanelSize, id: string | number | undefined) => {
      if (id === "sidebar" || id === "ai") {
        sizesRef.current[id] = Math.round(size.inPixels);
        if (saveTimer.current) clearTimeout(saveTimer.current);
        saveTimer.current = setTimeout(() => {
          setAppSetting("panel_sizes", JSON.stringify(sizesRef.current)).catch(() => {});
        }, 300);
      }
    },
    [],
  );

  function renderContent() {
    if (!activeTab) {
      const addTab = useStore.getState().addTab;
      return (
        <div className="h-full flex flex-col items-center justify-center gap-4 text-text-3">
          <span className="text-tiny tracking-widest uppercase text-accent/70">
            SELEKT · READY
          </span>
          <p className="text-body text-text-3">
            Pick an object from the sidebar, or press{" "}
            <kbd
              onClick={() => setCommandOpen(true)}
              className="cursor-pointer text-body text-accent bg-accent-soft border border-accent/30 rounded px-1.5 py-px hover:bg-accent-medium transition-colors"
            >
              ⌘P
            </kbd>
          </p>
          <button
            onClick={() => addTab({ id: `query-${Date.now()}`, type: "query", title: "SQL Query" })}
            className="mt-2 flex items-center gap-2 h-8 px-4 rounded border border-line hover:border-accent bg-panel hover:bg-accent-soft text-small text-text-3 hover:text-accent transition-all"
          >
            New SQL Editor
            <kbd className="text-small text-text-3 bg-panel-2 border border-line rounded px-1.5 py-px">⌘T</kbd>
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
      case "object_detail":
        return activeTab.objectKind ? (
          <ObjectDetail
            key={activeTab.id}
            kind={activeTab.objectKind}
            schema={activeTab.schema!}
            name={activeTab.objectName!}
            meta={activeTab.objectMeta}
          />
        ) : null;
      case "chart":
        return activeTab.chartData ? (
          <div className="h-full flex flex-col bg-inset">
            <div className="shrink-0 flex items-center px-4 h-9 border-b border-line-soft bg-panel">
              <span className="text-body text-text-2 font-medium">{activeTab.title}</span>
            </div>
            <div className="flex-1 min-h-0 p-4">
              <AiChart spec={activeTab.chartData} height={undefined} />
            </div>
          </div>
        ) : null;
      case "report":
        return activeTab.reportId ? <ReportView key={activeTab.reportId} reportId={activeTab.reportId} rev={activeTab.reportRev} /> : null;
      case "reports":
        return <ReportsList />;
      case "erd":
        return <ErDiagram key={activeTab.id} schema={activeTab.schema!} />;
      case "schema-diff":
        return <SchemaDiff />;
      default:
        return null;
    }
  }

  return (
    <div className="h-full flex flex-col bg-bg">
      <Toolbar />
      <div className="flex-1 min-h-0 flex flex-col">
        <div className="flex-1 min-h-0">
          <PanelGroup
            orientation="horizontal"
            id="pg-main"
            key={String(sidebarsSwapped)}
          >
            {sidebarsSwapped && aiPanelOpen && (
              <>
                <Panel
                  id="ai"
                  defaultSize={sizesRef.current.ai ?? 448}
                  minSize={260}
                  maxSize={600}
                  groupResizeBehavior="preserve-pixel-size"
                  onResize={handlePanelResize}
                >
                  <AiPanel />
                </Panel>
                <PanelResizeHandle className="w-[3px] bg-transparent cursor-col-resize" />
              </>
            )}
            {!sidebarsSwapped && (
              <>
                <Panel
                  id="sidebar"
                  defaultSize={sizesRef.current.sidebar ?? 280}
                  minSize={200}
                  maxSize={500}
                  groupResizeBehavior="preserve-pixel-size"
                  onResize={handlePanelResize}
                >
                  <Sidebar onCreateTable={() => setCreateTableOpen(true)} />
                </Panel>
                <PanelResizeHandle className="w-[3px] bg-transparent cursor-col-resize" />
              </>
            )}
            <Panel id="content" minSize={300}>
              <div className="h-full flex flex-col bg-inset">
                <TabBar />
                <div className="flex-1 min-h-0">
                  {renderContent()}
                  {hasNotifyTab && (
                    <div hidden={activeTab?.type !== "notify"} className="h-full">
                      <NotifyMonitor key={connKey} />
                    </div>
                  )}
                </div>
              </div>
            </Panel>
            {!sidebarsSwapped && aiPanelOpen && (
              <>
                <PanelResizeHandle className="w-[3px] bg-transparent cursor-col-resize" />
                <Panel
                  id="ai"
                  defaultSize={sizesRef.current.ai ?? 448}
                  minSize={260}
                  maxSize={600}
                  groupResizeBehavior="preserve-pixel-size"
                  onResize={handlePanelResize}
                >
                  <AiPanel />
                </Panel>
              </>
            )}
            {sidebarsSwapped && (
              <>
                <PanelResizeHandle className="w-[3px] bg-transparent cursor-col-resize" />
                <Panel
                  id="sidebar"
                  defaultSize={sizesRef.current.sidebar ?? 280}
                  minSize={200}
                  maxSize={500}
                  groupResizeBehavior="preserve-pixel-size"
                  onResize={handlePanelResize}
                >
                  <Sidebar onCreateTable={() => setCreateTableOpen(true)} />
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
